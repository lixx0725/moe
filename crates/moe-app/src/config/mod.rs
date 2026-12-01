//! 共享默认值、配置覆盖、字段校验与 CLI 元数据。

pub(crate) mod file;

use moe_macros::{Config, ConfigSection};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    io,
    path::{Path, PathBuf},
};
use toml_edit::{DocumentMut, Item, Table};

/// 文件中缺少的字段继承当前版本的默认值。
#[derive(Debug, Default, Clone, PartialEq, Deserialize, Serialize, Config)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    /// 终端字号和字体首选项。
    pub(crate) terminal: TerminalSettings,
    /// 受管提示符的编辑偏好。
    pub(crate) draft: DraftSettings,
    /// 工作区恢复偏好。
    pub(crate) workspace: WorkspaceSettings,
}

/// 终端网格、草稿和输入法共用的外观设置。
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, ConfigSection)]
#[config(section = "terminal")]
#[serde(default, deny_unknown_fields)]
pub(crate) struct TerminalSettings {
    /// 终端等宽字体族。省略时使用平台默认字体。
    #[config(validate = validate_font_family)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) font_family: Option<String>,
    /// 终端字号，单位为逻辑像素。
    #[config(default = 14.0, min = 6.0, max = 72.0)]
    pub(crate) font_size: f32,
    /// 单元格行高与基础字号的比例。
    #[config(default = 20.0 / 14.0, min = 1.0, max = 2.0)]
    pub(crate) line_height: f32,
    /// 按顺序补充缺字的字体族。空列表继续使用系统回退。
    pub(crate) font_fallbacks: Vec<String>,
}

/// 各个受管草稿使用的编辑偏好。
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, ConfigSection)]
#[config(section = "draft")]
#[serde(default, deny_unknown_fields)]
pub(crate) struct DraftSettings {
    /// 允许在受管草稿中输入和粘贴多行文字。
    #[config(default = true)]
    pub(crate) multiline: bool,
}

/// 只控制启动时是否恢复页签快照。
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, ConfigSection)]
#[config(section = "workspace")]
#[serde(default, deny_unknown_fields)]
pub(crate) struct WorkspaceSettings {
    /// 普通启动时恢复最近的有效工作区。
    #[config(default = true)]
    pub(crate) restore_on_startup: bool,
}

/// 从字段声明生成的配置元数据。
pub(crate) struct Field {
    /// TOML 表名。
    pub(crate) section: &'static str,
    /// TOML 字段名。
    pub(crate) key: &'static str,
    /// 第一段文档，用于短帮助和默认配置注释。
    pub(crate) brief: &'static str,
    /// 完整字段文档。
    pub(crate) description: &'static str,
    /// 字段开放 CLI 时的描述。
    pub(crate) cli: Option<CliField>,
    /// 将数值边界显示在帮助中。
    pub(crate) range: Option<&'static str>,
}

/// Clap 子命令所需的元数据。
pub(crate) struct CliField {
    /// 已发布的命令名。
    pub(crate) name: &'static str,
    /// 将 CLI 参数按字段实际类型解析。
    pub(crate) parse: fn(&str) -> Result<toml_edit::Value, String>,
}

/// 配置值不满足业务约定。
#[derive(Debug, thiserror::Error)]
#[error("{section}.{field}: {reason}")]
pub(crate) struct ValidationIssue {
    /// 出错的 TOML 表。
    section: &'static str,
    /// 表内字段。
    field: &'static str,
    /// 可以交给用户的原因。
    reason: &'static str,
}

impl ValidationIssue {
    /// 将校验结果关联到字段路径。
    pub(crate) const fn new(
        section: &'static str,
        field: &'static str,
        reason: &'static str,
    ) -> Self {
        Self {
            section,
            field,
            reason,
        }
    }
}

/// 配置读取、校验或保存失败。
#[derive(Debug, thiserror::Error)]
pub(crate) enum ConfigError {
    /// 当前系统未给出用户配置目录。
    #[error("the user configuration directory is unavailable")]
    Unavailable,
    /// 读写配置失败。
    #[error("{path}: {source}", path = .path.display())]
    Io {
        /// 正在访问的路径。
        path: PathBuf,
        /// 底层 IO 错误。
        source: io::Error,
    },
    /// TOML 或字段格式错误。
    #[error("{path}: {message}", path = .path.display())]
    Invalid {
        /// 解析目标路径。
        path: PathBuf,
        /// 包含字段或类型的诊断。
        message: String,
    },
}

/// 编译期检查根字段名与声明的配置表名。
pub(crate) const fn matches_section(field: &str, section: &str) -> bool {
    let field = field.as_bytes();
    let section = section.as_bytes();
    if field.len() != section.len() {
        return false;
    }
    let mut index = 0;
    while index < field.len() {
        if field[index] != section[index] {
            return false;
        }
        index += 1;
    }
    true
}

fn invalid(path: &Path, error: impl std::fmt::Display) -> ConfigError {
    ConfigError::Invalid {
        path: path.to_owned(),
        message: error.to_string(),
    }
}

