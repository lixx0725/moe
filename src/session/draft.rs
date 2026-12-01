//! 受管提示符的草稿、单次提交与最小执行记录。

use std::io;

use crate::{
    input::Key,
    shell::{DraftChannel, DraftEvent},
    terminal::PromptAnchor,
};

/// 当前受管提示符的输入归属。
enum Phase {
    /// 等待 PowerShell 首次报告。
    Starting,
    /// 草稿可以编辑和提交。
    Ready,
    /// 已发布请求，Shell 尚未确认。
    Pending {
        /// 本会话的提交身份。
        id: u64,
        /// 超过等待时限后显示未知状态。
        delayed: bool,
    },
    /// Shell 已接受原文，前台输入归 PTY。
    Running {
        /// 本会话的执行身份。
        id: u64,
    },
}

/// 每个会话保留的草稿和执行状态。
pub(crate) struct Draft {
    /// 独占的 Shell 提交通道。
    channel: DraftChannel,
    /// 当前输入归属。
    phase: Phase,
    /// 尚未获 Shell 接受的 UTF-8 草稿。
    text: String,
    /// 光标所在的 UTF-8 字节边界。
    cursor: usize,
    /// 下一个可用提交身份。
    next_id: u64,
    /// 当前提示符的身份与输入锚点。
    prompt: Option<(u64, PromptAnchor)>,
    /// 需要用户处理的提交错误。
    notice: Option<String>,
}

impl Draft {
    /// 等待 Shell 报告，不从普通终端输出推断提示符。
    pub(super) fn new(channel: DraftChannel) -> Self {
        Self {
            channel,
            phase: Phase::Starting,
            text: String::new(),
            cursor: 0,
            next_id: 1,
            prompt: None,
            notice: None,
        }
    }

    /// 是否允许本地编辑。
    pub(crate) fn editing(&self) -> bool {
        matches!(self.phase, Phase::Ready)
    }

    /// 受管会话只在前台运行时转交终端输入。
    pub(crate) fn accepts_terminal_input(&self) -> bool {
        matches!(self.phase, Phase::Running { .. })
    }

    /// 提示符就绪和等待确认时都在原处保留草稿。
    pub(crate) fn anchor(&self) -> Option<&PromptAnchor> {
        self.prompt.as_ref().map(|(_, anchor)| anchor)
    }

    /// 返回原始草稿和光标位置，供界面绘制。
    pub(crate) fn contents(&self) -> (&str, usize) {
        (&self.text, self.cursor)
    }

    /// 把粘贴及输入法提交转成草稿文本。
    pub(crate) fn insert(&mut self, text: &str) {
        let text: String = text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .chars()
            .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
            .collect();
        self.text.insert_str(self.cursor, &text);
        self.cursor += text.len();
    }

    /// 编辑键使用字节边界移动，保留多字节文本。
    pub(crate) fn edit_key(&mut self, key: Key<'_>) -> bool {
        let before = &self.text[..self.cursor];
        let after = &self.text[self.cursor..];
        let prev = before.char_indices().next_back().map_or(0, |(i, _)| i);
        let next = self.cursor + after.chars().next().map_or(0, char::len_utf8);
        let start = before.rfind('\n').map_or(0, |index| index + 1);
        let end = self.cursor + after.find('\n').unwrap_or(after.len());
        match key {
            Key::Left => self.cursor = prev,
            Key::Right => self.cursor = next,
            Key::Home => self.cursor = start,
            Key::End => self.cursor = end,
            Key::Backspace => {
                self.text.replace_range(prev..self.cursor, "");
                self.cursor = prev;
            }
            Key::Delete => self.text.replace_range(self.cursor..next, ""),
            Key::Up | Key::Down => {
                let column = self.text[start..self.cursor].chars().count();
                let (from, to) = if matches!(key, Key::Up) && start > 0 {
                    let to = start - 1;
                    (self.text[..to].rfind('\n').map_or(0, |i| i + 1), to)
                } else if matches!(key, Key::Down) && end < self.text.len() {
                    let from = end + 1;
                    let length = self.text[from..]
                        .find('\n')
                        .unwrap_or(self.text.len() - from);
                    let to = from + length;
                    (from, to)
                } else {
                    return true;
                };
                self.cursor = self.text[from..to]
                    .char_indices()
                    .nth(column)
                    .map_or(to, |(index, _)| from + index);
            }
            Key::Tab => self.insert("\t"),
            _ => return false,
        }
        true
    }

