//! 组装应用生命周期内使用的服务。

use super::paths::AppPaths;
use crate::{
    config::{self, Settings},
    error::{Error, Result},
    logging::{Field, Kind, Logger, Subject, debug, error, info, warn},
    profile::{ProfileChoice, Profiles, Selection, SessionProfile},
    session::{Session, SessionEvent, SessionId, StartError},
    shell::{DraftChannel, Launch, LaunchError},
    workspace::state::{self, Geometry, Snapshot, State},
};
use futures::channel::mpsc::UnboundedReceiver;
use std::{
    ffi::OsString,
    fs::File,
    path::{Path, PathBuf},
    time::Instant,
};

/// 一个已经启动的本地会话及其界面所需的初始数据。
pub(crate) struct StartedSession {
    /// 终端和 PTY 状态。
    pub(crate) session: Session,
    /// 此会话独有的有序事件流。
    pub(crate) events: UnboundedReceiver<SessionEvent>,
    /// Shell 程序名，供页签设置默认标题。
    pub(crate) title: String,
    /// 可恢复的启动 Profile，显式临时启动时缺省。
    pub(crate) restore_profile: Option<String>,
}

/// 启动入口组装的应用级服务。
pub(crate) struct AppServices {
    /// 配置、数据、缓存和 Shell 启动路径。
    paths: AppPaths,
    /// 最近一次成功校验的设置。
    pub(crate) settings: Settings,
    /// 上次观察到的配置内容或读取错误。
    observed_config: Option<std::result::Result<Option<String>, String>>,
    /// GUI 实例存在期间持有的共享文件锁。
    presence: Option<File>,
    /// 此进程的诊断入口。
    pub(crate) logger: Logger,
}

impl AppServices {
    /// 发现当前用户的应用路径。
    pub(super) fn new(logger: Logger) -> Self {
        Self {
            paths: AppPaths::discover(),
            settings: Settings::default(),
            observed_config: None,
            presence: None,
            logger,
        }
    }

    /// 保留已有配置并为首次启动生成带字段说明的模板。
    pub(super) fn initialize_config(&mut self) {
        if let Some(path) = self.paths.config_path()
            && let Err(error) = config::file::initialize(&path, &Settings::reference())
        {
            self.warn(Kind::ConfigLoadFailed, &path, &error);
        }
        self.reload_config();
    }

    /// 仅在内容变化时解析。失败保留上次成功的配置。
    pub(crate) fn reload_config(&mut self) -> bool {
        let Some(path) = self.paths.config_path() else {
            return false;
        };
        let found = config::file::read(&path).map_err(|error| error.to_string());
        if self.observed_config.as_ref() == Some(&found) {
            return false;
        }
        let result = match &found {
            Ok(content) => Settings::parse(&path, content.as_deref().unwrap_or_default())
                .map_err(|error| error.to_string()),
            Err(error) => Err(error.clone()),
        };
        self.observed_config = Some(found);
        match result {
            Ok(settings) if settings != self.settings => {
                self.settings = settings;
                true
            }
            Ok(_) => false,
            Err(error) => {
                self.warn(Kind::ConfigLoadFailed, &path, &error);
                false
            }
        }
    }

    /// 等候其他实例完成启动决策，同时读取最近的窗口和快照。
    pub(super) fn load_state(&mut self) -> (State, bool) {
        let Some(path) = self.paths.state_path() else {
            return (State::default(), false);
        };
        let can_restore = match state::join(&path) {
            Ok((presence, first)) => {
                self.presence = Some(presence);
                first
            }
            Err(error) => {
                self.warn(Kind::StateFailed, &path, &error);
                false
            }
        };
        let state = state::read(&path).unwrap_or_else(|error| {
            self.warn(Kind::StateFailed, &path, &error);
            State::default()
        });
        (state, can_restore)
    }

