//! The page as one text: blocks, a selection of two positions, and the
//! editing rules as plain functions over them. Nothing here needs a window.
//!
//! Blocks are shared (`Arc`), so a copy of a whole page costs a few pointers
//! per block. That is what makes undo a list of pages (`history.rs`) and lets
//! the layout tell an edited block from an untouched one by its address.

use std::ops::Range;
use std::sync::Arc;

use super::block::{Block, BlockContent, BlockId, types};
use super::mark::{MarkKind, ThreadId};

mod clipboard;
mod edit;
mod format;
mod motion;
mod shortcuts;
mod structure;
mod table;
mod threads;

pub use clipboard::Clip;
pub use motion::Unit;
pub use structure::Nest;
pub use threads::Thread;

#[cfg(test)]
mod tests;

/// A place in the page. A block without text has one position of its own,
/// offset 0; a table's `cell: None` is the table as a whole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position {
    pub block: usize,
    /// Row and column, in a table.
    pub cell: Option<(usize, usize)>,
    pub offset: usize,
}

impl Position {
    pub fn new(block: usize, offset: usize) -> Self {
        Self { block, cell: None, offset }
    }

    pub fn in_cell(block: usize, cell: (usize, usize), offset: usize) -> Self {
        Self { block, cell: Some(cell), offset }
    }

    /// Whether the two are in one run of text.
    pub fn same_text(&self, other: &Self) -> bool {
        self.block == other.block && self.cell == other.cell
    }
}

/// From where the selection began to where it is moving; the caret is the
/// head. Equal ends are a caret, or the whole of a block without text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Position,
    pub head: Position,
}

impl Selection {
    pub fn caret(at: Position) -> Self {
        Self { anchor: at, head: at }
    }
}

/// What the selection covers of one block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cover {
    /// Characters of its text, or of one cell. May be empty: the line is in
    /// the selection but has nothing in it.
    Text(Option<(usize, usize)>, Range<usize>),
    /// All of a block that has no text.
    Whole,
}

#[derive(Clone, Debug)]
pub struct Page {
    pub(super) blocks: Vec<Arc<Block>>,
    selection: Selection,
    /// What a formatting command with only a caret decided for the next
    /// typed text; gone as soon as the caret moves.
    stored: Option<Vec<MarkKind>>,
    pub(super) threads: Vec<Thread>,
    next_block: u64,
    next_thread: u64,
}

impl Page {
    pub fn new(content: Vec<BlockContent>) -> Self {
        let mut page = Self {
            blocks: Vec::with_capacity(content.len().max(1)),
            selection: Selection::default(),
            stored: None,
            threads: Vec::new(),
            next_block: 1,
            next_thread: 1,
        };
        for content in content {
            let block = page.fresh(content);
            page.blocks.push(block);
        }
        page.settle();
        page
    }

    pub fn blocks(&self) -> &[Arc<Block>] {
        &self.blocks
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.len() == 1 && self.blocks[0].is_empty_paragraph() && self.blocks[0].indent == 0
    }

    pub fn index_of(&self, id: BlockId) -> Option<usize> {
        self.blocks.iter().position(|block| block.id == id)
    }

    pub fn selection(&self) -> Selection {
        self.selection
    }

    pub fn head(&self) -> Position {
        self.selection.head
    }

    pub fn head_block(&self) -> &Block {
        &self.blocks[self.selection.head.block]
    }

    /// Moves the caret and selection, to the nearest places that exist.
    pub fn select(&mut self, selection: Selection) {
        let selection = Selection {
            anchor: self.nearest(selection.anchor),
            head: self.nearest(selection.head),
        };
        if selection != self.selection {
            self.stored = None;
        }
        self.selection = selection;
    }

    pub fn place_caret(&mut self, at: Position) {
        self.select(Selection::caret(at));
    }

    /// Takes the caret somewhere, leaving the anchor when extending.
    pub fn move_head(&mut self, to: Position, extend: bool) {
        let anchor = if extend { self.selection.anchor } else { to };
        self.select(Selection { anchor, head: to });
    }

    /// The text a position is in; blocks without any give an empty string.
    pub fn text_at(&self, at: Position) -> &str {
        let block = &self.blocks[at.block];
        match at.cell {
            Some((row, column)) => &block.rows[row][column],
            None => &block.text,
        }
    }

    /// Whether anything is selected, a lone block without text included.
    pub fn has_selection(&self) -> bool {
        let Selection { anchor, head } = self.selection;
        anchor != head || (head.cell.is_none() && !self.head_block().has_text())
    }

    /// The selection from its first position to its last. Unless it stays in
    /// one cell, a table at either end is covered whole.
    pub fn ordered(&self) -> (Position, Position) {
        let Selection { anchor, head } = self.selection;
        if anchor.same_text(&head) {
            return (anchor.min(head), anchor.max(head));
        }
        let whole = |at: Position| match at.cell {
            Some(_) => Position::new(at.block, 0),
            None => at,
        };
        let (anchor, head) = (whole(anchor), whole(head));
        (anchor.min(head), anchor.max(head))
    }

    /// The blocks the selection touches, or the one with the caret. What a
    /// closed toggle at its end hides goes with it.
    pub fn touched(&self) -> Range<usize> {
        let (start, end) = self.ordered();
        start.block..self.hidden_after(end.block)
    }

