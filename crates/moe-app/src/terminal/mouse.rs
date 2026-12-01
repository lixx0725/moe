//! 将终端网格中的指针操作编码为 PTY 鼠标报告。

use alacritty_terminal::term::TermMode;

/// 鼠标协议中的一个网格位置，行列从零开始。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct CellPoint {
    /// 网格列。
    pub(crate) column: u16,
    /// 可见网格行。
    pub(crate) row: u16,
}

/// 按终端模式编码一次鼠标报告。button 含协议规定的按键、滚轮或移动标记。
pub(crate) fn report(
    mode: TermMode,
    button: u8,
    modifiers: u8,
    point: CellPoint,
    release: bool,
) -> Option<Vec<u8>> {
    let x = point.column + 1;
    let y = point.row + 1;
    if mode.contains(TermMode::SGR_MOUSE) {
        let code = button | modifiers;
        let end = if release { 'm' } else { 'M' };
        return Some(format!("\x1b[<{code};{x};{y}{end}").into_bytes());
    }

    let utf8 = mode.contains(TermMode::UTF8_MOUSE);
    let limit = if utf8 { 2015 } else { 223 };
    if x > limit || y > limit {
        return None;
    }
    let code = if release { 3 } else { button } | modifiers;
    let mut bytes = vec![0x1b, b'[', b'M', 32 + code];
    for coord in [x, y] {
        let coord = coord + 32;
        if utf8 && coord >= 128 {
            let mut buffer = [0; 4];
            let ch = char::from_u32(u32::from(coord))?;
            bytes.extend(ch.encode_utf8(&mut buffer).as_bytes());
        } else {
            bytes.push(coord as u8);
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sgr_keeps_button_on_release_and_legacy_uses_release_code() {
        let point = CellPoint { column: 1, row: 2 };
        assert_eq!(
            report(TermMode::SGR_MOUSE, 0, 16, point, true).unwrap(),
            b"\x1b[<16;2;3m"
        );
        assert_eq!(
            report(TermMode::empty(), 0, 0, point, true).unwrap(),
            b"\x1b[M#\"#"
        );
    }
}
