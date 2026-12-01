use gpui::Action;

use super::{BindingPolicy, Condition, Scope};
use moe_macros::ActionCatalog;

/// 当前会话的草稿动作。
#[derive(Action, ActionCatalog, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
#[moe_action(scope = Scope::Terminal, when = Condition::Ready(Some("draft_editing")), binding = BindingPolicy::Configurable)]
pub(crate) enum DraftShortcut {
    /// 把当前草稿提交给 Shell。
    #[moe_action(id = "draft.submit")]
    Submit,
    /// 在光标位置插入一行。
    #[moe_action(id = "draft.newline", when = Condition::Ready(Some("draft_multiline")))]
    Newline,
}
