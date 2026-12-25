//! What acts on whole paragraphs: their type, nesting, order and copies.

use std::sync::Arc;

use super::{BlockContent, MarkKind, Page, Position, Selection, types};
use crate::editor::block::{Block, BlockAttrs, BlockId};
use crate::editor::mark::MarkList;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nest {
    Deeper,
    Out,
}

impl Page {
    /// Changes a block's type, keeping its text, nesting, spacing and, unless
    /// the new type is code, its marks.
    pub(super) fn retype(&mut self, ix: usize, ty: &'static str, attrs: BlockAttrs) {
        let block = self.block_mut(ix);
        block.ty = ty.into();
        block.attrs = BlockAttrs { spaced: block.attrs.spaced, ..attrs };
        if ty == types::CODE_BLOCK {
            block.marks = MarkList::default();
        }
    }

    pub fn is_type(&self, ty: &str, level: u8) -> bool {
        let mut texts = self.touched().filter(|ix| self.blocks[*ix].has_text()).peekable();
        texts.peek().is_some()
            && texts.all(|ix| {
                let block = &self.blocks[ix];
                block.is(ty) && (ty != types::HEADING || block.attrs.level.max(1) == level)
            })
    }

    /// Turns every touched paragraph into a type, or back to plain ones when
    /// they all have it already.
    pub fn set_type(&mut self, ty: &'static str, level: u8) -> bool {
        let back = self.is_type(ty, level);
        let touched: Vec<usize> =
            self.touched().filter(|ix| self.blocks[*ix].has_text()).collect();
        for ix in &touched {
            if back {
                self.retype(*ix, types::PARAGRAPH, BlockAttrs::default());
            } else if !self.blocks[*ix].is(ty) || ty == types::HEADING {
                self.retype(*ix, ty, BlockAttrs::level(level));
            }
        }
        self.settle();
        !touched.is_empty()
    }

    /// Tab and Shift+Tab outside a table.
    pub fn nest(&mut self, nest: Nest) -> bool {
        let head = self.head();
        if self.head_block().is(types::CODE_BLOCK) && self.selection().anchor.block == head.block {
            return self.indent_code(head.block, nest == Nest::Deeper);
        }
        let mut changed = false;
        for ix in self.touched() {
            let block = &self.blocks[ix];
            let (indent, listed) = (block.indent, block.is_list_item());
            match nest {
                Nest::Deeper => {
                    let room = ix
                        .checked_sub(1)
                        .map(|above| &self.blocks[above])
                        .is_some_and(|above| above.is_list_item() && indent <= above.indent);
                    if listed && room {
                        self.block_mut(ix).indent += 1;
                        changed = true;
                    }
                }
                Nest::Out if indent > 0 => {
                    self.block_mut(ix).indent -= 1;
                    changed = true;
                }
                Nest::Out if listed => {
                    self.retype(ix, types::PARAGRAPH, BlockAttrs::default());
                    changed = true;
                }
                Nest::Out => {}
            }
        }
        self.settle();
        changed
    }

    /// Mod+Enter: a to-do's tick, or a toggle's arrow.
    pub fn flip(&mut self, ix: usize) -> bool {
        let block = self.block_mut(ix);
        if block.is(types::TASK_LIST) {
            block.attrs.checked = !block.attrs.checked;
        } else if block.is(types::TOGGLE) {
            block.attrs.collapsed = !block.attrs.collapsed;
        } else {
            return false;
        }
        self.settle();
        true
    }

    /// Copies the touched paragraphs below themselves and selects the copies.
    pub fn duplicate(&mut self) {
        let touched = self.touched();
        let count = touched.len();
        let copies: Vec<Arc<Block>> = touched
            .clone()
            .map(|ix| {
                let mut content = self.blocks[ix].content.clone();
                // A thread is about the text it was made on, not a copy.
                let len = content.text.len();
                content.marks.remove_where(&(0..len), |kind| matches!(kind, MarkKind::Comment(_)));
                self.fresh(content)
            })
            .collect();
        self.blocks.splice(touched.end..touched.end, copies);
        let first = touched.end;
        let last = first + count - 1;
        let last = self.hider(last).unwrap_or(last);
        self.select(Selection { anchor: self.text_start(first), head: self.text_end(last) });
    }

