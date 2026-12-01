use gpui::Action;

use super::{BindingPolicy, Condition, Scope};
use crate::workspace::TabDirection;
use moe_macros::ActionCatalog;

/// 由工作区接收的页签动作，执行时按当前布局解析页签。
#[derive(Action, ActionCatalog, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
#[moe_action(scope = Scope::Window, when = Condition::Ready(None), binding = BindingPolicy::Configurable)]
pub(crate) enum TabShortcut {
    /// 用默认 Profile 创建页签。
    #[moe_action(id = "tab.new")]
    New,
    /// 关闭当前活动页签。
    #[moe_action(id = "tab.close")]
    CloseActive,
    /// 按给定方向切换页签。
    #[moe_action(id = "tab.select.next", value = Self::Select(TabDirection::Next))]
    #[moe_action(id = "tab.select.previous", value = Self::Select(TabDirection::Previous))]
    Select(TabDirection),
}
