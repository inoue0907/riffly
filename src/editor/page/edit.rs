//! Typing, deleting, splitting and joining.

use std::ops::Range;

use super::motion::{next_stop, previous_stop};
use super::{BlockContent, MarkKind, Page, Position, Selection, Unit, types};
use crate::editor::mark::MarkList;

/// One Tab's worth of code indentation.
const CODE_INDENT: &str = "    ";

/// What a block looks like when Enter starts another one below it.
fn continued(content: &BlockContent) -> BlockContent {
    let mut next = BlockContent::new(content.ty.clone(), "").with_indent(content.indent);
    next.attrs = content.attrs.clone();
    next.attrs.checked = false;
    next.attrs.collapsed = false;
    next.attrs.start = None;
    next
}

/// The part of a block's text, marks and all.
pub(super) fn part(content: &BlockContent, range: Range<usize>) -> BlockContent {
    let mut part = content.clone();
    part.text = content.text[range.clone()].to_string();
    part.marks = content.marks.slice(range);
    part
}

impl Page {
    /// Replaces text in one block or cell; marks stay on their characters.
    pub(super) fn splice(&mut self, at: Position, range: Range<usize>, new: &str) {
        let block = self.block_mut(at.block);
        match at.cell {
            Some((row, column)) => block.rows[row][column].replace_range(range, new),
            None => {
                block.text.replace_range(range.clone(), new);
                block.marks.splice(range, new.len());
            }
        }
    }

    /// Puts another block's text at the end of one.
    fn append_text(&mut self, ix: usize, tail: &BlockContent) {
        let block = self.block_mut(ix);
        let at = block.text.len();
        block.text.push_str(&tail.text);
        if block.is_prose() {
            block.marks.append(&tail.marks, at);
        }
    }

    /// Takes the selection out and joins what is left of its two ends.
    /// `false` when nothing was selected.
    pub(super) fn cut_out(&mut self) -> bool {
        if !self.has_selection() {
            return false;
        }
        let (start, end) = self.ordered();
        let whole = start.cell.is_none() && !self.blocks[start.block].has_text();
        if start.same_text(&end) && !whole {
            self.splice(start, start.offset..end.offset, "");
            self.place_caret(start);
            return true;
        }
        let after = if start.block < end.block {
            self.hidden_after(end.block)
        } else {
            end.block + 1
        };
        let last = &self.blocks[end.block];
        let tail = last.has_text().then(|| part(last, end.offset..last.text.len()));
        if !whole {
            let len = self.blocks[start.block].text.len();
            self.splice(start, start.offset..len, "");
            if let Some(tail) = tail {
                self.append_text(start.block, &tail);
            }
        } else if let Some(tail) = tail {
            self.blocks[start.block] = self.blocks[end.block].clone();
            *self.block_mut(start.block) = tail;
        } else {
            self.blocks[start.block] = self.fresh(BlockContent::paragraph(""));
        }
        self.blocks.drain(start.block + 1..after);
        self.place_caret(Position::new(start.block, start.offset));
        self.settle();
        true
    }

    /// Delete with something selected. With everything gone there is nothing
    /// left to be a heading or a list item, so the page starts over.
    pub fn delete_selection(&mut self) -> bool {
        if !self.has_selection() {
            return false;
        }
        let (start, end) = self.ordered();
        let all = start.cell.is_none()
            && start == Position::default()
            && end == self.text_end(self.last_shown());
        self.cut_out();
        if all {
            self.blocks = vec![self.fresh(BlockContent::paragraph(""))];
            self.place_caret(Position::default());
        }
        true
    }

    /// The marks the next typed text gets.
    pub fn typing_marks(&self) -> Vec<MarkKind> {
        if let Some(stored) = &self.stored {
            return stored.clone();
        }
        let (start, _) = self.ordered();
        let block = &self.blocks[start.block];
        if start.cell.is_some() || !block.is_prose() {
            return Vec::new();
        }
        let mut kinds = block.marks.typed_at(start.offset);
        if self.has_selection() {
            // Typing over bold text goes on in bold.
            for mark in block.marks.iter() {
                if mark.range.contains(&start.offset)
                    && mark.kind.continues()
                    && !kinds.iter().any(|kind| kind.excludes(&mark.kind))
                {
                    kinds.push(mark.kind.clone());
                }
            }
        }
        kinds
    }

    /// Types text in place of the selection. Line breaks stay in the block.
    pub fn insert_text(&mut self, text: &str) -> bool {
        let marks = self.typing_marks();
        self.insert_marked(text, &marks)
    }

