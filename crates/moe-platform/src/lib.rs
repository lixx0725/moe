//! 直接运行版的数据目录及原生窗口适配。
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum StateError {
    /// 操作系统未返回用户主目录
    #[error("Home directory unavailable")]
    NoHome,
    /// 文件读写失败
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// 窗口状态格式错误
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

/// 路径集中解析，安装版将来可替换根目录。
#[derive(Clone)]
pub struct AppPaths {
    /// 运行日志
    pub logs: PathBuf,
    /// 可丢弃的窗口状态文件
    window: PathBuf,
}
impl AppPaths {
    pub fn discover() -> Result<Self, StateError> {
        let root = std::env::home_dir()
            .ok_or(StateError::NoHome)?
            .join(".lixx")
            .join("moe");
        Ok(Self {
            logs: root.join("logs"),
            window: root.join("state/window.json"),
        })
    }
    pub fn load(&self) -> Result<Option<Position>, StateError> {
        match std::fs::read(&self.window) {
            Ok(data) => Ok(Some(serde_json::from_slice(&data)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub fn save(&self, pos: Position) -> Result<(), StateError> {
        std::fs::create_dir_all(self.window.parent().expect("state directory"))?;
        std::fs::write(&self.window, serde_json::to_vec(&pos)?)?;
        Ok(())
    }
}

/// 保存逻辑像素坐标，恢复时校验当前显示器范围。
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Position {
    /// 窗口左边缘
    pub x: f32,
    /// 窗口上边缘
    pub y: f32,
}

#[cfg(windows)]
pub mod native {
    use global_hotkey::{
        GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
        hotkey::{Code, HotKey, Modifiers},
    };
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::{Input::KeyboardAndMouse::ReleaseCapture, WindowsAndMessaging::*},
    };

    /// 必须在窗口线程上创建并保留管理器，退出时自动释放。
    pub fn register(tx: async_channel::Sender<()>) -> global_hotkey::Result<GlobalHotKeyManager> {
        let manager = GlobalHotKeyManager::new()?;
        let key = HotKey::new(Some(Modifiers::ALT), Code::Space);
        manager.register(key)?;
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.id() == key.id() && event.state() == HotKeyState::Pressed {
                let _ = tx.try_send(());
            }
        }));
        Ok(manager)
    }

    /// 句柄仅供当前同步调用使用，禁止缓存。
    fn handle(window: &impl HasWindowHandle) -> Option<HWND> {
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
            _ => None,
        }
    }
    pub fn drag(window: &impl HasWindowHandle) {
        if let Some(hwnd) = handle(window) {
            // SAFETY: 当前窗口仍存活，消息仅传递系统标题栏命中码。
            unsafe {
                ReleaseCapture();
                PostMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
            }
        }
    }
    pub fn visible(window: &impl HasWindowHandle, show: bool) {
        if let Some(hwnd) = handle(window) {
            // SAFETY: 仅在拥有窗口的 UI 线程修改其可见性。
            unsafe {
                ShowWindow(hwnd, if show { SW_SHOW } else { SW_HIDE });
                if show {
                    SetForegroundWindow(hwnd);
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn negative_monitor_position() {
        let p: Position = serde_json::from_str(r#"{"x":-1200,"y":14}"#).unwrap();
        assert_eq!(p.x, -1200.);
        assert!(serde_json::from_str::<Position>("{}").is_err());
    }
}
