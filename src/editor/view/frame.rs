//! Where every paragraph is.
//!
//! Only the paragraphs on screen are laid out in the frame that needs them.
//! The rest are given a likely height and are laid out a few milliseconds at
//! a time afterwards, so a document of thousands of paragraphs opens at once
//! and a keystroke lays out the one paragraph it changed. What is on screen
//! stays where it is while the heights above it settle.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{
    App, Bounds, Context, Pixels, Point, SharedString, TextRun, Window, point, px, size,
};

use super::layout::{Look, TextLayout};
use super::{Reveal, RifflyEditor};
use crate::editor::block::{Block, BlockId, types};
use crate::editor::highlight;
use crate::editor::page::{Cover, Position};
use crate::editor::theme::{ActiveEditorTheme, EditorTheme};

/// How long a frame may go on laying out paragraphs nobody sees yet.
const SPARE_TIME: Duration = Duration::from_millis(5);

/// Text being composed by an input method: shown in the paragraph, but not
/// part of the document until it is committed.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Composing {
    pub cell: Option<(usize, usize)>,
    pub offset: usize,
    pub text: SharedString,
}

struct Key {
    block: Arc<Block>,
    width: Pixels,
    theme: usize,
    composing: Option<Composing>,
}

pub(super) struct Cells {
    pub column: Pixels,
    /// The top of every row, and the bottom of the last.
    pub tops: Vec<Pixels>,
    pub texts: Vec<Vec<TextLayout>>,
    pub padding: Point<Pixels>,
}

impl Cells {
    pub fn width(&self) -> Pixels {
        self.column * self.texts.first().map_or(1, Vec::len)
    }

    pub fn cell_box(&self, (row, column): (usize, usize)) -> Bounds<Pixels> {
        Bounds::new(
            point(self.column * column, self.tops[row]),
            size(self.column, self.tops[row + 1] - self.tops[row]),
        )
    }

    fn text_corner(&self, (row, column): (usize, usize)) -> Point<Pixels> {
        point(self.column * column, self.tops[row]) + self.padding
    }

    fn cell_at(&self, at: Point<Pixels>) -> (usize, usize) {
        let rows = self.texts.len();
        let row = self.tops[1..].iter().position(|bottom| at.y < *bottom).unwrap_or(rows - 1);
        let columns = self.texts[row].len();
        let column = (at.x / self.column).floor().max(0.) as usize;
        (row, column.min(columns - 1))
    }
}

pub(super) enum Body {
    /// A text, and where its corner is from the corner of the block.
    Text(TextLayout, Point<Pixels>),
    Table(Cells),
    Object,
}

