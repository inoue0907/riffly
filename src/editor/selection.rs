//! Selecting text across the page.
//!
//! The page is one document to the person writing in it, so a selection runs
//! from a character in one paragraph to a character in another. Underneath,
//! every block is an input of its own, and an input can only select its own
//! text. So the first selected block's input keeps the focus and shows its
//! part natively, which is also what lets typing, an IME and paste replace
//! the selection, and the rest is painted as decorations.

use std::ops::Range;

use gpui_kit::base::actions::{SelectDown, SelectLeft, SelectRight, SelectUp};
use gpui_kit::component::input::{
    Copy, Cut, SelectAll, SelectToEnd, SelectToEndOfLine, SelectToNextWordEnd,
    SelectToPreviousWordStart, SelectToStart, SelectToStartOfLine,
};
use gpui_kit::{
    App, Bounds, ClipboardItem, Context, EntityInputHandler as _, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, point, px,
};
use unicode_segmentation::UnicodeSegmentation as _;

use super::block::{BlockContent, BlockId, types};
use super::history::Step;
use super::view::{Caret, RifflyEditor};

/// How far a press outside a block's own input has to travel to be a drag.
const DRAG_THRESHOLD: Pixels = px(3.);

/// A place in the document. In a block without text the offset is 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub block: BlockId,
    pub offset: usize,
}

/// A selection: where it was started and where it has been taken to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub anchor: Position,
    pub head: Position,
    /// The column Shift+Up and Shift+Down keep to across short lines.
    pub goal: Option<Pixels>,
}

/// A mouse button held down on the page.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Press {
    at: Position,
    start: Point<Pixels>,
    /// Whether the page, not the input under the press, does the selecting.
    owned: bool,
    moved: bool,
    /// The press landed beside the text rather than on it.
    margin: bool,
}

/// The rest of the last selected block, waiting to join what replaces the
/// selection. An IME holds it back until the text is committed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PendingJoin {
    first: BlockId,
    tail: Option<BlockId>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    Up,
    Down,
    Start,
    End,
}

impl RifflyEditor {
    pub(crate) fn is_textual(&self, ix: usize, cx: &App) -> bool {
        self.spec_at(ix, cx).caps().textual
    }

    /// The span's ends in document order: `(ix, offset)` twice.
    fn ordered(&self) -> Option<((usize, usize), (usize, usize))> {
        let span = self.span?;
        let place = |position: Position| {
            let ix = self.index_of(position.block)?;
            Some((ix, position.offset.min(self.blocks[ix].text.len())))
        };
        let (anchor, head) = (place(span.anchor)?, place(span.head)?);
        Some(if anchor <= head {
            (anchor, head)
        } else {
            (head, anchor)
        })
    }

    /// The part of each block the selection covers, in document order.
    pub(crate) fn selected_slices(&self) -> Vec<(usize, Range<usize>)> {
        let Some((low, high)) = self.ordered() else {
            return Vec::new();
        };
        (low.0..=high.0)
            .map(|ix| {
                let start = if ix == low.0 { low.1 } else { 0 };
                let end = if ix == high.0 {
                    high.1
                } else {
                    self.blocks[ix].text.len()
                };
                (ix, start..end)
            })
            .collect()
    }

    /// Blocks a selection reaches, in document order. A last block it only
    /// touches the front of is not one of them: selecting a whole line with
    /// Shift+Down ends there without meaning to include it.
    pub fn selected_blocks(&self) -> Vec<BlockId> {
        let mut slices = self.selected_slices();
        if slices.len() > 1
            && slices
                .last()
                .is_some_and(|(ix, range)| range.end == 0 && !self.blocks[*ix].text.is_empty())
        {
            slices.pop();
        }
        slices.iter().map(|(ix, _)| self.blocks[*ix].id).collect()
    }

    /// Whether the selection reaches past one block's own text.
    pub fn has_block_selection(&self) -> bool {
        self.span.is_some()
    }

    /// The first selected block, whose input stands for the selection.
    pub(crate) fn first_selected(&self) -> Option<BlockId> {
        self.ordered().map(|(low, _)| self.blocks[low.0].id)
    }

