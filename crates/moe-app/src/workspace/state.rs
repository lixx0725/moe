//! 保存窗口和最近有效页签，恢复时使用当前 Profile 启动新会话。

use crate::config::file;
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const VERSION: u32 = 1;

/// 工作区快照的读取与保存错误。
#[derive(Debug, thiserror::Error)]
pub(crate) enum StateError {
    /// 文件访问或锁失败。
    #[error(transparent)]
    Io(#[from] io::Error),
    /// 文件不符合当前支持的快照格式。
    #[error("unsupported or invalid workspace state: {0}")]
    Invalid(String),
}

/// 平台无关的窗口逻辑像素坐标。
#[derive(Clone, Copy, Deserialize, Serialize)]
pub(crate) struct Geometry {
    /// 捕获时刻，用于独立比较写入顺序。
    pub(crate) captured_at: i64,
    /// 窗口左缘。
    pub(crate) x: f32,
    /// 窗口上缘。
    pub(crate) y: f32,
    /// 普通窗口宽度。
    pub(crate) width: f32,
    /// 普通窗口高度。
    pub(crate) height: f32,
    /// 上次关闭时是否最大化。
    pub(crate) maximized: bool,
}

impl Geometry {
    /// 拒绝无法映射到操作系统窗口的坐标。
    fn valid(&self) -> bool {
        [self.x, self.y, self.width, self.height]
            .into_iter()
            .all(f32::is_finite)
            && self.width >= 1.0
            && self.height >= 1.0
    }
}

/// 应用当前 Profile 启动的一个终端。
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct SavedTab {
    /// 配置中稳定的 Profile ID。
    pub(crate) profile: String,
    /// 最近确认的本机目录。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) directory: Option<PathBuf>,
}

/// 按显示顺序保存的工作区。空的记录表示显式清空。
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Snapshot {
    /// 布局捕获时刻，用于合并多实例的写入。
    pub(crate) captured_at: i64,
    /// 活动页签在保存序列中的序号。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) active: Option<usize>,
    /// 可重新打开的页签。
    pub(crate) tabs: Vec<SavedTab>,
}

/// 文件格式版本与两个可独立更新的区段。
#[derive(Deserialize, Serialize)]
pub(crate) struct State {
    /// 持久快照格式版本。
    version: u32,
    /// 最近的窗口几何。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) window: Option<Geometry>,
    /// 最近的可恢复布局或清除记录。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) workspace: Option<Snapshot>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: VERSION,
            window: None,
            workspace: None,
        }
    }
}

/// 记录捕获时刻，磁盘比较使用 Unix 纳秒。
pub(crate) fn now() -> i64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    i64::try_from(nanos).unwrap_or(i64::MAX)
}

/// 读快照并保护高版本文件。损坏内容留给诊断或人工修复。
pub(crate) fn read(path: &Path) -> Result<State, StateError> {
    let Some(source) = file::read(path)? else {
        return Ok(State::default());
    };
    let mut state: State =
        toml::from_str(&source).map_err(|err| StateError::Invalid(err.to_string()))?;
    if state.version != VERSION {
        return Err(StateError::Invalid(format!("version {}", state.version)));
    }
    state.window = state.window.filter(Geometry::valid);
    if let Some(workspace) = &mut state.workspace {
        workspace.active = workspace
            .active
            .filter(|&active| active < workspace.tabs.len());
    }
    Ok(state)
}

/// 所有 GUI 实例持有共享存在锁，首个实例才领取自动恢复资格。
pub(crate) fn join(path: &Path) -> io::Result<(File, bool)> {
    let _startup = file::lock(path, "workspace-startup", true)?;
    let presence = path.with_file_name("workspace-presence.lock");
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(presence)?;
    let first = match file.try_lock() {
        Ok(()) => {
            file.unlock()?;
            true
        }
        Err(std::fs::TryLockError::WouldBlock) => false,
        Err(std::fs::TryLockError::Error(error)) => return Err(error),
    };
    file.lock_shared()?;
    Ok((file, first))
}

/// 在独立锁内更新两份区段。清除仅作用于观察过的工作区版本。
pub(crate) fn save(
    path: &Path,
    window: Geometry,
    workspace: Option<Snapshot>,
    clear_from: Option<i64>,
) -> Result<(), StateError> {
    let _lock = file::lock(path, "state", true)?;
    let mut state = read(path)?;
    if window.valid()
        && state
            .window
            .is_none_or(|prior| prior.captured_at < window.captured_at)
    {
        state.window = Some(window);
    }
    if let Some(workspace) = workspace
        && state
            .workspace
            .as_ref()
            .is_none_or(|prior| prior.captured_at < workspace.captured_at)
        && (!workspace.tabs.is_empty()
            || clear_from == state.workspace.as_ref().map(|prior| prior.captured_at))
    {
        state.workspace = Some(workspace);
    }
    let source =
        toml::to_string_pretty(&state).map_err(|err| StateError::Invalid(err.to_string()))?;
    file::replace(path, &source)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_only_and_stale_writes_keep_the_last_valid_workspace() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("state.toml");
        let geometry = |captured_at| Geometry {
            captured_at,
            x: 1.0,
            y: 2.0,
            width: 900.0,
            height: 560.0,
            maximized: false,
        };
        let snapshot = |captured_at| Snapshot {
            captured_at,
            active: Some(0),
            tabs: vec![SavedTab {
                profile: "system".into(),
                directory: None,
            }],
        };
        save(&path, geometry(2), Some(snapshot(2)), None).unwrap();
        save(&path, geometry(3), None, None).unwrap();
        save(&path, geometry(1), Some(snapshot(1)), None).unwrap();
        assert_eq!(read(&path).unwrap().workspace.unwrap().captured_at, 2);
        assert_eq!(read(&path).unwrap().window.unwrap().captured_at, 3);

        let clear = Snapshot {
            captured_at: 4,
            active: None,
            tabs: vec![],
        };
        save(&path, geometry(4), Some(clear.clone()), Some(1)).unwrap();
        assert_eq!(read(&path).unwrap().workspace.unwrap().tabs.len(), 1);
        save(&path, geometry(4), Some(clear), Some(2)).unwrap();
        assert!(read(&path).unwrap().workspace.unwrap().tabs.is_empty());
    }

    #[test]
    fn only_first_live_instance_can_restore() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("state.toml");
        let (first, eligible) = join(&path).unwrap();
        assert!(eligible);
        let (second, eligible) = join(&path).unwrap();
        assert!(!eligible);
        drop(first);
        assert!(!join(&path).unwrap().1);
        drop(second);
        assert!(join(&path).unwrap().1);
    }
}
