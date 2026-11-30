use gpui::Action;

use super::{ActionSpec, BindingPolicy, Condition, Scope};

/// 由持有焦点的选择器接收，具体业务由组件执行。
#[derive(Action, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
pub(crate) enum PickerShortcut {
    /// 移到下一项。
    Next,
    /// 移到上一项。
    Previous,
    /// 确认当前项。
    Confirm,
    /// 取消选择。
    Cancel,
}

pub(super) const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: "picker.select.next",
        scope: Scope::Picker,
        condition: Condition::Picking,
        policy: BindingPolicy::Fixed,
        create: || Box::new(PickerShortcut::Next),
    },
    ActionSpec {
        id: "picker.select.previous",
        scope: Scope::Picker,
        condition: Condition::Picking,
        policy: BindingPolicy::Fixed,
        create: || Box::new(PickerShortcut::Previous),
    },
    ActionSpec {
        id: "picker.confirm",
        scope: Scope::Picker,
        condition: Condition::Picking,
        policy: BindingPolicy::Fixed,
        create: || Box::new(PickerShortcut::Confirm),
    },
    ActionSpec {
        id: "picker.cancel",
        scope: Scope::Picker,
        condition: Condition::Picking,
        policy: BindingPolicy::Fixed,
        create: || Box::new(PickerShortcut::Cancel),
    },
];
