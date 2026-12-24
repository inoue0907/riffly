//! One piece of text laid out in rows: a paragraph, or one cell of a table.
//!
//! GPUI's text system shapes and wraps the lines. This keeps the table of
//! rows on top of it that a caret needs: which characters each row holds,
//! and where a point or an offset is.

use std::ops::Range;

use gpui_kit::{
    App, Bounds, FontWeight, Font, FontStyle, Hsla, Pixels, Point, SharedString, StrikethroughStyle,
    TextAlign, TextRun, UnderlineStyle, Window, WrappedLine, point, px, size,
};

use crate::editor::block::{Block, types};
use crate::editor::mark::{MarkKind, MarkList};
use crate::editor::theme::EditorTheme;

/// The mark an empty line shows when it is inside a selection.
pub(super) const SLIVER: Pixels = px(4.);

/// How the plain text of a block looks, before its marks.
#[derive(Clone, Debug)]
pub(super) struct Look {
    pub font: Font,
    pub size: Pixels,
    pub line_height: Pixels,
    pub color: Hsla,
    /// A ticked to-do: struck through, at half opacity.
    pub done: bool,
}

impl Look {
    pub fn of(block: &Block, header_cell: bool, theme: &EditorTheme) -> Self {
        let (rems, height, weight) = match block.ty.as_ref() {
            types::HEADING => {
                let (rems, weight) = match block.attrs.level {
                    0 | 1 => (1.5, FontWeight::BOLD),
                    2 => (1.25, FontWeight::BOLD),
                    3 => (1.125, FontWeight::SEMIBOLD),
                    _ => (1., FontWeight::SEMIBOLD),
                };
                (rems, 1.3, weight)
            }
            types::CODE_BLOCK => (0.875, 1.5, FontWeight::NORMAL),
            types::TABLE if header_cell => (0.9375, 1.5, FontWeight::SEMIBOLD),
            types::TABLE => (0.9375, 1.5, FontWeight::NORMAL),
            _ => (1., 1.6, FontWeight::NORMAL),
        };
        let family = if block.is(types::CODE_BLOCK) { &theme.mono_font } else { &theme.font };
        let size = theme.rems(rems);
        Self {
            font: Font { weight, ..gpui_kit::font(family.clone()) },
            size,
            line_height: (size * height).round(),
            color: theme.text,
            done: block.is(types::TASK_LIST) && block.attrs.checked,
        }
    }

    pub fn run(&self, len: usize) -> TextRun {
        TextRun {
            len,
            font: self.font.clone(),
            color: self.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }
}

/// Superscript and subscript. The full-size letters keep the space, so the
/// caret needs no special case, and small ones are painted in it.
#[derive(Clone, Debug)]
struct Small {
    range: Range<usize>,
    raised: bool,
    run: TextRun,
}

#[derive(Clone, Debug)]
struct Row {
    start: usize,
    /// Where the next row starts, or the line break ending this one.
    end: usize,
    line: usize,
    /// Where the row begins in its line, had the line not been wrapped.
    left: Pixels,
    wrapped: bool,
}

pub(super) struct TextLayout {
    text: SharedString,
    lines: Vec<(usize, WrappedLine)>,
    rows: Vec<Row>,
    small: Vec<Small>,
    size: Pixels,
    pub line_height: Pixels,
    width: Pixels,
}

/// The runs of a text with marks, and the parts to paint small.
fn marked_runs(marks: &MarkList, len: usize, look: &Look, theme: &EditorTheme) -> (Vec<TextRun>, Vec<Small>) {
    let mut runs = Vec::new();
    let mut small = Vec::new();
    for (range, kinds) in marks.runs(len) {
        let mut run = look.run(range.len());
        let mut raised = None;
        let line = |color| UnderlineStyle { thickness: px(1.), color: Some(color), wavy: false };
        for kind in &kinds {
            match kind {
                MarkKind::Bold => run.font.weight = FontWeight::BOLD,
                MarkKind::Italic => run.font.style = FontStyle::Italic,
                MarkKind::Code => {
                    run.font.family = theme.mono_font.clone();
                    run.color = theme.code_text;
                }
                MarkKind::Strike => {
                    run.strikethrough =
                        Some(StrikethroughStyle { thickness: px(1.), color: None })
                }
                MarkKind::Underline => run.underline = Some(line(look.color)),
                MarkKind::Mention(_) => run.color = theme.accent,
                MarkKind::Superscript => raised = Some(true),
                MarkKind::Subscript => raised = Some(false),
                _ => {}
            }
        }
        // After the rest: a link in inline code is still seen to be a link,
        // and a colour somebody picked wins over both.
        for kind in &kinds {
            match kind {
                MarkKind::Link(_) => {
                    run.color = theme.link;
                    run.underline = Some(line(theme.link));
                }
                MarkKind::Comment(_) => run.underline = Some(line(theme.comment_line)),
                _ => {}
            }
        }
        for kind in &kinds {
            if let MarkKind::TextColor(color) = kind {
                run.color = theme.text_color(*color);
            }
        }
        if look.done {
            run.color = run.color.opacity(0.5);
            run.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: None });
        }
        if let Some(raised) = raised {
            small.push(Small { range, raised, run: run.clone() });
            run.color = run.color.opacity(0.);
            run.underline = None;
            run.strikethrough = None;
        }
        runs.push(run);
    }
    (runs, small)
}

