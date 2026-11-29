//! 将终端区域的鼠标命中转换为本地滚动或终端协议。

use alacritty_terminal::term::TermMode;
use gpui::{
    Bounds, Context, Div, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ScrollEvent, Stateful, Window, prelude::*,
};

use super::TerminalView;
use crate::{
    interaction::{WheelTarget, route_wheel},
    terminal::mouse::{self, CellPoint},
};

/// 按下后由 PTY 持有的一个鼠标手势。
struct ReportedPress {
    /// 按钮的终端协议编码。
    button: u8,
    /// 最近一次有效上报位置，移出网格仍可在这里发送释放。
    point: CellPoint,
    /// 按下时的上报协议，保持同一手势的起止格式一致。
    mode: TermMode,
}

/// 属于一个终端视图的指针状态。
#[derive(Default)]
pub(super) struct PointerState {
    /// 上一帧的终端正文区域，使用窗口逻辑像素。
    pub(super) bounds: Bounds<Pixels>,
    /// 精确滚动的不足一行部分。
    remainder: f32,
    /// 上次滚轮的接收方，路由变化时清除旧增量。
    wheel_target: Option<WheelTarget>,
    /// 已经向 PTY 上报按下的按钮。
    press: Option<ReportedPress>,
    /// 无键悬停时最近一次上报的行列。
    hover: Option<CellPoint>,
}

