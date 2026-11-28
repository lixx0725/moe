//! 根据焦点和终端状态路由原生输入。

mod context;
mod keyboard;
mod pointer;

pub(crate) use context::{InteractionContext, Scope};
pub(crate) use keyboard::{KeyboardInput, route_key};
pub(crate) use pointer::{WheelTarget, route_wheel};