    /// 使用当前 Profile 打开保存的页签，并标明不可用目录是否回退。
    pub(super) fn restore_tab(
        &self,
        tab: &state::SavedTab,
    ) -> Result<Option<(StartedSession, bool)>> {
        let profiles = self.read_profiles()?;
        let (id, name, mut launch, draft, restore) =
            self.prepare_profile(&profiles, Some(&tab.profile), Vec::new())?;
        if !restore {
            return Ok(None);
        }
        let fell_back = tab
            .directory
            .as_deref()
            .is_some_and(|dir| !launch.restore_directory(dir));
        let mut started = self
            .start(SessionId::allocate(), Some(&id), name, draft, Ok(launch))
            .map_err(|error| error.for_profile(id.clone()))?;
        started.restore_profile = Some(id);
        Ok(Some((started, fell_back)))
    }

    /// 捕获完关窗状态后保存，旧实例不能覆盖较新的快照。
    pub(crate) fn save_state(
        &self,
        geometry: Geometry,
        workspace: Option<Snapshot>,
        clear: Option<i64>,
    ) {
        if self.presence.is_some()
            && let Some(path) = self.paths.state_path()
            && let Err(error) = state::save(&path, geometry, workspace, clear)
        {
            self.warn(Kind::StateFailed, &path, &error);
        }
    }

    /// 把文件失败交给现有诊断入口。
    fn warn(&self, kind: Kind, path: &Path, error: &dyn std::fmt::Display) {
        warn!(
            self.logger,
            kind,
            Subject::App,
            error,
            [Field::path("file", path)]
        );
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
                let (id, name, launch, _, _) =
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
                let keep = args.is_empty();
                let (profile, name, launch, draft, restore) =
                    self.prepare_profile(&profiles, requested, args)?;
                let mut started = self
                    .start(id, Some(&profile), name, draft, Ok(launch))
                    .map_err(|error| error.for_profile(profile.clone()))?;
                started.restore_profile = (keep && restore).then_some(profile);
                Ok(started)
            }
        }
    }

    /// 合并 Profile 的设置并解析程序路径，不启动子进程。
    fn prepare_profile(
        &self,
        profiles: &Profiles,
        requested: Option<&str>,
        args: Vec<OsString>,
    ) -> Result<(String, Option<String>, Launch, bool, bool)> {
        let SessionProfile {
            id,
            name,
            program,
            args: defaults,
            cwd,
            env,
            draft,
            restore,
        } = profiles.select(requested, self.paths.working_directory())?;
        let launch = Launch::prepare(program, defaults, args, cwd, env)
            .map_err(|error| Error::from(error).for_profile(id.clone()))?;
        let draft = draft.unwrap_or(true) && launch.supports_draft();
        let restore = restore && launch.allows_restore();
        Ok((id, name, launch, draft, restore))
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
        let (mut session, events) =
            Session::start(id, options, self.logger, draft).map_err(|source| {
                Error::from(StartError {
                    program: launch.program().to_owned(),
                    source,
                })
            })?;
        session.set_multiline(self.settings.draft.multiline);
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
            restore_profile: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_uses_the_current_profile_and_saved_directory() {
        let root = tempfile::tempdir().unwrap();
        let saved = root.path().join("saved");
        std::fs::create_dir(&saved).unwrap();
        std::fs::write(
            root.path().join("profiles.toml"),
            "[[profiles]]\nid = 'system'\nname = 'Updated name'\n",
        )
        .unwrap();
        let mut services = AppServices::new(Logger::default());
        services.paths.config_dir = Some(root.path().to_owned());
        let record = state::SavedTab {
            profile: "system".into(),
            directory: Some(saved.clone()),
        };
        let (mut started, fallback) = services.restore_tab(&record).unwrap().unwrap();
        assert!(!fallback);
        assert_eq!(started.title, "Updated name");
        assert_eq!(started.session.directory(), Some(saved.as_path()));
        started.session.request_close();
        std::fs::write(
            root.path().join("profiles.toml"),
            "[[profiles]]\nid = 'system'\nrestore = false\n",
        )
        .unwrap();
        assert!(services.restore_tab(&record).unwrap().is_none());
    }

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
            ..AppServices::new(Logger::default())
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
            ..AppServices::new(Logger::new(crate::logging::Level::Error))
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
        assert_eq!(
            generated,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/profiles.toml"
            ))
        );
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
            ..AppServices::new(Logger::new(crate::logging::Level::Error))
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
