//! 在显式路径或 PATH 中定位 Shell，并保留各平台的默认选择。

use std::{
    env, fs, io,
    path::{self, Component, Path, PathBuf},
};

/// 裸程序名在 PATH 中查找，带目录的路径从 Shell 工作目录解析。
pub(super) fn resolve(requested: &Path, working_directory: Option<&Path>) -> io::Result<PathBuf> {
    if requested.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the shell executable name or path is empty",
        ));
    }

    let mut components = requested.components();
    if matches!(components.next(), Some(Component::Normal(name)) if name == requested.as_os_str())
        && components.next().is_none()
    {
        let search_path = env::var_os("PATH")
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "PATH is not set"))?;
        return env::split_paths(&search_path)
            .find_map(|dir| {
                let candidate = absolute_path(&dir.join(requested), working_directory).ok()?;
                executable(candidate).ok()
            })
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "no executable was found in PATH")
            });
    }

    executable(absolute_path(requested, working_directory)?)
}

/// 将候选路径转换为绝对路径，保留符号链接和调用者选择的程序名。
fn absolute_path(path: &Path, working_directory: Option<&Path>) -> io::Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_owned());
    }
    match working_directory {
        Some(directory) => path::absolute(directory.join(path)),
        None => path::absolute(path),
    }
}

/// Windows 优先补上原生程序扩展名，避免把命令解释脚本当作 Shell 程序。
fn executable(path: PathBuf) -> io::Result<PathBuf> {
    #[cfg(windows)]
    if path.extension().is_none() {
        for extension in ["exe", "com"] {
            let candidate = path.with_extension(extension);
            if require_executable(&candidate).is_ok() {
                return Ok(candidate);
            }
        }
    }
    require_executable(&path)?;
    Ok(path)
}

/// 路径必须指向文件，Unix 上还必须有执行权限位。
fn require_executable(path: &Path) -> io::Result<()> {
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path is not a file",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "file has no execute permission",
            ));
        }
    }
    Ok(())
}

/// 当前平台提供的命名 Profile，Windows 也按这份顺序选择系统 Shell。
#[cfg(windows)]
pub(crate) const BUILTIN_PROFILE_IDS: &[&str] = &["pwsh", "windows-powershell", "cmd"];
/// Unix 平台提供的命名 Profile。
#[cfg(unix)]
pub(crate) const BUILTIN_PROFILE_IDS: &[&str] = &["sh", "bash", "zsh", "fish"];

/// 根据用户选择发现平台提供的命名 Profile。
#[cfg(windows)]
pub(crate) fn builtin_profile(id: &str) -> Option<crate::profile::Builtin> {
    let (id, name, program) = match id {
        "pwsh" => ("pwsh", "PowerShell 7", "pwsh.exe"),
        "windows-powershell" => ("windows-powershell", "Windows PowerShell", "powershell.exe"),
        "cmd" => ("cmd", "Command Prompt", "cmd.exe"),
        _ => return None,
    };
    let absolute = match id {
        "pwsh" => {
            env::var_os("ProgramFiles").map(|dir| PathBuf::from(dir).join(r"PowerShell\7\pwsh.exe"))
        }
        "windows-powershell" => env::var_os("SystemRoot")
            .map(|dir| PathBuf::from(dir).join(r"System32\WindowsPowerShell\v1.0\powershell.exe")),
        "cmd" => env::var_os("SystemRoot").map(|dir| PathBuf::from(dir).join(r"System32\cmd.exe")),
        _ => unreachable!(),
    };
    let program = if id == "pwsh" {
        resolve(Path::new(program), None)
            .ok()
            .or_else(|| absolute.filter(|path| path.is_absolute() && path.is_file()))
    } else {
        absolute
            .filter(|path| path.is_absolute() && path.is_file())
            .or_else(|| resolve(Path::new(program), None).ok())
    }?;
    Some(crate::profile::Builtin {
        name,
        program,
        args: if id == "cmd" { &[] } else { &["-NoLogo"] },
    })
}

/// 优先选择 PowerShell 7，之后尝试 Windows PowerShell 和命令提示符。
#[cfg(windows)]
pub(super) fn default_shell() -> io::Result<(PathBuf, Vec<&'static str>)> {
    BUILTIN_PROFILE_IDS
        .iter()
        .copied()
        .find_map(builtin_profile)
        .map(|profile| (profile.program, profile.args.to_vec()))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no system Shell was found"))
}

/// 根据 PATH 和系统路径展示当前机器支持的命名 Shell。
#[cfg(unix)]
pub(crate) fn builtin_profile(id: &str) -> Option<crate::profile::Builtin> {
    let (id, name) = match id {
        "sh" => ("sh", "POSIX Shell"),
        "bash" => ("bash", "Bash"),
        "zsh" => ("zsh", "Zsh"),
        "fish" => ("fish", "Fish"),
        _ => return None,
    };
    let program = resolve(Path::new(id), None)
        .ok()
        .or_else(|| resolve(&Path::new("/bin").join(id), None).ok())?;
    Some(crate::profile::Builtin {
        name,
        program,
        args: &[],
    })
}

/// 从账户配置选择 Shell，并按平台顺序回退。
#[cfg(unix)]
pub(super) fn default_shell() -> io::Result<(PathBuf, Vec<&'static str>)> {
    #[cfg(target_os = "macos")]
    let fallback = "/bin/zsh";
    #[cfg(not(target_os = "macos"))]
    let fallback = "/bin/sh";

    crate::platform::account_shell()
        .into_iter()
        .chain([PathBuf::from(fallback), PathBuf::from("/bin/sh")])
        .find(|path| path.is_absolute() && require_executable(path).is_ok())
        .map(|path| (path, Vec::new()))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "no executable login shell was found",
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_shell_path_preserves_spaces_and_unicode() {
        let root = tempfile::tempdir().expect("创建临时工作目录");
        let relative = Path::new("工具 目录").join(if cfg!(windows) {
            "测试.exe"
        } else {
            "测试"
        });
        let program = root.path().join(&relative);
        fs::create_dir_all(program.parent().expect("路径包含父目录")).expect("创建测试目录");
        fs::write(&program, "").expect("创建测试程序文件");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("设置执行权限");
        }
        assert_eq!(
            resolve(&relative, Some(root.path())).expect("解析 Shell 路径"),
            program
        );
    }
}
