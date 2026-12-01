use gpui::Action;

use super::{BindingPolicy, Condition, Scope};
use moe_macros::ActionCatalog;

/// 由持有焦点的选择器接收，具体业务由组件执行。
#[derive(Action, ActionCatalog, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
#[moe_action(scope = Scope::Picker, when = Condition::Picking, binding = BindingPolicy::Fixed)]
pub(crate) enum PickerShortcut {
    /// 移到下一项。
    #[moe_action(id = "picker.select.next")]
    Next,
    /// 移到上一项。
    #[moe_action(id = "picker.select.previous")]
    Previous,
    /// 确认当前项。
    #[moe_action(id = "picker.confirm")]
    Confirm,
    /// 取消选择。
    #[moe_action(id = "picker.cancel")]
    Cancel,
}