    /// 发布一次当前草稿，确认前保留原文。
    pub(crate) fn submit(&mut self) -> io::Result<Option<u64>> {
        if !self.editing() || self.text.trim().is_empty() {
            return Ok(None);
        }
        let Some((prompt_id, _)) = self.prompt else {
            return Ok(None);
        };
        let id = self.next_id;
        self.channel.submit(prompt_id, id, &self.text)?;
        self.next_id += 1;
        self.phase = Phase::Pending { id, delayed: false };
        self.notice = None;
        Ok(Some(id))
    }

    /// 超时仅提示未知，不自动交付第二次。
    pub(crate) fn submission_delayed(&mut self, id: u64) -> bool {
        if let Phase::Pending {
            id: pending,
            delayed,
        } = &mut self.phase
            && id == *pending
        {
            *delayed = true;
            return true;
        }
        false
    }

    /// 只让与当前提交匹配的事件移动状态。
    pub(super) fn handle_event(&mut self, event: DraftEvent, anchor: Option<PromptAnchor>) {
        match (&self.phase, event) {
            (Phase::Starting, DraftEvent::Ready) => {
                self.prompt = anchor.map(|anchor| (0, anchor));
                self.phase = Phase::Ready;
            }
            (Phase::Pending { id, .. }, DraftEvent::Start(received)) if *id == received => {
                self.text.clear();
                self.cursor = 0;
                self.prompt = None;
                self.phase = Phase::Running { id: received };
            }
            (Phase::Pending { id, .. }, DraftEvent::Reject(received, message))
                if *id == received =>
            {
                self.notice = Some(message);
                self.phase = Phase::Ready;
            }
            (
                Phase::Running { id } | Phase::Pending { id, .. },
                DraftEvent::ReadyAfterRun(received),
            ) if *id == received => {
                // 就绪回执也能确认未单独送达的执行开始。
                self.text.clear();
                self.cursor = 0;
                self.prompt = anchor.map(|anchor| (received, anchor));
                self.phase = Phase::Ready;
            }
            _ => {}
        }
    }

    /// 提交文件无法写入时保留原文和错误。
    pub(crate) fn report_submit_error(&mut self, error: &io::Error) {
        self.notice = Some(format!("Cannot submit draft: {error}"));
    }

    /// 只在提交有错误或确认超时时提供反馈。
    pub(crate) fn notice(&self) -> Option<&str> {
        match self.phase {
            Phase::Ready => self.notice.as_deref(),
            Phase::Pending { delayed: true, .. } => Some("Submission unconfirmed · Draft kept"),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_receipt_confirms_a_run_even_when_start_notification_is_lost() {
        let mut draft = Draft::new(DraftChannel::new().unwrap());
        let mut grid = alacritty_terminal::grid::Grid::new(3, 10, 0);
        draft.handle_event(DraftEvent::Ready, Some(PromptAnchor::capture(&mut grid)));
        draft.insert("Get-Location");
        assert_eq!(draft.submit().unwrap(), Some(1));
        draft.handle_event(DraftEvent::ReadyAfterRun(2), None);
        assert_eq!(draft.contents().0, "Get-Location");
        draft.handle_event(
            DraftEvent::ReadyAfterRun(1),
            Some(PromptAnchor::capture(&mut grid)),
        );
        assert!(draft.editing());
        assert_eq!(draft.contents(), ("", 0));
        assert_eq!(draft.notice(), None);
    }
}
