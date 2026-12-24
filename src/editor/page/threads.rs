//! Comment threads. A thread's words live here and its place is a mark, so
//! that it goes wherever its text goes.

use std::ops::Range;

use super::{MarkKind, Page, Position};
use crate::editor::mark::ThreadId;

/// How much of the text a thread quotes.
const QUOTE_LENGTH: usize = 80;

#[derive(Clone, Debug, PartialEq)]
pub struct Thread {
    pub id: ThreadId,
    pub quote: String,
    pub messages: Vec<String>,
    pub resolved: bool,
}

impl Page {
    /// Starts a thread on the selection, or on its first part with text when
    /// it spans paragraphs.
    pub fn start_thread(&mut self) -> Option<ThreadId> {
        if !self.has_selection() {
            return None;
        }
        let (ix, range) = self
            .prose_ranges()
            .into_iter()
            .find(|(ix, range)| !self.blocks[*ix].text[range.clone()].trim().is_empty())?;
        let id = ThreadId(self.next_thread);
        self.next_thread += 1;
        let text = &self.blocks[ix].text[range.clone()];
        let mut quote: String = text.chars().take(QUOTE_LENGTH).collect();
        if quote.len() < text.len() {
            quote.push('…');
        }
        self.block_mut(ix).marks.add(MarkKind::Comment(id), range);
        self.threads.push(Thread { id, quote, messages: Vec::new(), resolved: false });
        Some(id)
    }

    pub fn post(&mut self, id: ThreadId, message: String) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) {
            thread.messages.push(message);
        }
    }

    /// Settles a thread: its words are kept and its highlight goes.
    pub fn resolve_thread(&mut self, id: ThreadId) {
        self.unmark_thread(id);
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) {
            thread.resolved = true;
        }
    }

    pub fn delete_thread(&mut self, id: ThreadId) {
        self.unmark_thread(id);
        self.threads.retain(|thread| thread.id != id);
    }

    fn unmark_thread(&mut self, id: ThreadId) {
        let kind = MarkKind::Comment(id);
        for ix in 0..self.blocks.len() {
            if self.blocks[ix].marks.iter().any(|mark| mark.kind == kind) {
                let all = 0..self.blocks[ix].text.len();
                self.block_mut(ix).marks.remove(&kind, &all);
            }
        }
    }

    /// Every stretch of commented text, in the page's order.
    pub(super) fn placed_threads(
        &self,
    ) -> impl Iterator<Item = (usize, Range<usize>, ThreadId)> + '_ {
        self.blocks.iter().enumerate().flat_map(|(ix, block)| {
            block.marks.iter().filter_map(move |mark| match mark.kind {
                MarkKind::Comment(id) => Some((ix, mark.range.clone(), id)),
                _ => None,
            })
        })
    }

    /// Where a thread's text begins now, if any of it is left.
    pub fn thread_place(&self, id: ThreadId) -> Option<(usize, Range<usize>)> {
        self.placed_threads().find(|place| place.2 == id).map(|(ix, range, _)| (ix, range))
    }

    /// The thread on the text at a position. Where several overlap, the
    /// shortest: the others can still be reached beside it.
    pub fn thread_at(&self, at: Position) -> Option<ThreadId> {
        if at.cell.is_some() {
            return None;
        }
        self.blocks[at.block]
            .marks
            .iter()
            .filter(|mark| mark.range.start <= at.offset && at.offset <= mark.range.end)
            .filter_map(|mark| match mark.kind {
                MarkKind::Comment(id) => Some((mark.range.len(), id)),
                _ => None,
            })
            .min_by_key(|(len, _)| *len)
            .map(|(_, id)| id)
    }

    /// The open thread after or before the caret, or after the one given,
    /// going round at the ends.
    pub fn neighbour_thread(&self, from: Option<ThreadId>, forward: bool) -> Option<ThreadId> {
        let mut order: Vec<(Position, ThreadId)> = Vec::new();
        for (ix, range, id) in self.placed_threads() {
            if !order.iter().any(|(_, seen)| *seen == id) {
                order.push((Position::new(ix, range.start), id));
            }
        }
        let count = order.len();
        if count == 0 {
            return None;
        }
        let current = from.and_then(|id| order.iter().position(|(_, other)| *other == id));
        let ix = match current {
            Some(ix) if forward => (ix + 1) % count,
            Some(ix) => (ix + count - 1) % count,
            None => {
                let head = self.head();
                let after = order.iter().position(|(at, _)| *at >= head);
                if forward {
                    after.unwrap_or(0)
                } else {
                    (after.unwrap_or(count) + count - 1) % count
                }
            }
        };
        Some(order[ix].1)
    }
}
