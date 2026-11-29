//! 注册用户可见的动作身份，合并默认键位与用户配置，再交给 GPUI 分发。

use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate, OperatingSystem};
use std::{fs, io, path::Path, rc::Rc};
use thiserror::Error;

use super::Scope;
use crate::workspace::TabDirection;

/// 配置和界面共用的稳定动作标识。执行目标在动作触发时由所属组件解析。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ActionId {
    /// 在当前窗口创建页签。
    TabNew,
    /// 关闭当前活动页签。
    TabClose,
    /// 切换到下一个可用页签。
    TabSelectNext,
    /// 切换到上一个可用页签。
    TabSelectPrevious,
    /// 将剪贴板文字粘贴到获得焦点的会话。
    TerminalPaste,
    /// 复制获得焦点的会话的选区。
    TerminalCopy,
    /// 清除获得焦点的会话的选区。
    TerminalSelectionClear,
    /// 取消正在进行的应用内拖拽。
    DragCancel,
}

impl ActionId {
    /// 配置文件引用的稳定字符串，独立于 Rust 和 GPUI 类型名。
    const fn as_str(self) -> &'static str {
        match self {
            Self::TabNew => "tab.new",
            Self::TabClose => "tab.close",
            Self::TabSelectNext => "tab.select.next",
            Self::TabSelectPrevious => "tab.select.previous",
            Self::TerminalPaste => "terminal.paste",
            Self::TerminalCopy => "terminal.copy",
            Self::TerminalSelectionClear => "terminal.selection.clear",
            Self::DragCancel => "interaction.drag.cancel",
        }
    }

    /// 将一个公开 ID 解析成由对应组件接收的快捷键动作。
    fn shortcut(self) -> Box<dyn Action> {
        match self {
            Self::TabNew => Box::new(WindowShortcut::NewTab),
            Self::TabClose => Box::new(WindowShortcut::CloseActiveTab),
            Self::TabSelectNext => Box::new(WindowShortcut::SelectTab(TabDirection::Next)),
            Self::TabSelectPrevious => Box::new(WindowShortcut::SelectTab(TabDirection::Previous)),
            Self::TerminalPaste => Box::new(TerminalShortcut::Paste),
            Self::TerminalCopy => Box::new(TerminalShortcut::Copy),
            Self::TerminalSelectionClear => Box::new(TerminalShortcut::ClearSelection),
            Self::DragCancel => Box::new(WindowShortcut::CancelDrag),
        }
    }
}

/// 只有窗口接收的快捷键动作。位置或焦点目标由接收方在执行时解析。
#[derive(Action, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
pub(crate) enum WindowShortcut {
    /// 在当前窗口打开新页签。
    NewTab,
    /// 关闭当前活动页签。
    CloseActiveTab,
    /// 按给定方向切换页签。
    SelectTab(TabDirection),
    /// 取消当前拖拽手势。
    CancelDrag,
}

/// 由有焦点的终端组件接收的动作。
#[derive(Action, Clone, PartialEq)]
#[action(namespace = moe, no_json, no_register)]
pub(crate) enum TerminalShortcut {
    /// 从系统剪贴板粘贴文字。
    Paste,
    /// 将当前选区写入系统剪贴板。
    Copy,
    /// 清除当前选区并结束选择手势。
    ClearSelection,
}

/// 每组绑定的用户修改权限。
#[derive(Clone, Copy, Eq, PartialEq)]
enum BindingPolicy {
    /// 用户可以替换键位或清除该组绑定。
    Configurable,
    /// 保留内置键位，生效时优先于用户配置。
    Fixed,
}

/// 从焦点路径读取的绑定条件。
#[derive(Clone, Copy)]
enum Condition {
    /// 当前在正常交互中，原生输入法和拖拽持有输入时让出按键。
    Ready(Option<&'static str>),
    /// 仅在应用内拖拽期间接收按键。
    Dragging,
}

impl Condition {
    /// 由 GPUI 按当前焦点树计算条件。两个状态的绑定分别生效。
    fn predicate(self, scope: Scope) -> KeyBindingContextPredicate {
        let scope = scope.name();
        let expression = match self {
            Self::Ready(Some(extra)) => format!("{scope} && !composing && !dragging && ({extra})"),
            Self::Ready(None) => format!("{scope} && !composing && !dragging"),
            Self::Dragging => format!("{scope} && dragging"),
        };
        KeyBindingContextPredicate::parse(&expression).expect("有效的内置作用域")
    }

