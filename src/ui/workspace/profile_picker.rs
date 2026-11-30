//! 页签栏中的单选 Profile 列表。确认后交给工作区创建会话。

use gpui::{
    Context, FocusHandle, IntoElement, Pixels, ScrollHandle, Size, Window, div, prelude::*, px, rgb,
};

use super::WorkspaceView;
use crate::{
    interaction::{PickerShortcut, Scope},
    profile::{ProfileChoice, Selection},
};

/// 选择器打开期间的列表和焦点状态。
pub(super) struct ProfilePicker {
    /// 打开时读取的可用 Profile，确认时以稳定 ID 重新解析。
    choices: Vec<ProfileChoice>,
    /// 当前高亮项的下标，列表在一次打开期间保持稳定。
    selected: usize,
    /// 接收导航和确认动作的焦点。
    focus: FocusHandle,
    /// 使键盘高亮项保持在可视区域内。
    scroll: ScrollHandle,
}

impl WorkspaceView {
    /// 点击下拉按钮或触发窗口动作时，刷新列表并转移焦点。
    pub(super) fn open_profile_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.is_closing() || self.profile_picker.is_some() || cx.has_active_drag() {
            return;
        }
        match self.services.profile_choices() {
            Ok(choices) if !choices.is_empty() => {
                let focus = cx.focus_handle();
                window.focus(&focus, cx);
                self.profile_picker = Some(ProfilePicker {
                    choices,
                    selected: 0,
                    focus,
                    scroll: ScrollHandle::new(),
                });
                self.notice = None;
            }
            Ok(_) => self.notice = Some("No available Shell profiles".to_owned()),
            Err(error) => self.notice = Some(error.to_string()),
        }
        cx.notify();
    }

    /// 关闭浮层，把焦点还给当前活动终端。
    fn dismiss_profile_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.profile_picker.take().is_some() {
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    /// 以稳定 ID 使用会话启动入口，配置变更时解析结果由该入口决定。
    fn confirm_profile(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(choice) = self
            .profile_picker
            .as_ref()
            .and_then(|picker| picker.choices.get(index))
        else {
            return;
        };
        let selection = Selection::Profile(choice.id.clone());
        self.dismiss_profile_picker(window, cx);
        self.open(selection, window, cx);
    }

    /// 消费选择器域内的通用动作，确认和取消由当前浮层实现。
    fn profile_picker_action(
        &mut self,
        action: &PickerShortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = &mut self.profile_picker else {
            return;
        };
        if !picker.focus.is_focused(window) {
            return;
        }
        match action {
            PickerShortcut::Next | PickerShortcut::Previous => {
                picker.selected = if matches!(action, PickerShortcut::Next) {
                    (picker.selected + 1).min(picker.choices.len() - 1)
                } else {
                    picker.selected.saturating_sub(1)
                };
                picker.scroll.scroll_to_item(picker.selected);
                cx.notify();
            }
            PickerShortcut::Confirm => {
                let index = picker.selected;
                self.confirm_profile(index, window, cx);
            }
            PickerShortcut::Cancel => self.dismiss_profile_picker(window, cx),
        }
    }

    /// 绘制悬浮列表和点击遮罩，鼠标事件留在浮层内。
    pub(super) fn profile_picker_overlay(
        &self,
        picker: &ProfilePicker,
        viewport: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let width = (viewport.width - px(8.)).clamp(px(0.), px(300.));
        let height = (viewport.height - px(42.)).clamp(px(0.), px(280.));
        div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .child(
                div()
                    .id("profile-picker-backdrop")
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .occlude()
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.dismiss_profile_picker(window, cx);
                    })),
            )
            .child(
                div()
                    .id("profile-picker")
                    .absolute()
                    .top(px(37.))
                    .right(px(4.))
                    .w(width)
                    .max_h(height)
                    .p(px(4.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(rgb(0x414756))
                    .bg(rgb(0x23262e))
                    .text_size(px(13.))
                    .overflow_y_scroll()
                    .track_scroll(&picker.scroll)
                    .occlude()
                    .track_focus(&picker.focus)
                    .key_context(Scope::Picker.key_context())
                    .on_action(cx.listener(Self::profile_picker_action))
                    .children(picker.choices.iter().enumerate().map(|(index, choice)| {
                        div()
                            .id(("profile-option", index as u64))
                            .h(px(30.))
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(10.))
                            .px(px(8.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .when(index == picker.selected, |row| row.bg(rgb(0x373e4d)))
                            .hover(|row| row.bg(rgb(0x414b61)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(choice.name.clone()),
                            )
                            .when(choice.name != choice.id, |row| {
                                row.child(
                                    div()
                                        .max_w(px(98.))
                                        .truncate()
                                        .text_color(rgb(0xa4afc4))
                                        .child(choice.id.clone()),
                                )
                            })
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.confirm_profile(index, window, cx);
                            }))
                    })),
            )
    }
}
