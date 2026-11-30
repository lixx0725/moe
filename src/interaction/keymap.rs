//! 注册用户可见的动作身份，合并默认键位与用户配置，再交给 GPUI 分发。

use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate, OperatingSystem};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, io, path::Path, rc::Rc};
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
    /// 打开 Shell Profile 选择器。
    ProfilePickerOpen,
    /// 高亮选择器中的下一项。
    PickerSelectNext,
    /// 高亮选择器中的上一项。
    PickerSelectPrevious,
    /// 确认选择器当前项。
    PickerConfirm,
    /// 关闭当前选择器。
    PickerCancel,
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
            Self::ProfilePickerOpen => "profile.picker.open",
            Self::PickerSelectNext => "picker.select.next",
            Self::PickerSelectPrevious => "picker.select.previous",
            Self::PickerConfirm => "picker.confirm",
            Self::PickerCancel => "picker.cancel",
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
            Self::ProfilePickerOpen => Box::new(WindowShortcut::OpenProfilePicker),
            Self::PickerSelectNext => Box::new(PickerShortcut::Next),
            Self::PickerSelectPrevious => Box::new(PickerShortcut::Previous),
            Self::PickerConfirm => Box::new(PickerShortcut::Confirm),
            Self::PickerCancel => Box::new(PickerShortcut::Cancel),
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
    /// 显示 Shell Profile 选择器。
    OpenProfilePicker,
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
    /// 正常交互，输入法、拖拽和选择器持有输入时让出按键。
    Ready(Option<&'static str>),
    /// 仅在应用内拖拽期间接收按键。
    Dragging,
    /// 由具有选择器焦点的组件接收按键。
    Picking,
}

impl Condition {
    /// 由 GPUI 按当前焦点树计算条件。
    fn predicate(self, scope: Scope) -> KeyBindingContextPredicate {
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
    fn may_overlap(self, other: Self) -> bool {
        match self {
            Self::Ready(_) => matches!(other, Self::Ready(_)),
            Self::Dragging => matches!(other, Self::Dragging),
            Self::Picking => matches!(other, Self::Picking),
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
}

/// 绑定声明保持紧凑，平台键位与条件匹配由普通代码处理。
macro_rules! keymap {
    ($( $action:ident in $scope:ident, $policy:ident, $condition:expr; )+) => {
        &[$(BindingSpec {
            action: ActionId::$action,
            scope: Scope::$scope,
            condition: $condition,
            policy: BindingPolicy::$policy,
        }),+]
    };
}

const BINDINGS: &[BindingSpec] = keymap! {
    TabNew in Window, Configurable, Condition::Ready(None);
    TabClose in Window, Configurable, Condition::Ready(None);
    TabSelectNext in Window, Configurable, Condition::Ready(None);
    TabSelectPrevious in Window, Configurable, Condition::Ready(None);
    TerminalPaste in Terminal, Configurable, Condition::Ready(None);
    TerminalCopy in Terminal, Configurable, Condition::Ready(Some("has_selection"));
    TerminalSelectionClear in Terminal, Configurable, Condition::Ready(Some("has_selection"));
    DragCancel in Window, Fixed, Condition::Dragging;
    ProfilePickerOpen in Window, Configurable, Condition::Ready(None);
    PickerSelectNext in Picker, Fixed, Condition::Picking;
    PickerSelectPrevious in Picker, Fixed, Condition::Picking;
    PickerConfirm in Picker, Fixed, Condition::Picking;
    PickerCancel in Picker, Fixed, Condition::Picking;
};

const PLATFORM_NAMES: &[(OperatingSystem, &str)] = &[
    (OperatingSystem::Mac, "macos"),
    (OperatingSystem::Windows, "windows"),
    (OperatingSystem::Linux, "linux"),
];

/// 以稳定动作 ID 查找独立的键位及多步序列。
type Bindings = BTreeMap<String, Vec<String>>;

/// 一份可以只覆盖部分动作的绑定表。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BindingTable {
    /// 缺省为空，只修改文件中明确列出的动作。
    #[serde(default)]
    bindings: Bindings,
}

/// 应用内置的通用键位及按平台覆盖的少数默认键位。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DefaultKeymap {
    /// 每个已注册动作各有一项。
    bindings: Bindings,
    /// 按平台和动作补充覆盖项。
    #[serde(default)]
    platform: BTreeMap<String, BindingTable>,
}

impl DefaultKeymap {
    /// 校验发布包中的默认表，确保与动作注册一致。
    fn read() -> Result<Self, KeymapError> {
        let defaults: Self = toml::from_str(include_str!("../../assets/keymap.toml"))?;
        validate(&defaults.bindings, false)?;
        for spec in BINDINGS {
            if !defaults.bindings.contains_key(spec.action.as_str()) {
                return Err(KeymapError::Invalid(format!(
                    "Missing default binding for {}",
                    spec.action.as_str()
                )));
            }
        }
        for (platform, table) in &defaults.platform {
            if !PLATFORM_NAMES
                .iter()
                .any(|(_, name)| platform.as_str() == *name)
            {
                return Err(KeymapError::Invalid(format!(
                    "Unknown platform {platform}"
                )));
            }
            validate(&table.bindings, false)?;
        }
        Ok(defaults)
    }

