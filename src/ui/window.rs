//! 创建首个工作区窗口，最后一个窗口关闭后退出应用。

use gpui::{App, AppContext, Bounds, WindowBounds, WindowOptions, px, size};
use std::{cell::RefCell, rc::Rc};

use super::workspace::WorkspaceView;
use crate::{
    app::{AppServices, StartedSession},
    error::{Error, Result},
    interaction::install_keymap,
    logging::{Field, Kind, Subject},
};

/// 打开窗口并运行图形事件循环。
pub(crate) fn run(services: AppServices, first: StartedSession) -> Result<()> {
    let failure = Rc::new(RefCell::new(None));
    let launch_failure = failure.clone();
    gpui_platform::application().run(move |cx: &mut App| {
        let keybindings = services.keybindings_path();
        if let Some(error) = install_keymap(keybindings.as_deref(), cx) {
            crate::logging::warn!(
                services.logger,
                Kind::KeymapLoadFailed,
                Subject::App,
                format_args!("Using default shortcuts: {error}"),
                keybindings
                    .iter()
                    .map(|path| Field::path("config", path))
                    .collect::<Vec<_>>(),
            );
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(900.), px(560.)), cx);
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..WindowOptions::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| WorkspaceView::new(services, first, window, cx));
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
