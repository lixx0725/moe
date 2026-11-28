//! 描述一次输入命中的区域和终端状态。

use alacritty_terminal::term::TermMode;

/// 输入按原生焦点或指针命中进入对应区域。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    /// 窗口本身或没有终端焦点时的回退区域。
    Window,
    /// 页签和页签栏控件。
    TabBar,
    /// 当前活动会话的终端正文。
    Terminal,
}

impl Scope {
    /// 返回路由诊断中的稳定区域名。
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::TabBar => "tab_bar",
            Self::Terminal => "terminal",
        }
    }
}

/// 当前输入的焦点、输入法及终端协议状态。
pub(crate) struct InteractionContext {
    /// 原生焦点归属。
    pub(crate) scope: Scope,
    /// 原生输入法仍在组合文字。
    pub(crate) composing: bool,
    /// 当前终端模式，用于应用光标和括号粘贴。
    pub(crate) mode: TermMode,
}