pub(crate) fn io_error(path: &Path, source: io::Error) -> ConfigError {
    ConfigError::Io {
        path: path.to_owned(),
        source,
    }
}

/// 避免字体名为空或带终端控制字符。
fn valid_font_name(value: &str) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control)
}

/// 校验可缺省的首选终端字体。是否安装由平台解析。
fn validate_font_family(value: &Option<String>) -> Result<(), &'static str> {
    if value.as_deref().is_none_or(valid_font_name) {
        Ok(())
    } else {
        Err("must be a nonempty font family without control characters")
    }
}

/// 将字符串交给 Serde 处理字符串及枚举，其余标量按 TOML 类型读取。
pub(crate) fn parse_cli<T: DeserializeOwned>(raw: &str) -> Result<toml_edit::Value, String> {
    if T::deserialize(toml::Value::String(raw.to_owned())).is_ok() {
        return Ok(raw.into());
    }
    let value = raw
        .parse::<toml_edit::Value>()
        .map_err(|error| error.to_string())?;
    #[derive(Deserialize)]
    struct Argument<T> {
        /// 单一参数的类型检查入口。
        value: T,
    }
    let arg: Argument<T> =
        toml::from_str(&format!("value = {value}")).map_err(|error| error.to_string())?;
    let _ = arg.value;
    Ok(value)
}

impl Settings {
    /// 合并当前默认值并校验完整候选配置。
    pub(crate) fn parse(path: &Path, source: &str) -> Result<Self, ConfigError> {
        let settings: Self = toml::from_str(source).map_err(|err| invalid(path, err))?;
        settings.validate().map_err(|err| invalid(path, err))?;
        Ok(settings)
    }

    /// CLI 与手动编辑共用所有字段校验。
    fn validate(&self) -> Result<(), ValidationIssue> {
        self.validate_sections()?;
        if self
            .terminal
            .font_fallbacks
            .iter()
            .any(|font| !valid_font_name(font))
        {
            return Err(ValidationIssue::new(
                "terminal",
                "font_fallbacks",
                "all entries must be nonempty font families without control characters",
            ));
        }
        Ok(())
    }

    /// 读取缺失时回到本版本默认配置。
    pub(crate) fn read(path: &Path) -> Result<Self, ConfigError> {
        let source = file::read(path).map_err(|err| io_error(path, err))?;
        Self::parse(path, source.as_deref().unwrap_or_default())
    }

    /// 以 TOML 表达当前生效值。系统解析的字体用 auto 表示。
    pub(crate) fn value(&self, field: &Field) -> Option<toml::Value> {
        let value = toml::Value::try_from(self).expect("有效配置可以序列化");
        value.get(field.section)?.get(field.key).cloned()
    }

    /// 配置模板与 defaults 使用相同的字段注释及类型化默认值。
    pub(crate) fn reference() -> String {
        use std::fmt::Write;
        let defaults = Self::default();
        let mut reference = String::from("# Moe 用户配置。取消注释即可覆盖该字段的默认值。\n");
        let mut section = "";
        for field in Self::fields() {
            if section != field.section {
                section = field.section;
                let _ = writeln!(reference, "\n[{section}]");
            }
            let value = defaults.value(field).map_or_else(
                || "\"Maple Mono NF CN\"".to_owned(),
                |value| value.to_string(),
            );
            let _ = writeln!(reference, "# {}\n# {} = {value}", field.brief, field.key);
        }
        reference
    }

    /// 在锁内验证并写入单字段修改。删除覆盖后由当前版本提供默认值。
    pub(crate) fn update(
        path: &Path,
        field: &Field,
        value: Option<toml_edit::Value>,
    ) -> Result<Self, ConfigError> {
        let _lock = file::lock(path, "config", true).map_err(|err| io_error(path, err))?;
        let before = file::read(path).map_err(|err| io_error(path, err))?;
        let original = before.as_deref().unwrap_or_default();
        let mut doc = original
            .parse::<DocumentMut>()
            .map_err(|err| invalid(path, err))?;
        if value.is_some() && !doc.contains_key(field.section) {
            doc.insert(field.section, Item::Table(Table::new()));
        }
        if let Some(section) = doc.get_mut(field.section) {
            let table = section
                .as_table_like_mut()
                .ok_or_else(|| invalid(path, "expected a table"))?;
            if let Some(mut value) = value {
                if let Some(previous) = table.get(field.key).and_then(Item::as_value) {
                    *value.decor_mut() = previous.decor().clone();
                }
                table.insert(field.key, Item::Value(value));
            } else {
                table.remove(field.key);
            }
        }
        let updated = doc.to_string();
        let settings = Self::parse(path, &updated)?;
        if original != updated {
            if file::read(path).map_err(|err| io_error(path, err))? != before {
                return Err(invalid(
                    path,
                    "configuration changed during update; try again",
                ));
            }
            file::replace(path, &updated).map_err(|err| io_error(path, err))?;
        }
        Ok(settings)
    }
}
