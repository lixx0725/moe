use gpui::Action;

use super::{ActionSpec, BindingPolicy, Condition, Scope};

/// 由有焦点的终端组件接收的动作。
#[derive(Action, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
pub(crate) enum TerminalShortcut {
    /// 从系统剪贴板粘贴文字。
    Paste,
    /// 将当前选区写入系统剪贴板。
    Copy,
    /// 清除当前选区并结束选择手势。
    ClearSelection,
}

pub(super) const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: "terminal.paste",
        scope: Scope::Terminal,
        condition: Condition::Ready(None),
        policy: BindingPolicy::Configurable,
        create: || Box::new(TerminalShortcut::Paste),
    },
    ActionSpec {
        id: "terminal.copy",
        scope: Scope::Terminal,
        condition: Condition::Ready(Some("has_selection")),
        policy: BindingPolicy::Configurable,
        create: || Box::new(TerminalShortcut::Copy),
    },
    ActionSpec {
        id: "terminal.selection.clear",
        scope: Scope::Terminal,
        condition: Condition::Ready(Some("has_selection")),
        policy: BindingPolicy::Configurable,
        create: || Box::new(TerminalShortcut::ClearSelection),
    },
];
