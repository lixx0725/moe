//! 将快捷键分发后余下的终端按键编码为 PTY 输入。

use alacritty_terminal::term::TermMode;
use gpui::Keystroke;

use super::{InteractionContext, Scope};
use crate::terminal::input::{self, TerminalKey};

/// 决定是否接收按键，其他按键继续交给原生输入路径。
pub(crate) fn route_key(stroke: &Keystroke, context: &InteractionContext) -> Option<Vec<u8>> {
    if context.scope != Scope::Terminal || context.composing {
        return None;
    }
    let modifiers = stroke.modifiers;
    if modifiers.platform {
        return None;
    }
    let key = TerminalKey {
        name: &stroke.key,
        text: stroke.key_char.as_deref(),
        shift: modifiers.shift,
        alt: modifiers.alt,
        control: modifiers.control,
    };
    input::encode(&key, context.mode.contains(TermMode::APP_CURSOR))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_cursor_keys_and_interrupt_for_the_pty() {
        let context = InteractionContext {
            scope: Scope::Terminal,
            composing: false,
            mode: TermMode::APP_CURSOR,
        };
        let input = |key| route_key(&Keystroke::parse(key).unwrap(), &context);
        assert_eq!(input("up"), Some(b"\x1bOA".to_vec()));
        assert_eq!(input("ctrl-c"), Some(vec![3]));
        assert_eq!(input("ctrl-v"), Some(vec![22]));
        assert_eq!(input("a"), None);
    }

    #[test]
    fn focus_and_composition_own_keyboard_input() {
        let key = Keystroke::parse("enter").unwrap();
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
    }
}
