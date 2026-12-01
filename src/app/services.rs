//! 组装应用生命周期内使用的服务。

use super::paths::AppPaths;
use crate::{
    error::{Error, Result},
    logging::{Field, Kind, Logger, Subject, debug, error, info, warn},
    profile::{ProfileChoice, Profiles, Selection, SessionProfile},
    session::{Session, SessionEvent, SessionId, StartError},
    shell::{DraftChannel, Launch, LaunchError},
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

    /// 用户快捷键与其他配置文件位于同一目录。
    pub(crate) fn keymap_path(&self) -> Option<PathBuf> {
        self.paths
            .config_dir
            .as_ref()
            .map(|directory| directory.join("keymap.toml"))
    }

    /// 读写共用同一个用户配置路径。
    fn profiles_path(&self) -> Option<PathBuf> {
        self.paths
            .config_dir
            .as_ref()
            .map(|directory| directory.join("profiles.toml"))
    }

    /// 为窗口启动准备可编辑的模板，写入失败时保留现有会话。
    pub(super) fn initialize_profiles(&self) {
        if let Some(path) = self.profiles_path()
            && let Err(cause) = Profiles::create_default(&path)
        {
            warn!(
                self.logger,
                Kind::ProfileInitFailed,
                Subject::App,
                "Could not create the default profiles file",
                [Field::path("config", path), Field::cause(&cause)]
            );
        }
    }

    /// 枚举当前可解析的启动项，采用与实际启动相同的路径和 Profile 规则。
    pub(crate) fn profile_choices(&self) -> Result<Vec<ProfileChoice>> {
        let profiles = self.read_profiles()?;
        Ok(profiles
            .candidate_ids()
            .filter_map(|id| {
                let (id, name, launch, _) =
                    self.prepare_profile(&profiles, Some(id), Vec::new()).ok()?;
                launch.options().ok()?;
                Some(ProfileChoice {
                    id,
                    name: name.unwrap_or_else(|| "System Shell".to_owned()),
                })
            })
            .collect())
    }

    /// 每次打开选择器或启动会话时读取最新的用户配置。
    fn read_profiles(&self) -> Result<Profiles> {
        Ok(Profiles::read(self.profiles_path().as_deref())?)
    }

    /// 启动首个或后续 Shell。每个请求获得独立的会话编号。
    pub(crate) fn start_session(
        &self,
        selection: Selection,
        args: Vec<OsString>,
    ) -> Result<StartedSession> {
        let id = SessionId::allocate();
        let result = self.launch(id, selection, args);
        if let Err(error) = &result {
            error!(
                self.logger,
                Kind::ShellLaunchFailed,
                id.subject(),
                error,
                crate::logging::launch_failure_fields(error)
            );
        }
        result
    }

    /// 将当前选中的模板解析为一次调用，显式 Shell 复用原有解析规则。
    fn launch(
        &self,
        id: SessionId,
        selection: Selection,
        args: Vec<OsString>,
    ) -> Result<StartedSession> {
        match selection {
            Selection::Shell(program) => self.start(
                id,
                None,
                None,
                false,
                Launch::prepare(
                    Some(program),
                    None,
                    args,
                    self.paths.working_directory(),
                    Default::default(),
                ),
            ),
            selection => {
                let requested = match &selection {
                    Selection::Profile(id) => Some(id.as_str()),
                    _ => None,
                };
                let profiles = self.read_profiles()?;
                let (profile, name, launch, draft) =
                    self.prepare_profile(&profiles, requested, args)?;
                self.start(id, Some(&profile), name, draft, Ok(launch))
                    .map_err(|error| error.for_profile(profile))
            }
        }
    }

    /// 合并 Profile 的设置并解析程序路径，不启动子进程。
    fn prepare_profile(
        &self,
        profiles: &Profiles,
        requested: Option<&str>,
        args: Vec<OsString>,
    ) -> Result<(String, Option<String>, Launch, bool)> {
        let SessionProfile {
            id,
            name,
            program,
            args: defaults,
            cwd,
            env,
            draft,
        } = profiles.select(requested, self.paths.working_directory())?;
        let launch = Launch::prepare(program, defaults, args, cwd, env)
            .map_err(|error| Error::from(error).for_profile(id.clone()))?;
        let draft = draft.unwrap_or(true) && launch.supports_draft();
        Ok((id, name, launch, draft))
    }

    /// 启动已选择的程序，并集中生成会话诊断字段。
    fn start(
        &self,
        id: SessionId,
        profile: Option<&str>,
        name: Option<String>,
        draft: bool,
        launch: std::result::Result<Launch, LaunchError>,
    ) -> Result<StartedSession> {
        let launch = launch?;
        let title = name.unwrap_or_else(|| {
            launch
                .program()
                .file_name()
                .unwrap_or(launch.program().as_os_str())
                .to_string_lossy()
                .into_owned()
        });
        debug!(
            self.logger,
            Kind::ShellSelected,
            id.subject(),
            format_args!("Selected {title}"),
            crate::logging::launch_fields(profile, launch.program())
        );
        let draft = if draft {
            Some(DraftChannel::new().map_err(LaunchError::Draft)?)
        } else {
            None
        };
        let options = launch.options_with_draft(draft.as_ref())?;
        let start = Instant::now();
        let (session, events) =
            Session::start(id, options, self.logger, draft).map_err(|source| {
                Error::from(StartError {
                    program: launch.program().to_owned(),
                    source,
                })
            })?;
        let elapsed = start.elapsed().as_millis();
        info!(
            self.logger,
            Kind::SessionStarted,
            id.subject(),
            format_args!("{title} started in {elapsed} ms"),
            [
                Field::number("elapsed_ms", u64::try_from(elapsed).unwrap_or(u64::MAX))
                    .in_summary()
            ]
        );
        Ok(StartedSession {
            session,
            events,
            title,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 用实际 Profile 入口启动 PowerShell，等到能接收换行的受管提示符。
    #[test]
    #[ignore = "需要安装 PowerShell 7"]
    fn pty_pwsh_profile_enables_draft_unless_disabled_or_noninteractive() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(
            directory.path().join("profiles.toml"),
            r#"default_profile = "work"
[[profiles]]
id = "work"
program = "pwsh"
args = ["-NoLogo", "-NoProfile"]

[[profiles]]
id = "raw"
program = "pwsh"
args = ["-NoProfile"]
draft = false

[[profiles]]
id = "batch"
program = "pwsh"
args = ["-NoProfile", "-Command", "exit 0"]
"#,
        )
        .unwrap();
        let mut paths = AppPaths::discover();
        paths.config_dir = Some(directory.path().to_owned());
        let services = AppServices {
            paths,
            logger: Logger::default(),
        };

        for (profile, editing_supported) in [
            (Selection::Default, true),
            (Selection::Profile("raw".into()), false),
            (Selection::Profile("batch".into()), false),
        ] {
            let mut started = services.start_session(profile, Vec::new()).unwrap();
            assert_eq!(started.session.draft().is_some(), editing_supported);
            if editing_supported {
                let deadline = Instant::now() + std::time::Duration::from_secs(15);
                while !started.session.draft().is_some_and(|draft| draft.editing()) {
                    assert!(Instant::now() < deadline, "PowerShell 未报告 Draft 就绪");
                    if let Ok(event) = started.events.try_recv() {
                        started.session.handle_event(event);
                    } else {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                }
            }
            started.session.request_close();
        }
    }

    #[test]
    fn concurrent_startups_create_readable_profiles_and_keep_user_edits() {
        let directory = tempfile::tempdir().expect("创建空目录");
        let config = directory.path().join("config").join("moe");
        let mut paths = AppPaths::discover();
        paths.config_dir = Some(config.clone());
        let services = AppServices {
            paths,
            logger: Logger::new(crate::logging::Level::Error),
        };

        let barrier = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            let barrier = &barrier;
            let services = &services;
            let workers: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(move || {
                        barrier.wait();
                        services.initialize_profiles();
                    })
                })
                .collect();
            for worker in workers {
                worker.join().expect("等待配置初始化");
            }
        });

        let path = config.join("profiles.toml");
        let generated = std::fs::read_to_string(&path).expect("创建 Profile 文件");
        assert_eq!(generated, include_str!("../../assets/profiles.toml"));
        let profiles = Profiles::read(Some(&path)).expect("读取生成的 Profile");
        assert_eq!(profiles.select(None, None).unwrap().id, "system");

        let custom = "# 用户填写的配置\ndefault_profile = 'system'\n";
        std::fs::write(&path, custom).expect("保存用户已有的配置");
        services.initialize_profiles();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), custom);
    }

    #[test]
    fn explicit_profile_keeps_its_id_on_launch_failure() {
        let directory = tempfile::tempdir().expect("创建空目录");
        std::fs::write(directory.path().join("profiles.toml"),
            "default_profile = 'missing'\n[[profiles]]\nid = 'work'\nprogram = './missing-moe-profile-program'\n")
            .expect("写入用户 Profile");
        let mut paths = AppPaths::discover();
        paths.config_dir = Some(directory.path().to_owned());
        let services = AppServices {
            paths,
            logger: Logger::new(crate::logging::Level::Error),
        };
        let result = services.launch(
            SessionId::allocate(),
            Selection::Profile("work".into()),
            Vec::new(),
        );
        assert!(matches!(result, Err(Error::ProfileLaunch { ref id, .. }) if id == "work"));
        let result = services.launch(SessionId::allocate(), Selection::Default, Vec::new());
        assert!(
            matches!(result, Err(Error::Profile(crate::profile::ProfileError::NotFound(ref id))) if id == "missing")
        );
    }
}
