use gpui::Action;

use super::{BindingPolicy, Condition, Scope};
use moe_macros::ActionCatalog;

/// 由有焦点的终端组件接收的动作。
#[derive(Action, ActionCatalog, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
#[moe_action(scope = Scope::Terminal, when = Condition::Ready(None), binding = BindingPolicy::Configurable)]
pub(crate) enum TerminalShortcut {
    /// 从系统剪贴板粘贴文字。
    #[moe_action(id = "terminal.paste")]
    Paste,
    /// 将当前选区写入系统剪贴板。
    #[moe_action(id = "terminal.copy", when = Condition::Ready(Some("has_selection")))]
    Copy,
    /// 清除当前选区并结束选择手势。
    #[moe_action(id = "terminal.selection.clear", when = Condition::Ready(Some("has_selection")))]
    ClearSelection,
}
