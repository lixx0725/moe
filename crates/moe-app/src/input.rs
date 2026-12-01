//! 输入的通用表示，供界面适配和终端协议共同使用。

/// 输入适配后的逻辑按键。
#[derive(Clone, Copy)]
pub(crate) enum Key<'a> {
    /// 方向键上。
    Up,
    /// 方向键下。
    Down,
    /// 方向键左。
    Left,
    /// 方向键右。
    Right,
    /// 起始位置。
    Home,
    /// 终止位置。
    End,
    /// 插入键。
    Insert,
    /// 删除键。
    Delete,
    /// 向上翻页。
    PageUp,
    /// 向下翻页。
    PageDown,
    /// 功能键，检测到的编号从 1 开始。
    Function(u8),
    /// 回车。
    Enter,
    /// 退格。
    Backspace,
    /// 制表键。
    Tab,
    /// 取消键。
    Escape,
    /// 空格键。
    Space,
    /// 逻辑键产生的字符，可用于 Ctrl 组合。
    Character(char),
    /// 本机后端额外识别出的键名。
    Unknown(&'a str),
}

impl<'a> Key<'a> {
    /// 从原生界面识别出的逻辑名称转换，保留未识别的扩展键。
    pub(crate) fn from_name(name: &'a str) -> Self {
        match name {
            "up" => Self::Up,
            "down" => Self::Down,
            "left" => Self::Left,
            "right" => Self::Right,
            "home" => Self::Home,
            "end" => Self::End,
            "insert" => Self::Insert,
            "delete" => Self::Delete,
            "pageup" => Self::PageUp,
            "pagedown" => Self::PageDown,
            "enter" => Self::Enter,
            "backspace" => Self::Backspace,
            "tab" => Self::Tab,
            "escape" => Self::Escape,
            "space" | " " => Self::Space,
            name => {
                let mut chars = name.chars();
                if let (Some(character), None) = (chars.next(), chars.next()) {
                    return Self::Character(character);
                }
                if let Some(number) = name
                    .strip_prefix('f')
                    .and_then(|key| key.parse::<u8>().ok())
                    && number > 0
                {
                    return Self::Function(number);
                }
                Self::Unknown(name)
            }
        }
    }
}

/// 归一的终端按键修饰状态。
#[derive(Default)]
pub(crate) struct Modifiers {
    /// Shift 修饰键。
    pub(crate) shift: bool,
    /// Alt 或 Option 修饰键。
    pub(crate) alt: bool,
    /// Control 修饰键。
    pub(crate) control: bool,
    /// Command、Super、Windows 键等平台修饰键。
    pub(crate) platform: bool,
}

/// 一个逻辑按键及其附带文本，以事件回调的生命周期为界。
pub(crate) struct Keystroke<'a> {
    /// 键盘布局识别出的逻辑键。
    pub(crate) key: Key<'a>,
    /// 当前键的文本信息，仅用于明确接管的组合输入。
    pub(crate) text: Option<&'a str>,
    /// 本次输入的修饰状态。
    pub(crate) modifiers: Modifiers,
}

/// 已分流出的按下事件。普通文字和 IME 组合结果另行提交。
pub(crate) enum KeyEvent<'a> {
    /// 首次按下。
    Press(Keystroke<'a>),
    /// 原生键盘长按触发的重复输入。
    Repeat(Keystroke<'a>),
}

impl<'a> KeyEvent<'a> {
    /// 两种按下事件目前使用相同的传统终端编码。
    pub(crate) fn stroke(&self) -> &Keystroke<'a> {
        match self {
            Self::Press(stroke) | Self::Repeat(stroke) => stroke,
        }
    }
}
