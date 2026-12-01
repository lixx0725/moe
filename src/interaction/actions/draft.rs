use gpui::Action;

use super::{ActionSpec, BindingPolicy, Condition, Scope};

/// 当前会话的草稿动作。
#[derive(Action, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
pub(crate) enum DraftShortcut {
    /// 把当前草稿提交给 Shell。
    Submit,
    /// 在光标位置插入一行。
    Newline,
}

pub(super) const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: "draft.submit",
        scope: Scope::Terminal,
        condition: Condition::Ready(Some("draft_editing")),
        policy: BindingPolicy::Configurable,
        create: || Box::new(DraftShortcut::Submit),
    },
    ActionSpec {
        id: "draft.newline",
        scope: Scope::Terminal,
        condition: Condition::Ready(Some("draft_editing")),
        policy: BindingPolicy::Configurable,
        create: || Box::new(DraftShortcut::Newline),
    },
];
