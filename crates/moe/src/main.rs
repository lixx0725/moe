#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use moe_platform::AppPaths;
use tracing_subscriber::EnvFilter;

/// 入口只负责初始化日志、平台和窗口，不接触搜索逻辑。
fn main() {
    let paths = AppPaths::discover().ok();
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn,moe=info"));
    let writer = paths.as_ref().and_then(|p| {
        tracing_appender::rolling::Builder::new()
            .rotation(tracing_appender::rolling::Rotation::DAILY)
            .filename_prefix("moe.log")
            .max_log_files(7)
            .build(&p.logs)
            .ok()
    });
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_env_filter(filter);
    if let Some(writer) = writer {
        subscriber.with_writer(writer).init()
    } else {
        subscriber.with_writer(std::io::stderr).init();
        tracing::warn!("File logging unavailable");
    }
    let version = env!("CARGO_PKG_VERSION");
    tracing::info!(version, "Starting Moe");
    gpui_platform::application()
        .run(move |cx| moe_ui::open(moe_ui::MoeContext { paths, version }, cx));
}