pub(super) struct Laid {
    key: Key,
    pub height: Pixels,
    pub body: Body,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Slot {
    pub ix: usize,
    pub id: BlockId,
    /// From the top of the page, not of the window.
    pub top: Pixels,
    pub height: Pixels,
}

/// What the last drawn frame looked like. Everything that turns a point into
/// a place, or a place into a point, reads this.
#[derive(Default)]
pub(super) struct Frame {
    pub bounds: Bounds<Pixels>,
    pub left: Pixels,
    pub width: Pixels,
    /// One step of nesting.
    pub indent: Pixels,
    pub slots: Vec<Slot>,
    pub height: Pixels,
}

/// The left edge of the block's box: only nesting moves it.
pub(super) fn indent_of(block: &Block, theme: &EditorTheme) -> Pixels {
    theme.rems(1.5) * block.indent as f32
}

/// Where the text starts, from the corner of the block.
pub(super) fn text_corner(block: &Block, theme: &EditorTheme) -> Point<Pixels> {
    let (left, top) = match block.ty.as_ref() {
        types::BULLET_LIST | types::ORDERED_LIST | types::TASK_LIST | types::TOGGLE => (1.5, 0.),
        types::BLOCKQUOTE => (1., 0.),
        types::CALLOUT => (2.75, 1.),
        types::CODE_BLOCK => (1., 1.),
        _ => (0., 0.),
    };
    point(indent_of(block, theme) + theme.rems(left), theme.rems(top))
}

fn text_width(block: &Block, width: Pixels, theme: &EditorTheme) -> Pixels {
    let right = if block.is(types::CALLOUT) || block.is(types::CODE_BLOCK) { 1. } else { 0. };
    (width - text_corner(block, theme).x - theme.rems(right)).max(theme.rems(2.))
}

/// The space above a block.
fn gap(above: Option<&Block>, block: &Block, theme: &EditorTheme) -> Pixels {
    let Some(above) = above else { return px(0.) };
    let object = |block: &Block| !block.has_text();
    let heading_size = |block: &Block| Look::of(block, false, theme).size;
    let mut gap = if above.is_list_item() && block.is_list_item() {
        theme.rems(0.125)
    } else if object(above) || object(block) {
        theme.rems(1.5)
    } else if above.is(types::HEADING) {
        heading_size(above) * 0.125
    } else {
        theme.rems(1.25)
    };
    if block.is(types::HEADING) {
        let times = match block.attrs.level {
            0 | 1 => 3.,
            2 => 2.5,
            _ => 2.,
        };
        gap = gap.max(heading_size(block) * times);
    }
    gap
}

/// A likely height for a block nobody has laid out yet.
fn estimate(block: &Block, width: Pixels, theme: &EditorTheme) -> Pixels {
    match block.ty.as_ref() {
        types::HORIZONTAL_RULE => theme.rems(0.5),
        types::IMAGE => theme.rems(if block.attrs.src.is_some() { 16. } else { 7.5 }),
        types::TABLE => theme.rems(2.4) * block.rows.len() as f32,
        _ => {
            let look = Look::of(block, false, theme);
            // Half an em for a Latin letter and one for three bytes of
            // Japanese come to much the same per byte.
            let per_row = (text_width(block, width, theme) / (look.size * 0.42)).max(1.);
            let rows: f32 = block
                .text
                .split('\n')
                .map(|line| (line.len() as f32 / per_row).ceil().max(1.))
                .sum();
            look.line_height * rows + text_corner(block, theme).y * 2.
        }
    }
}

fn code_runs(language: Option<&str>, text: &str, look: &Look, cx: &App) -> Vec<TextRun> {
    let mut runs = Vec::new();
    let mut done = 0;
    for (range, style) in highlight::colours(language, text, cx) {
        if range.start < done || range.end > text.len() || range.is_empty() {
            continue;
        }
        if range.start > done {
            runs.push(look.run(range.start - done));
        }
        let mut run = look.run(range.len());
        if let Some(color) = style.color {
            run.color = color;
        }
        if let Some(weight) = style.font_weight {
            run.font.weight = weight;
        }
        if let Some(slant) = style.font_style {
            run.font.style = slant;
        }
        done = range.end;
        runs.push(run);
    }
    if done < text.len() {
        runs.push(look.run(text.len() - done));
    }
    runs
}

fn lay_block(key: Key, object: Option<Pixels>, theme: &EditorTheme, window: &Window, cx: &App) -> Laid {
    let block = &key.block;
    let composing = key.composing.as_ref();
    let (height, body) = match block.ty.as_ref() {
        types::TABLE => {
            let columns = block.rows.first().map_or(1, Vec::len);
            let room = key.width - indent_of(block, theme);
            let column = (room / columns as f32).floor().max(theme.rems(7.5));
            let padding = point(theme.rems(0.625), theme.rems(0.5));
            let mut tops = vec![px(0.)];
            let mut texts = Vec::new();
            for (row, cells) in block.rows.iter().enumerate() {
                let look = Look::of(block, row == 0, theme);
                let texts_of_row: Vec<TextLayout> = cells
                    .iter()
                    .enumerate()
                    .map(|(ix, cell)| {
                        let mut text = cell.to_string();
                        let composed = composing.filter(|it| it.cell == Some((row, ix))).map(|it| {
                            text.insert_str(it.offset, &it.text);
                            it.offset..it.offset + it.text.len()
                        });
                        let runs = vec![look.run(text.len())];
                        TextLayout::new(text.into(), runs, composed, &look, column - padding.x * 2., window)
                    })
                    .collect();
                let tallest =
                    texts_of_row.iter().fold(look.line_height, |most, text| most.max(text.height()));
                tops.push(tops[row] + tallest + padding.y * 2.);
                texts.push(texts_of_row);
            }
            (tops[tops.len() - 1], Body::Table(Cells { column, tops, texts, padding }))
        }
        types::HORIZONTAL_RULE => (theme.rems(0.5), Body::Object),
        types::IMAGE => (object.unwrap_or_else(|| estimate(block, key.width, theme)), Body::Object),
        _ => {
            let look = Look::of(block, false, theme);
            let corner = text_corner(block, theme);
            let width = text_width(block, key.width, theme);
            let mut text = block.text.to_string();
            let mut marks = block.marks.clone();
            let composed = composing.map(|it| {
                text.insert_str(it.offset, &it.text);
                marks.splice(it.offset..it.offset, it.text.len());
                it.offset..it.offset + it.text.len()
            });
            let layout = if block.is(types::CODE_BLOCK) {
                let runs = code_runs(block.attrs.language.as_deref(), &text, &look, cx);
                TextLayout::new(text.into(), runs, composed, &look, width, window)
            } else {
                TextLayout::marked(text.into(), &marks, composed, &look, theme, width, window)
            };
            (layout.height() + corner.y * 2., Body::Text(layout, corner))
        }
    };
    Laid { key, height, body }
}

impl RifflyEditor {
    fn composing(&self, ix: usize) -> Option<Composing> {
        let composed = self.composed.as_ref()?;
        let head = self.page.head();
        (head.block == ix).then(|| Composing {
            cell: head.cell,
            offset: head.offset,
            text: composed.text.clone(),
        })
    }

