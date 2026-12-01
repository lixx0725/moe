//! 读取 Shell 启动模板，将用户选择解析成一次会话启动。

use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use thiserror::Error;

const SYSTEM: &str = "system";
const INITIAL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/profiles.toml"
));

/// 同一个会话入口接受的三种选择。
pub(crate) enum Selection {
    /// 使用配置中的默认 Profile。
    Default,
    /// 使用指定的稳定 Profile ID。
    Profile(String),
    /// 直接启动指定 Shell，保持原有 CLI 语义。
    Shell(PathBuf),
}

/// 内置模板的身份、显示名和当前机器上的程序。
pub(crate) struct Builtin {
    /// 页签在 Shell 设置标题前显示的名称。
    pub(crate) name: &'static str,
    /// 当前机器上探测到的原生程序路径。
    pub(crate) program: PathBuf,
    /// 该命名 Shell 的默认参数。
    pub(crate) args: &'static [&'static str],
}

/// Profile 读取和解析错误。
#[derive(Debug, Error)]
pub(crate) enum ProfileError {
    /// 文件存在但无法读取。
    #[error("cannot read profiles {}: {source}", .path.display())]
    Read {
        /// 配置路径。
        path: PathBuf,
        /// 文件系统错误。
        #[source]
        source: io::Error,
    },
    /// TOML 内容与 Profile 格式不符。
    #[error("invalid profiles {} at line {line}, column {column}", .path.display())]
    Parse {
        /// 配置路径。
        path: PathBuf,
        /// 从 1 开始的输入行。
        line: usize,
        /// 从 1 开始的字符列。
        column: usize,
        /// 保留原始 TOML 错误，日志层省略可能包含配置原文的内容。
        #[source]
        source: Box<toml::de::Error>,
    },
    /// TOML 可解析，但启用项或字段不符合约束。
    #[error("invalid profile {id:?}: {reason}")]
    Invalid {
        /// 出错的 Profile ID。
        id: String,
        /// 配置中失败的约束。
        reason: &'static str,
    },
    /// 显式指定或配置的默认项在当前平台不可用。
    #[error("profile {0:?} was not found")]
    NotFound(String),
    /// 明确配置的工作目录不可用。
    #[error("working directory for profile {id:?} is unavailable: {}", .path.display())]
    WorkingDirectory {
        /// 请求的 Profile ID。
        id: String,
        /// 解析后的起始目录。
        path: PathBuf,
    },
}

/// 用户文件中的单项覆盖。参数列表的缺省和显式空数组有不同语义。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Override {
    /// CLI 和默认选择使用的稳定标识。
    id: String,
    /// 用户提供的显示名，允许 Unicode。
    name: Option<String>,
    /// PATH 中的程序名或路径。
    program: Option<PathBuf>,
    /// 显式给定时替换内置启动参数。
    args: Option<Vec<String>>,
    /// 起始目录，相对路径按 moe 启动目录解析。
    cwd: Option<PathBuf>,
    /// 草稿开关。缺省按实际 Shell 及其启动参数启用。
    draft: Option<bool>,
    /// 显式允许或禁止此 Profile 加入自动恢复。
    restore: Option<bool>,
    /// 该子进程的环境覆盖。
    #[serde(default)]
    env: BTreeMap<String, String>,
}

/// 一份已读取并检查过的 Profile 配置。
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Profiles {
    /// 省略时由系统默认模板接管。
    default_profile: Option<String>,
    /// 用户覆盖和自定义模板。
    profiles: Vec<Override>,
}

/// 应用将其交给 Shell 解析器的一次启动配置。
pub(crate) struct SessionProfile {
    /// 用于启动错误及诊断的稳定身份。
    pub(crate) id: String,
    /// 供 UI 展示的名称，缺省时使用实际程序名称。
    pub(crate) name: Option<String>,
    /// 模板程序，缺省由平台负责发现系统默认 Shell。
    pub(crate) program: Option<PathBuf>,
    /// 继承或覆盖内置 Shell 参数。
    pub(crate) args: Option<Vec<OsString>>,
    /// 最终使用的工作目录。
    pub(crate) cwd: Option<PathBuf>,
    /// 显式草稿开关，缺省由解析后的启动方式决定。
    pub(crate) draft: Option<bool>,
    /// 当前 Profile 可以自动恢复。
    pub(crate) restore: bool,
    /// 为子进程设置的环境。
    pub(crate) env: BTreeMap<String, String>,
}

