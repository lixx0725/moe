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
    /// 正在接收焦点的选择器。
    Picker,
}

impl Scope {
    /// 返回快捷键上下文与路由诊断共用的稳定区域名。
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::TabBar => "tab_bar",
            Self::Terminal => "terminal",
            Self::Picker => "picker",
        }
    }

    /// 将当前组件注册到 GPUI 的焦点路径。
    pub(crate) fn key_context(self) -> gpui::KeyContext {
        let mut context = gpui::KeyContext::default();
        context.add(self.name());
        context
    }
}

/// 当前输入的焦点、输入法及终端协议状态。
pub(crate) struct InteractionContext {
    /// 原生焦点归属。
    pub(crate) scope: Scope,
    /// 原生输入法仍在组合文字。
    pub(crate) composing: bool,
    /// 当前终端模式，用于编码应用光标等按键。
    pub(crate) mode: TermMode,
}