    fn is_laid(&self, ix: usize, width: Pixels, theme: &EditorTheme) -> bool {
        let block = &self.page.blocks()[ix];
        self.laid.get(&block.id).is_some_and(|laid| {
            Arc::ptr_eq(&laid.key.block, block)
                && laid.key.width == width
                && laid.key.theme == theme.version
                && laid.key.composing == self.composing(ix)
        })
    }

    /// How many times any block has been laid out: what a key costs in a long
    /// document, which tests keep an eye on.
    pub fn layouts(&self) -> usize {
        self.layouts
    }

    /// Makes sure one block is laid out as it is now.
    pub(super) fn lay(&mut self, ix: usize, window: &Window, cx: &App) -> &Laid {
        let theme = cx.editor_theme();
        let block = self.page.blocks()[ix].clone();
        let id = block.id;
        if !self.is_laid(ix, self.frame.width, theme) {
            let key = Key {
                block,
                width: self.frame.width,
                theme: theme.version,
                composing: self.composing(ix),
            };
            let object = self.object_heights.get(&id).copied();
            self.layouts += 1;
            self.laid.insert(id, lay_block(key, object, theme, window, cx));
        }
        &self.laid[&id]
    }

    /// Tells the page how tall a picture came out, and whether that is news.
    fn object_is(&mut self, id: BlockId, height: Pixels) -> bool {
        if self.object_heights.insert(id, height) == Some(height) {
            return false;
        }
        if let Some(laid) = self.laid.get_mut(&id) {
            laid.height = height;
        }
        true
    }

    /// Puts every block at its place, laying out the ones on screen.
    pub(super) fn arrange(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let theme = cx.editor_theme().clone();
        let side = theme.rems(3.).min(bounds.size.width * 0.06);
        let width = (bounds.size.width - side * 2.).min(theme.rems(44.25)).max(theme.rems(5.)).floor();
        let shown: Vec<usize> =
            std::iter::successors(Some(0), |ix| self.page.next_shown(*ix)).collect();

        // What the reader is looking at must not move, unless they are at
        // the very top, where new lines are welcome to push the page down.
        let scroll = self.scroll.y();
        let anchor = (scroll > px(0.))
            .then(|| self.frame.slots.iter().find(|slot| slot.top + slot.height > scroll))
            .flatten()
            .map(|slot| (slot.id, scroll - slot.top));

        self.frame.bounds = bounds;
        self.frame.left = bounds.left() + ((bounds.size.width - width) / 2.).floor();
        self.frame.width = width;
        self.frame.indent = theme.rems(1.5);
        for _ in 0..8 {
            self.stack(&shown, &theme);
            self.place_scroll(anchor, &theme, window, cx);
            if !self.lay_visible(&theme, window, cx) {
                break;
            }
        }
        self.reveal = None;
        self.lay_spare(&shown, &theme, window, cx);

        if self.laid.len() > self.page.len() * 2 + 64 {
            let alive: HashSet<BlockId> = self.page.blocks().iter().map(|block| block.id).collect();
            self.laid.retain(|id, _| alive.contains(id));
            self.object_heights.retain(|id, _| alive.contains(id));
            self.table_x.retain(|id, _| alive.contains(id));
        }
    }

    fn stack(&mut self, shown: &[usize], theme: &EditorTheme) {
        let blocks = self.page.blocks();
        let mut slots = std::mem::take(&mut self.frame.slots);
        slots.clear();
        let mut y = theme.rems(3.);
        let mut above: Option<&Block> = None;
        for &ix in shown {
            let block = &blocks[ix];
            y += gap(above, block, theme);
            let height = self
                .laid
                .get(&block.id)
                .map_or_else(|| estimate(block, self.frame.width, theme), |laid| laid.height);
            slots.push(Slot { ix, id: block.id, top: y, height });
            y += height;
            above = Some(block);
        }
        self.frame.slots = slots;
        self.frame.height = y + theme.rems(17.5);
        self.scroll.set_sizes(self.frame.bounds, self.frame.height);
    }

