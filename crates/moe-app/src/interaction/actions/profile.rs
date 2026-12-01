use gpui::Action;

use super::{BindingPolicy, Condition, Scope};
use moe_macros::ActionCatalog;

/// 打开当前工作区的 Shell Profile 选择器。
#[derive(Action, ActionCatalog, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
#[moe_action(id = "profile.picker.open", scope = Scope::Window, when = Condition::Ready(None), binding = BindingPolicy::Configurable)]
pub(crate) struct OpenProfilePicker;