    /// 正常交互和拖拽互斥。同一阶段的附加条件可能同时成立。
    fn may_overlap(self, other: Self) -> bool {
        match self {
            Self::Ready(_) => matches!(other, Self::Ready(_)),
            Self::Dragging => matches!(other, Self::Dragging),
        }
    }
}

/// 一组拥有相同生效条件和权限的快捷键。
struct BindingSpec {
    /// 当前组触发的动作。
    action: ActionId,
    /// 当前组所在的焦点区域。
    scope: Scope,
    /// 由组件提供的运行时状态条件。
    condition: Condition,
    /// 用户配置是否能替换当前组。
    policy: BindingPolicy,
    /// 每个字符串是一个独立替代键位，也可以是空格分隔的多步序列。
    defaults: &'static [&'static str],
}

/// 绑定声明保持紧凑，平台键位与条件匹配由普通代码处理。
macro_rules! keymap {
    ($( $action:ident in $scope:ident, $policy:ident, $condition:expr => [$($key:literal),+]; )+) => {
        &[$(BindingSpec {
            action: ActionId::$action,
            scope: Scope::$scope,
            condition: $condition,
            policy: BindingPolicy::$policy,
            defaults: &[$($key),+],
        }),+]
    };
}

const BINDINGS: &[BindingSpec] = keymap! {
    TabNew in Window, Configurable, Condition::Ready(None) => ["secondary-shift-t"];
    TabClose in Window, Configurable, Condition::Ready(None) => ["ctrl-shift-w"];
    TabSelectNext in Window, Configurable, Condition::Ready(None) => ["ctrl-tab", "ctrl-pagedown"];
    TabSelectPrevious in Window, Configurable, Condition::Ready(None) => ["ctrl-shift-tab", "ctrl-pageup"];
    TerminalPaste in Terminal, Configurable, Condition::Ready(None) => ["ctrl-shift-v"];
    TerminalCopy in Terminal, Configurable, Condition::Ready(Some("has_selection")) => ["ctrl-c"];
    TerminalSelectionClear in Terminal, Configurable, Condition::Ready(Some("has_selection")) => ["escape"];
    DragCancel in Window, Fixed, Condition::Dragging => ["escape"];
};

/// 仅列出需要覆盖公共默认键的宿主约定。
const PLATFORM_DEFAULTS: &[(OperatingSystem, ActionId, &[&str])] = &[
    (OperatingSystem::Mac, ActionId::TabClose, &["cmd-w"]),
    (OperatingSystem::Mac, ActionId::TerminalPaste, &["cmd-v"]),
    (OperatingSystem::Mac, ActionId::TerminalCopy, &["ctrl-c", "cmd-c"]),
];

/// 选择平台默认覆盖，用户配置仍由同一套校验和编译逻辑处理。
fn default_keys(spec: &BindingSpec, os: OperatingSystem) -> &'static [&'static str] {
    PLATFORM_DEFAULTS
        .iter()
        .find(|(platform, action, _)| *platform == os && *action == spec.action)
        .map_or(spec.defaults, |(_, _, keys)| *keys)
}

