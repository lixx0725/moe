use gpui::Action;

use super::{BindingPolicy, Condition, Scope};
use moe_macros::ActionCatalog;

/// 取消窗口内当前的拖拽手势。
#[derive(Action, ActionCatalog, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
#[moe_action(id = "interaction.drag.cancel", scope = Scope::Window, when = Condition::Dragging, binding = BindingPolicy::Fixed)]
pub(crate) struct CancelDrag;
