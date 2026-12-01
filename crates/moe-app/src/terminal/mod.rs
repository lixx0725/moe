//! 维护终端网格、协议输入和调色板。

pub(crate) mod input;
pub(crate) mod mouse;
pub(crate) mod palette;
mod prompt;

pub(crate) use prompt::PromptAnchor;

use alacritty_terminal::{
    event::{EventListener, WindowSize},
    grid::{Dimensions, Scroll},
    index::{Column, Point, Side},
    selection::{Selection, SelectionType},
    sync::FairMutex,
    term::{Config, Term, test::TermSize, viewport_to_point},
};
use std::sync::Arc;

/// 修改共享网格选区。坐标是当前视口内从零开始的网格行列。
pub(crate) enum SelectionChange {
    /// 替换选区并记录拖拽起点。
    Begin(mouse::CellPoint, Side),
    /// 使用当前视口中的新终点延伸选区。
    Extend(mouse::CellPoint, Side),
    /// 清除当前选区。
    Clear,
}

/// 供 PTY 写入和界面读取的共享屏幕。
pub(crate) struct Screen<L> {
    /// Alacritty 网格、光标、滚动位置和模式。
    inner: Arc<FairMutex<Term<L>>>,
}
impl<L: EventListener> Screen<L> {
    /// 创建默认配置的屏幕。
    pub(crate) fn new(size: WindowSize, events: L) -> Self {
        let grid = TermSize::new(usize::from(size.num_cols), usize::from(size.num_lines));
        Self {
            inner: Arc::new(FairMutex::new(Term::new(Config::default(), &grid, events))),
        }
    }

    /// 将同一个网格交给 PTY 循环。
    pub(crate) fn share(&self) -> Arc<FairMutex<Term<L>>> {
        self.inner.clone()
    }

    /// 从网格读取数据，闭包返回后释放锁。
    pub(crate) fn read<R>(&self, read: impl FnOnce(&Term<L>) -> R) -> R {
        read(&self.inner.lock())
    }

    /// 移动当前会话的历史视口。
    pub(crate) fn scroll(&self, lines: i32) {
        self.inner.lock().scroll_display(Scroll::Delta(lines));
    }

    /// 在同一把锁内转换历史坐标和更新选区，避免 PTY 输出改变视口。
    pub(crate) fn change_selection(&self, change: SelectionChange) -> bool {
        let mut term = self.inner.lock();
        let (cell, side) = match change {
            SelectionChange::Begin(cell, side) | SelectionChange::Extend(cell, side) => {
                (cell, side)
            }
            SelectionChange::Clear => return term.selection.take().is_some(),
        };
        let grid = term.grid();
        let row = usize::from(cell.row).min(grid.screen_lines() - 1);
        let column = usize::from(cell.column).min(grid.columns() - 1);
        let point = viewport_to_point(grid.display_offset(), Point::new(row, Column(column)));
        if matches!(change, SelectionChange::Begin(..)) {
            term.selection = Some(Selection::new(SelectionType::Simple, point, side));
            true
        } else if let Some(selection) = &mut term.selection {
            selection.update(point, side);
            true
        } else {
            false
        }
    }

    /// 保持尺寸入队和网格更新的顺序。
    pub(crate) fn resize(&self, size: WindowSize, send: impl FnOnce() -> bool) -> bool {
        let mut grid = self.inner.lock();
        if !send() {
            return false;
        }
        grid.resize(TermSize::new(
            usize::from(size.num_cols),
            usize::from(size.num_lines),
        ));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::{event::VoidListener, vte::ansi::Handler};

    #[test]
    fn selection_copies_wide_characters_across_a_soft_wrap() {
        let screen = Screen::new(
            WindowSize {
                num_cols: 4,
                num_lines: 2,
                cell_width: 8,
                cell_height: 19,
            },
            VoidListener,
        );
        {
            let mut term = screen.inner.lock();
            for ch in "A你BC".chars() {
                term.input(ch);
            }
        }
        let first = mouse::CellPoint { row: 0, column: 0 };
        let last = mouse::CellPoint { row: 1, column: 0 };
        assert!(screen.change_selection(SelectionChange::Begin(first, Side::Left)));
        assert!(screen.read(|term| term.selection_to_string().is_none()));
        assert!(screen.change_selection(SelectionChange::Extend(last, Side::Right)));
        assert_eq!(
            screen.read(|term| term.selection_to_string()).as_deref(),
            Some("A你BC"),
        );
        assert!(screen.change_selection(SelectionChange::Clear));
        assert!(screen.read(|term| term.selection_to_string().is_none()));
    }
}