    fn place_scroll(
        &mut self,
        anchor: Option<(BlockId, Pixels)>,
        theme: &EditorTheme,
        window: &Window,
        cx: &App,
    ) {
        if let Some((id, offset)) = anchor
            && let Some(slot) = self.frame.slots.iter().find(|slot| slot.id == id)
        {
            self.scroll.set_y(slot.top + offset);
        }
        let view = self.frame.bounds.size.height;
        match self.reveal {
            None => {}
            Some(Reveal::Top(id)) => {
                if let Some(slot) = self.frame.slots.iter().find(|slot| slot.id == id) {
                    self.scroll.set_y(slot.top - theme.rems(1.));
                }
            }
            Some(Reveal::Caret) => {
                let head = self.page.head();
                self.lay(head.block, window, cx);
                let Some(caret) = self.caret_bounds(head, self.upstream) else { return };
                self.show_table_column(caret, theme);
                let top = caret.top() - self.frame.bounds.top();
                let room = theme.rems(1.5).min(view / 4.);
                let y = self.scroll.y();
                if top < room {
                    self.scroll.set_y(y + top - room);
                } else if top + caret.size.height > view - room {
                    self.scroll.set_y(y + top + caret.size.height - view + room);
                }
            }
        }
    }

    /// Scrolls a wide table sideways until the caret is inside the column.
    fn show_table_column(&mut self, caret: Bounds<Pixels>, theme: &EditorTheme) {
        let head = self.page.head();
        if head.cell.is_none() {
            return;
        }
        let room = theme.rems(0.75);
        let left = self.frame.left + room;
        let right = self.frame.left + self.frame.width - room;
        let by = if caret.left() < left {
            caret.left() - left
        } else if caret.left() > right {
            caret.left() - right
        } else {
            return;
        };
        self.scroll_table(head.block, by);
    }

    /// Whether the table moved.
    pub(super) fn scroll_table(&mut self, ix: usize, by: Pixels) -> bool {
        let id = self.page.blocks()[ix].id;
        let Some(Laid { body: Body::Table(cells), key, .. }) = self.laid.get(&id) else {
            return false;
        };
        let theme_indent = self.table_indent(&key.block);
        let most = (cells.width() - (self.frame.width - theme_indent)).max(px(0.));
        let old = self.table_x.get(&id).copied().unwrap_or_default();
        let new = (old + by).clamp(px(0.), most);
        self.table_x.insert(id, new);
        new != old
    }

    fn table_indent(&self, block: &Block) -> Pixels {
        self.frame.indent * block.indent as f32
    }

    /// The slots on screen, and a little above and below.
    pub(super) fn visible(&self) -> Range<usize> {
        let spare = px(64.);
        let top = self.scroll.y() - spare;
        let bottom = self.scroll.y() + self.frame.bounds.size.height + spare;
        let slots = &self.frame.slots;
        let first = slots.partition_point(|slot| slot.top + slot.height < top);
        let last = slots.partition_point(|slot| slot.top <= bottom);
        first..last.max(first)
    }

    /// Lays out what is on screen. True when a height came out different, so
    /// the blocks have to be put in place again.
    fn lay_visible(&mut self, theme: &EditorTheme, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut moved = false;
        for slot in self.visible() {
            let Slot { ix, id, height, .. } = self.frame.slots[slot];
            if !self.is_laid(ix, self.frame.width, theme) {
                moved |= self.lay(ix, window, cx).height != height;
            }
            if self.page.blocks()[ix].is(types::IMAGE) {
                let tall = self.measure_image(ix, window, cx);
                moved |= self.object_is(id, tall);
            }
        }
        moved
    }

