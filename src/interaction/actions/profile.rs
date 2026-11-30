use gpui::Action;

use super::{ActionSpec, BindingPolicy, Condition, Scope};

/// 打开当前工作区的 Shell Profile 选择器。
#[derive(Action, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
pub(crate) struct OpenProfilePicker;

pub(super) const ACTIONS: &[ActionSpec] = &[ActionSpec {
    id: "profile.picker.open",
    scope: Scope::Window,
    condition: Condition::Ready(None),
    policy: BindingPolicy::Configurable,
    create: || Box::new(OpenProfilePicker),
}];
