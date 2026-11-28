//! 为终端滚轮选择会话内的接收方。

use alacritty_terminal::term::TermMode;

/// 终端滚轮在当前模式下的接收方。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WheelTarget {
    /// 移动此会话的本地历史视口。
    History,
    /// 由启用鼠标上报的程序接收滚轮。
    MouseReport,
    /// 替代屏幕中的程序收到应用光标键。
    AlternateScreen,
}

/// Shift 或已置于历史中的视口优先留在本地。
pub(crate) fn route_wheel(mode: TermMode, local: bool) -> WheelTarget {
    if local {
        WheelTarget::History
    } else if mode.intersects(TermMode::MOUSE_MODE) {
        WheelTarget::MouseReport
    } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
        WheelTarget::AlternateScreen
    } else {
        WheelTarget::History
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_history_takes_precedence_over_terminal_mouse_modes() {
        let alternate = TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL;
        assert!(matches!(
            route_wheel(alternate, false),
            WheelTarget::AlternateScreen
        ));
        let mouse = alternate | TermMode::MOUSE_REPORT_CLICK;
        assert!(matches!(
            route_wheel(mouse, false),
            WheelTarget::MouseReport
        ));
        assert!(matches!(route_wheel(mouse, true), WheelTarget::History));
    }
}
