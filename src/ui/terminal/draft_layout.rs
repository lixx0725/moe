//! 将草稿排到提示符后的终端格子，不改动实际 PTY 网格。

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// 草稿相对原生网格的行列位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Position {
    /// 从原生视口顶端起算的逻辑行，可延伸到视口以外。
    pub(super) row: usize,
    /// 从行首起算的终端列。
    pub(super) column: usize,
}

impl Position {
    /// 已填满一行时，下一个插入点位于下一行。
    fn wrap(&mut self, columns: usize) {
        if self.column == columns {
            self.row += 1;
            self.column = 0;
        }
    }
}

/// 在同一行连续绘制的草稿字符。
pub(super) struct DraftSpan {
    /// 含有字符的单元格起点。
    pub(super) at: Position,
    /// 草稿文本或输入法组合文本。
    pub(super) text: String,
    /// 占用的终端列数。
    pub(super) width: usize,
    /// 是否按单列字符固定间距绘制。
    pub(super) fixed_width: bool,
    /// 是否仍由输入法持有。
    pub(super) composing: bool,
}

/// 草稿及输入法在终端网格上的投影。
pub(super) struct DraftLayout {
    /// 草稿的绘制内容，不含 PTY 提示符。
    pub(super) spans: Vec<DraftSpan>,
    /// Moe 光标的位置。
    pub(super) caret: Position,
    /// 草稿占用的最后一行。
    pub(super) end_row: usize,
}

impl DraftLayout {
    /// 起点使用 Shell 提示符完成后留下的光标位置。
    pub(super) fn new(
        mut at: Position,
        columns: usize,
        text: &str,
        cursor: usize,
        marked: &str,
    ) -> Self {
        at.wrap(columns);
        let mut spans = Vec::new();
        let (before, after) = text.split_at(cursor);
        append(&mut spans, &mut at, columns, before, false);
        let mut caret = at;
        caret.wrap(columns);
        append(&mut spans, &mut at, columns, marked, true);
        append(&mut spans, &mut at, columns, after, false);
        Self {
            spans,
            caret,
            end_row: at.row.max(caret.row),
        }
    }

    /// 容纳草稿续行时只移动视图，超长草稿优先保持光标可见。
    pub(super) fn viewport_top(&self, rows: usize) -> usize {
        self.end_row.saturating_sub(rows - 1).min(self.caret.row)
    }
}

/// 追加一段编辑或组合文本，按终端列处理宽字、组合字和制表符。
fn append(
    spans: &mut Vec<DraftSpan>,
    at: &mut Position,
    columns: usize,
    text: &str,
    composing: bool,
) {
    for grapheme in text.graphemes(true) {
        if matches!(grapheme, "\n" | "\r" | "\r\n") {
            at.row += 1;
            at.column = 0;
            continue;
        }
        at.wrap(columns);
        if grapheme == "\t" {
            at.column += (4 - at.column % 4).min(columns - at.column);
            continue;
        }
        let width = grapheme.width().clamp(1, columns);
        if width > columns - at.column {
            at.row += 1;
            at.column = 0;
        }
        let fixed_width = width == 1 && grapheme.chars().count() == 1;
        if fixed_width
            && let Some(last) = spans.last_mut()
            && last.fixed_width
            && last.composing == composing
            && last.at.row == at.row
            && last.at.column + last.width == at.column
        {
            last.text.push_str(grapheme);
            last.width += width;
        } else {
            spans.push(DraftSpan {
                at: *at,
                text: grapheme.to_owned(),
                width,
                fixed_width,
                composing,
            });
        }
        at.column += width;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_continues_from_the_prompt_and_keeps_blank_rows() {
        let at = Position { row: 3, column: 4 };
        let text = "你\n\nā";
        let layout = DraftLayout::new(at, 8, text, text.len(), "");
        assert_eq!(layout.spans[0].at, at);
        assert_eq!(layout.spans[1].at, Position { row: 5, column: 0 });
        assert_eq!(layout.caret, Position { row: 5, column: 1 });
        assert_eq!(layout.viewport_top(4), 2);
    }

    #[test]
    fn wide_text_and_composition_wrap_without_moving_the_edit_cursor() {
        let at = Position { row: 0, column: 4 };
        let layout = DraftLayout::new(at, 5, "a\nxyz\n12", 1, "汉");
        assert_eq!(layout.caret, Position { row: 1, column: 0 });
        assert_eq!(layout.spans[1].at, layout.caret);
        assert!(layout.spans[1].composing);
        assert_eq!(layout.viewport_top(1), 1);
        let full = DraftLayout::new(at, 5, "a\n", 2, "");
        assert_eq!(full.caret, Position { row: 1, column: 0 });
    }
}
