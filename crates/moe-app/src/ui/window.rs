//! 创建首个工作区窗口，最后一个窗口关闭后退出应用。

use gpui::{App, AppContext, Bounds, WindowBounds, WindowOptions, point, px, size};
use std::{cell::RefCell, rc::Rc};

use super::workspace::WorkspaceView;
use crate::{
    app::{AppServices, WindowStartup},
    error::{Error, Result},
    workspace::state::Geometry,
};

/// 打开窗口并运行图形事件循环。
pub(crate) fn run(services: AppServices, startup: WindowStartup) -> Result<()> {
    let failure = Rc::new(RefCell::new(None));
    let launch_failure = failure.clone();
    gpui_platform::application().run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = restored_bounds(startup.geometry, cx);
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(bounds),
                ..WindowOptions::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| WorkspaceView::new(services, startup, window, cx));
                let weak_view = view.downgrade();
                window.on_window_should_close(cx, move |window, cx| {
                    // 暂留窗口接收结束事件，PTY 回收不阻塞 UI 线程。
                    weak_view
                        .update(cx, |view, cx| view.request_close(window, cx))
                        .unwrap_or(true)
                });
                view
            },
        );
        match window {
            Ok(_) => cx.activate(true),
            Err(error) => {
                *launch_failure.borrow_mut() = Some(error);
                cx.quit();
            }
        }
    });
    if let Some(error) = failure.take() {
        Err(Error::Window(error.into()))
    } else {
        Ok(())
    }
}

/// 将保存的几何映射到一个仍可用的显示器。
fn restored_bounds(geometry: Option<Geometry>, cx: &App) -> WindowBounds {
    let initial = || WindowBounds::centered(None, size(px(900.), px(560.)), cx);
    let Some(geometry) = geometry else {
        return initial();
    };
    let origin = point(px(geometry.x), px(geometry.y));
    let display = cx
        .displays()
        .into_iter()
        .find(|display| display.visible_bounds().contains(&origin))
        .or_else(|| cx.primary_display());
    let Some(display) = display else {
        return initial();
    };
    let area = display.visible_bounds();
    let width = px(geometry.width).max(px(320.)).min(area.size.width);
    let height = px(geometry.height).max(px(180.)).min(area.size.height);
    let x = origin
        .x
        .clamp(area.origin.x, area.origin.x + area.size.width - width);
    let y = origin
        .y
        .clamp(area.origin.y, area.origin.y + area.size.height - height);
    let bounds = Bounds::new(point(x, y), size(width, height));
    if geometry.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}
