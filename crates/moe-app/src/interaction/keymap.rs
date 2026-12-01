//! 从动作目录解析键位，合并默认键表与用户配置，再交给 GPUI 分发。

use gpui::{App, KeyBinding, OperatingSystem};
use serde::Deserialize;
use std::{collections::BTreeMap, io, path::Path, rc::Rc};
use thiserror::Error;

use super::actions::{self, ActionSpec, BindingPolicy};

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
        let defaults: Self = toml::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/keymap.toml"
        )))?;
        if let Some(id) = actions::duplicate_id(actions::all()) {
            return Err(KeymapError::Invalid(format!("Duplicate action ID {id}")));
        }
        validate(&defaults.bindings, false)?;
        for spec in actions::all() {
            if !defaults.bindings.contains_key(spec.id) {
                return Err(KeymapError::Invalid(format!(
                    "Missing default binding for {}",
                    spec.id
                )));
            }
        }
        for (platform, table) in &defaults.platform {
            if !PLATFORM_NAMES
                .iter()
                .any(|(_, name)| platform.as_str() == *name)
            {
                return Err(KeymapError::Invalid(format!("Unknown platform {platform}")));
            }
            validate(&table.bindings, false)?;
        }
        Ok(defaults)
    }

    /// 平台没有覆盖时使用通用默认键位。
    fn keys(&self, id: &str, os: OperatingSystem) -> &[String] {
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

/// 记录文件变化。配置解析失败时保留已安装的键位。
#[derive(Default)]
pub(crate) struct KeymapWatch {
    /// 最近看到的文件内容或读取错误。
    observed: Option<Result<Option<String>, String>>,
}

impl KeymapWatch {
    /// 只有有效的新键表才替换当前绑定。
    pub(crate) fn reload(&mut self, path: Option<&Path>, cx: &mut App) -> Option<KeymapError> {
        let source = path.map_or(Ok(None), read_override_source);
        let observed = source
            .as_ref()
            .map(Clone::clone)
            .map_err(ToString::to_string);
        if self.observed.as_ref() == Some(&observed) {
            return None;
        }
        let initial = self.observed.is_none();
        self.observed = Some(observed);
        let defaults = DefaultKeymap::read().expect("有效的内置键表");
        let custom = source
            .map_err(KeymapError::Read)
            .and_then(|source| {
                source.map_or(Ok(Bindings::new()), |source| parse_overrides(&source))
            })
            .and_then(|table| compile(&defaults, &table, cx));
        match custom {
            Ok(bindings) => {
                cx.clear_key_bindings();
                cx.bind_keys(bindings);
                None
            }
            Err(error) => {
                if initial {
                    let bindings =
                        compile(&defaults, &Bindings::new(), cx).expect("有效的内置快捷键");
                    cx.bind_keys(bindings);
                }
                Some(error)
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn install_keymap(path: Option<&Path>, cx: &mut App) -> Option<KeymapError> {
    KeymapWatch::default().reload(path, cx)
}

/// 优先读取新文件，缺失时兼容旧文件名。空的新文件也代表明确选择。
fn read_override_source(path: &Path) -> io::Result<Option<String>> {
    let legacy = path.with_file_name("keybindings.toml");
    for candidate in [path, legacy.as_path()] {
        if let Some(source) = crate::config::file::read(candidate)? {
            return Ok(Some(source));
        }
    }
    Ok(None)
}

#[cfg(test)]
fn read_overrides(path: &Path) -> Result<Bindings, KeymapError> {
    read_override_source(path)?
        .map_or_else(|| Ok(Bindings::new()), |source| parse_overrides(&source))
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
        if !actions::find(action)
            .is_some_and(|spec| !user || spec.policy == BindingPolicy::Configurable)
        {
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
    spec: &'static ActionSpec,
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
    for spec in actions::all() {
        let action = spec.id;
        let custom = overrides.get(action);
        let keys = custom.map_or_else(
            || defaults.keys(action, cx.platform_info().os),
            Vec::as_slice,
        );
        let predicate = Rc::new(spec.condition.predicate(spec.scope));
        for key in keys {
            let binding = KeyBinding::load(
                &gpui_keys(key),
                (spec.create)(),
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
                if old.spec.id == spec.id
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
                        old.spec.id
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
    use std::fs;

    use crate::interaction::Scope;

    #[test]
    fn platform_defaults_keep_common_keys_and_override_native_conventions() {
        let defaults = DefaultKeymap::read().unwrap();
        let tab_close = defaults.keys("tab.close", OperatingSystem::Mac);
        let paste_windows = defaults.keys("terminal.paste", OperatingSystem::Windows);
        let paste_mac = defaults.keys("terminal.paste", OperatingSystem::Mac);
        let tab_next = defaults.keys("tab.select.next", OperatingSystem::Linux);
        assert_eq!(tab_close, &["primary-w"]);
        assert_eq!(paste_windows, &["primary-shift-v"]);
        assert_eq!(paste_mac, &["primary-v"]);
        assert_eq!(tab_next, &["control-tab", "control-pagedown"]);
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
        let spec = actions::find("terminal.copy").unwrap();
        let copy = spec.condition.predicate(spec.scope);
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

        use crate::interaction::{
            CancelDrag, OpenProfilePicker, PickerShortcut, TabShortcut, TerminalShortcut,
        };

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
                    .and_then(|binding| binding.action().as_any().downcast_ref::<TabShortcut>())
                    .cloned()
            };
            assert!(matches!(
                matched_action("ctrl-tab", &normal),
                Some(TabShortcut::New)
            ));
            assert!(matches!(
                matched_action("alt-t", &normal),
                Some(TabShortcut::New)
            ));
            assert!(matches!(
                matched_action("escape", &normal),
                Some(TabShortcut::CloseActive)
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
            let drag_path = [dragging, terminal];
            let escape = [Keystroke::parse("escape").unwrap()];
            let bindings = keymap.bindings_for_input(&escape, &drag_path).0;
            assert_eq!(bindings.len(), 1);
            assert!(bindings[0].action().as_any().is::<CancelDrag>());

            let open_picker = [Keystroke::parse("ctrl-alt-p").unwrap()];
            let bindings = keymap.bindings_for_input(&open_picker, &normal).0;
            assert_eq!(bindings.len(), 1);
            assert!(bindings[0].action().as_any().is::<OpenProfilePicker>());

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