    pub(super) fn insert_marked(&mut self, text: &str, marks: &[MarkKind]) -> bool {
        let removed = self.cut_out();
        if text.is_empty() {
            return removed;
        }
        let at = self.head();
        let range = at.offset..at.offset + text.len();
        self.splice(at, at.offset..at.offset, text);
        let block = self.block_mut(at.block);
        if at.cell.is_none() && block.is_prose() {
            // A thread spans whatever is typed inside it; the rest is said.
            block.marks.remove_where(&range, |kind| !matches!(kind, MarkKind::Comment(_)));
            for kind in marks {
                block.marks.add(kind.clone(), range.clone());
            }
        }
        self.place_caret(Position { offset: range.end, ..at });
        true
    }

    /// Replaces a stretch of the caret's own text, as a menu does with its
    /// query. The caret goes after the new text.
    pub fn replace_range(&mut self, range: Range<usize>, text: &str, marks: &[MarkKind]) {
        let at = self.head();
        self.select(Selection {
            anchor: Position { offset: range.start, ..at },
            head: Position { offset: range.end, ..at },
        });
        self.insert_marked(text, marks);
    }

    pub fn delete(&mut self, unit: Unit, forward: bool) -> bool {
        if self.delete_selection() {
            return true;
        }
        let at = self.head();
        let text = self.text_at(at);
        let range = if forward {
            at.offset..next_stop(text, at.offset, unit)
        } else {
            previous_stop(text, at.offset, unit)..at.offset
        };
        if !range.is_empty() {
            let start = range.start;
            self.splice(at, range, "");
            self.place_caret(Position { offset: start, ..at });
            return true;
        }
        if at.cell.is_some() {
            return false;
        }
        if forward { self.join_next(at.block) } else { self.backspace_at_start(at.block) }
    }

    fn backspace_at_start(&mut self, ix: usize) -> bool {
        let block = &self.blocks[ix];
        if block.indent > 0 {
            self.block_mut(ix).indent -= 1;
            self.settle();
            return true;
        }
        if !block.is(types::PARAGRAPH) {
            self.retype(ix, types::PARAGRAPH, Default::default());
            return true;
        }
        let Some(above) = self.previous_shown(ix) else {
            return false;
        };
        if !self.blocks[above].has_text() {
            self.blocks.remove(above);
            self.place_caret(Position::new(ix - 1, 0));
            return true;
        }
        self.join(above, ix);
        true
    }

    fn join_next(&mut self, ix: usize) -> bool {
        let Some(next) = self.next_shown(ix) else {
            return false;
        };
        if self.blocks[next].has_text() {
            self.join(ix, next);
        } else {
            self.blocks.remove(next);
            self.settle();
        }
        true
    }

    fn join(&mut self, above: usize, below: usize) {
        let at = self.text_end(above);
        let tail = self.blocks.remove(below);
        self.append_text(above, &tail);
        self.place_caret(at);
        self.settle();
    }

    /// Enter.
    pub fn split(&mut self) -> bool {
        if !self.cut_out() && self.fence_on_enter() {
            return true;
        }
        let at = self.head();
        if at.cell.is_some() {
            return self.insert_text("\n");
        }
        let block = &self.blocks[at.block];
        if block.is(types::CODE_BLOCK) {
            return self.split_code(at);
        }
        if block.text.is_empty() && !block.is(types::PARAGRAPH) && !block.is(types::HEADING) {
            if block.indent > 0 {
                self.block_mut(at.block).indent -= 1;
            } else {
                self.retype(at.block, types::PARAGRAPH, Default::default());
            }
            self.settle();
            return true;
        }
        if at.offset == 0 && !block.text.is_empty() {
            // The text keeps its block, and the new line goes above it.
            let mut above = continued(block);
            if block.is(types::HEADING) {
                above = BlockContent::paragraph("").with_indent(block.indent);
            }
            above.attrs.start = block.attrs.start;
            if block.attrs.start.is_some() {
                self.block_mut(at.block).attrs.start = None;
            }
            let above = self.fresh(above);
            self.blocks.insert(at.block, above);
            self.place_caret(Position::new(at.block + 1, 0));
            return true;
        }
        let len = block.text.len();
        let tail = part(block, at.offset..len);
        let mut next = continued(block);
        let mut below = at.block + 1;
        if block.is(types::HEADING) && tail.text.is_empty() {
            next = BlockContent::paragraph("").with_indent(block.indent);
        } else if block.is(types::TOGGLE) {
            if block.attrs.collapsed {
                below = self.hidden_after(at.block);
            } else {
                // An open toggle's next line is the first thing inside it.
                next = BlockContent::paragraph("").with_indent(block.indent + 1);
            }
        }
        // Text typed on goes on looking the same, across the split too.
        let marks: Vec<MarkKind> =
            self.typing_marks().into_iter().filter(MarkKind::continues).collect();
        next.text = tail.text;
        next.marks = tail.marks;
        let plain = next.text.is_empty();
        self.splice(at, at.offset..len, "");
        let next = self.fresh(next);
        self.blocks.insert(below, next);
        self.place_caret(Position::new(below, 0));
        if plain && !marks.is_empty() && !self.blocks[at.block].is(types::HEADING) {
            self.stored = Some(marks);
        }
        true
    }

