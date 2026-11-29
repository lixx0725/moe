//! 将控制键转换为终端序列，普通文字通过输入法接口提交。

use crate::input::{Key, KeyEvent};

const CSI: &[u8] = b"\x1b[";
const SS3: &[u8] = b"\x1bO";
const ESC: u8 = 0x1b;

/// 根据终端模式生成 PTY 输入字节。
pub(crate) fn encode(event: &KeyEvent<'_>, application_cursor: bool) -> Option<Vec<u8>> {
    let key = event.stroke();
    let modifiers = &key.modifiers;
    if modifiers.platform {
        return None;
    }
    let parameter = 1
        + u8::from(modifiers.shift)
        + u8::from(modifiers.alt) * 2
        + u8::from(modifiers.control) * 4;

    let cursor = match key.key {
        Key::Up => Some(b'A'),
        Key::Down => Some(b'B'),
        Key::Right => Some(b'C'),
        Key::Left => Some(b'D'),
        Key::Home => Some(b'H'),
        Key::End => Some(b'F'),
        _ => None,
    };
    if let Some(final_byte) = cursor {
        let plain_prefix = if application_cursor { SS3 } else { CSI };
        return Some(letter_sequence(final_byte, parameter, plain_prefix));
    }
    if let Key::Function(key @ 1..=12) = key.key {
        return Some(if key <= 4 {
            letter_sequence(b'P' + key - 1, parameter, SS3)
        } else {
            numbered_sequence(
                [15, 17, 18, 19, 20, 21, 23, 24][usize::from(key - 5)],
                parameter,
            )
        });
    }
    let number = match key.key {
        Key::Insert => Some(2),
        Key::Delete => Some(3),
        Key::PageUp => Some(5),
        Key::PageDown => Some(6),
        _ => None,
    };
    if let Some(number) = number {
        return Some(numbered_sequence(number, parameter));
    }
    if matches!(key.key, Key::Tab) && modifiers.shift {
        return Some(b"\x1b[Z".to_vec());
    }
    let byte = match key.key {
        Key::Enter => Some(b'\r'),
        Key::Backspace => Some(if modifiers.control { 8 } else { 127 }),
        Key::Tab => Some(b'\t'),
        Key::Escape => return Some(vec![ESC]),
        Key::Space if modifiers.control => Some(0),
        Key::Character(character) if modifiers.control => control_byte(character),
        Key::Unknown("") => return None,
        _ => None,
    };
    if let Some(byte) = byte {
        return Some(if modifiers.alt {
            vec![ESC, byte]
        } else {
            vec![byte]
        });
    }
    if modifiers.alt && !modifiers.control {
        let text = key.text?;
        return Some([&[ESC], text.as_bytes()].concat());
    }
    None
}

fn letter_sequence(letter: u8, parameter: u8, prefix: &[u8]) -> Vec<u8> {
    // 光标应用模式只改变无修饰键的前缀，带修饰键统一使用 CSI 1;<参数>。
    let mut bytes = if parameter == 1 {
        prefix.to_vec()
    } else {
        format!("\x1b[1;{parameter}").into_bytes()
    };
    bytes.push(letter);
    bytes
}

fn numbered_sequence(number: u8, parameter: u8) -> Vec<u8> {
    if parameter > 1 {
        format!("\x1b[{number};{parameter}~").into_bytes()
    } else {
        format!("\x1b[{number}~").into_bytes()
    }
}

fn control_byte(character: char) -> Option<u8> {
    match character {
        '@' | '2' => Some(0),
        '3' => Some(27),
        '4' => Some(28),
        '5' => Some(29),
        '6' => Some(30),
        '-' | '7' => Some(31),
        '8' | '?' => Some(127),
        'a'..='z' | '['..='_' => Some(character as u8 & 0x1f),
        _ => None,
    }
}

/// 按终端设置编码剪贴板文本。
pub(crate) fn paste(text: &str, bracketed: bool) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len() + if bracketed { 12 } else { 0 });
    if bracketed {
        bytes.extend_from_slice(b"\x1b[200~");
    }
    let mut source = text.bytes().peekable();
    while let Some(byte) = source.next() {
        match byte {
            b'\r' => {
                source.next_if_eq(&b'\n');
                bytes.push(b'\r');
            }
            b'\n' => bytes.push(b'\r'),
            // 粘贴内容中的 ESC 不能提前结束括号粘贴。
            ESC if bracketed => {}
            byte => bytes.push(byte),
        }
    }
    if bracketed {
        bytes.extend_from_slice(b"\x1b[201~");
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Keystroke, Modifiers};

    #[test]
    fn controls_and_terminal_modes_encode_expected_bytes() {
        for (name, shift, alt, control, application_cursor, expected) in [
            ("c", false, false, true, false, b"\x03".as_slice()),
            ("[", false, false, true, false, b"\x1b"),
            ("up", false, false, false, false, b"\x1b[A"),
            ("up", false, false, false, true, b"\x1bOA"),
            ("left", true, false, true, true, b"\x1b[1;6D"),
            ("f5", false, true, false, false, b"\x1b[15;3~"),
        ] {
            let key = KeyEvent::Press(Keystroke {
                key: Key::from_name(name),
                text: None,
                modifiers: Modifiers {
                    shift,
                    alt,
                    control,
                    ..Modifiers::default()
                },
            });
            assert_eq!(encode(&key, application_cursor).as_deref(), Some(expected));
        }
    }

    #[test]
    fn bracketed_paste_normalizes_newlines_and_protects_its_delimiters() {
        assert_eq!(paste("目录\r\n文件\n", false), "目录\r文件\r".as_bytes());
        assert_eq!(paste("a\x1bb", true), b"\x1b[200~ab\x1b[201~");
    }
}
