//! 连接 Shell、PTY 和终端网格，统一处理输入、协议回复和退出。

mod draft;
mod id;
mod lifecycle;
mod pty;
#[cfg(test)]
mod tests;

use crate::{
    logging::{Field, Kind, Level, Logger},
    shell::{DraftChannel, DraftEvent},
    terminal::{Screen, SelectionChange, palette},
};
use alacritty_terminal::{
    event::{Event, WindowSize},
    term::{Term, TermMode},
    tty::Options,
};
pub(crate) use draft::Draft;
use futures::channel::mpsc::UnboundedReceiver;
pub(crate) use id::SessionId;
pub(crate) use lifecycle::EndReason;
use lifecycle::Lifecycle;
pub(crate) use pty::SessionEvent;
use pty::{PtyWorker, TerminalEvents};
use std::{io, path::PathBuf};

/// Shell 已解析，但 PTY 或子进程启动失败。
#[derive(Debug, thiserror::Error)]
#[error("could not start shell {}: {source}", .program.display())]
pub(crate) struct StartError {
    /// 已解析的程序路径。
    pub(crate) program: PathBuf,
    /// PTY 或操作系统返回的错误。
    #[source]
    pub(crate) source: io::Error,
}

/// 工作区需要处理的会话变化。
pub(crate) enum SessionUpdate {
    /// 网格或光标改变，需要重绘。
    Redraw,
    /// 草稿或运行状态改变，需要更新终端和页签栏。
    DraftChanged,
    /// 更新窗口标题，空值表示恢复默认标题。
    Title(Option<String>),
    /// PTY 已释放，可以移除会话。
    Finished(EndReason),
}

/// 在本地 PTY 上运行的终端会话。
pub(crate) struct Session {
    /// 会话创建时分配的内部编号。
    id: SessionId,
    /// 会话事件使用的诊断入口。
    logger: Logger,
    /// Alacritty 驱动的终端网格。
    screen: Screen<TerminalEvents>,
    /// 已提交给 PTY 的尺寸。行列以单元格计，字宽及行高以物理像素计。
    size: WindowSize,
    /// 工作线程的控制句柄。
    worker: PtyWorker,
    /// 事件发送端，记录重绘提醒是否正在等待消费。
    events: TerminalEvents,
    /// 运行及关闭状态。
    lifecycle: Lifecycle,
    /// 由当前会话独占的受管提示符和草稿。
    draft: Option<Draft>,
    /// Shell 报告的最后确认目录，初始为用于启动的目录。
    directory: Option<PathBuf>,
}

