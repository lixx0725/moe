//! 记录应用诊断事件，供控制台和后续日志界面使用。

mod console;

use chrono::{DateTime, Local};
use std::{borrow::Cow, error::Error, fmt, path::PathBuf};

/// 诊断等级，按排查所需的详细程度排序。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, clap::ValueEnum)]
pub(crate) enum Level {
    /// 极细的输入归属和路由决策。
    Trace,
    /// 正常的内部状态变化。
    Debug,
    /// 应用和会话的重要生命周期事件。
    Info,
    /// 操作出现局部故障，应用可以继续使用。
    #[default]
    Warn,
    /// 操作失败，需要向使用者说明。
    Error,
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Self::Trace => "TRACE",
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        })
    }
}

/// 事件类型的稳定身份，与英文摘要的措辞独立。
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// 应用开始启动。
    AppStarted,
    /// 应用已经关闭。
    AppExited,
    /// 应用服务或窗口启动失败。
    AppStartFailed,
    /// 成功选择了本地 Shell。
    ShellSelected,
    /// 解析或启动 Shell 失败。
    ShellLaunchFailed,
    /// PTY 和 Shell 已启动。
    SessionStarted,
    /// 会话开始回收。
    SessionClosing,
    /// 会话已经结束。
    SessionExited,
    /// PTY 非预期结束。
    SessionFailed,
    /// 尺寸已提交并更新到网格。
    SessionResized,
    /// 尺寸无法交给 PTY。
    SessionResizeFailed,
    /// 页签已加入工作区。
    TabOpened,
    /// 当前页签已变化。
    TabActivated,
    /// 页签已移除。
    TabClosed,
    /// 控件操作来自明确的指针命中区域。
    InputScopeHit,
    /// 当前输入区域随页签切换。
    InputFocusChanged,
    /// 无法加载用户快捷键，应用采用内置默认设置。
    KeymapLoadFailed,
    /// 窗口已开始关闭。
    WindowClosing,
}

/// 独立保留来源模块和该模块的事件名。
struct EventName {
    /// 产生事件的业务模块。
    source: &'static str,
    /// 该模块下稳定的事件类型。
    name: &'static str,
}

impl Kind {
    /// 返回可独立筛选的来源和事件名。
    fn identity(self) -> EventName {
        let (source, name) = match self {
            Self::AppStarted => ("app", "started"),
            Self::AppExited => ("app", "exited"),
            Self::AppStartFailed => ("app", "start.failed"),
            Self::ShellSelected => ("shell", "selected"),
            Self::ShellLaunchFailed => ("shell", "launch.failed"),
            Self::SessionStarted => ("session", "started"),
            Self::SessionClosing => ("session", "closing"),
            Self::SessionExited => ("session", "exited"),
            Self::SessionFailed => ("session", "failed"),
            Self::SessionResized => ("session", "resized"),
            Self::SessionResizeFailed => ("session", "resize.failed"),
            Self::TabOpened => ("workspace", "tab.opened"),
            Self::TabActivated => ("workspace", "tab.activated"),
            Self::TabClosed => ("workspace", "tab.closed"),
            Self::InputFocusChanged => ("interaction", "focus.changed"),
            Self::InputScopeHit => ("interaction", "scope.hit"),
            Self::KeymapLoadFailed => ("interaction", "keymap.load.failed"),
            Self::WindowClosing => ("workspace", "window.closing"),
        };
        EventName { source, name }
    }
}

/// 事件关联的主要对象，编号的有效范围是当前进程。
#[derive(Clone, Copy)]
pub(crate) enum Subject {
    /// 应用进程。
    App,
    /// 当前工作区所在的窗口。
    Window,
    /// 窗口内的页签。
    Tab(u64),
    /// 本地 PTY 会话。
    Session(u64),
}

/// 一项可单独读取的诊断数据。
pub(crate) struct Field {
    /// 稳定的英文字段名。
    name: &'static str,
    /// 保留原类型的值。
    value: Value,
    /// 控制台是否输出字段。摘要中已有的值仍保存在事件中。
    show_in_console: bool,
}

/// 控制台呈现前的诊断数据类型。
enum Value {
    /// 编号、尺寸或耗时等非负数字。
    Number(u64),
    /// 系统错误码、退出码等可能为负的数字。
    Signed(i32),
    /// 保留操作系统原始路径。
    Path(PathBuf),
    /// 标识符或文字描述。
    Text(Cow<'static, str>),
    /// 从外层原因到根因的有序错误链。
    Causes(Vec<String>),
}

impl Field {
    /// 记录非负数字。
    pub(crate) fn number(name: &'static str, value: impl Into<u64>) -> Self {
        Self {
            name,
            value: Value::Number(value.into()),
            show_in_console: true,
        }
    }

    /// 记录退出码或操作系统错误码。
    pub(crate) fn signed(name: &'static str, value: i32) -> Self {
        Self {
            name,
            value: Value::Signed(value),
            show_in_console: true,
        }
    }

    /// 记录路径，在控制台使用引号。
    pub(crate) fn path(name: &'static str, value: impl Into<PathBuf>) -> Self {
        Self {
            name,
            value: Value::Path(value.into()),
            show_in_console: true,
        }
    }

    /// 记录标识符或说明。
    pub(crate) fn text(name: &'static str, value: impl Into<Cow<'static, str>>) -> Self {
        Self {
            name,
            value: Value::Text(value.into()),
            show_in_console: true,
        }
    }

    /// 摘要已经呈现此值，结构化事件仍保留原字段。
    pub(crate) fn in_summary(mut self) -> Self {
        self.show_in_console = false;
        self
    }

    /// 捕获原因链，保留各层错误的顺序。
    pub(crate) fn cause(error: &dyn Error) -> Self {
        let mut causes = vec![error.to_string()];
        let mut source = error.source();
        while let Some(error) = source {
            causes.push(error.to_string());
            source = error.source();
        }
        Self {
            name: "cause",
            value: Value::Causes(causes),
            show_in_console: true,
        }
    }
}

/// 可直接交给任意呈现端的一条诊断事件。
struct Record {
    /// 带日期和本地偏移的完整时间。
    time: DateTime<Local>,
    /// 诊断等级。
    level: Level,
    /// 稳定事件身份。
    kind: Kind,
    /// 主要关联对象。
    subject: Subject,
    /// 人读的英文摘要。
    summary: String,
    /// 保留顺序及类型的附加字段。
    fields: Vec<Field>,
}

/// 应用级诊断入口。副本共用相同的过滤设置。
#[derive(Clone, Copy, Default)]
pub(crate) struct Logger {
    /// 本次运行的最低可见等级。
    minimum: Level,
}

impl Logger {
    /// 为本次启动创建诊断入口。
    pub(crate) fn new(minimum: Level) -> Self {
        Self { minimum }
    }

    /// 在构造日志字段前检查是否需要记录。
    pub(crate) fn enabled(self, level: Level) -> bool {
        level >= self.minimum
    }

    /// 记录事件，格式化呈现由输出端完成。
    pub(crate) fn log(
        self,
        level: Level,
        kind: Kind,
        subject: Subject,
        summary: impl fmt::Display,
        fields: impl Into<Vec<Field>>,
    ) {
        if self.enabled(level) {
            console::write(&Record {
                time: Local::now(),
                level,
                kind,
                subject,
                summary: summary.to_string(),
                fields: fields.into(),
            });
        }
    }
}