    /// Where the selection starts and ends in the document.
    pub(crate) fn span_ends(&self) -> Option<(Position, Position)> {
        self.ordered().map(|(low, high)| {
            let at = |(ix, offset): (usize, usize)| Position {
                block: self.blocks[ix].id,
                offset,
            };
            (at(low), at(high))
        })
    }

    /// Whether a thing that is not text — an image, a rule, a table — lies in
    /// the selection and is drawn as selected.
    pub(crate) fn shows_as_selected(&self, ix: usize, cx: &App) -> bool {
        self.ordered()
            .is_some_and(|(low, high)| (low.0..=high.0).contains(&ix) && !self.is_textual(ix, cx))
    }

    /// Whether the selection runs over an empty line, which has no glyphs of
    /// its own to paint behind.
    pub(crate) fn selects_empty_line(&self, ix: usize, cx: &App) -> bool {
        self.ordered().is_some_and(|(low, high)| {
            (low.0..high.0).contains(&ix)
                && self.is_textual(ix, cx)
                && self.blocks[ix].text.is_empty()
        })
    }

    /// Let go of the selection at one end of it, the way an arrow key does.
    /// Answers whether there was one.
    pub(crate) fn leave_selection(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((low, high)) = self.span_ends() else {
            return false;
        };
        let end = if forward { high } else { low };
        let Some(ix) = self.index_of(end.block) else {
            return false;
        };
        self.drop_span(cx);
        if self.is_textual(ix, cx) {
            self.focus_block(end.block, Caret::At(end.offset), window, cx);
        } else if forward {
            if !self.focus_sibling(ix, 1, Caret::Start, window, cx) {
                let id = self.ensure_paragraph_after(ix, window, cx);
                self.focus_block(id, Caret::Start, window, cx);
            }
        } else if !self.focus_sibling(ix, -1, Caret::End, window, cx) {
            self.select_block_as_node(end.block, window, cx);
        }
        true
    }

    /// The part of a block to paint as selected. The first block's own input
    /// paints its part, but only while it has the focus: with the right-click
    /// menu open the selection seemed to lose its first paragraph.
    pub(crate) fn painted_selection(&self, ix: usize, cx: &App) -> Option<Range<usize>> {
        if self.context_menu_is_open() && self.focused == Some(self.blocks[ix].id) {
            let native = self.blocks[ix].state.read(cx).selected_range();
            return (!native.is_empty()).then_some(native);
        }
        let (low, high) = self.ordered()?;
        if ix <= low.0 || ix > high.0 || !self.is_textual(ix, cx) {
            return None;
        }
        let end = if ix == high.0 {
            high.1
        } else {
            self.blocks[ix].text.len()
        };
        (end > 0).then_some(0..end)
    }

    /// Whether the first selected input still shows the selection's start.
    /// It stops doing so when something moves its caret.
    pub(crate) fn span_is_intact(&self, cx: &App) -> bool {
        let Some((low, _)) = self.ordered() else {
            return false;
        };
        if !self.is_textual(low.0, cx) {
            return true;
        }
        let block = &self.blocks[low.0];
        block.state.read(cx).selected_range() == (low.1..block.text.len())
    }

    pub(crate) fn set_span(
        &mut self,
        span: Option<Span>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut touched: Vec<BlockId> = self
            .selected_slices()
            .iter()
            .map(|(ix, _)| self.blocks[*ix].id)
            .collect();
        self.span = span;
        self.inner = None;
        for (ix, _) in self.selected_slices() {
            let id = self.blocks[ix].id;
            if !touched.contains(&id) {
                touched.push(id);
            }
        }
        if let Some((low, _)) = self.ordered() {
            if self.is_textual(low.0, cx) {
                let len = self.blocks[low.0].text.len();
                self.focused = Some(self.blocks[low.0].id);
                self.blocks[low.0].state.clone().update(cx, |state, cx| {
                    state.focus(window, cx);
                    state.set_selected_range(low.1..len, cx);
                });
            } else {
                self.take_focus_from_blocks(window, cx);
            }
        }
        for id in touched {
            self.apply_decorations(id, cx);
        }
        cx.notify();
    }

