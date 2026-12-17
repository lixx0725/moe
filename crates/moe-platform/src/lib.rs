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
    /// 只由客户区绘制边缘，避免系统在圆角区域外合成矩形非客户区阴影。
    pub fn disable_frame(window: &impl HasWindowHandle) -> Result<(), i32> {
        use windows_sys::Win32::Graphics::Dwm::{
            DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY, DwmSetWindowAttribute,
        };
        if let Some(hwnd) = handle(window) {
            let policy = DWMNCRP_DISABLED;
            // SAFETY: 窗口仍存活，策略值在同步调用返回前有效，大小与类型一致。
            let status = unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_NCRENDERING_POLICY as u32,
                    std::ptr::from_ref(&policy).cast(),
                    std::mem::size_of_val(&policy) as u32,
                )
            };
            if status < 0 {
                return Err(status);
            }
        }
        Ok(())
    }

    /// 将原生窗口裁到可见客户区。记录上次几何防止
    /// SetWindowRgn 引发的窗口位置通知再次设置同一个区域。
    #[derive(Default)]
    pub struct Corners {
        /// 客户区相对于原生窗口的物理像素位置、大小和圆角直径
        last: Option<[i32; 5]>,
    }
    impl Corners {
        /// 仅在客户区尺寸或缩放改变时重建裁切区域。
        pub fn apply(&mut self, window: &impl HasWindowHandle, radius: f32) -> std::io::Result<()> {
            use windows_sys::Win32::{
                Foundation::{POINT, RECT},
                Graphics::Gdi::{ClientToScreen, CreateRoundRectRgn, DeleteObject, SetWindowRgn},
            };
            let Some(hwnd) = handle(window) else {
                return Ok(());
            };
            // SAFETY: HWND 由存活窗口借用，查询只写入栈上有效的结构体。
            unsafe {
                if IsIconic(hwnd) != 0 {
                    return Ok(());
                }
                let mut outer = RECT::default();
                let mut client = RECT::default();
                let mut origin = POINT::default();
                if GetWindowRect(hwnd, &mut outer) == 0
                    || GetClientRect(hwnd, &mut client) == 0
                    || ClientToScreen(hwnd, &mut origin) == 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                let x = origin.x - outer.left;
                let y = origin.y - outer.top;
                let (width, height) = (client.right, client.bottom);
                if width <= 0 || height <= 0 {
                    return Ok(());
                }
                let diameter = ((2. * radius).round() as i32).clamp(1, width.min(height));
                let geometry = [x, y, width, height, diameter];
                if self.last == Some(geometry) {
                    return Ok(());
                }
                // GDI 圆角区域的右、下端点留出一个像素，避免切掉细边。
                let region =
                    CreateRoundRectRgn(x, y, x + width + 1, y + height + 1, diameter, diameter);
                if region.is_null() {
                    return Err(std::io::Error::last_os_error());
                }
                self.last = Some(geometry);
                // 成功后区域归系统所有，只有失败路径自行释放。
                if SetWindowRgn(hwnd, region, 1) == 0 {
                    let error = std::io::Error::last_os_error();
                    self.last = None;
                    DeleteObject(region);
                    return Err(error);
                }
            }
            Ok(())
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
