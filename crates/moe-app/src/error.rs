//! 将各模块的结构化错误汇总到应用入口，并保留原始原因。

use crate::{profile::ProfileError, session::StartError, shell::LaunchError};

/// 跨模块调用使用的应用返回类型。
pub(crate) type Result<T> = std::result::Result<T, Error>;

/// 应用能够向用户报告的失败。
#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    /// 配置读取、验证或写入失败。
    #[error(transparent)]
    Config(#[from] crate::config::ConfigError),
    /// Profile 读取、验证或选择失败。
    #[error(transparent)]
    Profile(#[from] ProfileError),
    /// Shell 解析或启动选项准备失败。
    #[error(transparent)]
    Shell(#[from] LaunchError),
    /// 会话启动失败。
    #[error(transparent)]
    Session(#[from] StartError),
    /// 窗口无法创建。
    #[error("could not open the Moe window: {0}")]
    Window(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// Windows 原生运行标记创建失败。
    #[cfg(windows)]
    #[error(transparent)]
    Platform(#[from] crate::platform::windows::PlatformError),
    /// 指定 Profile 的程序或 PTY 无法启动。
    #[error("could not launch profile {id:?}: {source}")]
    ProfileLaunch {
        /// 配置中的稳定标识。
        id: String,
        /// 保留原始启动错误的原因链。
        #[source]
        source: Box<Error>,
    },
}

impl Error {
    /// 将失败关联到已选中的 Profile，同时保留原始错误。
    pub(crate) fn for_profile(self, id: String) -> Self {
        Self::ProfileLaunch {
            id,
            source: Box::new(self),
        }
    }
}