/// 配置无效时使用完整默认表，保留可定位问题的错误信息。
#[derive(Debug, Error)]
pub(crate) enum KeymapError {
    /// 配置存在且无法读取。
    #[error(transparent)]
    Read(#[from] io::Error),
    /// TOML 文本解析失败。
    #[error(transparent)]
    Toml(#[from] toml::de::Error),
    /// 动作、键位或冲突违反注册规则。
    #[error("{0}")]
    Invalid(String),
}

/// 读取用户配置并一次性向 GPUI 注册键位。
pub(crate) fn install_keymap(path: Option<&Path>, cx: &mut App) -> Option<KeymapError> {
    let custom = path.map_or_else(|| Ok(toml::Table::new()), read_overrides);
    match custom.and_then(|table| compile(&table, cx)) {
        Ok(bindings) => {
            cx.bind_keys(bindings);
            None
        }
        Err(error) => {
            let defaults = compile(&toml::Table::new(), cx).expect("有效的内置快捷键");
            cx.bind_keys(defaults);
            Some(error)
        }
    }
}

/// 将缺失配置视作空覆盖，应用启动时无需创建配置文件。
fn read_overrides(path: &Path) -> Result<toml::Table, KeymapError> {
    match fs::read_to_string(path) {
        Ok(source) => parse_overrides(&source),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(toml::Table::new()),
        Err(error) => Err(error.into()),
    }
}

/// 验证配置只覆盖已注册的可修改动作，且每个键位都是非空字符串。
fn parse_overrides(source: &str) -> Result<toml::Table, KeymapError> {
    let mut root = source.parse::<toml::Table>()?;
    let bindings = root.remove("bindings");
    if let Some(unknown) = root.keys().next() {
        return Err(KeymapError::Invalid(format!(
            "Unknown keymap section {unknown}"
        )));
    }
    let Some(bindings) = bindings else {
        return Ok(toml::Table::new());
    };
    let toml::Value::Table(bindings) = bindings else {
        return Err(KeymapError::Invalid("Expected a [bindings] table".into()));
    };
    for (action, keys) in &bindings {
        if !BINDINGS.iter().any(|item| {
            item.action.as_str() == action && item.policy == BindingPolicy::Configurable
        }) {
            return Err(KeymapError::Invalid(format!(
                "Unknown or fixed action {action}"
            )));
        }
        if !keys.as_array().is_some_and(|keys| {
            keys.iter()
                .all(|key| key.as_str().is_some_and(|key| !key.trim().is_empty()))
        }) {
            return Err(KeymapError::Invalid(format!(
                "Expected an array of non-empty keys for {action}"
            )));
        }
    }
    Ok(bindings)
}

/// 已解析的平台键位及其来源，用于合并前检查冲突。
struct ResolvedBinding {
    /// 当前键位所属的静态定义。
    spec: &'static BindingSpec,
    /// 用户是否显式配置了该键位。
    custom: bool,
    /// GPUI 完成原生键名和修饰键解析后的绑定。
    binding: KeyBinding,
}

/// 用户键位优先于同域默认键位。等价的用户键位冲突由配置错误报告。
fn compile(overrides: &toml::Table, cx: &App) -> Result<Vec<KeyBinding>, KeymapError> {
    let mut resolved: Vec<ResolvedBinding> = Vec::new();
    for spec in BINDINGS {
        let action = spec.action.as_str();
        let custom = (spec.policy == BindingPolicy::Configurable)
            .then(|| overrides.get(action))
            .flatten();
        let keys: Vec<&str> = match custom {
            Some(keys) => keys
                .as_array()
                .expect("已验证的键位列表")
                .iter()
                .map(|key| key.as_str().expect("已验证的键位字符串"))
                .collect(),
            None => default_keys(spec, cx.platform_info().os).to_vec(),
        };
        let predicate = Rc::new(spec.condition.predicate(spec.scope));
        for key in keys {
            let binding = KeyBinding::load(
                key,
                spec.action.shortcut(),
                Some(predicate.clone()),
                false,
                None,
                cx,
            )
            .map_err(|error| KeymapError::Invalid(format!("{action}: {error}")))?;
            let entry = ResolvedBinding {
                spec,
                custom: custom.is_some(),
                binding,
            };
            if let Some(old) = resolved.iter_mut().find(|old| conflicts(old, &entry)) {
                if old.spec.policy == BindingPolicy::Fixed
                    || spec.policy == BindingPolicy::Fixed
                    || old.custom == entry.custom
                {
                    return Err(KeymapError::Invalid(format!(
                        "{key} conflicts between {} and {action}",
                        old.spec.action.as_str()
                    )));
                }
                if entry.custom {
                    *old = entry;
                }
            } else {
                resolved.push(entry);
            }
        }
    }
    Ok(resolved.into_iter().map(|entry| entry.binding).collect())
}

/// 同时生效的固定绑定也保留其序列前缀，避免等待后续按键时吞掉固定键。
fn conflicts(old: &ResolvedBinding, new: &ResolvedBinding) -> bool {
    if !old.spec.condition.may_overlap(new.spec.condition) {
        return false;
    }
    let fixed = old.spec.policy == BindingPolicy::Fixed || new.spec.policy == BindingPolicy::Fixed;
    let left = old.binding.keystrokes();
    let right = new.binding.keystrokes();
    (fixed || (old.spec.scope == new.spec.scope && left.len() == right.len()))
        && left
            .iter()
            .zip(right)
            .all(|(left, right)| left.inner() == right.inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_defaults_keep_common_keys_and_override_native_conventions() {
        let keys = |action, os| {
            let spec = BINDINGS.iter().find(|spec| spec.action == action).unwrap();
            default_keys(spec, os)
        };
        assert_eq!(keys(ActionId::TabClose, OperatingSystem::Mac), &["cmd-w"]);
        assert_eq!(
            keys(ActionId::TerminalPaste, OperatingSystem::Windows),
            &["ctrl-shift-v"]
        );
        assert_eq!(
            keys(ActionId::TerminalPaste, OperatingSystem::Mac),
            &["cmd-v"]
        );
        assert_eq!(
            keys(ActionId::TabSelectNext, OperatingSystem::Linux),
            &["ctrl-tab", "ctrl-pagedown"]
        );
    }

    #[test]
    fn configuration_accepts_aliases_and_unbinding_and_rejects_fixed_ids() {
        let overrides = parse_overrides(
            r#"[bindings]
"tab.select.next" = ["ctrl-tab", "alt-right"]
"terminal.paste" = []
"#,
        )
        .unwrap();
        assert_eq!(overrides["tab.select.next"].as_array().unwrap().len(), 2);
        assert!(overrides["terminal.paste"].as_array().unwrap().is_empty());
        for invalid in [
            r#""interaction.drag.cancel" = []"#,
            r#""tab.unknown" = ["alt-right"]"#,
            r#""tab.new" = "ctrl-t""#,
            r#""tab.new" = ["  "]"#,
        ] {
            assert!(parse_overrides(&format!("[bindings]\n{invalid}")).is_err());
        }
    }

    #[test]
    fn conditional_bindings_match_the_focused_component_state() {
        let window = Scope::Window.key_context();
        let mut terminal = Scope::Terminal.key_context();
        let copy = Condition::Ready(Some("has_selection")).predicate(Scope::Terminal);
        assert_eq!(copy.depth_of(&[window.clone(), terminal.clone()]), None);
        terminal.add("has_selection");
        assert!(copy.depth_of(&[window.clone(), terminal.clone()]).is_some());
        terminal.add("composing");
        assert_eq!(copy.depth_of(&[window, terminal]), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn effective_bindings_preserve_fixed_escape_and_terminal_fallback() {
        use gpui::{Keymap, Keystroke};

        gpui_platform::headless().run(|cx| {
            let customized = parse_overrides(
                r#"[bindings]
"tab.new" = ["ctrl-tab", "alt-t", "ctrl-k ctrl-t"]
"tab.close" = ["escape"]
"terminal.paste" = []
"#,
            )
            .unwrap();
            let keymap = Keymap::new(compile(&customized, cx).unwrap());
            let window = Scope::Window.key_context();
            let terminal = Scope::Terminal.key_context();
            let normal = [window.clone(), terminal.clone()];
            let matched_action = |key, contexts: &[gpui::KeyContext]| {
                let keys = &[Keystroke::parse(key).unwrap()];
                keymap
                    .bindings_for_input(keys, contexts)
                    .0
                    .first()
                    .and_then(|binding| binding.action().as_any().downcast_ref::<WindowShortcut>())
                    .cloned()
            };
            assert!(matches!(
                matched_action("ctrl-tab", &normal),
                Some(WindowShortcut::NewTab)
            ));
            assert!(matches!(
                matched_action("alt-t", &normal),
                Some(WindowShortcut::NewTab)
            ));
            assert!(matches!(
                matched_action("escape", &normal),
                Some(WindowShortcut::CloseActiveTab)
            ));
            let ctrl_c = [Keystroke::parse("ctrl-c").unwrap()];
            assert!(keymap.bindings_for_input(&ctrl_c, &normal).0.is_empty());
            let mut selection = terminal.clone();
            selection.add("has_selection");
            let selected = [window.clone(), selection];
            let copy = keymap.bindings_for_input(&ctrl_c, &selected).0;
            assert!(matches!(
                copy.first().and_then(|binding| {
                    binding.action().as_any().downcast_ref::<TerminalShortcut>()
                }),
                Some(TerminalShortcut::Copy)
            ));
            assert!(
                keymap
                    .bindings_for_input(&[Keystroke::parse("ctrl-k").unwrap()], &normal)
                    .1
            );
            assert!(
                keymap
                    .bindings_for_input(&[Keystroke::parse("ctrl-shift-v").unwrap()], &normal)
                    .0
                    .is_empty()
            );

            let mut dragging = window;
            dragging.add("dragging");
            assert!(matches!(
                matched_action("escape", &[dragging, terminal]),
                Some(WindowShortcut::CancelDrag)
            ));

            let conflict = parse_overrides(
                r#"[bindings]
"tab.new" = ["secondary-t"]
"tab.close" = ["ctrl-t"]
"#,
            )
            .unwrap();
            assert!(compile(&conflict, cx).is_err());
            cx.spawn(async |cx| {
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    }
}
