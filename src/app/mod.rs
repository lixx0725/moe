//! 组装应用服务，启动首个会话和窗口。

pub(crate) mod paths;
mod services;

pub(crate) use services::{AppServices, StartedSession};
use std::{error::Error, ffi::OsString, path::PathBuf};

use crate::{
    logging::{Field, Kind, Level, Logger, Subject},
    ui,
};

/// 解析本次 Shell 选择，再启动会话与图形窗口。
pub(crate) fn run(program: Option<PathBuf>, shell_args: Vec<OsString>, logger: Logger) -> bool {
    logger.log(
        Level::Info,
        Kind::AppStarted,
        Subject::App,
        "Starting Moe",
        [Field::text("version", env!("CARGO_PKG_VERSION"))],
    );
    let result = run_window(program, shell_args, logger);
    logger.log(
        Level::Info,
        Kind::AppExited,
        Subject::App,
        "Moe exited",
        [Field::number("code", u64::from(!result))],
    );
    result
}

/// 初始化服务并打开一个工作区窗口。Shell 启动错误由服务层记录。
fn run_window(program: Option<PathBuf>, shell_args: Vec<OsString>, logger: Logger) -> bool {
    #[cfg(windows)]
    let _installation_guard = match crate::platform::windows::hold_installation_guard() {
        Ok(guard) => guard,
        Err(error) => {
            report_start_failure(logger, "Could not initialize Moe", &error);
            return false;
        }
    };
    let services = AppServices::new(logger);
    let Ok(first) = services.start_session(program, shell_args) else {
        return false;
    };
    if let Err(error) = ui::run(services, first) {
        report_start_failure(logger, "Could not open the Moe window", error.as_ref());
        return false;
    }
    true
}

/// 记录应用级故障及其原因链。
fn report_start_failure(logger: Logger, summary: &str, error: &dyn Error) {
    logger.log(
        Level::Error,
        Kind::AppStartFailed,
        Subject::App,
        summary,
        [Field::cause(error)],
    );
}
