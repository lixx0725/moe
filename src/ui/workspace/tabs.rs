//! 绘制页签、关闭按钮和新建按钮。

use gpui::{Context, IntoElement, div, prelude::*, px, rgb};

use super::WorkspaceView;

impl WorkspaceView {
    /// 页签列表独立横向滚动，新建按钮一直可见。
    pub(super) fn tab_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.workspace.active();
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(35.))
            .flex_shrink_0()
            .px(px(4.))
            .bg(rgb(0x23262e))
            .text_size(px(13.))
            .child(
                div()
                    .id("tab-list")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(4.))
                    .overflow_x_scroll()
                    .track_scroll(&self.tabs_scroll)
                    .children(self.workspace.tabs().iter().map(|tab| {
                        let id = tab.id;
                        div()
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .rounded(px(5.))
                            .bg(rgb(if Some(id) == active {
                                0x373e4d
                            } else {
                                0x282c35
                            }))
                            .child(
                                div()
                                    .id(("activate-tab", id.get()))
                                    .h(px(27.))
                                    .line_height(px(27.))
                                    .px(px(9.))
                                    .max_w(px(200.))
                                    .truncate()
                                    .cursor_pointer()
                                    .child(tab.title().to_owned())
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.activate(id, window, cx)
                                    })),
                            )
                            .child(
                                div()
                                    .id(("close-tab", id.get()))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .mr(px(3.))
                                    .size(px(21.))
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .child("×")
                                    .hover(|style| style.bg(rgb(0x4b505c)))
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.close(id, window, cx)
                                    })),
                            )
                            .when(tab.closing, |view| view.opacity(0.55))
                    })),
            )
            .when(!self.workspace.is_closing(), |view| {
                view.child(
                    div()
                        .id("new-tab")
                        .flex()
                        .justify_center()
                        .items_center()
                        .size(px(27.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .child("+")
                        .hover(|style| style.bg(rgb(0x3d4351)))
                        .on_click(cx.listener(|view, _, window, cx| view.open(window, cx))),
                )
            })
    }
}
