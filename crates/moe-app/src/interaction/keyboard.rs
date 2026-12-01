//! 将快捷键分发后余下的终端按键编码为 PTY 输入。

use alacritty_terminal::term::TermMode;
use gpui::{App, KeyDownEvent, Window};

use super::{DraftShortcut, InteractionContext, Scope};
use crate::{
    input::{Key, KeyEvent, Keystroke, Modifiers},
    terminal::input,
};

/// 原生后端把回车标为文本优先时，按当前焦点和键表恢复草稿动作。
pub(crate) fn draft_action_for_text_input(
    event: &KeyDownEvent,
    window: &Window,
    cx: &App,
) -> Option<DraftShortcut> {
    let key = &event.keystroke;
    if !event.prefer_character_input
        || !matches!(Key::from_name(&key.key), Key::Enter)
        || !matches!(key.key_char.as_deref(), None | Some("\r" | "\n" | "\r\n"))
    {
        return None;
    }
    let (bindings, pending) = cx
        .key_bindings()
        .borrow()
        .bindings_for_input(std::slice::from_ref(key), &window.context_stack());
    if pending {
        return None;
    }
    bindings
        .first()?
        .action()
        .as_any()
        .downcast_ref::<DraftShortcut>()
        .cloned()
}

/// 将 GPUI 交付的按键适配到项目表示，并为原生文本和 IME 保留提交路径。
pub(crate) fn route_key(event: &KeyDownEvent, context: &InteractionContext) -> Option<Vec<u8>> {
    if context.scope != Scope::Terminal || context.composing || event.prefer_character_input {
        return None;
    }
    let native = &event.keystroke;
    let stroke = Keystroke {
        key: Key::from_name(&native.key),
        text: native.key_char.as_deref(),
        modifiers: Modifiers {
            shift: native.modifiers.shift,
            alt: native.modifiers.alt,
            control: native.modifiers.control,
            platform: native.modifiers.platform,
        },
    };
    let key = if event.is_held {
        KeyEvent::Repeat(stroke)
    } else {
        KeyEvent::Press(stroke)
    };
    input::encode(&key, context.mode.contains(TermMode::APP_CURSOR))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(key: &'static str) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: gpui::Keystroke::parse(key).unwrap(),
            is_held: false,
            prefer_character_input: false,
        }
    }

    #[test]
    fn normalizes_cursor_keys_and_interrupt_for_the_pty() {
        let context = InteractionContext {
            scope: Scope::Terminal,
            composing: false,
            mode: TermMode::APP_CURSOR,
        };
        let input = |key| route_key(&event(key), &context);
        assert_eq!(input("up"), Some(b"\x1bOA".to_vec()));
        assert_eq!(input("ctrl-c"), Some(vec![3]));
        assert_eq!(input("ctrl-v"), Some(vec![22]));
        assert_eq!(input("a"), None);
    }

    #[test]
    fn focus_and_composition_own_keyboard_input() {
        let key = event("enter");
        let mut context = InteractionContext {
            scope: Scope::Window,
            composing: false,
            mode: TermMode::empty(),
        };
        assert_eq!(route_key(&key, &context), None);
        context.scope = Scope::Terminal;
        context.composing = true;
        assert_eq!(route_key(&key, &context), None);
        context.composing = false;
        assert_eq!(route_key(&key, &context), Some(vec![b'\r']));
        let mut alt_gr = event("ctrl-alt-c");
        alt_gr.prefer_character_input = true;
        assert_eq!(route_key(&alt_gr, &context), None);
        let mut held = event("ctrl-c");
        held.is_held = true;
        assert_eq!(route_key(&held, &context), Some(vec![3]));
    }
}
