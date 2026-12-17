//! 首版仅提供纵向列表。显示顺序与执行目标都由 Session 决定。
use super::*;
use gpui::prelude::FluentBuilder;

impl Render for Launcher {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = self.dark;
        let glass = if dark {
            rgba(0x191d26ed)
        } else {
            rgba(0xf5f8fcef)
        };
        let ink = rgb(if dark { 0xf0f3fc } else { 0x212738 });
        let muted = rgb(if dark { 0xafbbd0 } else { 0x5b687f });
        let line = if dark {
            rgba(0xffffff22)
        } else {
            rgba(0x15284b18)
        };
        let tint = if dark {
            rgba(0x93baff2c)
        } else {
            rgba(0x4879df20)
        };
        let accent = rgb(if dark { 0xa9ccff } else { 0x2d60b5 });
        let panel = self.session.panel().is_some();
        let current = self.session.entry(self.session.cursor());
        let count = self.session.len_results();
        let cap = |text: String| {
            div()
                .flex()
                .items_center()
                .justify_center()
                .min_w(px(21.))
                .h(px(21.))
                .px(px(6.))
                .border_1()
                .border_color(line)
                .rounded(px(6.))
                .text_size(px(11.))
                .text_color(muted)
                .child(text)
        };
        let header = div()
            .flex()
            .flex_none()
            .h(px(HEADER - 2.))
            .items_center()
            .px(px(19.))
            .gap(px(14.))
            .child(
                div()
                    .id("drag")
                    .cursor_move()
                    .size(px(31.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(10.))
                    .bg(tint)
                    .border_1()
                    .border_color(line)
                    .text_color(accent)
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(20.))
                    .child("M")
                    .on_mouse_down(MouseButton::Left, |_, w, _| {
                        #[cfg(windows)]
                        moe_platform::native::drag(w);
                        #[cfg(not(windows))]
                        w.start_window_move();
                    }),
            )
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.input)
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .h(px(44.))
                        .text_size(px(21.))
                        .text_color(ink),
                ),
            )
            .child(
                div()
                    .id("expand")
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if this.session.expanded() {
                            this.session.toggle_panel();
                        } else {
                            this.session.navigate(1);
                        }
                        this.focus(w, cx);
                        this.sync(w, cx);
                    }))
                    .child(cap(if panel {
                        "Esc"
                    } else if count > 0 {
                        "Ctrl K"
                    } else if self.session.expanded() {
                        "0"
                    } else {
                        "↓"
                    }
                    .into())),
            );
        let mut shell = div()
            .id("launcher")
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(18.))
            .bg(glass)
            .border_1()
            .border_color(line)
            .text_color(ink)
            .text_size(px(15.))
            .on_modifiers_changed(cx.listener(|this, e: &ModifiersChangedEvent, _, cx| {
                this.ctrl = e.modifiers.control;
                cx.notify();
            }))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, w, cx| {
                let y = e.delta.pixel_delta(px(ROW)).y;
                if y != px(0.) {
                    this.session.navigate(if y > px(0.) { -1 } else { 1 });
                    this.sync(w, cx);
                }
            }))
            .child(header);
        if !self.session.expanded() {
            return shell;
        }
        let mut list = div().flex().flex_col().px(px(9.));
        let rows = if panel {
            ACTIONS.len()
        } else {
            count.saturating_sub(self.offset).min(PAGE)
        };
        if rows == 0 {
            list = list.child(
                div()
                    .h(px(ROW))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.))
                    .text_color(muted)
                    .child("没有匹配的应用"),
            );
        }
        for slot in 0..rows {
            let index = if panel { slot } else { self.offset + slot };
            let selected = self.session.panel().unwrap_or(self.session.cursor()) == index;
            let mut row = div()
                .id(("row", slot))
                .flex()
                .items_center()
                .gap(px(13.))
                .h(px(ROW))
                .px(px(12.))
                .cursor_pointer()
                .rounded(px(11.))
                .when(selected, |d| d.bg(tint))
                .when(!selected, |d| d.hover(|s| s.bg(line)))
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.session.select(index);
                    this.run(None, w, cx);
                }));
            if panel {
                let (title, key) = match ACTIONS.get(slot).expect("panel row within action count") {
                    Action::Open => ("模拟启动", "Enter"),
                    Action::Favorite => (
                        if current.is_some_and(|(_, f)| f) {
                            "取消收藏"
                        } else {
                            "收藏"
                        },
                        "Ctrl F",
                    ),
                    Action::Hide => ("隐藏", "Ctrl H"),
                };
                row = row
                    .child(div().flex_1().child(title))
                    .child(cap(key.into()));
            } else if let Some((entry, favorite)) = self.session.entry(index) {
                row = row
                    .child(
                        div()
                            .size(px(30.))
                            .rounded(px(9.))
                            .bg(rgb(entry.color))
                            .border_1()
                            .border_color(rgba(0xffffff32))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(0xffffff))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .child(entry.mark),
                    )
                    .child(div().flex_1().child(entry.name))
                    .when(favorite, |d| d.child(div().text_color(accent).child("★")))
                    .when(self.ctrl, |d| d.child(cap((slot + 1).to_string())))
                    .when(!self.ctrl && selected, |d| {
                        d.child(
                            div()
                                .text_color(accent)
                                .text_size(px(12.))
                                .child("模拟启动 ↵"),
                        )
                    });
            }
            list = list.child(row);
        }
        let status = if panel {
            current.map(|(e, _)| e.name.to_owned()).unwrap_or_default()
        } else {
            self.notice
                .clone()
                .unwrap_or_else(|| format!("Moe  {}  ·  模拟数据", self.context.version))
        };
        let bar = div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(FOOTER))
            .px(px(21.))
            .text_color(muted)
            .text_size(px(12.))
            .child(status)
            .child(if panel {
                "↑ ↓  选择操作".to_string()
            } else if count > 0 {
                format!(
                    "{} / {}    ·    操作  Ctrl K",
                    self.session.cursor() + 1,
                    count
                )
            } else {
                "Esc  收起".into()
            });
        shell = shell.child(list).child(bar);
        shell
    }
}