    /// What the selection covers of a block; `None` when nothing does.
    pub fn cover(&self, ix: usize) -> Option<Cover> {
        if !self.has_selection() {
            return None;
        }
        let (start, end) = self.ordered();
        if ix < start.block || ix > end.block {
            return None;
        }
        if start.same_text(&end) && start.cell.is_some() {
            return Some(Cover::Text(start.cell, start.offset..end.offset));
        }
        let block = &self.blocks[ix];
        if !block.has_text() {
            return Some(Cover::Whole);
        }
        let from = if ix == start.block { start.offset } else { 0 };
        let to = if ix == end.block { end.offset } else { block.text.len() };
        Some(Cover::Text(None, from..to))
    }

    /// The selected characters of every block that marks apply to.
    pub(super) fn prose_ranges(&self) -> Vec<(usize, Range<usize>)> {
        let (start, end) = self.ordered();
        (start.block..=end.block)
            .filter(|ix| self.blocks[*ix].is_prose())
            .filter_map(|ix| match self.cover(ix)? {
                Cover::Text(None, range) if !range.is_empty() => Some((ix, range)),
                _ => None,
            })
            .collect()
    }

    // ---- toggles ---------------------------------------------------------

    /// Whether a closed toggle above hides the block.
    pub fn is_hidden(&self, ix: usize) -> bool {
        self.hider(ix).is_some()
    }

    /// The outermost closed toggle that hides a block.
    pub(super) fn hider(&self, ix: usize) -> Option<usize> {
        let mut level = self.blocks[ix].indent;
        let mut found = None;
        for above in (0..ix).rev() {
            if level == 0 {
                break;
            }
            let block = &self.blocks[above];
            if block.indent < level {
                level = block.indent;
                if block.is(types::TOGGLE) && block.attrs.collapsed {
                    found = Some(above);
                }
            }
        }
        found
    }

    /// The index after a block and whatever it hides.
    pub fn hidden_after(&self, ix: usize) -> usize {
        let block = &self.blocks[ix];
        let mut after = ix + 1;
        if block.is(types::TOGGLE) && block.attrs.collapsed {
            while after < self.blocks.len() && self.blocks[after].indent > block.indent {
                after += 1;
            }
        }
        after
    }

    pub fn next_shown(&self, ix: usize) -> Option<usize> {
        let next = self.hidden_after(ix);
        (next < self.blocks.len()).then_some(next)
    }

    pub fn previous_shown(&self, ix: usize) -> Option<usize> {
        let above = ix.checked_sub(1)?;
        Some(self.hider(above).unwrap_or(above))
    }

    pub fn last_shown(&self) -> usize {
        let last = self.blocks.len() - 1;
        self.hider(last).unwrap_or(last)
    }

    // ---- reading ---------------------------------------------------------

    /// Every numbered item's number; 0 for other blocks. One pass, because
    /// an item's number depends on all its neighbours above.
    pub fn numbers(&self) -> Vec<u64> {
        let mut counters: Vec<Option<u64>> = Vec::new();
        self.blocks
            .iter()
            .map(|block| {
                counters.resize(block.indent + 1, None);
                let counter = &mut counters[block.indent];
                if block.is(types::ORDERED_LIST) {
                    let number = match *counter {
                        Some(last) => last + 1,
                        None => block.attrs.start.unwrap_or(1),
                    };
                    *counter = Some(number);
                    number
                } else {
                    *counter = None;
                    0
                }
            })
            .collect()
    }

    /// The heading the caret is under.
    pub fn current_heading(&self) -> Option<BlockId> {
        self.blocks[..=self.selection.head.block]
            .iter()
            .rev()
            .find(|block| block.is(types::HEADING))
            .map(|block| block.id)
    }

    // ---- upkeep ----------------------------------------------------------

    fn fresh(&mut self, content: BlockContent) -> Arc<Block> {
        let id = BlockId(self.next_block);
        self.next_block += 1;
        Arc::new(Block { id, content })
    }

    /// A block to write to. Anyone still holding the old version, the layout
    /// or an undo step, keeps it.
    fn block_mut(&mut self, ix: usize) -> &mut BlockContent {
        &mut Arc::make_mut(&mut self.blocks[ix]).content
    }

    /// Restores what every edit may assume: there is a block, and both ends
    /// of the selection are places that exist and show.
    fn settle(&mut self) {
        if self.blocks.is_empty() {
            let block = self.fresh(BlockContent::paragraph(""));
            self.blocks.push(block);
        }
        self.selection = Selection {
            anchor: self.nearest(self.selection.anchor),
            head: self.nearest(self.selection.head),
        };
    }

    fn nearest(&self, at: Position) -> Position {
        let block_ix = at.block.min(self.blocks.len() - 1);
        if let Some(toggle) = self.hider(block_ix) {
            return Position::new(toggle, self.blocks[toggle].text.len());
        }
        let block = &self.blocks[block_ix];
        let cell = at.cell.filter(|_| block.is(types::TABLE)).map(|(row, column)| {
            (row.min(block.rows.len() - 1), column.min(block.rows[0].len() - 1))
        });
        let mut place = Position { block: block_ix, cell, offset: 0 };
        let text = self.text_at(place);
        let mut offset = at.offset.min(text.len());
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        place.offset = offset;
        place
    }

    /// Goes back to an earlier page. Ids given out since stay used, or a new
    /// block could be taken for one the layout remembers.
    pub fn restore(&mut self, earlier: Page) {
        let (next_block, next_thread) = (self.next_block, self.next_thread);
        *self = earlier;
        self.next_block = self.next_block.max(next_block);
        self.next_thread = self.next_thread.max(next_thread);
    }

    pub fn thread(&self, id: ThreadId) -> Option<&Thread> {
        self.threads.iter().find(|thread| thread.id == id)
    }
}
