//! 将网格数据转成 GPUI 绘制使用的字形和颜色。

use super::{
    TerminalView,
    draft_layout::{DraftLayout, Position},
};
use crate::{interaction::Scope, terminal::palette};
use alacritty_terminal::{
    event::WindowSize,
    term::{TermMode, cell::Flags, color::Colors},
    vte::ansi::{Color, CursorShape, NamedColor, Rgb},
};
use gpui::{
    Bounds, Context, DispatchPhase, ElementInputHandler, Font, FontWeight, Hsla, IntoElement,
    MouseMoveEvent, Pixels, Point, Size, TextAlign, TextRun, Window, canvas, div, fill, point,
    prelude::*, px, rgb, size,
};

impl TerminalView {
    /// 同步尺寸并读取一帧所需的绘制数据。
    fn capture(&mut self, bounds: Bounds<Pixels>, scale: f32) -> Vec<CellRun> {
        let aligned = |value: Pixels| px((f32::from(value) * scale).round() / scale);
        self.origin = point(aligned(bounds.origin.x), aligned(bounds.origin.y));
        self.pointer.bounds = bounds;
        let grid = self.grid_extent();
        let rows = grid.height as u16;
        self.session.fit(WindowSize {
            num_cols: grid.width as u16,
            num_lines: rows,
            cell_width: (f32::from(self.cell.width) * scale).round().clamp(1., 63.) as u16,
            cell_height: (f32::from(self.cell.height) * scale)
                .round()
                .clamp(1., 127.) as u16,
        });
        let draft = self
            .session
            .draft()
            .filter(|draft| !draft.accepts_terminal_input());
        let (cursor, runs, viewport_top, inserted) = self.session.read_screen(|term| {
            let content = term.renderable_content();
            let cursor = content.cursor;
            // 历史行以负数编号。将显示偏移加回网格坐标，得到视口从零开始的行。
            let offset = content.display_offset as i32;
            let rows = usize::from(rows);
            let cursor_color = resolve(Color::Named(NamedColor::Cursor), content.colors);
            // 只绘制已确认的提示符锚点，前台输出可独立移动 PTY 光标。
            let layout = draft
                .filter(|_| offset == 0 && !term.mode().contains(TermMode::ALT_SCREEN))
                .and_then(|draft| {
                    let point = draft.anchor()?.locate(term.grid())?;
                    let at = Position {
                        row: point.line.0 as usize,
                        column: point.column.0,
                    };
                    let (text, cursor) = draft.contents();
                    Some((
                        at.row,
                        DraftLayout::new(at, grid.width as usize, text, cursor, &self.marked),
                    ))
                });
            let viewport_top = layout
                .as_ref()
                .map_or(0, |(_, layout)| layout.viewport_top(rows));
            let inserted = layout.as_ref().map_or(0..0, |(first_row, layout)| {
                (first_row + 1)..(layout.end_row + 1)
            });
            let caret = if let Some((_, layout)) = &layout {
                Some(Caret {
                    row: layout.caret.row - viewport_top,
                    column: layout.caret.column,
                    shape: if draft.is_some_and(|draft| draft.editing()) {
                        CursorShape::Beam
                    } else {
                        CursorShape::Hidden
                    },
                    color: cursor_color,
                })
            } else if draft.is_none() {
                usize::try_from(cursor.point.line.0 + offset)
                    .ok()
                    .filter(|row| *row < rows)
                    .map(|row| Caret {
                        row,
                        column: cursor.point.column.0,
                        shape: cursor.shape,
                        color: cursor_color,
                    })
            } else {
                None
            };

            let mut runs: Vec<CellRun> = Vec::new();
            for entry in content.display_iter {
                let Ok(row) = usize::try_from(entry.point.line.0 + offset) else {
                    continue;
                };
                // 草稿续行占自己的行，原生后台输出在续行之后绘制。
                let row = row
                    + if row >= inserted.start {
                        inserted.len()
                    } else {
                        0
                    };
                let Some(row) = row.checked_sub(viewport_top).filter(|row| *row < rows) else {
                    continue;
                };
                let column = entry.point.column.0;
                let cell = entry.cell;
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    continue;
                }
                // 使用后端的宽字符边界判断，光标仍由 Moe 单独绘制。
                let selected = content.selection.is_some_and(|selection| {
                    selection.contains_cell(&entry, entry.point, CursorShape::Hidden)
                });
                let leading_spacer = cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER);
                if leading_spacer && !selected {
                    continue;
                }
                let mut fg = resolve(cell.fg, content.colors);
                let mut bg = resolve(cell.bg, content.colors);
                if cell.flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if selected {
                    fg = rgb(0xf5f8ff).into();
                    bg = rgb(0x335478).into();
                }
                let style = Style {
                    fg,
                    bg,
                    bold: cell.flags.contains(Flags::BOLD),
                };
                let wide = cell.flags.contains(Flags::WIDE_CHAR);
                let hidden = leading_spacer || cell.flags.contains(Flags::HIDDEN);
                let character = if hidden || cell.c == '\t' {
                    ' '
                } else {
                    cell.c
                };
                let marks = if hidden {
                    &[]
                } else {
                    cell.zerowidth().unwrap_or_default()
                };
                let width = if wide { 2 } else { 1 };
                // 独立绘制宽字和组合字，后续字符仍按终端列定位。
                let single = wide || !marks.is_empty();
                if !single
                    && let Some(previous) = runs.last_mut()
                    && previous.row == row
                    && previous.column + previous.width == column
                    && !previous.single
                    && previous.style == style
                {
                    previous.text.push(character);
                    previous.width += width;
                } else {
                    let mut text = character.to_string();
                    text.extend(marks.iter().copied());
                    runs.push(CellRun {
                        row,
                        column,
                        width,
                        text,
                        style,
                        single,
                    });
                }
            }
            if let Some((_, layout)) = layout {
                for span in layout.spans {
                    if let Some(row) = span
                        .at
                        .row
                        .checked_sub(viewport_top)
                        .filter(|row| *row < rows)
                    {
                        runs.push(CellRun {
                            row,
                            column: span.at.column,
                            width: span.width,
                            text: span.text,
                            style: Style {
                                fg: if span.composing {
                                    rgb(0xf7cf8b).into()
                                } else {
                                    resolve(Color::Named(NamedColor::Foreground), content.colors)
                                },
                                bg: resolve(Color::Named(NamedColor::Background), content.colors),
                                bold: false,
                            },
                            single: !span.fixed_width,
                        });
                    }
                }
            }
            (caret, runs, viewport_top, inserted)
        });
        self.cursor = cursor;
        self.draft_viewport_top = viewport_top;
        self.draft_rows = inserted;
        runs
    }
}

