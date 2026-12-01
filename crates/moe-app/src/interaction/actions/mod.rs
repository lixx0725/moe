//! 汇总按业务域登记的动作，提供统一的枚举和查找入口。

mod draft;
mod drag;
mod picker;
mod profile;
mod tabs;
mod terminal;

use gpui::{Action, KeyBindingContextPredicate};
use std::collections::BTreeSet;

use super::Scope;

pub(crate) use draft::DraftShortcut;
pub(crate) use drag::CancelDrag;
pub(crate) use picker::PickerShortcut;
pub(crate) use profile::OpenProfilePicker;
pub(crate) use tabs::TabShortcut;
pub(crate) use terminal::TerminalShortcut;

/// 每组绑定的用户修改权限。
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum BindingPolicy {
    /// 用户可以替换键位或清除该组绑定。
    Configurable,
    /// 保留内置键位，生效时优先于用户配置。
    Fixed,
}

/// 从焦点路径读取的绑定条件。
#[derive(Clone, Copy)]
pub(super) enum Condition {
    /// 正常交互，输入法、拖拽和选择器持有输入时让出按键。
    Ready(Option<&'static str>),
    /// 仅在应用内拖拽期间接收按键。
    Dragging,
    /// 由具有选择器焦点的组件接收按键。
    Picking,
}

impl Condition {
    /// 由 GPUI 按当前焦点树计算条件。
    pub(super) fn predicate(self, scope: Scope) -> KeyBindingContextPredicate {
        let scope = scope.name();
        let expression = match self {
            Self::Ready(Some(extra)) => {
                format!("{scope} && !composing && !dragging && !picker_open && ({extra})")
            }
            Self::Ready(None) => format!("{scope} && !composing && !dragging && !picker_open"),
            Self::Dragging => format!("{scope} && dragging && !picker_open"),
            Self::Picking => scope.to_owned(),
        };
        KeyBindingContextPredicate::parse(&expression).expect("有效的内置作用域")
    }

    /// 正常交互、拖拽与选择器互斥。同一阶段的附加条件可能同时成立。
    pub(super) fn may_overlap(self, other: Self) -> bool {
        match self {
            Self::Ready(_) => matches!(other, Self::Ready(_)),
            Self::Dragging => matches!(other, Self::Dragging),
            Self::Picking => matches!(other, Self::Picking),
        }
    }
}

/// 配置引用的动作及其输入路由规则。执行仍由收到动作的组件负责。
pub(super) struct ActionSpec {
    /// 跨版本稳定的 ID，供默认键表和用户配置引用。
    pub(super) id: &'static str,
    /// 接收动作的焦点区域。
    pub(super) scope: Scope,
    /// 路由时需要匹配的组件状态。
    pub(super) condition: Condition,
    /// 用户是否可以修改或清除键位。
    pub(super) policy: BindingPolicy,
    /// 为各个键位构造独立的 GPUI 动作值。
    pub(super) create: fn() -> Box<dyn Action>,
}

const GROUPS: &[&[ActionSpec]] = &[
    TabShortcut::CATALOG,
    TerminalShortcut::CATALOG,
    CancelDrag::CATALOG,
    OpenProfilePicker::CATALOG,
    PickerShortcut::CATALOG,
    DraftShortcut::CATALOG,
];

/// 按注册顺序枚举全部动作。
pub(super) fn all() -> impl Iterator<Item = &'static ActionSpec> {
    GROUPS.iter().flat_map(|group| group.iter())
}

/// 用配置中的 ID 查找动作。
pub(super) fn find(id: &str) -> Option<&'static ActionSpec> {
    all().find(|action| action.id == id)
}

/// 返回第一个重复 ID，避免不同组件争用同一个配置键。
pub(super) fn duplicate_id(
    actions: impl IntoIterator<Item = &'static ActionSpec>,
) -> Option<&'static str> {
    let mut seen = BTreeSet::new();
    actions
        .into_iter()
        .map(|action| action.id)
        .find(|id| !seen.insert(*id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_ids_are_unique_across_domains() {
        assert_eq!(duplicate_id(all()), None);
        let copy = find("terminal.copy").unwrap();
        assert_eq!(duplicate_id([copy, copy]), Some("terminal.copy"));
    }
}