    fn split_code(&mut self, at: Position) -> bool {
        let text = &self.blocks[at.block].text;
        if at.offset == text.len() && (text.ends_with("\n\n") || text == "\n") {
            let kept = text.trim_end_matches('\n').len();
            self.splice(at, kept..at.offset, "");
            let indent = self.blocks[at.block].indent;
            let next = self.fresh(BlockContent::paragraph("").with_indent(indent));
            self.blocks.insert(at.block + 1, next);
            self.place_caret(Position::new(at.block + 1, 0));
            return true;
        }
        self.insert_text("\n")
    }

    /// Tab and Shift+Tab in code, on every line the selection touches.
    pub(super) fn indent_code(&mut self, ix: usize, deeper: bool) -> bool {
        let Selection { anchor, head } = self.selection();
        if deeper && anchor == head {
            return self.insert_text(CODE_INDENT);
        }
        let (start, end) = self.ordered();
        let text = &self.blocks[ix].text;
        let first = text[..start.offset].rfind('\n').map_or(0, |at| at + 1);
        let mut lines = vec![first];
        lines.extend(text[first..end.offset].match_indices('\n').map(|(at, _)| first + at + 1));
        let (mut anchor, mut head) = (anchor, head);
        let mut changed = false;
        for line in lines.into_iter().rev() {
            let text = &self.blocks[ix].text;
            let (gone, new) = if deeper {
                (0, CODE_INDENT)
            } else {
                let rest = &text[line..];
                let spaces = rest.len() - rest.trim_start_matches(' ').len();
                let tab = usize::from(rest.starts_with('\t'));
                (spaces.min(CODE_INDENT.len()).max(tab), "")
            };
            if gone == 0 && new.is_empty() {
                continue;
            }
            self.splice(Position::new(ix, 0), line..line + gone, new);
            changed = true;
            for end in [&mut anchor, &mut head] {
                if end.offset >= line {
                    end.offset = end.offset.saturating_sub(gone).max(line) + new.len();
                }
            }
        }
        self.select(Selection { anchor, head });
        changed
    }

    /// Down from the last line, or a click below it.
    pub fn add_last_paragraph(&mut self) -> bool {
        let last = self.blocks.len() - 1;
        if self.blocks[last].is_empty_paragraph() && !self.is_hidden(last) {
            self.place_caret(Position::new(last, 0));
            return false;
        }
        let block = self.fresh(BlockContent::paragraph(""));
        self.blocks.push(block);
        self.place_caret(Position::new(last + 1, 0));
        true
    }

    /// Puts blocks in place of the selection, joining the outer ones to the
    /// text on either side as if it had been typed there.
    pub fn insert_blocks(&mut self, mut content: Vec<BlockContent>) -> bool {
        if content.is_empty() {
            return false;
        }
        self.cut_out();
        let at = self.head();
        let block = &self.blocks[at.block];
        let len = block.text.len();
        let tail = part(block, at.offset..len);
        let mut from = at.block + 1;
        if len == 0 && block.is(types::PARAGRAPH) {
            self.blocks.remove(at.block);
            from = at.block;
        } else {
            self.splice(at, at.offset..len, "");
            let joins = content[0].is(types::PARAGRAPH) || content[0].is(&self.blocks[at.block].ty);
            if joins && content[0].is_prose() {
                let first = content.remove(0);
                self.append_text(at.block, &first);
            } else if at.offset == 0 {
                self.blocks.remove(at.block);
                from = at.block;
            }
        }
        let count = content.len();
        for (ix, content) in content.into_iter().enumerate() {
            let block = self.fresh(content);
            self.blocks.insert(from + ix, block);
        }
        let last = from + count - 1;
        if tail.text.is_empty() && self.blocks[last].has_text() {
            self.place_caret(self.text_end(last));
        } else if self.blocks[last].is_prose() {
            let end = self.text_end(last);
            self.append_text(last, &tail);
            self.place_caret(end);
        } else {
            let mut rest = tail;
            if rest.text.is_empty() {
                rest = BlockContent::paragraph("");
                rest.marks = MarkList::default();
            }
            let rest = self.fresh(rest);
            self.blocks.insert(last + 1, rest);
            self.place_caret(Position::new(last + 1, 0));
        }
        self.settle();
        true
    }
}