    /// Forget the selection without touching any input's own.
    pub(crate) fn drop_span(&mut self, cx: &mut Context<Self>) {
        self.inner = None;
        if self.span.is_none() {
            return;
        }
        let touched: Vec<BlockId> = self
            .selected_slices()
            .iter()
            .map(|(ix, _)| self.blocks[*ix].id)
            .collect();
        self.span = None;
        for id in touched {
            self.apply_decorations(id, cx);
        }
        cx.notify();
    }

    /// Collapse the selection to where it starts.
    pub fn clear_block_selection(&mut self, cx: &mut Context<Self>) {
        let start = self.ordered().map(|(low, _)| low);
        self.drop_span(cx);
        if let Some((ix, offset)) = start
            && self.is_textual(ix, cx)
        {
            self.blocks[ix]
                .state
                .clone()
                .update(cx, |state, cx| state.set_selected_range(offset..offset, cx));
        }
    }

    /// Select between two places, in either direction.
    fn select_between(
        &mut self,
        anchor: Position,
        head: Position,
        goal: Option<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let span = Span { anchor, head, goal };
        let ix = self.index_of(anchor.block);
        if anchor.block != head.block || ix.is_some_and(|ix| !self.is_textual(ix, cx)) {
            self.set_span(Some(span), window, cx);
            return;
        }
        let Some(ix) = ix else { return };
        self.drop_span(cx);
        self.focused = Some(anchor.block);
        let range = anchor.offset.min(head.offset)..anchor.offset.max(head.offset);
        self.blocks[ix].state.clone().update(cx, |state, cx| {
            state.focus(window, cx);
            state.set_selected_range(range, cx);
        });
        self.inner = Some(span);
        cx.notify();
    }

    /// The selection as an anchor and the end that moves.
    fn current_ends(&self, cx: &App) -> Option<(Position, Position, Option<Pixels>)> {
        if let Some(span) = self.span {
            return Some((span.anchor, span.head, span.goal));
        }
        let id = self.focused?;
        let block = self.block(id)?;
        let state = block.state.read(cx);
        let range = state.selected_range();
        if let Some(inner) = self.inner
            && inner.anchor.block == id
        {
            let (a, b) = (inner.anchor.offset, inner.head.offset);
            if range == (a.min(b)..a.max(b)) {
                return Some((inner.anchor, inner.head, inner.goal));
            }
        }
        let head = state.cursor().min(block.text.len());
        let anchor = if head == range.start {
            range.end
        } else {
            range.start
        };
        let at = |offset| Position { block: id, offset };
        Some((at(anchor), at(head), None))
    }

    /// Select whole blocks between two indexes, inclusive.
    pub fn select_block_range(
        &mut self,
        from: usize,
        to: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.blocks.is_empty() {
            return;
        }
        let last = self.blocks.len() - 1;
        let (from, to) = (from.min(last), to.min(last));
        let front = |ix: usize| Position {
            block: self.blocks[ix].id,
            offset: 0,
        };
        let back = |ix: usize| Position {
            block: self.blocks[ix].id,
            offset: self.blocks[ix].text.len(),
        };
        let (anchor, head) = if from <= to {
            (front(from), back(to))
        } else {
            (back(from), front(to))
        };
        self.select_between(anchor, head, None, window, cx);
    }