impl TerminalView {
    /// 安装终端区域的滚轮和鼠标监听。页签栏有自己的命中范围。
    pub(super) fn bind_pointer(
        mut element: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            element = element
                .on_mouse_down(button, cx.listener(Self::mouse_down))
                .on_mouse_up(button, cx.listener(Self::mouse_up))
                .on_mouse_up_out(button, cx.listener(Self::mouse_up));
        }
        element
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_scroll(cx.listener(Self::scroll))
    }

    /// 将逻辑像素转换为网格行列，排除边缘留白。
    fn cell_at(&self, position: Point<Pixels>) -> Option<CellPoint> {
        let relative = position - self.origin;
        let column = (relative.x / self.cell.width).floor();
        let row = (relative.y / self.cell.height).floor();
        let columns = (self.pointer.bounds.size.width / self.cell.width)
            .floor()
            .clamp(2., 1024.);
        let rows = (self.pointer.bounds.size.height / self.cell.height)
            .floor()
            .clamp(1., 512.);
        (self.pointer.bounds.contains(&position)
            && (0. ..columns).contains(&column)
            && (0. ..rows).contains(&row))
        .then_some(CellPoint {
            column: column as u16,
            row: row as u16,
        })
    }

    /// 保持触控板的亚行精度，历史浏览、程序鼠标和应用光标走独立路径。
    fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.pointer.bounds.contains(&event.position) {
            return;
        }
        let local = event.modifiers.shift || self.session.display_offset() > 0;
        let mode = self.session.mode();
        let target = route_wheel(mode, local);
        if self.pointer.wheel_target != Some(target) {
            self.pointer.remainder = 0.;
            self.pointer.wheel_target = Some(target);
        }
        self.pointer.remainder += event.delta.pixel_delta(self.cell.height).y / self.cell.height;
        let lines = self.pointer.remainder.trunc();
        self.pointer.remainder -= lines;
        let lines = (lines as i32).clamp(-128, 128);
        if lines != 0 {
            match target {
                WheelTarget::History => {
                    self.session.scroll(lines);
                    cx.notify();
                }
                WheelTarget::MouseReport => {
                    if let Some(point) = self.cell_at(event.position)
                        && let Some(bytes) = mouse::report(
                            mode,
                            if lines > 0 { 64 } else { 65 },
                            modifier_bits(event.modifiers),
                            point,
                            false,
                        )
                    {
                        self.session
                            .write(bytes.repeat(lines.unsigned_abs() as usize));
                    }
                }
                WheelTarget::AlternateScreen => {
                    let key = if lines > 0 { b"\x1bOA" } else { b"\x1bOB" };
                    self.session
                        .write(key.repeat(lines.unsigned_abs() as usize));
                }
            }
        }
        cx.stop_propagation();
    }

    /// 同一次按下和释放交给同一个 PTY，普通点击只给终端设置焦点。
    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if cx.has_active_drag() {
            return;
        }
        if event.button == MouseButton::Left {
            window.focus(&self.focus, cx);
        }
        if self.pointer.press.is_some()
            || event.modifiers.shift
            || !self.session.is_running()
            || self.session.display_offset() > 0
        {
            return;
        }
        let mode = self.session.mode();
        if !mode.intersects(TermMode::MOUSE_MODE) {
            return;
        }
        if let Some(point) = self.cell_at(event.position)
            && let Some(button) = button_code(event.button)
            && let Some(bytes) =
                mouse::report(mode, button, modifier_bits(event.modifiers), point, false)
        {
            self.pointer.press = Some(ReportedPress {
                button,
                point,
                mode,
            });
            self.session.write(bytes);
            cx.stop_propagation();
        }
    }

    /// 仅给已收到按下通知的程序发送释放，允许鼠标在网格外松开。
    fn mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self
            .pointer
            .press
            .as_ref()
            .is_some_and(|press| Some(press.button) == button_code(event.button))
        {
            let point = self.cell_at(event.position);
            self.release_pointer(point, modifier_bits(event.modifiers));
            cx.stop_propagation();
        }
    }

    /// 在报告移动的模式下按网格位置去重。
    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if cx.has_active_drag() {
            return;
        }
        let Some(point) = self.cell_at(event.position) else {
            return;
        };
        if let Some(press) = &mut self.pointer.press {
            if point == press.point {
                return;
            }
            let mode = press.mode;
            if !mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) {
                return;
            }
            if let Some(bytes) = mouse::report(
                mode,
                press.button | 32,
                modifier_bits(event.modifiers),
                point,
                false,
            ) {
                press.point = point;
                self.session.write(bytes);
                cx.stop_propagation();
            }
            return;
        }
        let mode = self.session.mode();
        if event.pressed_button.is_some()
            || event.modifiers.shift
            || !mode.contains(TermMode::MOUSE_MOTION)
            || self.session.display_offset() > 0
            || self.pointer.hover == Some(point)
        {
            return;
        }
        if let Some(bytes) = mouse::report(mode, 35, modifier_bits(event.modifiers), point, false) {
            self.pointer.hover = Some(point);
            self.session.write(bytes);
        }
    }

    /// 失去焦点时结束已上报的手势，避免程序一直以为按钮按下。
    pub(super) fn reset_pointer(&mut self) {
        self.release_pointer(None, 0);
        self.pointer.hover = None;
        self.pointer.remainder = 0.;
        self.pointer.wheel_target = None;
    }

    /// 发送相应协议的释放，坐标越界时回退到最后一次成功上报的位置。
    fn release_pointer(&mut self, point: Option<CellPoint>, modifiers: u8) {
        let Some(press) = self.pointer.press.take() else {
            return;
        };
        let report = point
            .and_then(|point| mouse::report(press.mode, press.button, modifiers, point, true))
            .or_else(|| mouse::report(press.mode, press.button, modifiers, press.point, true));
        if let Some(bytes) = report {
            self.session.write(bytes);
        }
    }
}

/// 映射终端协议的三个标准按键。
fn button_code(button: MouseButton) -> Option<u8> {
    match button {
        MouseButton::Left => Some(0),
        MouseButton::Middle => Some(1),
        MouseButton::Right => Some(2),
        MouseButton::Navigate(_) => None,
    }
}

/// 将平台修饰键映射到 XTerm 鼠标报告使用的标记。
fn modifier_bits(modifiers: Modifiers) -> u8 {
    (u8::from(modifiers.shift) << 2)
        | (u8::from(modifiers.alt) << 3)
        | (u8::from(modifiers.control) << 4)
}
