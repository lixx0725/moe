//! 单层搜索窗。结果、操作共用同一套行距和高亮，提示只在需要时出现。
use super::*;
use gpui::prelude::FluentBuilder;
use icon::symbol;

impl Render for Launcher {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let reduce = cx.reduce_motion();
        let mut active = false;
        let motion = &mut self.motion;
        let height = motion.height.frame(now, reduce, &mut active).round();
        let highlight = motion.cursor.frame(now, reduce, &mut active);
        let reveal = motion.reveal.frame(now, reduce, &mut active);
        let intro = motion.intro.frame(now, reduce, &mut active);
        if active {
            w.request_animation_frame();
        }
        if height != motion.requested {
            motion.requested = height;
            w.resize(size(px(WIDTH), px(height)));
        }
        // 原生 resize 可能异步完成，裁切以实际的 HWND 尺寸为准。
        #[cfg(windows)]
        if let Err(error) = self.corners.apply(w, RADIUS * w.scale_factor()) {
            tracing::warn!(%error,"Failed to clip window corners");
        }

        let dark = self.dark;
        let (top, bottom, ink, muted, edge, selection, hover) = if dark {
            (
                0x2b2d34ed, 0x1f2127ef, 0xf1f2f5, 0xb0b4bd, 0xffffff24, 0xffffff18, 0xffffff0b,
            )
        } else {
            (
                0xffffffed, 0xf7f8fae6, 0x26292f, 0x70747c, 0x262a331c, 0x343f5611, 0x343f5609,
            )
        };
        // Windows 无背景模糊时保持面板实色，防止背后文字透过输入框。
        #[cfg(windows)]
        let (top, bottom) = (top | 0xff, bottom | 0xff);
        let surface = linear_gradient(
            150.,
            linear_color_stop(rgba(top), 0.),
            linear_color_stop(rgba(bottom), 1.),
        );
        let panel = self.session.panel().is_some();
        let current = self.session.entry(self.session.cursor());
        let count = self.session.len_results();
        let expanded = self.session.expanded();
        let status = div()
            .id("weather-clock")
            .flex_none()
            .flex()
            .items_center()
            .rounded(px(8.))
            .h(px(30.))
            .px(px(6.))
            .text_size(px(13.))
            .text_color(rgb(muted))
            .child(clock::status(dark, intro))
            .tooltip(move |w, cx| {
                gpui_component::tooltip::Tooltip::new(if count > 0 {
                    "模拟天气 · 点击切换操作面板"
                } else {
                    "模拟天气 · 本地时间"
                })
                .build(w, cx)
            })
            .when(count > 0, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(rgba(hover)))
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.session.toggle_panel();
                        this.focus(w, cx);
                        this.sync(w, cx);
                    }))
            });
        let mut header = div()
            .flex()
            .flex_none()
            .h(px(HEADER - 2.))
            .items_center()
            .pl(px(17.))
            .pr(px(18.))
            .gap(px(10.))
            .opacity(0.35 + 0.65 * intro)
            .child(
                div()
                    .id("drag")
                    .cursor_move()
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(muted))
                    .child(symbol("search", 22.).text_color(rgb(muted)))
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
                        // Input::h 仅影响多行文本。单行裁切范围跟随行高，
                        // 给 Maple Mono 的 g、p、y 等下伸笔画预留垂直空间。
                        .min_h(px(42.))
                        .py_0()
                        .line_height(px(32.))
                        .text_size(px(19.))
                        .text_color(rgb(ink)),
                ),
            );
        // 临时反馈和操作对象复用同一处位置，空闲时无需常驻状态栏。
        let note = if panel {
            current.map(|(e, _)| e.name.to_owned())
        } else {
            self.notice.clone()
        };
        if let Some(text) = note {
            header = header.child(div().text_size(px(12.)).text_color(rgb(muted)).child(text));
        }
        let mut shell = div()
            .id("launcher")
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(rgba(edge))
            .bg(surface)
            .text_color(rgb(ink))
            .text_size(px(14.))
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
            .child(header.child(status));
        if !expanded {
            return shell;
        }

        let mut list = div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .mx(px(8.))
            .opacity(reveal)
            .mt(px((1. - reveal) * 5.));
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
                    .text_size(px(13.))
                    .text_color(rgb(muted))
                    .child("没有匹配的应用"),
            );
        } else {
            list = list.child(
                div()
                    .absolute()
                    .top(px(highlight))
                    .left_0()
                    .right_0()
                    .h(px(ROW))
                    .rounded(px(12.))
                    .bg(rgba(selection)),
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
                .px(px(13.))
                .cursor_pointer()
                .rounded(px(12.))
                .when(!selected, |d| d.hover(|s| s.bg(rgba(hover))))
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.session.select(index);
                    this.run(None, w, cx);
                }));
            if panel {
                let (icon, title, key) =
                    match ACTIONS.get(slot).expect("panel row within action count") {
                        Action::Open => ("open", "模拟启动", "↵"),
                        Action::Favorite => (
                            "star",
                            if current.is_some_and(|(_, f)| f) {
                                "取消收藏"
                            } else {
                                "收藏"
                            },
                            "Ctrl F",
                        ),
                        Action::Hide => ("hide", "隐藏", "Ctrl H"),
                    };
                row = row
                    .child(
                        div()
                            .flex()
                            .size(px(24.))
                            .items_center()
                            .justify_center()
                            .text_color(rgb(muted))
                            .child(symbol(icon, 18.).text_color(rgb(muted))),
                    )
                    .child(div().flex_1().child(title))
                    .child(div().text_color(rgb(muted)).text_size(px(12.)).child(key));
            } else if let Some((entry, favorite)) = self.session.entry(index) {
                let mut accent: Hsla = rgb(entry.color).into();
                if dark {
                    accent.l = accent.l.max(0.72);
                }
                row = row
                    .child(
                        div()
                            .size(px(26.))
                            .rounded(px(8.))
                            .bg(accent.opacity(if dark { 0.14 } else { 0.09 }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(accent)
                            .child(symbol(entry.mark, 18.).text_color(accent)),
                    )
                    .child(div().flex_1().child(entry.name))
                    .when(favorite, |d| {
                        d.child(
                            div()
                                .text_color(rgb(muted))
                                .child(symbol("star", 15.).text_color(rgb(muted))),
                        )
                    })
                    .when(self.ctrl, |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(muted))
                                .child((slot + 1).to_string()),
                        )
                    })
                    .when(!self.ctrl && selected, |d| {
                        d.child(
                            div()
                                .text_color(rgb(muted))
                                .child(symbol("enter", 16.).text_color(rgb(muted))),
                        )
                    });
            }
            list = list.child(row);
        }
        shell = shell.child(list);
        shell
    }
}
