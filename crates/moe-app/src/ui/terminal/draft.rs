//! 接收受管提示符的草稿动作。

use gpui::{Context, KeyDownEvent, Window};
use std::time::Duration;

use super::TerminalView;
use crate::{
    input::Key,
    interaction::{self, DraftShortcut},
};

impl TerminalView {
    /// 继续编辑时让视口回到正在编辑的提示符。
    pub(super) fn draft_edited(&mut self, cx: &mut Context<Self>) {
        let offset = self.session.display_offset();
        if offset > 0 {
            self.session.scroll(-(offset.min(i32::MAX as usize) as i32));
        }
        cx.notify();
        self.refresh_draft_notice(cx);
    }

    /// 草稿持有输入时由编辑器处理，普通文字和 IME 走原生文本接口。
    pub(super) fn route_draft_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(draft) = self.session.draft_mut() else {
            return false;
        };
        if draft.accepts_terminal_input() {
            return false;
        }
        if !draft.editing() || !self.marked.is_empty() {
            return true;
        }
        let keys = &event.keystroke;
        if !draft.multiline()
            && matches!(Key::from_name(&keys.key), Key::Enter)
            && keys.modifiers.shift
        {
            // 文本优先的回车也在这里消费，避免被识别成提交。
            cx.stop_propagation();
        } else if let Some(action) = interaction::draft_action_for_text_input(event, window, cx) {
            self.draft_shortcut(&action, window, cx);
            cx.stop_propagation();
        } else if !event.prefer_character_input
            && !keys.modifiers.control
            && !keys.modifiers.alt
            && !keys.modifiers.platform
            && draft.edit_key(Key::from_name(&keys.key))
        {
            self.draft_edited(cx);
            cx.stop_propagation();
        }
        true
    }

    /// 对当前草稿执行已注册的键位。
    pub(super) fn draft_shortcut(
        &mut self,
        action: &DraftShortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.focus.is_focused(window) || !self.marked.is_empty() {
            cx.propagate();
            return;
        }
        let Some(draft) = self.session.draft_mut().filter(|draft| draft.editing()) else {
            cx.propagate();
            return;
        };
        match action {
            DraftShortcut::Newline => {
                if draft.multiline() {
                    draft.insert("\n");
                }
                self.draft_edited(cx);
                return;
            }
            DraftShortcut::Submit => match self.session.submit_draft() {
                Ok(Some(id)) => {
                    let executor = cx.background_executor().clone();
                    cx.spawn_in(window, async move |view, cx| {
                        executor.timer(Duration::from_secs(5)).await;
                        let _ = view.update_in(cx, |view, _, cx| {
                            if view
                                .session
                                .draft_mut()
                                .is_some_and(|draft| draft.submission_delayed(id))
                            {
                                cx.notify();
                                view.refresh_draft_notice(cx);
                            }
                        });
                    })
                    .detach();
                }
                Ok(None) => {}
                Err(error) => {
                    if let Some(draft) = self.session.draft_mut() {
                        draft.report_submit_error(&error);
                    }
                }
            },
        }
        cx.notify();
        self.refresh_draft_notice(cx);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::{
        config::Settings,
        interaction::install_keymap,
        logging::Logger,
        session::{Session, SessionId},
        shell::{DraftChannel, Launch},
    };
    use gpui::{AnyWindowHandle, App, AppContext, Keystroke, PlatformInput, WindowOptions};

    #[test]
    fn shift_enter_preserves_a_blank_line_until_enter_submits() {
        let channel = DraftChannel::new().unwrap();
        let ready = format!("{}ready", channel.event_prefix());
        let command =
            format!("printf 'path\\n> \\033]2;{ready}\\007\\r\\nbackground'; read -r input");
        let launch = Launch::resolve(
            Some("/bin/sh".into()),
            vec!["-c".into(), command.into()],
            None,
        )
        .unwrap();
        let draft_options = launch.options_with_draft(Some(&channel)).unwrap();
        let request =
            std::path::Path::new(&draft_options.env["MOE_DRAFT_DIRECTORY"]).join("request");
        let (mut session, mut events) = Session::start(
            SessionId::allocate(),
            launch.options().unwrap(),
            Logger::default(),
            Some(channel),
        )
        .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !session.draft().unwrap().editing()
            || session.read_screen(|term| term.grid().cursor.point.line.0) != 2
        {
            assert!(
                std::time::Instant::now() < deadline,
                "等待提示符和后一行后台输出"
            );
            if let Ok(event) = events.try_recv() {
                session.handle_event(event);
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        session.draft_mut().unwrap().insert("first");

        gpui_platform::headless().run(move |cx| {
            assert!(install_keymap(None, cx).is_none());
            let terminal = cx
                .open_window(WindowOptions::default(), |window, cx| {
                    let view = cx.new(|cx| TerminalView::new(session, events, window, cx));
                    let focus = view.read(cx).focus_handle();
                    window.focus(&focus, cx);
                    view
                })
                .unwrap();
            let window = AnyWindowHandle::from(terminal);
            let press = |cx: &mut App, key, prefer_character_input| {
                window
                    .update(cx, |_, window, cx| {
                        window.dispatch_event(
                            PlatformInput::KeyDown(KeyDownEvent {
                                keystroke: Keystroke::parse(key).unwrap(),
                                is_held: false,
                                prefer_character_input,
                            }),
                            cx,
                        );
                    })
                    .unwrap();
            };
            press(cx, "f2", false);
            let caret = terminal.read(cx).unwrap().cursor.unwrap();
            assert_eq!((caret.row, caret.column), (1, 7));

            let mut settings = Settings::default();
            settings.draft.multiline = false;
            terminal
                .update(cx, |view, _, cx| {
                    view.apply_settings(&settings, Logger::default(), cx);
                })
                .unwrap();
            press(cx, "shift-enter", false);
            press(cx, "shift-enter", true);
            assert_eq!(
                terminal
                    .read(cx)
                    .unwrap()
                    .session
                    .draft()
                    .unwrap()
                    .contents(),
                ("first", 5)
            );
            assert!(!request.exists());

            settings.draft.multiline = true;
            terminal
                .update(cx, |view, _, cx| {
                    view.apply_settings(&settings, Logger::default(), cx);
                })
                .unwrap();
            press(cx, "shift-enter", false);
            press(cx, "shift-enter", true);
            press(cx, "f2", false);
            let caret = terminal.read(cx).unwrap().cursor.unwrap();
            assert_eq!((caret.row, caret.column), (3, 0));
            terminal
                .update(cx, |view, _, _| {
                    let draft = view.session.draft_mut().unwrap();
                    assert_eq!(draft.contents(), ("first\n\n", 7));
                    assert!(!request.exists());
                    draft.insert("last");
                })
                .unwrap();
            press(cx, "enter", false);
            assert_eq!(
                std::fs::read_to_string(request).unwrap(),
                "0/1\nfirst\n\nlast"
            );
            terminal
                .update(cx, |_, window, _| window.remove_window())
                .unwrap();
            cx.spawn(async |cx| {
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    }
}