/// Underlines what the input method has not committed yet.
fn underline(runs: Vec<TextRun>, composed: &Range<usize>) -> Vec<TextRun> {
    let mut at = 0;
    let mut out = Vec::with_capacity(runs.len() + 2);
    for run in runs {
        let end = at + run.len;
        for (from, to, inside) in [
            (at, end.min(composed.start), false),
            (at.max(composed.start), end.min(composed.end), true),
            (at.max(composed.end), end, false),
        ] {
            if from < to {
                let mut part = TextRun { len: to - from, ..run.clone() };
                if inside {
                    part.underline = Some(UnderlineStyle {
                        thickness: px(1.),
                        color: Some(part.color),
                        wavy: false,
                    });
                }
                out.push(part);
            }
        }
        at = end;
    }
    out
}

impl TextLayout {
    pub fn new(
        text: SharedString,
        runs: Vec<TextRun>,
        composed: Option<Range<usize>>,
        look: &Look,
        width: Pixels,
        window: &Window,
    ) -> Self {
        Self::shape(text, runs, Vec::new(), composed, look, width, window)
    }

    pub fn marked(
        text: SharedString,
        marks: &MarkList,
        composed: Option<Range<usize>>,
        look: &Look,
        theme: &EditorTheme,
        width: Pixels,
        window: &Window,
    ) -> Self {
        let (runs, small) = marked_runs(marks, text.len(), look, theme);
        Self::shape(text, runs, small, composed, look, width, window)
    }

    fn shape(
        text: SharedString,
        mut runs: Vec<TextRun>,
        small: Vec<Small>,
        composed: Option<Range<usize>>,
        look: &Look,
        width: Pixels,
        window: &Window,
    ) -> Self {
        let width = width.max(px(1.));
        if let Some(composed) = &composed {
            runs = underline(runs, composed);
        }
        let shaped = if text.is_empty() {
            Default::default()
        } else {
            window
                .text_system()
                .shape_text(text.clone(), look.size, &runs, Some(width), None)
                .unwrap_or_default()
        };
        let mut lines = Vec::with_capacity(shaped.len());
        let mut rows = Vec::with_capacity(shaped.len().max(1));
        let mut start = 0;
        for (ix, line) in shaped.into_iter().enumerate() {
            let end = start + line.len();
            let mut from = start;
            let mut left = Pixels::ZERO;
            for boundary in line.wrap_boundaries() {
                let glyph = &line.runs()[boundary.run_ix].glyphs[boundary.glyph_ix];
                let next = start + glyph.index;
                rows.push(Row { start: from, end: next, line: ix, left, wrapped: true });
                from = next;
                left = glyph.position.x;
            }
            rows.push(Row { start: from, end, line: ix, left, wrapped: false });
            lines.push((start, line));
            start = end + 1;
        }
        // Nothing to shape, but still a row for the caret.
        if rows.is_empty() {
            rows.push(Row { start: 0, end: 0, line: 0, left: Pixels::ZERO, wrapped: false });
        }
        Self { text, lines, rows, small, size: look.size, line_height: look.line_height, width }
    }

    pub fn height(&self) -> Pixels {
        self.line_height * self.rows.len() as f32
    }

    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    pub fn text(&self) -> &SharedString {
        &self.text
    }

    /// Which row a caret is in. Where a line wraps, the place between two
    /// rows is the start of the lower one, except after End or a click at
    /// the end of the upper one (`upstream`).
    pub fn row_of(&self, offset: usize, upstream: bool) -> usize {
        let after = self.rows.partition_point(|row| row.start <= offset).max(1) - 1;
        let row = &self.rows[after];
        if upstream && after > 0 && row.start == offset && self.rows[after - 1].wrapped {
            after - 1
        } else {
            after
        }
    }