impl Session {
    /// 启动默认尺寸的本地会话。
    pub(crate) fn start(
        id: SessionId,
        options: Options,
        logger: Logger,
        draft: Option<DraftChannel>,
    ) -> io::Result<(Self, UnboundedReceiver<SessionEvent>)> {
        let size = WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 19,
        };
        let (events, receiver) =
            TerminalEvents::channel(draft.as_ref().map(DraftChannel::event_prefix));
        let screen = Screen::new(size, events.clone());
        let options_directory = options.working_directory.clone();
        let worker = PtyWorker::start(options, size, &screen, events.clone())?;
        Ok((
            Self {
                id,
                logger,
                screen,
                size,
                worker,
                events,
                lifecycle: Lifecycle::default(),
                draft: draft.map(Draft::new),
                directory: options_directory,
            },
            receiver,
        ))
    }

    /// 返回会话身份，切换页签时保持不变。
    pub(crate) fn id(&self) -> SessionId {
        self.id
    }

    /// 当前会话的草稿能力。
    pub(crate) fn draft(&self) -> Option<&Draft> {
        self.draft.as_ref()
    }

    /// 编辑当前会话的本地草稿。
    pub(crate) fn draft_mut(&mut self) -> Option<&mut Draft> {
        self.draft.as_mut()
    }

    /// 返回已知的工作目录，供关窗捕获快照。
    pub(crate) fn directory(&self) -> Option<&std::path::Path> {
        self.directory.as_deref()
    }

    /// 更新受管草稿对后续输入的换行限制。
    pub(crate) fn set_multiline(&mut self, enabled: bool) {
        if let Some(draft) = &mut self.draft {
            draft.set_multiline(enabled);
        }
    }

    /// 对当前提示符提交一次。锚点丢失时保留草稿，等待重新确认。
    pub(crate) fn submit_draft(&mut self) -> io::Result<Option<u64>> {
        let Some(draft) = &mut self.draft else {
            return Ok(None);
        };
        self.screen.read(|term| {
            if draft.anchor().is_some_and(|anchor| {
                !term.mode().contains(TermMode::ALT_SCREEN) && anchor.locate(term.grid()).is_some()
            }) {
                draft.submit()
            } else {
                Ok(None)
            }
        })
    }

    /// 仅在需要用户知道提交异常时给现有通知区域提供消息。
    pub(crate) fn draft_notice(&self) -> Option<&str> {
        let draft = self.draft()?;
        draft.notice().or_else(|| {
            (draft.editing()
                && !draft.contents().0.is_empty()
                && !draft.anchor().is_some_and(|anchor| {
                    self.screen.read(|term| {
                        !term.mode().contains(TermMode::ALT_SCREEN)
                            && anchor.locate(term.grid()).is_some()
                    })
                }))
            .then_some("Prompt position unavailable · Draft kept")
        })
    }

    /// 是否仍接收按键、鼠标与输入法提交。
    pub(crate) fn is_running(&self) -> bool {
        self.lifecycle.is_running()
    }

    /// 改变此会话本地回滚位置，增量以终端行为单位。
    pub(crate) fn scroll(&self, lines: i32) {
        self.screen.scroll(lines);
    }

    /// 更新当前会话的本地选区，客户端据返回值决定是否重绘。
    pub(crate) fn change_selection(&self, change: SelectionChange) -> bool {
        self.screen.change_selection(change)
    }

    /// 返回历史回滚行数，用于滚轮与鼠标上报的优先级判断。
    pub(crate) fn display_offset(&self) -> usize {
        self.screen.read(|term| term.grid().display_offset())
    }

    /// 运行期间向 PTY 提交已编码的输入。
    pub(crate) fn write(&self, bytes: Vec<u8>) {
        if self.lifecycle.is_running() {
            self.worker.write(bytes);
        }
    }

    /// 读取当前终端模式，供输入路由使用。
    pub(crate) fn mode(&self) -> TermMode {
        self.screen.read(|term| *term.mode())
    }

    /// 短暂读取网格，在返回后释放锁。
    pub(crate) fn read_screen<R>(&self, read: impl FnOnce(&Term<TerminalEvents>) -> R) -> R {
        self.screen.read(read)
    }

    /// 将尺寸变更同步到 PTY 和网格。
    pub(crate) fn fit(&mut self, next: WindowSize) {
        let current = self.size;
        if !self.lifecycle.is_running()
            || (
                current.num_cols,
                current.num_lines,
                current.cell_width,
                current.cell_height,
            ) == (
                next.num_cols,
                next.num_lines,
                next.cell_width,
                next.cell_height,
            )
        {
            return;
        }
        let (level, kind, summary) = if self.screen.resize(next, || self.worker.resize(next)) {
            self.size = next;
            (Level::Debug, Kind::SessionResized, "Resized the terminal")
        } else {
            (
                Level::Warn,
                Kind::SessionResizeFailed,
                "The PTY could not accept the resize request",
            )
        };
        if self.logger.enabled(level) {
            crate::logging::event!(
                self.logger,
                level,
                kind,
                self.id.subject(),
                summary,
                [
                    Field::number("columns", next.num_cols),
                    Field::number("rows", next.num_lines),
                ],
            );
        }
    }

    /// 发起关闭。返回值表示界面是否可以立即销毁。
    pub(crate) fn request_close(&mut self) -> bool {
        if self.lifecycle.begin_close(EndReason::Requested) {
            self.worker.shutdown();
            crate::logging::debug!(
                self.logger,
                Kind::SessionClosing,
                self.id.subject(),
                "Closing the session",
                [],
            );
        }
        self.lifecycle == Lifecycle::Finished
    }

    /// 处理协议回复、输出更新和关闭事件。
    pub(crate) fn handle_event(&mut self, event: SessionEvent) -> Option<SessionUpdate> {
        match event {
            SessionEvent::Terminal(Event::Wakeup) => {
                self.events.redraw_handled();
                Some(SessionUpdate::Redraw)
            }
            SessionEvent::Draft(event, anchor) => {
                let draft = self.draft.as_mut()?;
                let (event, directory) = match event {
                    DraftEvent::PromptDirectory(id, directory) => (
                        id.map_or(DraftEvent::Ready, DraftEvent::ReadyAfterRun),
                        Some(directory),
                    ),
                    event => (event, None),
                };
                if !draft.handle_event(event, anchor) {
                    return None;
                }
                if let Some(directory) = directory {
                    self.directory = Some(directory);
                }
                Some(SessionUpdate::Redraw)
            }
            SessionEvent::Terminal(Event::Title(title)) => Some(SessionUpdate::Title(Some(title))),
            SessionEvent::Terminal(Event::ResetTitle) => Some(SessionUpdate::Title(None)),
            SessionEvent::Terminal(Event::PtyWrite(text)) => {
                self.worker.write(text.into_bytes());
                None
            }
            SessionEvent::Terminal(Event::TextAreaSizeRequest(reply)) => {
                self.worker.write(reply(self.size).into_bytes());
                None
            }
            SessionEvent::Terminal(Event::ColorRequest(index, reply)) => {
                let rgb = self
                    .screen
                    .read(|term| palette::reported(index, term.colors()));
                self.worker.write(reply(rgb).into_bytes());
                None
            }
            SessionEvent::Terminal(Event::ChildExit(status)) => {
                self.lifecycle.begin_close(EndReason::Shell(Some(status)));
                None
            }
            SessionEvent::Terminal(Event::Exit) => {
                self.lifecycle.begin_close(EndReason::Shell(None));
                None
            }
            SessionEvent::Terminal(_) => None,
            SessionEvent::WorkerStopped { panicked } => {
                let reason = self.lifecycle.finish(panicked)?;
                self.report_finished(reason);
                Some(SessionUpdate::Finished(reason))
            }
        }
    }

    /// 在工作线程释放 PTY 之后记录最终退出状态。
    fn report_finished(&self, reason: EndReason) {
        let (level, kind, summary, fields) = match reason {
            EndReason::Requested => (Level::Info, Kind::SessionExited, "Session closed", vec![]),
            EndReason::Shell(status) => {
                let mut fields = Vec::new();
                if let Some(status) = status {
                    if let Some(code) = status.code() {
                        fields.push(Field::signed("code", code));
                    }
                    #[cfg(unix)]
                    {
                        use std::os::unix::process::ExitStatusExt;
                        if let Some(signal) = status.signal() {
                            fields.push(Field::signed("signal", signal));
                        }
                    }
                }
                (Level::Info, Kind::SessionExited, "Shell exited", fields)
            }
            EndReason::PtyStopped | EndReason::PtyPanicked => (
                Level::Error,
                Kind::SessionFailed,
                reason.error_message().unwrap_or("PTY failed"),
                vec![],
            ),
        };
        crate::logging::event!(self.logger, level, kind, self.id.subject(), summary, fields);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // 启动失败等路径也要请求结束，资源由后台线程回收。
        self.request_close();
    }
}