/// 选择器中一条可启动的 Shell Profile。
pub(crate) struct ProfileChoice {
    /// 确认时提交的稳定 ID。
    pub(crate) id: String,
    /// 列表显示名。
    pub(crate) name: String,
}

impl Profiles {
    /// 用同目录临时文件发布首份配置，保留其他实例或用户已经创建的文件。
    pub(crate) fn create_default(path: &Path) -> io::Result<()> {
        if path.try_exists()? {
            return Ok(());
        }
        let parent = path.parent().filter(|path| !path.as_os_str().is_empty());
        let directory = parent.unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(directory)?;
        let mut temp = tempfile::NamedTempFile::new_in(directory)?;
        temp.write_all(INITIAL.as_bytes())?;
        temp.as_file().sync_all()?;
        match temp.persist_noclobber(path) {
            Ok(_) => Ok(()),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            Err(error) => Err(error.error),
        }
    }

    /// 用户配置缺失时使用内置值，供首次启动和配置目录不可用时使用。
    pub(crate) fn read(path: Option<&Path>) -> Result<Self, ProfileError> {
        let Some(path) = path else {
            return Ok(Self::default());
        };
        match fs::read_to_string(path) {
            Ok(source) => Self::parse(path, &source),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(ProfileError::Read {
                path: path.to_owned(),
                source,
            }),
        }
    }

    /// 所有用户项先完成结构校验，再参与选择。
    fn parse(path: &Path, source: &str) -> Result<Self, ProfileError> {
        let config = toml::from_str::<Self>(source).map_err(|error| {
            let offset = error.span().map_or(0, |span| span.start.min(source.len()));
            let prefix = &source.as_bytes()[..offset];
            let line = prefix.iter().filter(|&&byte| byte == b'\n').count() + 1;
            let line_start = prefix
                .iter()
                .rposition(|&byte| byte == b'\n')
                .map_or(0, |index| index + 1);
            let column = String::from_utf8_lossy(&prefix[line_start..])
                .chars()
                .count()
                + 1;
            ProfileError::Parse {
                path: path.to_owned(),
                line,
                column,
                source: Box::new(error),
            }
        })?;
        let mut seen = BTreeSet::new();
        if let Some(id) = &config.default_profile {
            validate_id(id)?;
        }
        for entry in &config.profiles {
            validate_id(&entry.id)?;
            let invalid = |reason| ProfileError::Invalid {
                id: entry.id.clone(),
                reason,
            };
            if !seen.insert(&entry.id) {
                return Err(invalid("duplicate profile ID"));
            }
            if entry
                .name
                .as_ref()
                .is_some_and(|name| name.trim().is_empty() || name.chars().any(char::is_control))
            {
                return Err(invalid(
                    "display name must be non-empty and contain no control characters",
                ));
            }
            if entry.program.as_ref().is_some_and(|program| {
                program.as_os_str().is_empty()
                    || program.as_os_str().as_encoded_bytes().contains(&0)
            }) {
                return Err(invalid("program must be non-empty and contain no NUL"));
            }
            if entry
                .args
                .as_ref()
                .is_some_and(|args| args.iter().any(|arg| arg.contains('\0')))
            {
                return Err(invalid("arguments must contain no NUL"));
            }
            let mut environment = BTreeSet::new();
            for (key, value) in &entry.env {
                if key.is_empty() || key.contains(['=', '\0']) || value.contains('\0') {
                    return Err(invalid(
                        "environment keys and values must be valid process strings",
                    ));
                }
                if !environment.insert(crate::platform::environment_key(key)) {
                    return Err(invalid("duplicate environment key"));
                }
            }
        }
        Ok(config)
    }

    /// 按系统、内置和用户配置的顺序枚举候选，覆盖项共享原有 ID。
    pub(crate) fn candidate_ids(&self) -> impl Iterator<Item = &str> {
        let mut seen = BTreeSet::new();
        std::iter::once(SYSTEM)
            .chain(crate::shell::BUILTIN_PROFILE_IDS.iter().copied())
            .chain(self.profiles.iter().map(|profile| profile.id.as_str()))
            .filter(move |id| seen.insert(*id))
    }

