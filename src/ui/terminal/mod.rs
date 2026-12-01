//! 接入单个终端会话的事件与原生输入。

mod draft;
mod draft_layout;
mod ime;
mod pointer;
mod render;

use alacritty_terminal::term::TermMode;
use futures::{StreamExt, channel::mpsc::UnboundedReceiver};
use gpui::{
    ClipboardItem, Context, EventEmitter, FocusHandle, Font, FontFeatures, KeyDownEvent, Pixels,
    Point, Size, Window, font, px, size,
};
use std::ops::Range;

use self::{pointer::PointerState, render::Caret};
use crate::{
    interaction::{self, InteractionContext, Scope, TerminalShortcut},
    platform,
    session::{Session, SessionEvent, SessionUpdate},
    terminal::{SelectionChange, input},
};

/// 绘制一个会话并保存属于它的原生输入状态。
pub(super) struct TerminalView {
    /// 当前终端的原生键盘焦点。
    focus: FocusHandle,
    /// 终端网格、协议和 PTY 生命周期。
    session: Session,
    /// 已选择的终端字体。
    font: Font,
    /// 单元格的逻辑像素尺寸。
    cell: Size<Pixels>,
    /// 网格左上角的逻辑像素坐标。
    origin: Point<Pixels>,
    /// 当前帧可见的光标位置。
    cursor: Option<Caret>,
    /// 草稿续行使网格在当前视图上移的行数。
    draft_viewport_top: usize,
    /// 草稿续行在绘制中插入的行区间。
    draft_rows: Range<usize>,
    /// 最近同步给工作区的草稿异常说明。
    draft_notice: Option<String>,
    /// 当前滚轮累积量和鼠标上报状态。
    pointer: PointerState,
    /// 输入法尚未确认的文本。
    marked: String,
    /// 输入法选区，使用 UTF-16 码元索引。
    marked_selection: Range<usize>,
}

const FONT_SIZE: Pixels = px(14.);

impl EventEmitter<SessionUpdate> for TerminalView {}

impl TerminalView {
    /// 初始化终端度量，并持续驱动本会话的事件，包括隐藏页签。
    pub(super) fn new(
        session: Session,
        mut events: UnboundedReceiver<SessionEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let mut font = font(platform::terminal_font());
        font.features = FontFeatures::disable_ligatures();
        let text = cx.text_system();
        let advance = text
            .advance(text.resolve_font(&font), FONT_SIZE, 'M')
            .map_or(px(8.4), |size| size.width.max(px(1.)));
        cx.on_blur(&focus, window, |view, _, cx| {
            view.deactivate();
            cx.notify();
        })
        .detach();
        cx.observe_window_activation(window, |view, window, cx| {
            if !window.is_window_active() {
                view.deactivate();
                cx.notify();
            }
        })
        .detach();
        cx.spawn_in(window, async move |view, cx| {
            while let Some(event) = events.next().await {
                let result = view.update_in(cx, |view, _, cx| view.on_event(event, cx));
                if !matches!(result, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        Self {
            focus,
            session,
            font,
            cell: size(advance, px(20.)),
            origin: Point::default(),
            cursor: None,
            draft_viewport_top: 0,
            draft_rows: 0..0,
            draft_notice: None,
            pointer: PointerState::default(),
            marked: String::new(),
            marked_selection: 0..0,
        }
    }

    /// 工作区将原生焦点交给活动终端。
    pub(super) fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// 向工作区提供需要反馈的草稿异常。
    pub(super) fn draft_notice(&self) -> Option<&str> {
        self.draft_notice.as_deref()
    }

    /// 只在异常反馈变化时重绘工作区。
    fn refresh_draft_notice(&mut self, cx: &mut Context<Self>) {
        let notice = self.session.draft_notice();
        if notice != self.draft_notice.as_deref() {
            self.draft_notice = notice.map(str::to_owned);
            cx.emit(SessionUpdate::DraftChanged);
        }
    }

    /// 页签失焦时清除临时输入，防止组合文字跨页签提交。
    pub(super) fn deactivate(&mut self) {
        self.marked.clear();
        self.marked_selection = 0..0;
        self.reset_pointer();
    }

    /// 转交关闭请求，等会话收尾。
    pub(super) fn request_close(&mut self) -> bool {
        self.session.request_close()
    }

    /// 网格重绘留在终端，标题和结束状态交给工作区。
    fn on_event(&mut self, event: SessionEvent, cx: &mut Context<Self>) -> bool {
        match self.session.handle_event(event) {
            Some(SessionUpdate::Redraw) => {
                cx.notify();
                self.refresh_draft_notice(cx);
            }
            Some(update) => {
                let finished = matches!(update, SessionUpdate::Finished(_));
                cx.emit(update);
                if finished {
                    cx.notify();
                    return false;
                }
            }
            None => {}
        }
        true
    }

    /// 路由按键，普通文本由原生输入处理器提交。
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.is_focused(window) && self.route_draft_key(event, window, cx) {
            return;
        }
        let context = InteractionContext {
            scope: if self.focus.is_focused(window) {
                Scope::Terminal
            } else {
                Scope::Window
            },
            composing: !self.marked.is_empty(),
            mode: self.session.mode(),
        };
        if let Some(bytes) = interaction::route_key(event, &context) {
            self.session.write(bytes);
            cx.stop_propagation();
        }
    }

    /// 重新检查焦点和选区，网格在上一帧之后变化时允许按键继续分发。
    fn shortcut(&mut self, action: &TerminalShortcut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) || !self.marked.is_empty() {
            cx.propagate();
            return;
        }
        match action {
            TerminalShortcut::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    if let Some(draft) = self.session.draft_mut() {
                        if draft.editing() {
                            draft.insert(&text);
                            self.draft_edited(cx);
                            return;
                        }
                        if !draft.accepts_terminal_input() {
                            return;
                        }
                    }
                    let bracketed = self.session.mode().contains(TermMode::BRACKETED_PASTE);
                    self.session.write(input::paste(&text, bracketed));
                }
            }
            TerminalShortcut::Copy => {
                match self.session.read_screen(|term| term.selection_to_string()) {
                    Some(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
                    None => cx.propagate(),
                }
            }
            TerminalShortcut::ClearSelection => {
                self.stop_selection_drag();
                if self.session.change_selection(SelectionChange::Clear) {
                    cx.notify();
                } else {
                    cx.propagate();
                }
            }
        }
    }
}