    fn lay_spare(&mut self, shown: &[usize], theme: &EditorTheme, window: &mut Window, cx: &mut Context<Self>) {
        let started = Instant::now();
        let mut unsettled = false;
        for &ix in shown {
            if self.is_laid(ix, self.frame.width, theme) {
                continue;
            }
            if started.elapsed() > SPARE_TIME {
                cx.on_next_frame(window, |_, _, cx| cx.notify());
                return;
            }
            let before = self.laid.get(&self.page.blocks()[ix].id).map(|laid| laid.height);
            let height = self.lay(ix, window, cx).height;
            // The heights this changes are put right by the next frame.
            if before != Some(height) {
                unsettled = true;
            }
        }
        if unsettled {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
    }

    // ---- from places to points -------------------------------------------

    pub(super) fn slot_of(&self, ix: usize) -> Option<&Slot> {
        let slots = &self.frame.slots;
        let slot = &slots[slots.binary_search_by_key(&ix, |slot| slot.ix).ok()?];
        // The page may have changed since the frame was drawn.
        (self.page.blocks().get(ix)?.id == slot.id).then_some(slot)
    }

    /// The corner of a block in the window.
    pub(super) fn corner(&self, slot: &Slot) -> Point<Pixels> {
        point(self.frame.left, self.frame.bounds.top() + slot.top - self.scroll.y())
    }

    pub(super) fn table_corner(&self, slot: &Slot) -> Point<Pixels> {
        let indent = self.table_indent(&self.page.blocks()[slot.ix]);
        let scrolled = self.table_x.get(&slot.id).copied().unwrap_or_default();
        self.corner(slot) + point(indent - scrolled, px(0.))
    }

    /// The text a place is in, and the window position of its corner.
    pub(super) fn text_of(&self, at: Position) -> Option<(&TextLayout, Point<Pixels>)> {
        let slot = self.slot_of(at.block)?;
        match (&self.laid.get(&slot.id)?.body, at.cell) {
            (Body::Text(text, corner), None) => Some((text, self.corner(slot) + *corner)),
            (Body::Table(cells), Some(cell)) => {
                let text = cells.texts.get(cell.0)?.get(cell.1)?;
                Some((text, self.table_corner(slot) + cells.text_corner(cell)))
            }
            _ => None,
        }
    }

    /// The caret at a place, in the window. None for a place that has no
    /// text to stand in, or has not been laid out.
    pub(in crate::editor) fn caret_bounds(&self, at: Position, upstream: bool) -> Option<Bounds<Pixels>> {
        let (text, corner) = self.text_of(at)?;
        let mut offset = at.offset;
        if at == self.page.head()
            && let Some(composed) = &self.composed
        {
            offset += composed.selected.end;
        }
        Some(Bounds::new(corner + text.caret(offset, upstream), size(px(2.), text.line_height)))
    }

    /// Where the selected text of one block is, in the window.
    pub(super) fn selected_boxes(&self, ix: usize) -> Vec<Bounds<Pixels>> {
        let Some(Cover::Text(cell, range)) = self.page.cover(ix) else { return Vec::new() };
        let at = Position { block: ix, cell, offset: range.start };
        let Some((text, corner)) = self.text_of(at) else { return Vec::new() };
        let breaks = self.page.touched().end > ix + 1;
        text.boxes(&range, breaks)
            .into_iter()
            .map(|part| Bounds::new(part.origin + corner, part.size))
            .collect()
    }

    pub(super) fn block_box(&self, slot: &Slot) -> Bounds<Pixels> {
        Bounds::new(self.corner(slot), size(self.frame.width, slot.height))
    }

    // ---- from points to places -------------------------------------------

    /// The slot nearest to a height in the window.
    pub(super) fn slot_at(&self, y: Pixels) -> Option<Slot> {
        let y = y - self.frame.bounds.top() + self.scroll.y();
        let slots = &self.frame.slots;
        let below = slots.partition_point(|slot| slot.top + slot.height <= y);
        let slot = match (below.checked_sub(1).and_then(|ix| slots.get(ix)), slots.get(below)) {
            (Some(above), Some(below)) => {
                // In the gap: whichever is nearer.
                if below.top - y > y - (above.top + above.height) { above } else { below }
            }
            (above, below) => below.or(above)?,
        };
        (self.page.blocks().get(slot.ix)?.id == slot.id).then_some(*slot)
    }

    pub(super) fn cell_at(&self, slot: &Slot, at: Point<Pixels>) -> Option<(usize, usize)> {
        match &self.laid.get(&slot.id)?.body {
            Body::Table(cells) => Some(cells.cell_at(at - self.table_corner(slot))),
            _ => None,
        }
    }

    /// The place nearest to a point of the window.
    pub(in crate::editor) fn position_at_point(&self, at: Point<Pixels>) -> Option<(Position, bool)> {
        let slot = self.slot_at(at.y)?;
        let mut place = Position::new(slot.ix, 0);
        place.cell = self.cell_at(&slot, at);
        let Some((text, corner)) = self.text_of(place) else { return Some((place, false)) };
        let (offset, upstream) = text.offset_at(at - corner);
        Some((Position { offset, ..place }, upstream))
    }
}