    /// 将显示名、显式字段与当前平台可用的内置项合并。
    pub(crate) fn select(
        &self,
        requested: Option<&str>,
        base: Option<PathBuf>,
    ) -> Result<SessionProfile, ProfileError> {
        let id = requested
            .or(self.default_profile.as_deref())
            .unwrap_or(SYSTEM);
        validate_id(id)?;
        let custom = self.profiles.iter().find(|profile| profile.id == id);
        let builtin = crate::shell::builtin_profile(id);
        let program = custom
            .and_then(|entry| entry.program.clone())
            .or_else(|| builtin.as_ref().map(|entry| entry.program.clone()));
        if id != SYSTEM && program.is_none() {
            return Err(ProfileError::NotFound(id.to_owned()));
        }
        let cwd = match custom.and_then(|entry| entry.cwd.as_ref()) {
            Some(cwd) => {
                let resolved = base
                    .as_ref()
                    .map_or_else(|| cwd.clone(), |base| base.join(cwd));
                if cwd.as_os_str().is_empty() || !resolved.is_dir() {
                    return Err(ProfileError::WorkingDirectory {
                        id: id.to_owned(),
                        path: resolved,
                    });
                }
                Some(resolved)
            }
            None => base,
        };
        Ok(SessionProfile {
            id: id.to_owned(),
            name: custom
                .and_then(|entry| entry.name.clone())
                .or_else(|| builtin.as_ref().map(|entry| entry.name.to_owned()))
                .or_else(|| (id != SYSTEM).then(|| id.to_owned())),
            program,
            args: custom
                .and_then(|entry| entry.args.as_ref())
                .map(|args| args.iter().map(OsString::from).collect())
                .or_else(|| {
                    builtin
                        .as_ref()
                        .map(|entry| entry.args.iter().map(OsString::from).collect())
                }),
            cwd,
            draft: custom.and_then(|entry| entry.draft),
            restore: custom.and_then(|entry| entry.restore).unwrap_or_else(|| {
                (id == SYSTEM || builtin.is_some())
                    && custom.is_none_or(|entry| entry.program.is_none() && entry.args.is_none())
            }),
            env: custom
                .map(|entry| &entry.env)
                .into_iter()
                .flatten()
                .map(|(key, value)| {
                    (
                        crate::platform::environment_key(key).into_owned(),
                        value.clone(),
                    )
                })
                .collect(),
        })
    }
}

/// 保持项目配置和 CLI 引用采用相同的 ID 规则。
fn validate_id(id: &str) -> Result<(), ProfileError> {
    if id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
    {
        Ok(())
    } else {
        Err(ProfileError::Invalid {
            id: id.to_owned(),
            reason: "IDs start with a lowercase ASCII letter and contain only a-z, 0-9, - or _",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_overrides_keep_inheritance_distinct_from_empty_arguments() {
        let profiles = Profiles::parse(
            Path::new("profiles.toml"),
            "default_profile = 'work'\n[[profiles]]\nid = 'work'\nprogram = 'custom-shell'\nname = '开发'\nargs = []\n[profiles.env]\nMOE_TEST = 'yes'\n[[profiles]]\nid = 'system'\nname = '系统终端'\n",
        ).unwrap();
        let work = profiles.select(None, None).unwrap();
        assert_eq!(work.id, "work");
        assert_eq!(work.name.as_deref(), Some("开发"));
        assert_eq!(work.program, Some(PathBuf::from("custom-shell")));
        assert_eq!(work.args, Some(Vec::new()));
        assert_eq!(work.env["MOE_TEST"], "yes");
        let system = profiles.select(Some("system"), None).unwrap();
        assert_eq!(system.program, None);
        assert_eq!(system.args, None);
        assert!(matches!(
            profiles.select(Some("missing"), None),
            Err(ProfileError::NotFound(_))
        ));
    }

    #[test]
    fn duplicate_ids_and_invalid_environment_are_rejected() {
        for source in [
            "[[profiles]]\nid='system'\n[[profiles]]\nid='system'\n",
            "[[profiles]]\nid='system'\n[profiles.env]\n'A=B'='value'\n",
        ] {
            assert!(matches!(
                Profiles::parse(Path::new("profiles.toml"), source),
                Err(ProfileError::Invalid { .. })
            ));
        }
    }
}