    pub fn row_range(&self, row: usize) -> Range<usize> {
        let row = &self.rows[row.min(self.rows.len() - 1)];
        row.start..row.end
    }

    pub fn row_is_wrapped(&self, row: usize) -> bool {
        self.rows.get(row).is_some_and(|row| row.wrapped)
    }

    fn x_in(&self, row: &Row, offset: usize) -> Pixels {
        let Some((start, line)) = self.lines.get(row.line) else {
            return Pixels::ZERO;
        };
        let inside = offset.clamp(row.start, row.end) - start;
        line.unwrapped_layout.x_for_index(inside) - row.left
    }

    /// The top of the caret, from the layout's own corner. Spaces typed past
    /// the end of a row hang out of the column; the caret stays in it.
    pub fn caret(&self, offset: usize, upstream: bool) -> Point<Pixels> {
        let row = self.row_of(offset, upstream);
        let x = self.x_in(&self.rows[row], offset).min(self.width);
        point(x, self.line_height * row as f32)
    }

    /// The offset nearest to `x` in a row, and whether it is the end of a
    /// row that wraps.
    pub fn offset_in_row(&self, row: usize, x: Pixels) -> (usize, bool) {
        let row = &self.rows[row.min(self.rows.len() - 1)];
        let Some((start, line)) = self.lines.get(row.line) else {
            return (0, false);
        };
        let found = start + line.unwrapped_layout.closest_index_for_x(x.max(Pixels::ZERO) + row.left);
        let offset = found.clamp(row.start, row.end);
        (offset, row.wrapped && offset == row.end)
    }

    pub fn offset_at(&self, at: Point<Pixels>) -> (usize, bool) {
        let row = (at.y / self.line_height).max(0.) as usize;
        self.offset_in_row(row, at.x)
    }

    /// The boxes behind a range, a row each. With `breaks`, a line break
    /// inside the range shows as a sliver, and so does an empty range.
    pub fn boxes(&self, range: &Range<usize>, breaks: bool) -> Vec<Bounds<Pixels>> {
        let mut boxes = Vec::new();
        let first = self.row_of(range.start, false);
        for (ix, row) in self.rows.iter().enumerate().skip(first) {
            if row.start > range.end || (row.start == range.end && !range.is_empty()) {
                break;
            }
            let left = self.x_in(row, range.start.max(row.start));
            let mut right = self.x_in(row, range.end.min(row.end)).min(self.width.max(left));
            let past_break = !row.wrapped && range.end > row.end;
            if breaks && (past_break || range.is_empty()) {
                right = right.max(left + SLIVER);
            }
            if right > left {
                boxes.push(Bounds::new(
                    point(left, self.line_height * ix as f32),
                    size(right - left, self.line_height),
                ));
            }
        }
        boxes
    }

    pub fn paint(&self, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        // A code block can be thousands of lines long.
        let seen = window.content_mask().bounds;
        let mut row = 0;
        for (ix, (_, line)) in self.lines.iter().enumerate() {
            let rows = self.rows[row..].iter().take_while(|row| row.line == ix).count();
            let top = origin.y + self.line_height * row as f32;
            let bottom = top + self.line_height * rows as f32;
            row += rows;
            if bottom < seen.top() {
                continue;
            }
            if top > seen.bottom() {
                break;
            }
            let at = point(origin.x, top);
            let _ = line.paint(at, self.line_height, TextAlign::Left, None, window, cx);
        }
        for small in &self.small {
            self.paint_small(small, origin, window, cx);
        }
    }

    fn paint_small(&self, small: &Small, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let shift = self.size * if small.raised { -0.35 } else { 0.2 };
        for (ix, row) in self.rows.iter().enumerate() {
            let from = small.range.start.max(row.start);
            let to = small.range.end.min(row.end);
            if from >= to {
                continue;
            }
            let run = TextRun { len: to - from, ..small.run.clone() };
            let text = SharedString::from(self.text[from..to].to_owned());
            let line = window.text_system().shape_line(text, self.size * 0.7, &[run], None);
            let at = point(
                origin.x + self.x_in(row, from),
                origin.y + self.line_height * ix as f32 + shift,
            );
            let _ = line.paint(at, self.line_height, TextAlign::Left, None, window, cx);
        }
    }
}
