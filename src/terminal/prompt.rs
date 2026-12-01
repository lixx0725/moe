//! 跟踪同一 PTY 流中就绪的提示符输入位置。

use alacritty_terminal::{
    grid::{Dimensions, Grid},
    index::{Column, Line, Point},
    term::cell::{Cell, Flags},
};
use std::{cell::Cell as Cached, sync::Arc};

/// 跟随网格内容滚动与重排的输入位置。对应单元格被覆盖时锚点失效。
pub(crate) struct PromptAnchor {
    /// 存在期间保持网格里的标记有效。
    marker: Arc<()>,
    /// 最近成功定位的单元格，从当前屏幕顶端起算。
    last_cell: Cached<Point>,
    /// 提示符刚好填满行时，输入位于标记后的列。
    advance: usize,
}

impl PromptAnchor {
    /// 在 PTY 解析器处理完提示符的一刻记录位置，保留延迟换行。
    pub(crate) fn capture(grid: &mut Grid<Cell>) -> Self {
        let mut cell = grid.cursor.point;
        let mut advance = usize::from(grid.cursor.input_needs_wrap);
        if advance > 0 && grid[cell].flags.contains(Flags::WIDE_CHAR_SPACER) {
            cell.column -= 1;
            advance = 2;
        }
        let marker = Arc::new(());
        grid[cell].mark(&marker);
        Self {
            marker,
            last_cell: Cached::new(cell),
            advance,
        }
    }

    /// 返回当前屏幕上的位置，列等于网格宽度表示在下一行开始输入。
    pub(crate) fn locate(&self, grid: &Grid<Cell>) -> Option<Point> {
        let last = self.last_cell.get();
        let cell = if (0..grid.screen_lines() as i32).contains(&last.line.0)
            && last.column.0 < grid.columns()
            && grid[last].has_marker(&self.marker)
        {
            last
        } else {
            let updated = (0..grid.screen_lines() as i32).find_map(|row| {
                (0..grid.columns())
                    .map(|column| Point::new(Line(row), Column(column)))
                    .find(|point| grid[*point].has_marker(&self.marker))
            })?;
            self.last_cell.set(updated);
            updated
        };
        Some(Point::new(cell.line, cell.column + self.advance))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::{
        event::VoidListener,
        term::{Config, Term, test::TermSize},
        vte::ansi::{Handler, Processor},
    };

    #[test]
    fn anchor_moves_with_reflow_and_scroll_then_disappears_on_overwrite() {
        let mut terminal = Term::new(Config::default(), &TermSize::new(12, 4), VoidListener);
        let mut parser: Processor = Processor::new();
        parser.advance(&mut terminal, b"first\r\nsecond\r\nlong-prompt ");
        let anchor = PromptAnchor::capture(terminal.grid_mut());
        assert_eq!(
            anchor.locate(terminal.grid()),
            Some(Point::new(Line(2), Column(12)))
        );

        terminal.resize(TermSize::new(8, 4));
        let point = anchor.locate(terminal.grid()).expect("重排保留锚点");
        assert_eq!(point.column, Column(4));

        terminal.goto(3, 0);
        terminal.linefeed();
        let moved = anchor.locate(terminal.grid()).expect("滚动保留锚点");
        assert_eq!(moved, Point::new(point.line - 1, point.column));

        terminal.goto(moved.line.0, moved.column.0 - 1);
        terminal.input('X');
        assert_eq!(anchor.locate(terminal.grid()), None);
    }
}
