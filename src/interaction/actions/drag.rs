use gpui::Action;

use super::{ActionSpec, BindingPolicy, Condition, Scope};

/// 取消窗口内当前的拖拽手势。
#[derive(Action, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
pub(crate) struct CancelDrag;

pub(super) const ACTIONS: &[ActionSpec] = &[ActionSpec {
    id: "interaction.drag.cancel",
    scope: Scope::Window,
    condition: Condition::Dragging,
    policy: BindingPolicy::Fixed,
    create: || Box::new(CancelDrag),
}];
