//! 组装应用服务，启动首个会话和窗口。

pub(crate) mod paths;
mod services;

pub(crate) use services::{AppServices, StartedSession};
use std::ffi::OsString;

use crate::{
    error::Result,
    logging::{Field, Kind, Logger, Subject, error, info},
    profile::Selection,
    ui,
};

/// 创建窗口前完成的启动决策和需要显示的会话。
#[derive(Default)]
pub(crate) struct WindowStartup {
    /// 按显示顺序列出的会话。
    pub(crate) sessions: Vec<StartedSession>,
    /// 恢复后的活动索引。
    pub(crate) active: usize,
    /// 可独立恢复的窗口几何。
    pub(crate) geometry: Option<crate::workspace::state::Geometry>,
    /// 恢复时观察的快照版本，用于有条件清除。
    pub(crate) restored_from: Option<i64>,
    /// 恢复时遇到的部分失败。
    pub(crate) notice: Option<String>,
}

/// 解析本次 Shell 选择，再启动会话与图形窗口。
pub(crate) fn run(selection: Selection, shell_args: Vec<OsString>, logger: Logger) -> bool {
    info!(
        logger,
        Kind::AppStarted,
        Subject::App,
        "Starting Moe",
        [Field::text("version", env!("CARGO_PKG_VERSION"))]
    );
    let result = run_window(selection, shell_args, logger);
    info!(
        logger,
        Kind::AppExited,
        Subject::App,
        "Moe exited",
        [Field::number("code", u64::from(result.is_err()))]
    );
    result.is_ok()
}

/// 初始化平台保护、首个会话与窗口。会话启动错误由服务层报告。
fn run_window(selection: Selection, shell_args: Vec<OsString>, logger: Logger) -> Result<()> {
    #[cfg(windows)]
    let _installation_guard =
        crate::platform::windows::hold_installation_guard().inspect_err(|cause| {
            error!(
                logger,
                Kind::AppStartFailed,
                Subject::App,
                "Could not initialize Moe",
                [Field::cause(cause)]
            );
        })?;
    let mut services = AppServices::new(logger);
    services.initialize_config();
    services.initialize_profiles();
    let (state, first_instance) = services.load_state();
    let ordinary = matches!(&selection, Selection::Default) && shell_args.is_empty();
    let mut startup = WindowStartup {
        geometry: state.window,
        ..WindowStartup::default()
    };
    if ordinary
        && first_instance
        && services.settings.workspace.restore_on_startup
        && let Some(snapshot) = state.workspace.filter(|snapshot| !snapshot.tabs.is_empty())
    {
        let mut skipped = 0;
        let mut directory_fallbacks = 0;
        for (index, tab) in snapshot.tabs.iter().enumerate() {
            match services.restore_tab(tab) {
                Ok(Some((started, fallback))) => {
                    if snapshot.active == Some(index) {
                        startup.active = startup.sessions.len();
                    }
                    startup.sessions.push(started);
                    directory_fallbacks += usize::from(fallback);
                }
                _ => skipped += 1,
            }
        }
        if !startup.sessions.is_empty() {
            startup.restored_from = Some(snapshot.captured_at);
        }
        if skipped != 0 || directory_fallbacks != 0 {
            startup.notice = Some(format!(
                "Workspace restored: {skipped} tab(s) skipped, {directory_fallbacks} directory fallback(s)"
            ));
        }
    }
    if startup.sessions.is_empty() {
        let mut first = services.start_session(selection, shell_args)?;
        if !ordinary || startup.notice.is_some() {
            first.restore_profile = None;
        }
        startup.sessions.push(first);
    }
    ui::run(services, startup).inspect_err(|cause| {
        error!(
            logger,
            Kind::AppStartFailed,
            Subject::App,
            "Could not open the Moe window",
            [Field::cause(cause)]
        );
    })
}