    /// 平台没有覆盖时使用通用默认键位。
    fn keys(&self, action: ActionId, os: OperatingSystem) -> &[String] {
        let id = action.as_str();
        PLATFORM_NAMES
            .iter()
            .find(|(platform, _)| *platform == os)
            .and_then(|(_, name)| self.platform.get(*name))
            .and_then(|table| table.bindings.get(id))
            .unwrap_or(&self.bindings[id])
    }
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
    let defaults = DefaultKeymap::read().expect("有效的内置键表");
    let custom = path.map_or_else(|| Ok(Bindings::new()), read_overrides);
    match custom.and_then(|table| compile(&defaults, &table, cx)) {
        Ok(bindings) => {
            cx.bind_keys(bindings);
            None
        }
        Err(error) => {
            let bindings =
                compile(&defaults, &Bindings::new(), cx).expect("有效的内置快捷键");
            cx.bind_keys(bindings);
            Some(error)
        }
    }
}

/// 优先读取新文件，缺失时兼容旧文件名。空的新文件也代表明确选择。
fn read_overrides(path: &Path) -> Result<Bindings, KeymapError> {
    let legacy = path.with_file_name("keybindings.toml");
    for candidate in [path, legacy.as_path()] {
        match fs::read_to_string(candidate) {
            Ok(source) => return parse_overrides(&source),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(Bindings::new())
}

/// 验证配置只覆盖已注册的可修改动作，且每个键位都是非空字符串。
fn parse_overrides(source: &str) -> Result<Bindings, KeymapError> {
    let table: BindingTable = toml::from_str(source)?;
    validate(&table.bindings, true)?;
    Ok(table.bindings)
}

/// 共用动作和键位校验，用户文件额外受改键权限约束。
fn validate(bindings: &Bindings, user: bool) -> Result<(), KeymapError> {
    for (action, keys) in bindings {
        if !BINDINGS.iter().any(|item| {
            item.action.as_str() == action && (!user || item.policy == BindingPolicy::Configurable)
        }) {
            return Err(KeymapError::Invalid(format!(
                "Unknown or fixed action {action}"
            )));
        }
        if keys.iter().any(|key| key.trim().is_empty()) {
            return Err(KeymapError::Invalid(format!(
                "Expected an array of non-empty keys for {action}"
            )));
        }
    }
    Ok(())
}

/// 将 Moe 的修饰键转换到 GPUI 词表。旧键名由 GPUI 继续识别。
fn gpui_keys(sequence: &str) -> String {
    sequence
        .split_whitespace()
        .map(|stroke| {
            let Some((modifiers, key)) = stroke.rsplit_once('-') else {
                return stroke.to_owned();
            };
            modifiers
                .split('-')
                .map(|modifier| match modifier {
                    "primary" => "secondary",
                    "control" => "ctrl",
                    other => other,
                })
                .chain(std::iter::once(key))
                .collect::<Vec<_>>()
                .join("-")
        })
        .collect::<Vec<_>>()
        .join(" ")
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
fn compile(
    defaults: &DefaultKeymap,
    overrides: &Bindings,
    cx: &App,
) -> Result<Vec<KeyBinding>, KeymapError> {
    let mut resolved: Vec<ResolvedBinding> = Vec::new();
    for spec in BINDINGS {
        let action = spec.action.as_str();
        let custom = overrides.get(action);
        let keys = custom.map_or_else(
            || defaults.keys(spec.action, cx.platform_info().os),
            Vec::as_slice,
        );
        let predicate = Rc::new(spec.condition.predicate(spec.scope));
        for key in keys {
            let binding = KeyBinding::load(
                &gpui_keys(key),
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
                // 同一动作的别名映射成相同键位时只注册一次。
                if old.spec.action == spec.action
                    && old.binding.keystrokes().len() == entry.binding.keystrokes().len()
                {
                    continue;
                }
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
        let defaults = DefaultKeymap::read().unwrap();
        let keys = |action, os| defaults.keys(action, os);
        assert_eq!(
            keys(ActionId::TabClose, OperatingSystem::Mac),
            &["primary-w"]
        );
        assert_eq!(
            keys(ActionId::TerminalPaste, OperatingSystem::Windows),
            &["primary-shift-v"]
        );
        assert_eq!(
            keys(ActionId::TerminalPaste, OperatingSystem::Mac),
            &["primary-v"]
        );
        assert_eq!(
            keys(ActionId::TabSelectNext, OperatingSystem::Linux),
            &["control-tab", "control-pagedown"]
        );
        assert_eq!(gpui_keys("primary-k control-t"), "secondary-k ctrl-t");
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
        assert_eq!(overrides["tab.select.next"].len(), 2);
        assert!(overrides["terminal.paste"].is_empty());
        for invalid in [
            r#""interaction.drag.cancel" = []"#,
            r#""picker.confirm" = []"#,
            r#""tab.unknown" = ["alt-right"]"#,
            r#""tab.new" = "ctrl-t""#,
            r#""tab.new" = ["  "]"#,
        ] {
            assert!(parse_overrides(&format!("[bindings]\n{invalid}")).is_err());
        }
    }

    #[test]
    fn new_keymap_takes_precedence_over_legacy_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("keymap.toml");
        fs::write(
            directory.path().join("keybindings.toml"),
            "[bindings]\n\"terminal.copy\" = [\"ctrl-shift-c\"]\n",
        )
        .unwrap();
        assert_eq!(
            read_overrides(&path).unwrap()["terminal.copy"],
            ["ctrl-shift-c"]
        );
        fs::write(&path, "[bindings]\n").unwrap();
        assert!(read_overrides(&path).unwrap().is_empty());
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
            let defaults = DefaultKeymap::read().unwrap();
            let customized = parse_overrides(
                r#"[bindings]
"tab.new" = ["ctrl-tab", "alt-t", "ctrl-k ctrl-t"]
"tab.close" = ["escape"]
"terminal.paste" = []
"#,
            )
            .unwrap();
            let keymap = Keymap::new(compile(&defaults, &customized, cx).unwrap());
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
            assert_eq!(copy.len(), 1);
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

            let mut dragging = window.clone();
            dragging.add("dragging");
            assert!(matches!(
                matched_action("escape", &[dragging, terminal]),
                Some(WindowShortcut::CancelDrag)
            ));

            let mut picking = window;
            picking.add("picker_open");
            let picker_path = [picking, Scope::Picker.key_context()];
            for (key, expected) in [
                ("down", PickerShortcut::Next),
                ("up", PickerShortcut::Previous),
                ("enter", PickerShortcut::Confirm),
                ("escape", PickerShortcut::Cancel),
            ] {
                let keys = [Keystroke::parse(key).unwrap()];
                let bindings = keymap.bindings_for_input(&keys, &picker_path).0;
                assert_eq!(bindings.len(), 1);
                assert!(
                    bindings[0]
                        .action()
                        .as_any()
                        .downcast_ref::<PickerShortcut>()
                        .is_some_and(|action| *action == expected)
                );
            }

            let conflict = parse_overrides(
                r#"[bindings]
"tab.new" = ["secondary-t"]
"tab.close" = ["ctrl-t"]
"#,
            )
            .unwrap();
            assert!(compile(&defaults, &conflict, cx).is_err());
            cx.spawn(async |cx| {
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    }
}