    pub fn select_all_blocks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select_block_range(0, self.blocks.len().saturating_sub(1), window, cx);
    }

    /// Select one thing that is not text: an image, a rule, a table.
    pub fn select_block_as_node(
        &mut self,
        id: BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.index_of(id) {
            self.select_block_range(ix, ix, window, cx);
        }
    }

    /// Hold the keyboard on the page itself, so no input shows a caret.
    pub(crate) fn take_focus_from_blocks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focused = None;
        let handle = self.focus_handle_for_editor();
        handle.focus(window, cx);
    }

    // ------------------------------------------------------------- deleting

    /// Delete what is selected and join what is left on either side of it.
    pub fn delete_selected_blocks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((low, high)) = self.ordered() else {
            return;
        };
        self.record(Step::Structural, cx);
        self.drop_span(cx);

        let (first_is_text, last_is_text) =
            (self.is_textual(low.0, cx), self.is_textual(high.0, cx));
        let first = self.blocks[low.0].id;
        let last = self.blocks[high.0].id;
        let doomed: Vec<BlockId> = self.blocks[low.0..=high.0]
            .iter()
            .map(|block| block.id)
            .filter(|id| !(*id == first && first_is_text || *id == last && last_is_text))
            .collect();

        if first_is_text && last_is_text {
            let tail = self.blocks[high.0].text[high.1..].to_string();
            let tail_marks = self.blocks[high.0].marks.split_off(high.1);
            for id in doomed {
                self.remove_block(id, cx);
            }
            if last != first {
                self.remove_block(last, cx);
            }
            let mut text = self.blocks[low.0].text[..low.1].to_string();
            text.push_str(&tail);
            let _ = self.blocks[low.0].marks.split_off(low.1);
            self.blocks[low.0].marks.extend_from(&tail_marks, low.1);
            if !self.spec_at(low.0, cx).caps().marks {
                self.blocks[low.0].marks.clear();
            }
            let emptied = text.is_empty() && self.blocks.len() == 1;
            self.set_block_text(low.0, text, Some(low.1), window, cx);
            if emptied {
                self.set_block_type(
                    first,
                    types::PARAGRAPH.into(),
                    Default::default(),
                    window,
                    cx,
                );
            }
            self.focus_block(first, Caret::At(low.1), window, cx);
            return;
        }

        for id in doomed {
            self.remove_block(id, cx);
        }
        if first_is_text {
            self.edit_block_text(
                low.0,
                low.1..self.blocks[low.0].text.len(),
                "",
                Some(low.1),
                window,
                cx,
            );
            self.focus_block(first, Caret::At(low.1), window, cx);
        } else if last_is_text {
            if let Some(ix) = self.index_of(last) {
                self.edit_block_text(ix, 0..high.1, "", Some(0), window, cx);
            }
            self.focus_block(last, Caret::Start, window, cx);
        } else {
            if self.blocks.is_empty() {
                self.insert_block(0, BlockContent::paragraph(""), window, cx);
            }
            let id = self.blocks[low.0.min(self.blocks.len() - 1)].id;
            self.focus_block(id, Caret::Start, window, cx);
        }
    }

    /// The first selected input has just replaced its part of the selection
    /// with what was typed, composed or pasted; delete the parts it could not
    /// reach. Answers whether there was such a selection.
    pub(crate) fn absorb_replaced_span(
        &mut self,
        id: BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((low, high)) = self.ordered() else {
            return false;
        };
        let first = &self.blocks[low.0];
        if first.id != id
            || low.0 == high.0
            || !self.is_textual(low.0, cx)
            || first.state.read(cx).value().as_ref() as &str == first.text.as_str()
        {
            return false;
        }
        self.record(Step::Structural, cx);
        self.drop_span(cx);
        let last = self.blocks[high.0].id;
        let keeps_tail = self.is_textual(high.0, cx) && high.1 < self.blocks[high.0].text.len();
        let doomed: Vec<BlockId> = self.blocks[low.0 + 1..=high.0]
            .iter()
            .map(|block| block.id)
            .filter(|id| !(*id == last && keeps_tail))
            .collect();
        for id in doomed {
            self.remove_block(id, cx);
        }
        if keeps_tail && let Some(ix) = self.index_of(last) {
            self.edit_block_text(ix, 0..high.1, "", None, window, cx);
        }
        self.pending_join = Some(PendingJoin {
            first: id,
            tail: keeps_tail.then_some(last),
        });
        true
    }

    /// Whether an IME is still composing in a block.
    pub(crate) fn is_composing(
        &self,
        id: BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.block(id)
            .map(|block| block.state.clone())
            .is_some_and(|state| {
                state.update(cx, |state, cx| {
                    state.marked_text_range(window, cx).is_some()
                })
            })
    }

    /// Join what was left of the last selected block to what replaced the
    /// selection, leaving the caret between the two.
    pub(crate) fn finish_pending_join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_join else {
            return;
        };
        if self.is_composing(pending.first, window, cx) {
            return;
        }
        self.pending_join = None;
        let Some(ix) = pending.tail.and_then(|tail| self.index_of(tail)) else {
            return;
        };
        let tail = self.blocks[ix].id;
        if ix == 0 || !self.is_textual(ix - 1, cx) {
            self.focus_block(tail, Caret::Start, window, cx);
            return;
        }
        let at = self.blocks[ix - 1].text.len();
        let text = format!("{}{}", self.blocks[ix - 1].text, self.blocks[ix].text);
        let marks = self.blocks[ix].marks.clone();
        self.remove_block(tail, cx);
        self.blocks[ix - 1].marks.extend_from(&marks, at);
        if !self.spec_at(ix - 1, cx).caps().marks {
            self.blocks[ix - 1].marks.clear();
        }
        self.set_block_text(ix - 1, text, Some(at), window, cx);
        let id = self.blocks[ix - 1].id;
        self.focus_block(id, Caret::At(at), window, cx);
    }

    // -------------------------------------------------------------- copying

    /// The selection as markdown. A block taken from its middle gives its
    /// text alone: half a heading is not a heading.
    pub fn selected_markdown(&self, _: &App) -> String {
        let slices = self.selected_slices();
        let several = slices.len() > 1;
        slices
            .into_iter()
            .filter(|(ix, range)| !several || !range.is_empty() || self.blocks[*ix].text.is_empty())
            .map(|(ix, range)| self.slice_markdown(ix, range))
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Named blocks as markdown, in document order.
    pub fn markdown_of(&self, ids: &[BlockId], _: &App) -> String {
        self.blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| ids.contains(&block.id))
            .map(|(ix, block)| self.slice_markdown(ix, 0..block.text.len()))
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    fn slice_markdown(&self, ix: usize, range: Range<usize>) -> String {
        let block = &self.blocks[ix];
        let whole_front = range.start == 0;
        let text = &block.text[range];
        let prefix = match block.ty.as_ref() {
            types::HORIZONTAL_RULE => return "---".to_string(),
            types::TABLE => return self.grid_markdown(block.id).unwrap_or_default(),
            _ if !whole_front => return text.to_string(),
            types::CODE_BLOCK => {
                let language = block.attrs.language.clone().unwrap_or_default();
                return format!("```{language}\n{text}\n```");
            }
            types::HEADING => "#".repeat(block.attrs.level.max(1) as usize) + " ",
            types::BULLET_LIST => "- ".to_string(),
            types::ORDERED_LIST => "1. ".to_string(),
            types::TASK_LIST if block.attrs.checked => "- [x] ".to_string(),
            types::TASK_LIST => "- [ ] ".to_string(),
            types::BLOCKQUOTE => "> ".to_string(),
            _ => String::new(),
        };
        format!("{}{prefix}{text}", "    ".repeat(block.indent))
    }

    pub fn copy_selected_blocks(&mut self, cx: &mut Context<Self>) {
        if self.span.is_some() {
            let markdown = self.selected_markdown(cx);
            cx.write_to_clipboard(ClipboardItem::new_string(markdown));
        }
    }

    // -------------------------------------------------- places on the screen

    /// Whether a press is still down inside the document.
    pub fn press_in_progress(&self) -> bool {
        self.press.is_some()
    }

    /// The block under a pointer position: the one it is inside, else the
    /// nearest one above or below, so a drag into the margins still lands.
    pub(crate) fn block_at_point(&self, position: Point<Pixels>) -> Option<BlockId> {
        let mut nearest: Option<(Pixels, BlockId)> = None;
        for block in &self.blocks {
            let Some(bounds) = self.block_bounds.get(&block.id) else {
                continue;
            };
            if position.y >= bounds.top() && position.y < bounds.bottom() {
                return Some(block.id);
            }
            let distance = if position.y < bounds.top() {
                bounds.top() - position.y
            } else {
                position.y - bounds.bottom()
            };
            if nearest.is_none_or(|(best, _)| distance < best) {
                nearest = Some((distance, block.id));
            }
        }
        nearest.map(|(_, id)| id)
    }

    /// Where the caret stands at an offset, once the block has laid out.
    fn caret_bounds(&self, ix: usize, offset: usize, cx: &App) -> Option<Bounds<Pixels>> {
        self.blocks[ix]
            .state
            .read(cx)
            .range_to_bounds(&(offset..offset))
    }

    /// The offset in a block nearest a point. Offsets run in reading order,
    /// so the last one at or before the point is found by halving.
    fn offset_at_point(&self, ix: usize, mut p: Point<Pixels>, cx: &App) -> usize {
        let text = &self.blocks[ix].text;
        if text.is_empty() || !self.is_textual(ix, cx) {
            return 0;
        }
        let (Some(first), Some(last)) = (
            self.caret_bounds(ix, 0, cx),
            self.caret_bounds(ix, text.len(), cx),
        ) else {
            let above = self
                .block_bounds
                .get(&self.blocks[ix].id)
                .is_some_and(|bounds| p.y < bounds.center().y);
            return if above { 0 } else { text.len() };
        };
        p.y = p.y.max(first.top()).min(last.bottom() - px(0.5));

        let mut offsets: Vec<usize> = text.grapheme_indices(true).map(|(at, _)| at).collect();
        offsets.push(text.len());
        let before = |at: usize| {
            self.caret_bounds(ix, at, cx)
                .is_some_and(|b| b.bottom() <= p.y || (b.top() <= p.y && b.left() <= p.x))
        };
        let after = offsets.partition_point(|at| before(*at));
        if after == 0 {
            return 0;
        }
        let at = offsets[after - 1];
        let (Some(here), Some(next)) = (
            self.caret_bounds(ix, at, cx),
            offsets
                .get(after)
                .and_then(|next| self.caret_bounds(ix, *next, cx)),
        ) else {
            return at;
        };
        if here.bottom() <= p.y {
            // Left of everything on its line, which starts at the next one.
            offsets[after]
        } else if next.top() < here.bottom() && next.left() - p.x < p.x - here.left() {
            offsets[after]
        } else {
            at
        }
    }

    pub(crate) fn position_at_point(&self, p: Point<Pixels>, cx: &App) -> Option<Position> {
        let block = self.block_at_point(p)?;
        let ix = self.index_of(block)?;
        Some(Position {
            block,
            offset: self.offset_at_point(ix, p, cx),
        })
    }

    // --------------------------------------------------------- keyboard moves

    fn neighbour(&self, ix: usize, forward: bool) -> Option<usize> {
        if forward {
            (ix + 1..self.blocks.len()).find(|ix| self.is_visible(*ix))
        } else {
            (0..ix).rev().find(|ix| self.is_visible(*ix))
        }
    }

    /// Where a key takes the moving end of the selection.
    fn moved(
        &self,
        head: Position,
        goal: Option<Pixels>,
        motion: Motion,
        cx: &App,
    ) -> Option<(Position, Option<Pixels>)> {
        let ix = self.index_of(head.block)?;
        let text = self.blocks[ix].text.as_str();
        let at = head.offset.min(text.len());
        let front = |ix: usize| Position {
            block: self.blocks[ix].id,
            offset: 0,
        };
        let back = |ix: usize| Position {
            block: self.blocks[ix].id,
            offset: self.blocks[ix].text.len(),
        };
        let here = |offset| Position { offset, ..head };

        let to = match motion {
            Motion::Start => front(0),
            Motion::End => back(
                (0..self.blocks.len())
                    .rev()
                    .find(|ix| self.is_visible(*ix))
                    .unwrap_or(ix),
            ),
            Motion::Left | Motion::WordLeft if at == 0 => {
                self.neighbour(ix, false).map_or(head, back)
            }
            Motion::Right | Motion::WordRight if at == text.len() => {
                self.neighbour(ix, true).map_or(head, front)
            }
            Motion::Left => here(
                text[..at]
                    .grapheme_indices(true)
                    .next_back()
                    .map_or(0, |(at, _)| at),
            ),
            Motion::Right => here(at + text[at..].graphemes(true).next().map_or(0, str::len)),
            Motion::WordLeft => here(
                text[..at]
                    .unicode_word_indices()
                    .next_back()
                    .map_or(0, |(at, _)| at),
            ),
            Motion::WordRight => here(
                text[at..]
                    .unicode_word_indices()
                    .next()
                    .map_or(text.len(), |(from, word)| at + from + word.len()),
            ),
            Motion::LineStart | Motion::LineEnd => {
                let end = motion == Motion::LineEnd;
                match self.caret_bounds(ix, at, cx) {
                    Some(line) if self.is_textual(ix, cx) => {
                        let x = if end { px(1e6) } else { px(-1e6) };
                        here(self.offset_at_point(ix, point(x, line.center().y), cx))
                    }
                    _ if end => back(ix),
                    _ => front(ix),
                }
            }
            Motion::Up | Motion::Down => {
                let down = motion == Motion::Down;
                let caret = self
                    .is_textual(ix, cx)
                    .then(|| self.caret_bounds(ix, at, cx))
                    .flatten();
                let x = goal
                    .or(caret.map(|caret| caret.left()))
                    .or(self
                        .block_bounds
                        .get(&head.block)
                        .map(|bounds| bounds.left()))
                    .unwrap_or_default();
                let edge = self.caret_bounds(ix, if down { text.len() } else { 0 }, cx);
                if let (Some(caret), Some(edge)) = (caret, edge) {
                    let half = caret.size.height / 2.;
                    let inside = if down {
                        caret.bottom() + half < edge.bottom()
                    } else {
                        caret.top() - half > edge.top()
                    };
                    if inside {
                        let y = if down {
                            caret.bottom() + half
                        } else {
                            caret.top() - half
                        };
                        return Some((here(self.offset_at_point(ix, point(x, y), cx)), Some(x)));
                    }
                }
                let Some(next) = self.neighbour(ix, down) else {
                    return Some((if down { back(ix) } else { front(ix) }, Some(x)));
                };
                let y = if down { px(-1e6) } else { px(1e6) };
                let offset = self.offset_at_point(next, point(x, y), cx);
                return Some((
                    Position {
                        block: self.blocks[next].id,
                        offset,
                    },
                    Some(x),
                ));
            }
        };
        Some((to, None))
    }

    /// Take the selection's moving end somewhere, across blocks if need be.
    /// Moves that stay inside one block's text are left to its input.
    fn extend_selection(&mut self, motion: Motion, window: &mut Window, cx: &mut Context<Self>) {
        if self.focused_cell().is_some()
            || self.link_editor_is_open()
            || self.comment_draft_is_open()
        {
            return;
        }
        let Some((anchor, head, goal)) = self.current_ends(cx) else {
            return;
        };
        let Some((to, goal)) = self.moved(head, goal, motion, cx) else {
            return;
        };
        let ours = self.span.is_some()
            || self
                .inner
                .is_some_and(|inner| inner.anchor == anchor && inner.head == head);
        if !ours && to.block == head.block {
            return;
        }
        self.select_between(anchor, to, goal, window, cx);
        self.scroll_to(to, cx);
        cx.stop_propagation();
    }

    /// Bring a place into view after the keyboard took the selection there.
    fn scroll_to(&mut self, to: Position, cx: &App) {
        let Some(ix) = self.index_of(to.block) else {
            return;
        };
        let place = self
            .is_textual(ix, cx)
            .then(|| self.caret_bounds(ix, to.offset, cx))
            .flatten()
            .or(self.block_bounds.get(&to.block).copied());
        let view = self.page_scroll.bounds();
        let Some(place) = place.filter(|_| view.size.height > px(0.)) else {
            return;
        };
        let margin = px(16.);
        let mut offset = self.page_scroll.offset();
        if place.top() < view.top() + margin {
            offset.y += view.top() + margin - place.top();
        } else if place.bottom() > view.bottom() - margin {
            offset.y -= place.bottom() - view.bottom() + margin;
        } else {
            return;
        }
        offset.y = offset.y.min(px(0.));
        self.page_scroll.set_offset(offset);
    }

    // ---------------------------------------------------------------- mouse

    pub(crate) fn on_page_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        self.press = None;
        let Some(at) = self.position_at_point(event.position, cx) else {
            return;
        };
        let Some(ix) = self.index_of(at.block) else {
            return;
        };
        let textual = self.is_textual(ix, cx);
        let on_input = textual
            && self.blocks[ix]
                .state
                .read(cx)
                .input_bounds()
                .contains(&event.position);
        let beside = self.block_bounds.get(&at.block).is_some_and(|bounds| {
            (event.position.x < bounds.left() || event.position.x >= bounds.right())
                && event.position.y >= bounds.top()
                && event.position.y < bounds.bottom()
        });
        let mut press = Press {
            at,
            start: event.position,
            owned: !on_input,
            moved: false,
            margin: beside && textual,
        };

        if event.modifiers.shift
            && let Some((anchor, _, _)) = self.current_ends(cx)
        {
            press.at = anchor;
            press.margin = false;
            let native = self.span.is_none() && self.inner.is_none() && anchor.block == at.block;
            if !native || !on_input {
                press.owned = true;
                self.select_between(anchor, at, None, window, cx);
                cx.stop_propagation();
            }
            self.press = Some(press);
            return;
        }

        self.clear_block_selection(cx);
        // A picture or a rule has no caret to take: pressing it selects it.
        if !textual && !beside && !self.spec_at(ix, cx).caps().grid {
            self.focus_block(at.block, Caret::Start, window, cx);
        }
        self.press = Some(press);
    }

    pub(crate) fn on_page_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut press) = self.press else { return };
        if event.pressed_button != Some(MouseButton::Left) || cx.has_active_drag() {
            return;
        }
        let travelled = event.position - press.start;
        if !press.moved && travelled.x.abs() < DRAG_THRESHOLD && travelled.y.abs() < DRAG_THRESHOLD
        {
            return;
        }
        press.moved = true;
        let head = self.position_at_point(event.position, cx);
        if let Some(head) = head {
            if head.block != press.at.block {
                press.owned = true;
                self.select_between(press.at, head, None, window, cx);
                self.scroll_to(head, cx);
            } else if press.owned
                && self
                    .index_of(head.block)
                    .is_some_and(|ix| self.is_textual(ix, cx))
            {
                self.select_between(press.at, head, None, window, cx);
            }
        }
        self.press = Some(press);
    }

    pub(crate) fn on_page_mouse_up(
        &mut self,
        _: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(press) = self.press.take() else {
            return;
        };
        if press.margin && !press.moved {
            self.focus_block(press.at.block, Caret::At(press.at.offset), window, cx);
        }
        cx.notify();
    }

    // ------------------------------------------------------------- handlers

    pub(crate) fn on_select_all(
        &mut self,
        _: &SelectAll,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.focused_cell().is_some()
            || self.link_editor_is_open()
            || self.comment_draft_is_open()
        {
            return;
        }
        self.select_all_blocks(window, cx);
        cx.stop_propagation();
    }

    pub(crate) fn on_copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if self.span.is_some() {
            self.copy_selected_blocks(cx);
            cx.stop_propagation();
        }
    }

    pub(crate) fn on_cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if self.span.is_some() {
            self.copy_selected_blocks(cx);
            self.delete_selected_blocks(window, cx);
            cx.stop_propagation();
        }
    }
}

/// One handler per Shift+arrow action, each a motion of the moving end.
macro_rules! select_handlers {
    ($($name:ident: $action:ty => $motion:ident),* $(,)?) => {
        impl RifflyEditor {
            $(pub(crate) fn $name(
                &mut self,
                _: &$action,
                window: &mut Window,
                cx: &mut Context<Self>,
            ) {
                self.extend_selection(Motion::$motion, window, cx);
            })*
        }
    };
}

select_handlers! {
    on_select_left: SelectLeft => Left,
    on_select_right: SelectRight => Right,
    on_select_up: SelectUp => Up,
    on_select_down: SelectDown => Down,
    on_select_word_left: SelectToPreviousWordStart => WordLeft,
    on_select_word_right: SelectToNextWordEnd => WordRight,
    on_select_line_start: SelectToStartOfLine => LineStart,
    on_select_line_end: SelectToEndOfLine => LineEnd,
    on_select_to_start: SelectToStart => Start,
    on_select_to_end: SelectToEnd => End,
}
