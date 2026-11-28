//! 为本地会话分配进程内稳定身份。

use std::sync::atomic::{AtomicU64, Ordering};

use crate::logging::Subject;

/// 同一进程中唯一的终端会话编号，关闭后也不会重复分配。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SessionId(u64);

impl SessionId {
    /// 在会话启动前预留编号，启动失败的事件也能关联到本次请求。
    pub(crate) fn allocate() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }

    /// 返回结构化日志使用的数字。
    pub(crate) fn get(self) -> u64 {
        self.0
    }

    /// 将会话关联到日志。
    pub(crate) fn subject(self) -> Subject {
        Subject::Session(self.0)
    }
}
