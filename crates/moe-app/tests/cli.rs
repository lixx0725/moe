//! 通过真实二进制验证命令行入口。

use std::process::Command;

/// 创建无需显示服务器的命令行测试进程。
fn moe() -> Command {
    #[cfg(windows)]
    // Windows 通过安装包使用的控制台启动器测试参数、管道和退出码。
    let executable = env!("CARGO_BIN_EXE_moe-cli");
    #[cfg(not(windows))]
    let executable = env!("CARGO_BIN_EXE_moe");
    let mut command = Command::new(executable);
    command.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
    command
}

#[test]
fn version_succeeds_without_a_display() {
    let output = moe().arg("--version").output().expect("运行 moe --version");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).expect("版本输出为 UTF-8"),
        concat!("moe ", env!("CARGO_PKG_VERSION"), "\n")
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn help_describes_shell_selection_without_a_display() {
    for flag in ["-h", "--help"] {
        let output = moe().arg(flag).output().expect("运行 moe 帮助命令");
        assert!(output.status.success(), "{output:?}");
        let help = String::from_utf8(output.stdout).expect("帮助输出为 UTF-8");
        assert!(help.contains("--shell"), "{help}");
        assert!(help.contains("--profile"), "{help}");
        assert!(help.contains("--log-level"), "{help}");
    }
}

#[test]
fn unknown_option_reports_cli_error_before_launch() {
    let output = moe()
        .arg("--moe-unknown-option")
        .output()
        .expect("运行带未知参数的 moe");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let error = String::from_utf8(output.stderr).expect("诊断输出为 UTF-8");
    assert!(error.contains("--moe-unknown-option"), "{error}");
}

#[test]
fn missing_explicit_shell_reports_its_path_without_falling_back() {
    let directory = tempfile::tempdir().expect("创建空的 Shell 查找目录");
    let missing = directory.path().join("missing-moe-shell.exe");
    let output = moe()
        .arg("--shell")
        .arg(&missing)
        .output()
        .expect("运行带无效 Shell 路径的 moe");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let error = String::from_utf8(output.stderr).expect("诊断输出为 UTF-8");
    assert!(
        error.contains("ERROR  [Session 1] shell.launch.failed · "),
        "{error}"
    );
    assert!(error.contains("missing-moe-shell.exe"), "{error}");
    assert_eq!(error.lines().count(), 1, "{error}");
}

#[test]
fn explicit_log_level_shows_app_lifecycle_on_stderr() {
    let directory = tempfile::tempdir().expect("创建空的 Shell 查找目录");
    let output = moe()
        .args(["--log-level", "info", "--shell"])
        .arg(directory.path().join("missing-moe-shell.exe"))
        .output()
        .expect("运行带日志参数的 moe");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let error = String::from_utf8(output.stderr).expect("诊断输出为 UTF-8");
    let lines: Vec<_> = error.lines().collect();
    assert_eq!(lines.len(), 3, "{error}");
    assert!(lines[0].contains("INFO   [App] app.started"), "{error}");
    assert!(lines[1].contains("shell.launch.failed"), "{error}");
    assert!(lines[2].contains("INFO   [App] app.exited"), "{error}");
}

#[test]
fn profile_and_explicit_shell_are_mutually_exclusive() {
    let output = moe()
        .args(["--profile", "system", "--shell", "moe-unused-shell"])
        .output()
        .expect("运行互斥的 Shell 参数");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("--profile") && error.contains("--shell"),
        "{error}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn config_commands_preserve_overrides_and_validate_before_writing() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("moe/config.toml");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(
        &config,
        "[terminal]\nfont_size = 15 # keep this\n[ draft ]\nmultiline = true\n",
    )
    .unwrap();
    let run = |args: &[&str]| {
        moe()
            .env("XDG_CONFIG_HOME", directory.path())
            .arg("config")
            .args(args)
            .output()
            .unwrap()
    };

    let changed = run(&["terminal-font-size", "16"]);
    assert!(changed.status.success(), "{changed:?}");
    let before = std::fs::read_to_string(&config).unwrap();
    assert!(before.contains("16 # keep this"), "{before}");
    let invalid = run(&["terminal-font-size", "100"]);
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("terminal.font_size"));
    assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
    let flag = run(&["draft-multiline", "false"]);
    assert!(flag.status.success(), "{flag:?}");
    assert_eq!(flag.stdout, b"false\n");
    let reset = run(&["terminal-font-size", "--reset"]);
    assert!(reset.status.success(), "{reset:?}");
    let displayed = String::from_utf8(reset.stdout).unwrap();
    assert_eq!(displayed.trim().parse::<f32>().unwrap(), 14.0);
    let help = run(&["terminal-font-size", "--help"]);
    assert!(String::from_utf8_lossy(&help.stdout).contains("终端字号"));
    assert!(!run(&["terminal-font-fallbacks"]).status.success());
}
