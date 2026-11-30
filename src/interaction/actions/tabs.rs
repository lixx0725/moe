use gpui::Action;

use super::{ActionSpec, BindingPolicy, Condition, Scope};
use crate::workspace::TabDirection;

/// 由工作区接收的页签动作，执行时按当前布局解析页签。
#[derive(Action, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
pub(crate) enum TabShortcut {
    /// 用默认 Profile 创建页签。
    NewTab,
    /// 关闭当前活动页签。
    CloseActiveTab,
    /// 按给定方向切换页签。
    SelectTab(TabDirection),
}

pub(super) const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: "tab.new",
        scope: Scope::Window,
        condition: Condition::Ready(None),
        policy: BindingPolicy::Configurable,
        create: || Box::new(TabShortcut::NewTab),
    },
    ActionSpec {
        id: "tab.close",
        scope: Scope::Window,
        condition: Condition::Ready(None),
        policy: BindingPolicy::Configurable,
        create: || Box::new(TabShortcut::CloseActiveTab),
    },
    ActionSpec {
        id: "tab.select.next",
        scope: Scope::Window,
        condition: Condition::Ready(None),
        policy: BindingPolicy::Configurable,
        create: || Box::new(TabShortcut::SelectTab(TabDirection::Next)),
    },
    ActionSpec {
        id: "tab.select.previous",
        scope: Scope::Window,
        condition: Condition::Ready(None),
        policy: BindingPolicy::Configurable,
        create: || Box::new(TabShortcut::SelectTab(TabDirection::Previous)),
    },
];
