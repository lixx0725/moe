//! 绘制页签，连接页签栏的点击和同窗口拖拽。

use gpui::{Context, EntityId, IntoElement, Render, Window, div, prelude::*, px, rgb};

use super::WorkspaceView;
use crate::{
    interaction::Scope,
    profile::Selection,
    workspace::{DropSide, TabId},
};

/// 拖起时捕获来源，落下时由目标工作区重新解析页签身份。
struct TabDrag {
    /// 来源工作区。页签编号只在这个工作区内有效。
    workspace: EntityId,
    /// 源页签的稳定身份。
    tab: TabId,
}

/// 指针下方的拖拽预览，仅复制可见标题。
struct TabDragPreview {
    /// 拖起时可见的页签标题。
    title: String,
}

impl Render for TabDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(200.))
            .px(px(9.))
            .py(px(5.))
            .rounded(px(5.))
            .bg(rgb(0x373e4d))
            .text_color(rgb(0xe2e5eb))
            .text_size(px(13.))
            .truncate()
            .child(self.title.clone())
    }
}

impl WorkspaceView {
    /// 页签列表独立横向滚动，新建按钮一直可见。
    pub(super) fn tab_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.workspace.active();
        let owner = cx.entity_id();
        let workspace = cx.entity().downgrade();
        div()
            .key_context(Scope::TabBar.key_context())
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
                        let title = tab.title().to_owned();
                        let preview_workspace = workspace.clone();
                        div()
                            .id(("tab", id.get()))
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .rounded(px(5.))
                            .bg(rgb(if Some(id) == active {
                                0x373e4d
                            } else {
                                0x282c35
                            }))
                            .drag_over::<TabDrag>(move |style, drag, _, cx| {
                                let side = preview_workspace.upgrade().and_then(|view| {
                                    (drag.workspace == owner)
                                        .then(|| view.read(cx).workspace.drop_side(drag.tab, id))
                                        .flatten()
                                });
                                match side {
                                    Some(DropSide::Before) => {
                                        style.border_l_2().border_color(rgb(0x90b3fa))
                                    }
                                    Some(DropSide::After) => {
                                        style.border_r_2().border_color(rgb(0x90b3fa))
                                    }
                                    None => style,
                                }
                            })
                            .on_drop(cx.listener(move |view, drag: &TabDrag, _, cx| {
                                if drag.workspace == owner && view.workspace.move_tab(drag.tab, id)
                                {
                                    cx.notify();
                                }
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
                                    .child(title.clone())
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.activate_from_tab_bar(id, window, cx)
                                    }))
                                    .when(!tab.closing, |label| {
                                        label.on_drag(
                                            TabDrag {
                                                workspace: owner,
                                                tab: id,
                                            },
                                            move |_, _, _, cx| {
                                                cx.new(|_| TabDragPreview {
                                                    title: title.clone(),
                                                })
                                            },
                                        )
                                    }),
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
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .rounded(px(5.))
                        .bg(rgb(0x282c35))
                        .child(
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
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.open(Selection::Default, window, cx);
                                })),
                        )
                        .child(
                            div()
                                .id("open-profile-picker")
                                .flex()
                                .justify_center()
                                .items_center()
                                .h(px(27.))
                                .w(px(23.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .child("⌄")
                                .hover(|style| style.bg(rgb(0x3d4351)))
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.open_profile_picker(window, cx);
                                })),
                        ),
                )
            })
    }
}
