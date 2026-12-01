use gpui::Action;

use super::{ActionSpec, BindingPolicy, Condition, Scope};
use crate::workspace::TabDirection;

/// 由工作区接收的页签动作，执行时按当前布局解析页签。
#[derive(Action, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
pub(crate) enum TabShortcut {
    /// 用默认 Profile 创建页签。
    New,
    /// 关闭当前活动页签。
    CloseActive,
    /// 按给定方向切换页签。
    Select(TabDirection),
}

pub(super) const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: "tab.new",
        scope: Scope::Window,
        condition: Condition::Ready(None),
        policy: BindingPolicy::Configurable,
        create: || Box::new(TabShortcut::New),
    },
    ActionSpec {
        id: "tab.close",
        scope: Scope::Window,
        condition: Condition::Ready(None),
        policy: BindingPolicy::Configurable,
        create: || Box::new(TabShortcut::CloseActive),
    },
    ActionSpec {
        id: "tab.select.next",
        scope: Scope::Window,
        condition: Condition::Ready(None),
        policy: BindingPolicy::Configurable,
        create: || Box::new(TabShortcut::Select(TabDirection::Next)),
    },
    ActionSpec {
        id: "tab.select.previous",
        scope: Scope::Window,
        condition: Condition::Ready(None),
        policy: BindingPolicy::Configurable,
        create: || Box::new(TabShortcut::Select(TabDirection::Previous)),
    },
];