    pub fn delete_paragraphs(&mut self) {
        let touched = self.touched();
        let start = touched.start;
        self.blocks.drain(touched);
        self.caret_near(start);
    }

    /// The caret after blocks before `ix` were removed there: at the start of
    /// the text that moved up, or else the end of the text above.
    fn caret_near(&mut self, ix: usize) {
        if self.blocks.is_empty() {
            self.settle();
            self.place_caret(Position::default());
            return;
        }
        let shown = |page: &Self, ix: usize| page.blocks[ix].has_text() && !page.is_hidden(ix);
        let below = (ix..self.blocks.len()).find(|ix| shown(self, *ix));
        let above = (0..ix.min(self.blocks.len())).rev().find(|ix| shown(self, *ix));
        self.place_caret(match (below, above) {
            (Some(below), _) => self.text_start(below),
            (None, Some(above)) => self.text_end(above),
            (None, None) => Position::new(ix, 0),
        });
    }

    /// Moves the touched paragraphs past the one above or below.
    pub fn move_paragraphs(&mut self, down: bool) -> bool {
        let touched = self.touched();
        let Selection { mut anchor, mut head } = self.selection();
        let count = touched.len();
        let to = if down {
            if touched.end >= self.blocks.len() {
                return false;
            }
            self.hidden_after(touched.end) - count
        } else {
            match self.previous_shown(touched.start) {
                Some(above) => above,
                None => return false,
            }
        };
        let moved: Vec<_> = self.blocks.drain(touched.clone()).collect();
        self.blocks.splice(to..to, moved);
        for end in [&mut anchor, &mut head] {
            end.block = end.block - touched.start + to;
        }
        self.select(Selection { anchor, head });
        true
    }

    /// Inserts a block from a menu or a key: in place of an empty paragraph,
    /// after anything else. One without text gets a paragraph to go on in.
    pub fn insert_object(&mut self, content: BlockContent) -> usize {
        let (_, end) = self.ordered();
        let here = &self.blocks[end.block];
        let content = content.with_indent(here.indent);
        let (has_text, indent, table) =
            (content.has_text(), content.indent, content.is(types::TABLE));
        let ix = if here.is_empty_paragraph() {
            self.blocks.remove(end.block);
            end.block
        } else {
            self.hidden_after(end.block)
        };
        let block = self.fresh(content);
        self.blocks.insert(ix, block);
        if has_text {
            self.place_caret(self.text_end(ix));
            return ix;
        }
        let followed = self.blocks.get(ix + 1).is_some_and(|next| next.is_empty_paragraph());
        if !followed {
            let next = self.fresh(BlockContent::paragraph("").with_indent(indent));
            self.blocks.insert(ix + 1, next);
        }
        self.place_caret(if table {
            Position::in_cell(ix, (0, 0), 0)
        } else {
            Position::new(ix + 1, 0)
        });
        ix
    }

    /// Changes a block's attributes in place, as its own controls do.
    pub fn set_attrs(&mut self, ix: usize, change: impl FnOnce(&mut BlockAttrs)) {
        change(&mut self.block_mut(ix).attrs);
        self.settle();
    }

    // ---- for code outside the editor --------------------------------------

    pub fn insert_at(&mut self, ix: usize, content: BlockContent) -> BlockId {
        let ix = ix.min(self.blocks.len());
        let block = self.fresh(content);
        let id = block.id;
        self.blocks.insert(ix, block);
        let Selection { mut anchor, mut head } = self.selection();
        for end in [&mut anchor, &mut head] {
            if end.block >= ix {
                end.block += 1;
            }
        }
        self.selection = Selection { anchor, head };
        self.settle();
        id
    }

    pub fn remove_at(&mut self, ix: usize) {
        self.blocks.remove(ix);
        let Selection { mut anchor, mut head } = self.selection();
        if anchor.block == ix || head.block == ix {
            self.caret_near(ix);
            return;
        }
        for end in [&mut anchor, &mut head] {
            if end.block > ix {
                end.block -= 1;
            }
        }
        self.selection = Selection { anchor, head };
        self.settle();
    }
}
