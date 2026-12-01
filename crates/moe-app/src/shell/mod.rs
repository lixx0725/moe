//! 解析本次启动描述，并将程序、参数和目录传递给 PTY。

mod draft;
mod program;

use alacritty_terminal::tty::{Options, Shell};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};
use thiserror::Error;

pub(crate) use draft::{DraftChannel, DraftEvent};
pub(crate) use program::{BUILTIN_PROFILE_IDS, builtin_profile};

/// 解析或启动 Shell 时可以报告给用户的错误。
#[derive(Debug, Error)]
pub(crate) enum LaunchError {
    /// 当前平台找不到可用的默认 Shell。
    #[error("cannot select a default shell: {0}")]
    Default(#[source] io::Error),
    /// 用户显式选择的程序无法解析。
    #[error("cannot use shell {}: {source}", .program.display())]
    Selection {
        /// 用户给出的程序名或路径。
        program: PathBuf,
        /// 文件检查或路径解析失败的原因。
        #[source]
        source: io::Error,
    },
    /// PTY 后端的 Shell 路径参数要求 UTF-8。
    #[error("shell path is not valid UTF-8: {}", .0.display())]
    ProgramEncoding(PathBuf),
    /// PTY 后端的某个 Shell 参数无法无损转换为 UTF-8。
    #[error("argument {position} for shell {} is not valid UTF-8", .program.display())]
    ArgumentEncoding {
        /// 即将启动的 Shell 路径。
        program: PathBuf,
        /// 从 1 开始的 Shell 参数位置。
        position: usize,
    },
    /// 无法为受管 Shell 创建本机草稿通道。
    #[error("could not prepare PowerShell Draft: {0}")]
    Draft(#[source] io::Error),
}

impl LaunchError {
    /// 能定位到程序时保留原生路径，供日志输出。
    pub(crate) fn program(&self) -> Option<&Path> {
        match self {
            Self::Default(_) | Self::Draft(_) => None,
            Self::Selection { program, .. }
            | Self::ProgramEncoding(program)
            | Self::ArgumentEncoding { program, .. } => Some(program),
        }
    }
}

/// 一次未持久化的 Shell 启动，供 CLI 和后续窗口入口共用。
#[derive(Debug)]
pub(crate) struct Launch {
    /// 已解析的可执行文件路径。
    program: PathBuf,
    /// 分开的进程参数，进入 PTY 之前保持原始字符表示。
    args: Vec<OsString>,
    /// 传给子进程的起始目录，缺省时由后端继承。
    working_directory: Option<PathBuf>,
    /// 要覆盖的子进程环境变量。
    env: BTreeMap<String, String>,
}

impl Launch {
    /// 解析默认或显式程序。默认参数只随平台默认选择启用。
    #[cfg(test)]
    pub(crate) fn resolve(
        requested: Option<PathBuf>,
        args: Vec<OsString>,
        working_directory: Option<PathBuf>,
    ) -> Result<Self, LaunchError> {
        Self::prepare(requested, None, args, working_directory, BTreeMap::new())
    }

    /// 将 Profile 默认参数与本次命令行参数合并，保留显式空数组。
    pub(crate) fn prepare(
        requested: Option<PathBuf>,
        profile_args: Option<Vec<OsString>>,
        args: Vec<OsString>,
        working_directory: Option<PathBuf>,
        env: BTreeMap<String, String>,
    ) -> Result<Self, LaunchError> {
        let inherit = profile_args.is_none();
        let mut effective_args = profile_args.unwrap_or_default();
        let program =
            match requested {
                Some(requested) => program::resolve(&requested, working_directory.as_deref())
                    .map_err(|source| LaunchError::Selection {
                        program: requested,
                        source,
                    })?,
                None => {
                    let (program, defaults) =
                        program::default_shell().map_err(LaunchError::Default)?;
                    if inherit {
                        effective_args.extend(defaults.into_iter().map(OsString::from));
                    }
                    program
                }
            };
        effective_args.extend(args);
        Ok(Self {
            program,
            args: effective_args,
            working_directory,
            env,
        })
    }

    /// 返回已解析的程序路径，启动失败时可报告给用户。
    pub(crate) fn program(&self) -> &Path {
        &self.program
    }

    /// 转换为 Alacritty PTY 的启动配置，在边界校验后端字符串表示。
    pub(crate) fn options(&self) -> Result<Options, LaunchError> {
        self.options_with_draft(None)
    }

    /// 只对交互式 pwsh 启用草稿，用户提供的命令模式由 Shell 自己处理。
    pub(crate) fn supports_draft(&self) -> bool {
        self.program
            .file_stem()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("pwsh"))
            && self.args.iter().all(|arg| {
                arg.to_str().is_some_and(|arg| {
                    matches!(
                        arg.to_ascii_lowercase().as_str(),
                        "-nologo" | "-nol" | "-noprofile" | "-nop"
                    )
                })
            })
    }

    /// 恢复目录优先于启动目录。目录缺失时由当前 Profile 决定。
    pub(crate) fn restore_directory(&mut self, directory: &Path) -> bool {
        if !directory.is_absolute() || !directory.is_dir() {
            return false;
        }
        self.working_directory = Some(directory.to_owned());
        true
    }

    /// 排除已知的一次性 Shell 命令和脚本参数。
    pub(crate) fn allows_restore(&self) -> bool {
        !self.args.iter().any(|arg| {
            arg.to_str().is_none_or(|arg| {
                let option = arg.to_ascii_lowercase();
                let option = option.split('=').next().unwrap_or(&option);
                matches!(
                    option,
                    "-c" | "-command"
                        | "--command"
                        | "-file"
                        | "-f"
                        | "-encodedcommand"
                        | "-enc"
                        | "-ec"
                        | "-noninteractive"
                        | "-noni"
                ) || (option.starts_with('-')
                    && !option.starts_with("--")
                    && option[1..].len() <= 4
                    && option[1..].bytes().all(|c| b"ilsc".contains(&c))
                    && option[1..].contains('c'))
            })
        })
    }

    /// 将会话专用通道交给 PowerShell 启动脚本。
    pub(crate) fn options_with_draft(
        &self,
        draft: Option<&DraftChannel>,
    ) -> Result<Options, LaunchError> {
        let program = self
            .program
            .to_str()
            .ok_or_else(|| LaunchError::ProgramEncoding(self.program.clone()))?;
        // Windows PTY 后端直接拼接程序名。把它引用为一个参数，保留路径中的空格。
        #[cfg(windows)]
        let program = format!("\"{program}\"");
        #[cfg(not(windows))]
        let program = program.to_owned();
        let mut args = self
            .args
            .iter()
            .enumerate()
            .map(|(index, arg)| {
                arg.to_str()
                    .map(str::to_owned)
                    .ok_or_else(|| LaunchError::ArgumentEncoding {
                        program: self.program.clone(),
                        position: index + 1,
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut env: std::collections::HashMap<String, String> = [
            ("TERM".into(), "xterm-256color".into()),
            ("COLORTERM".into(), "truecolor".into()),
        ]
        .into();
        env.extend(self.env.clone());
        if let Some(draft) = draft {
            draft
                .configure(&mut args, &mut env)
                .map_err(LaunchError::Draft)?;
        }
        Ok(Options {
            shell: Some(Shell::new(program, args)),
            working_directory: self.working_directory.clone(),
            drain_on_exit: true,
            env,
            #[cfg(windows)]
            escape_args: true,
        })
    }
}
