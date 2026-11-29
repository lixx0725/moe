//! 提供平台系统查询和终端字体选择。

#[cfg(unix)]
mod unix;
#[cfg(windows)]
pub(crate) mod windows;
#[cfg(unix)]
pub(crate) use unix::account_shell;

/// 返回当前平台的终端等宽字体族名。
pub(crate) fn terminal_font() -> &'static str {
    if cfg!(windows) {
        "Consolas"
    } else if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "DejaVu Sans Mono"
    }
}

/// 将 Windows 不区分大小写的环境键归一，Unix 保留原名。
pub(crate) fn environment_key(key: &str) -> std::borrow::Cow<'_, str> {
    #[cfg(windows)]
    return std::borrow::Cow::Owned(key.to_ascii_uppercase());
    #[cfg(not(windows))]
    std::borrow::Cow::Borrowed(key)
}
