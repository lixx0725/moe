//! 组装应用生命周期内使用的服务。

use super::paths::AppPaths;
use crate::{
    logging::{Field, Kind, Level, Logger},
    session::{Session, SessionEvent, SessionId},
    shell::{Launch, LaunchError},
};
use futures::channel::mpsc::UnboundedReceiver;
use std::{ffi::OsString, path::PathBuf, time::Instant};

/// 一个已经启动的本地会话及其界面所需的初始数据。
pub(crate) struct StartedSession {
    /// 终端和 PTY 状态。
    pub(crate) session: Session,
    /// 此会话独有的有序事件流。
    pub(crate) events: UnboundedReceiver<SessionEvent>,
    /// Shell 程序名，供页签设置默认标题。
    pub(crate) title: String,
}

/// 启动入口组装的应用级服务。
pub(crate) struct AppServices {
    /// 配置、数据、缓存和 Shell 启动路径。
    paths: AppPaths,
    /// 此进程的诊断入口。
    pub(crate) logger: Logger,
}

impl AppServices {
    /// 发现当前用户的应用路径。
    pub(super) fn new(logger: Logger) -> Self {
        Self {
            paths: AppPaths::discover(),
            logger,
        }
    }

    /// 当前版本的用户快捷键文件。旧版 keymap.toml 保留原有含义。
    pub(crate) fn keybindings_path(&self) -> Option<PathBuf> {
        self.paths
            .config_dir
            .as_ref()
            .map(|directory| directory.join("keybindings.toml"))
    }

    /// 启动首个或后续 Shell。每个请求获得独立的会话编号。
    pub(crate) fn start_session(
        &self,
        program: Option<PathBuf>,
        args: Vec<OsString>,
    ) -> Result<StartedSession, LaunchError> {
        let id = SessionId::allocate();
        let result = self.launch(id, program, args);
        if let Err(error) = &result {
            let mut fields = Vec::new();
            if let Some(exe) = error.program() {
                fields.push(Field::path("exe", exe));
            }
            if let Some(cause) = error.io_cause() {
                if let Some(code) = cause.raw_os_error() {
                    fields.push(Field::signed("os_error", code));
                }
                fields.push(Field::cause(cause));
            }
            self.logger.log(
                Level::Error,
                Kind::ShellLaunchFailed,
                id.subject(),
                error.summary(),
                fields,
            );
        }
        result
    }

    /// 将 Shell 配置转换为本地 PTY 请求，并记录启动耗时。
    fn launch(
        &self,
        id: SessionId,
        program: Option<PathBuf>,
        args: Vec<OsString>,
    ) -> Result<StartedSession, LaunchError> {
        let launch = Launch::resolve(program, args, self.paths.working_directory())?;
        let title = launch
            .program()
            .file_name()
            .unwrap_or(launch.program().as_os_str())
            .to_string_lossy()
            .into_owned();
        self.logger.log(
            Level::Debug,
            Kind::ShellSelected,
            id.subject(),
            format_args!("Selected {title}"),
            [Field::text(
                "exe",
                launch.program().to_string_lossy().into_owned(),
            )],
        );
        let options = launch.options()?;
        let start = Instant::now();
        let (session, events) =
            Session::start(id, options, self.logger).map_err(|source| LaunchError::Start {
                program: launch.program().to_owned(),
                source,
            })?;
        let elapsed = start.elapsed().as_millis();
        self.logger.log(
            Level::Info,
            Kind::SessionStarted,
            id.subject(),
            format_args!("{title} started in {elapsed} ms"),
            [
                Field::text("shell", title.clone()).in_summary(),
                Field::number("elapsed_ms", u64::try_from(elapsed).unwrap_or(u64::MAX))
                    .in_summary(),
            ],
        );
        Ok(StartedSession {
            session,
            events,
            title,
        })
    }
}
