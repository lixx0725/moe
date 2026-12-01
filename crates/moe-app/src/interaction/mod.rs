//! 根据焦点和终端状态路由原生输入。

mod actions;
mod context;
mod keyboard;
mod keymap;
mod pointer;

pub(crate) use actions::{
    CancelDrag, DraftShortcut, OpenProfilePicker, PickerShortcut, TabShortcut, TerminalShortcut,
};
pub(crate) use context::{InteractionContext, Scope};
pub(crate) use keyboard::{draft_action_for_text_input, route_key};
pub(crate) use keymap::KeymapWatch;
#[cfg(test)]
pub(crate) use keymap::install_keymap;
pub(crate) use pointer::{PressTarget, WheelTarget, route_press, route_wheel};
