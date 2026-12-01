//! 在真实 PTY 上验证会话，不依赖显示服务器。

use alacritty_terminal::{
    event::{Event, WindowSize},
    grid::Dimensions,
    term::cell::Flags,
    tty::Options,
};
use futures::channel::mpsc::UnboundedReceiver;
use std::{
    collections::VecDeque,
    ffi::OsString,
    fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

use super::{EndReason, Session, SessionEvent, SessionId, SessionUpdate};
use crate::{
    app::paths::AppPaths,
    logging::Logger,
    profile::{Profiles, SessionProfile},
    shell::{DraftChannel, Launch},
};

const DEADLINE: Duration = Duration::from_secs(15);

/// 驱动真实会话并收集失败诊断。
struct Harness {
    /// 测试和应用共用的会话对象。
    session: Session,
    /// 来自真实 PTY 的有序事件。
    events: UnboundedReceiver<SessionEvent>,
    /// 最近的事件摘要。
    recent: VecDeque<String>,
    /// 资源回收后的退出原因。
    ended: Option<EndReason>,
}
impl Harness {
    /// 启动测试会话。
    fn start(options: Options) -> Self {
        Self::start_with_draft(options, None)
    }

    /// 启动原生或受管会话，使用同一套真实 PTY 事件驱动。
    fn start_with_draft(options: Options, draft: Option<DraftChannel>) -> Self {
        let (session, events) =
            Session::start(SessionId::allocate(), options, Logger::default(), draft)
                .expect("启动真实 PTY");
        Self {
            session,
            events,
            recent: VecDeque::new(),
            ended: None,
        }
    }

    /// 发送一行 Shell 输入。
    fn command(&self, command: &str) {
        self.session.write(format!("{command}\r").into_bytes());
    }

    /// 读取当前可见文本，跳过宽字符的占位单元格。
    fn screen(&self) -> String {
        self.session.read_screen(|term| {
            term.renderable_content()
                .display_iter
                .filter(|entry| {
                    !entry
                        .cell
                        .flags
                        .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                })
                .map(|entry| entry.cell.c)
                .collect()
        })
    }

    /// 分批处理事件，持续输出时也能检查超时。
    fn until<T>(&mut self, step: &str, ready: impl Fn(&Self) -> Option<T>) -> T {
        let deadline = Instant::now() + DEADLINE;
        loop {
            for _ in 0..64 {
                let Ok(event) = self.events.try_recv() else {
                    break;
                };
                if self.recent.len() == 12 {
                    self.recent.pop_front();
                }
                self.recent.push_back(match &event {
                    SessionEvent::Draft(..) => "Draft report".to_owned(),
                    SessionEvent::Terminal(Event::Wakeup) => "Wakeup".to_owned(),
                    SessionEvent::Terminal(event) => format!("{event:?}"),
                    SessionEvent::WorkerStopped { panicked } => {
                        format!("WorkerStopped(panicked={panicked})")
                    }
                });
                if let Some(SessionUpdate::Finished(reason)) = self.session.handle_event(event) {
                    self.ended = Some(reason);
                }
            }
            if let Some(result) = ready(self) {
                return result;
            }
            if self.ended.is_some() || Instant::now() >= deadline {
                let tail: String = self
                    .screen()
                    .chars()
                    .rev()
                    .skip_while(|ch| ch.is_whitespace())
                    .take(900)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                panic!(
                    "{step}失败\n结束原因：{:?}\n最近事件：{:?}\n输出末尾：{tail:?}",
                    self.ended, self.recent
                );
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// 等待由命令拼接出的标记，输入回显无法匹配。
    fn wait_for(&mut self, marker: &str) {
        self.until(marker, |harness| {
            harness.screen().contains(marker).then_some(())
        });
    }

    /// 等待 PTY 完全释放。
    fn wait_for_end(&mut self) -> EndReason {
        self.until("等待 PTY 释放资源", |harness| harness.ended)
    }

    /// 重复请求关闭，验证会话只清理一次。
    fn close(&mut self) {
        assert!(!self.session.request_close());
        assert!(!self.session.request_close());
        assert_eq!(self.wait_for_end(), EndReason::Requested);
        assert!(self.session.request_close());
    }
}

#[test]
#[ignore = "需要安装 PowerShell 7"]
fn pty_pwsh_draft_submits_multiline_once_and_keeps_shell_state() {
    let directory = shell_working_directory();
    let child = directory.path().join("draft cwd");
    fs::create_dir(&child).unwrap();
    let launch = Launch::resolve(
        Some(PathBuf::from("pwsh")),
        vec!["-NoProfile".into(), "-NoLogo".into()],
        Some(directory.path().to_owned()),
    )
    .unwrap();
    let channel = DraftChannel::new().unwrap();
    let options = launch.options_with_draft(Some(&channel)).unwrap();
    let mut harness = Harness::start_with_draft(options, Some(channel));
    harness.session.fit(WindowSize {
        num_cols: 240,
        num_lines: 24,
        cell_width: 8,
        cell_height: 19,
    });
    let ready = |harness: &Harness| {
        harness
            .session
            .draft()
            .filter(|draft| draft.editing())
            .map(|_| ())
    };
    harness.until("等待受管提示符", ready);

    let draft = harness.session.draft_mut().unwrap();
    draft.insert("$moeProbe = 41\n\nSet-Location -LiteralPath 'draft cwd'");
    assert_eq!(draft.submit().unwrap(), Some(1));
    assert_eq!(draft.submit().unwrap(), None);
    harness.until("等待多行提交完成", ready);
    assert_eq!(harness.screen().matches("$moeProbe = 41").count(), 1);
    let directory = harness.session.directory().expect("收到 PowerShell 目录");
    assert_eq!(directory, child);

    let draft = harness.session.draft_mut().unwrap();
    assert_eq!(draft.contents(), ("", 0));
    draft.insert(concat!(
        "if ((Get-Location).Path.EndsWith('draft cwd')) { ",
        "Write-Output ('moe_' + ($moeProbe + 1)) }",
    ));
    assert_eq!(draft.submit().unwrap(), Some(2));
    harness.until("等待第二个 Run 完成", ready);
    harness.wait_for("moe_42");

    let draft = harness.session.draft_mut().unwrap();
    draft.insert("Write-Output ('moe_' + 'sleeping'); Start-Sleep -Seconds 30");
    assert_eq!(draft.submit().unwrap(), Some(3));
    harness.until("等待 Run 接管输入", |harness| {
        harness
            .session
            .draft()
            .filter(|draft| draft.accepts_terminal_input())
            .map(|_| ())
    });
    harness.wait_for("moe_sleeping");
    harness.session.write(vec![3]);
    harness.until("Ctrl+C 返回受管提示符", ready);

    let prompt = harness.session.read_screen(|term| term.grid().cursor.point);
    let draft = harness.session.draft_mut().unwrap();
    let invalid = "Write-Output (";
    draft.insert(invalid);
    assert_eq!(draft.submit().unwrap(), Some(4));
    harness.until("等待语法错误返回草稿", ready);
    let draft = harness.session.draft().unwrap();
    assert_eq!(draft.contents(), (invalid, invalid.len()));
    assert!(draft.notice().is_some());
    assert_eq!(
        harness.session.read_screen(|term| term.grid().cursor.point),
        prompt,
    );
    harness.close();
}

/// 使用固定 Shell，避免本机配置脚本干扰测试。
fn fixture() -> Harness {
    let directory = AppPaths::discover().working_directory();
    #[cfg(windows)]
    let launch = Launch::resolve(
        Some(powershell_program()),
        vec![OsString::from("-NoProfile")],
        directory,
    );
    #[cfg(unix)]
    let launch = Launch::resolve(
        Some(PathBuf::from("/bin/sh")),
        vec![OsString::from("-i")],
        directory,
    );
    let options = launch
        .expect("选择测试 Shell")
        .options()
        .expect("构建测试 Shell 的 PTY 参数");
    #[cfg(unix)]
    let options = {
        let mut options = options;
        options.env.insert("ENV".to_owned(), String::new());
        options
    };
    Harness::start(options)
}

/// PowerShell 专用测试固定程序，独立于系统默认 Profile 的 CMD 回退。
#[cfg(windows)]
fn powershell_program() -> PathBuf {
    crate::shell::builtin_profile("pwsh")
        .or_else(|| crate::shell::builtin_profile("windows-powershell"))
        .expect("测试环境提供 PowerShell")
        .program
}

/// 选取当前测试 Shell 对应的命令。
fn command_for_shell<'a>(windows: &'a str, unix: &'a str) -> &'a str {
    if cfg!(windows) { windows } else { unix }
}

#[test]
fn pty_default_shell_executes_and_exits() {
    let directory = AppPaths::discover().working_directory();
    let launch = Launch::resolve(None, Vec::new(), directory).expect("发现平台默认 Shell");
    #[cfg(windows)]
    let cmd = launch
        .program()
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("cmd.exe"));
    let mut harness = Harness::start(launch.options().expect("构建默认 PTY 参数"));
    #[cfg(windows)]
    if cmd {
        harness.command("set MOE_DEFAULT_PROBE=ready");
        harness.command("echo moe_%MOE_DEFAULT_PROBE%");
    } else {
        harness.command("Write-Host ('moe_' + 'ready')");
    }
    #[cfg(unix)]
    harness.command("printf 'moe_%s\\n' ready");
    harness.wait_for("moe_ready");
    harness.command("exit");
    assert!(matches!(harness.wait_for_end(), EndReason::Shell(_)));
}

/// 创建包含空格和中文的工作目录，并写入供 Shell 查询的文件。
fn shell_working_directory() -> tempfile::TempDir {
    let directory = tempfile::Builder::new()
        .prefix("moe 测试 ")
        .tempdir()
        .expect("创建 Shell 工作目录");
    fs::write(directory.path().join("moe-workdir-probe.txt"), b"")
        .expect("在工作目录中创建验收文件");
    directory
}

#[cfg(windows)]
#[test]
fn pty_explicit_cmd_observes_working_directory_and_startup_arguments() {
    let directory = shell_working_directory();
    let launch = Launch::resolve(
        Some(PathBuf::from("cmd.exe")),
        ["/D", "/Q", "/V:ON"].map(OsString::from).to_vec(),
        Some(directory.path().to_owned()),
    )
    .expect("从 PATH 选择 CMD");
    let mut harness = Harness::start(launch.options().expect("构建 CMD 的 PTY 参数"));
    harness.command("set MOE_SELECTED=cmd");
    harness.command("if exist moe-workdir-probe.txt echo moe_!MOE_SELECTED!");
    harness.wait_for("moe_cmd");
    harness.command("exit");
    assert!(matches!(harness.wait_for_end(), EndReason::Shell(_)));
}

#[cfg(windows)]
#[test]
fn pty_explicit_powershell_runs_unicode_startup_command() {
    let directory = shell_working_directory();
    let program = powershell_program();
    let edition = if program.ends_with("pwsh.exe") {
        "Core"
    } else {
        "Desktop"
    };
    let launch = Launch::resolve(
        Some(program),
        [
            "-NoProfile",
            "-Command",
            "if (Test-Path -LiteralPath 'moe-workdir-probe.txt') { Write-Host -NoNewline ('moe_' + $PSVersionTable.PSEdition + '_参数 空格') }",
        ].map(OsString::from).to_vec(),
        Some(directory.path().to_owned()),
    )
    .expect("按路径显式选择 PowerShell");
    let mut harness = Harness::start(launch.options().expect("构建 PowerShell 的 PTY 参数"));
    assert!(matches!(harness.wait_for_end(), EndReason::Shell(_)));
    assert!(
        harness
            .screen()
            .contains(&format!("moe_{edition}_参数 空格"))
    );
}

#[cfg(unix)]
#[test]
fn pty_explicit_shell_keeps_argument_boundaries_and_working_directory() {
    let directory = shell_working_directory();
    let executable = directory.path().join("指定 Shell");
    std::os::unix::fs::symlink("/bin/bash", &executable).expect("在含中文和空格的路径引用 Bash");
    let launch = Launch::resolve(
        Some(executable),
        [
            "-c",
            "test -f moe-workdir-probe.txt && test \"$2\" = '' && printf 'moe_%s:%s' \"$1\" \"$3\"",
            "moe",
            "参数 空格",
            "",
            "--help",
        ]
        .map(OsString::from)
        .to_vec(),
        Some(directory.path().to_owned()),
    )
    .expect("按路径显式选择 Bash");
    let mut harness = Harness::start(launch.options().expect("构建 Bash 的 PTY 参数"));
    assert!(matches!(harness.wait_for_end(), EndReason::Shell(_)));
    assert!(harness.screen().contains("moe_参数 空格:--help"));
}

#[test]
fn pty_unicode_round_trip() {
    let mut harness = fixture();
    harness.command(command_for_shell(
        "Write-Host ('moe_' + '中文' + 'é')",
        "printf 'moe_%s%s\\n' '中文' 'é'",
    ));
    harness.wait_for("moe_中文é");
    harness.close();
}

#[test]
fn pty_resize_reaches_the_shell_and_terminal_grid() {
    let mut harness = fixture();
    harness.session.fit(WindowSize {
        num_cols: 97,
        num_lines: 29,
        ..harness.session.size
    });
    assert_eq!(
        harness
            .session
            .read_screen(|term| (term.columns(), term.screen_lines())),
        (97, 29)
    );
    harness.command(command_for_shell(
        "Write-Host ('moe_' + 'size_' + [Console]::WindowHeight + 'x' + [Console]::WindowWidth)",
        "printf 'moe_%s%s\\n' size_ \"$(stty size | tr ' ' x)\"",
    ));
    harness.wait_for("moe_size_29x97");
    harness.close();
}

#[test]
fn pty_ctrl_c_interrupts_foreground_command_and_keeps_shell_running() {
    let mut harness = fixture();
    #[cfg(windows)]
    {
        // 等新提示符再发送后续命令，避免输入进入中断处理过程。
        harness.command("function prompt { $global:moePromptNumber++; 'moe_prompt_' + $global:moePromptNumber + '> ' }");
        harness.wait_for("moe_prompt_1>");
    }
    harness.command(command_for_shell(
        "Write-Host ('moe_' + 'busy'); Start-Sleep -Seconds 120",
        "/bin/sh -c 'printf \"moe_%s\\n\" busy; exec sleep 120'",
    ));
    harness.wait_for("moe_busy");
    harness.session.write(vec![3]);
    #[cfg(windows)]
    harness.wait_for("moe_prompt_2>");
    harness.command(command_for_shell(
        "Write-Host ('moe_' + 'resumed')",
        "printf 'moe_%s\\n' resumed",
    ));
    harness.wait_for("moe_resumed");
    harness.close();
}

#[test]
fn pty_exit_preserves_final_output_and_status_when_available() {
    let mut harness = fixture();
    harness.command(command_for_shell(
        "Write-Host -NoNewline ('moe_' + 'final'); exit 7",
        "printf 'moe_%s' final; exit 7",
    ));
    let EndReason::Shell(status) = harness.wait_for_end() else {
        panic!("未收到 Shell 退出事件");
    };
    if let Some(status) = status {
        assert_eq!(status.code(), Some(7));
    }
    assert!(harness.screen().contains("moe_final"));
}

#[test]
fn pty_close_idle_session() {
    let mut harness = fixture();
    harness.command(command_for_shell(
        "Write-Host ('moe_' + 'idle')",
        "printf 'moe_%s\\n' idle",
    ));
    harness.wait_for("moe_idle");
    harness.close();
}

#[test]
fn pty_close_while_shell_is_producing_output() {
    let mut harness = fixture();
    harness.command(command_for_shell(
        "while ($true) { Write-Host ('moe_' + 'pulse'); Start-Sleep -Milliseconds 25 }",
        "while :; do printf 'moe_%s\\n' pulse; sleep 0.025; done",
    ));
    harness.wait_for("moe_pulse");
    harness.close();
}

#[test]
fn pty_two_sessions_keep_input_scrolling_and_shutdown_independent() {
    let mut first = fixture();
    let mut second = fixture();
    assert_ne!(first.session.id(), second.session.id());
    // 标记后停在读取输入，避免第一会话的新行或下一次提示符改变回滚偏移。
    first.command(command_for_shell(
        "1..120 | ForEach-Object { Write-Output $_ }; Write-Host -NoNewline ('moe_' + 'first_history'); $null = [Console]::ReadLine()",
        r#"i=0; while [ "$i" -lt 120 ]; do echo "$i"; i=$((i + 1)); done; printf 'moe_%s' first_history; IFS= read -r line"#,
    ));
    first.wait_for("moe_first_history");
    first.session.scroll(10);
    assert_eq!(first.session.display_offset(), 10);
    assert_eq!(second.session.display_offset(), 0);

    second.command(command_for_shell(
        "Write-Host ('moe_' + 'second_alive')",
        "printf 'moe_%s\\n' second_alive",
    ));
    second.wait_for("moe_second_alive");
    assert!(!second.screen().contains("moe_first_history"));
    assert_eq!(first.session.display_offset(), 10);

    first.close();
    second.command(command_for_shell(
        "Write-Host ('moe_' + 'second_still_alive')",
        "printf 'moe_%s\\n' second_still_alive",
    ));
    second.wait_for("moe_second_still_alive");
    second.close();
}

#[test]
fn pty_profile_applies_arguments_directory_and_environment() {
    let directory = shell_working_directory();
    let config_path = directory.path().join("profiles.toml");
    let (id, args) = if cfg!(windows) {
        (
            "system",
            r#"['-NoProfile', '-Command', 'if ((Test-Path moe-workdir-probe.txt) -and $env:MOE_PROFILE_PROBE -eq "yes") { Write-Host ("moe_" + "profile_ready") }']"#,
        )
    } else {
        (
            "sh",
            r#"['-c', 'test -f moe-workdir-probe.txt && test "$MOE_PROFILE_PROBE" = yes && printf "moe_%s\n" profile_ready']"#,
        )
    };
    fs::write(&config_path, format!("default_profile = '{id}'\n[[profiles]]\nid = '{id}'\nargs = {args}\ncwd = '.'\n[profiles.env]\nMOE_PROFILE_PROBE = 'yes'\n"))
        .expect("写入 Profile 配置");
    let profiles = Profiles::read(Some(&config_path)).expect("读取 Profile");
    let SessionProfile {
        program,
        args,
        cwd,
        env,
        ..
    } = profiles
        .select(None, Some(directory.path().to_owned()))
        .expect("选择测试 Profile");
    let launch = Launch::prepare(program, args, Vec::new(), cwd, env).expect("解析启动选项");
    let mut harness = Harness::start(launch.options().expect("构建 PTY 参数"));
    assert!(matches!(harness.wait_for_end(), EndReason::Shell(_)));
    assert!(harness.screen().contains("moe_profile_ready"));
}