/// 连续单元格共用的绘制样式。
#[derive(Clone, Copy, PartialEq)]
struct Style {
    /// 前景色。
    fg: Hsla,
    /// 背景色。
    bg: Hsla,
    /// 是否使用粗体。
    bold: bool,
}

/// 当前光标的网格位置、形状与有效颜色。输入法使用同一份位置。
#[derive(Clone, Copy)]
pub(super) struct Caret {
    /// 可见网格行。
    pub(super) row: usize,
    /// 起始网格列。
    pub(super) column: usize,
    /// 终端协议指定的光标形状。
    shape: CursorShape,
    /// 有效绘制颜色。
    color: Hsla,
}

/// 样式一致的一段网格内容。
struct CellRun {
    /// 可见网格行。
    row: usize,
    /// 起始网格列。
    column: usize,
    /// 占用的网格列数。
    width: usize,
    /// 连续单元格的文字。
    text: String,
    /// 连续单元格的绘制样式。
    style: Style,
    /// 宽字符和组合字符单独整形。
    single: bool,
}

impl Render for TerminalView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let capture = cx.entity();
        let typing = capture.clone();
        let pointer = capture.downgrade();
        let focus = self.focus.clone();
        let cell = self.cell;
        let font_size = self.font_size;
        let font = self.font.clone();
        let background = display_color(palette::background());
        let mut keys = Scope::Terminal.key_context();
        if !self.marked.is_empty() {
            keys.add("composing");
        }
        if let Some(draft) = self.session.draft().filter(|draft| draft.editing()) {
            keys.add("draft_editing");
            if draft.multiline() {
                keys.add("draft_multiline");
            }
        }
        if self.session.read_screen(|term| {
            term.selection
                .as_ref()
                .is_some_and(|selection| selection.to_range(term).is_some())
        }) {
            keys.add("has_selection");
        }
        Self::bind_pointer(div().id("terminal"), cx)
            .track_focus(&self.focus)
            .key_context(keys)
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .p(px(8.))
            .bg(background)
            .on_action(cx.listener(Self::shortcut))
            .on_action(cx.listener(Self::draft_shortcut))
            .on_key_down(cx.listener(Self::key_down))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        capture.update(cx, |view, _| {
                            let runs = view.capture(bounds, window.scale_factor());
                            let inline_draft = view
                                .session
                                .draft()
                                .is_some_and(|draft| !draft.accepts_terminal_input());
                            let marked = if inline_draft {
                                String::new()
                            } else {
                                view.marked.clone()
                            };
                            (runs, view.origin, view.cursor, marked)
                        })
                    },
                    move |bounds, (runs, origin, cursor, marked), window, cx| {
                        let pointer = pointer.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if matches!(phase, DispatchPhase::Capture) {
                                let _ = pointer
                                    .update(cx, |view, cx| view.track_selection_drag(event, cx));
                            }
                        });
                        if focus.is_focused(window) {
                            window.handle_input(
                                &focus,
                                ElementInputHandler::new(bounds, typing.clone()),
                                cx,
                            );
                        }
                        let at = |row, column| {
                            origin + point(cell.width * column as f32, cell.height * row as f32)
                        };
                        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                            for run in runs {
                                let origin = at(run.row, run.column);
                                if run.style.bg != background {
                                    window.paint_quad(fill(
                                        Bounds::new(
                                            origin,
                                            size(cell.width * run.width as f32, cell.height),
                                        ),
                                        run.style.bg,
                                    ));
                                }
                                let mut font = font.clone();
                                if run.style.bold {
                                    font.weight = FontWeight::BOLD;
                                }
                                draw_text(
                                    run.text,
                                    origin,
                                    cell,
                                    font_size,
                                    font,
                                    run.style.fg,
                                    (!run.single).then_some(cell.width),
                                    window,
                                    cx,
                                );
                            }
                            if let Some(cursor) = cursor {
                                let origin = at(cursor.row, cursor.column);
                                if cursor.shape != CursorShape::Hidden {
                                    let (offset, extent) = match cursor.shape {
                                        CursorShape::Underline => (
                                            point(px(0.), cell.height - px(2.)),
                                            size(cell.width, px(2.)),
                                        ),
                                        _ => (Point::default(), size(px(2.), cell.height)),
                                    };
                                    window.paint_quad(fill(
                                        Bounds::new(origin + offset, extent),
                                        cursor.color,
                                    ));
                                }
                                if !marked.is_empty() {
                                    draw_text(
                                        marked,
                                        origin,
                                        cell,
                                        font_size,
                                        font,
                                        rgb(0xf7cf8b).into(),
                                        None,
                                        window,
                                        cx,
                                    );
                                }
                            }
                        });
                    },
                )
                .w_full()
                .flex_1()
                .min_h_0(),
            )
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_text(
    text: String,
    origin: Point<Pixels>,
    cell: Size<Pixels>,
    font_size: Pixels,
    font: Font,
    color: Hsla,
    width: Option<Pixels>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    if text.trim().is_empty() {
        return;
    }
    let run = TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text.into(), font_size, &[run], width);
    let _ = line.paint(origin, cell.height, TextAlign::Left, None, window, cx);
}

fn display_color(color: Rgb) -> Hsla {
    rgb(u32::from_be_bytes([0, color.r, color.g, color.b])).into()
}

fn resolve(color: Color, overrides: &Colors) -> Hsla {
    display_color(palette::resolve(color, overrides))
}
