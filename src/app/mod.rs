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
    let services = AppServices::new(logger);
    let first = services.start_session(selection, shell_args)?;
    services.initialize_profiles();
    ui::run(services, first).inspect_err(|cause| {
        error!(
            logger,
            Kind::AppStartFailed,
            Subject::App,
            "Could not open the Moe window",
            [Field::cause(cause)]
        );
    })
}
