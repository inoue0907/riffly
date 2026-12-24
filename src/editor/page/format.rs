//! Marks on the selection, or on what is typed next.

use std::ops::Range;

use gpui_kit::SharedString;

use super::{MarkKind, Page};

impl Page {
    /// Whether marks can be set where the caret or selection is.
    pub fn takes_marks(&self) -> bool {
        if self.has_selection() {
            return !self.prose_ranges().is_empty();
        }
        self.head().cell.is_none() && self.head_block().is_prose()
    }

    /// Whether all of the selection has a mark, or text typed now would.
    pub fn is_marked(&self, kind: &MarkKind) -> bool {
        if !self.has_selection() {
            return self.typing_marks().contains(kind);
        }
        let ranges = self.prose_ranges();
        !ranges.is_empty()
            && ranges.iter().all(|(ix, range)| self.blocks[*ix].marks.has(kind, range))
    }

    pub fn toggle_mark(&mut self, kind: MarkKind) -> bool {
        let on = self.is_marked(&kind);
        self.set_mark(kind, !on)
    }

    /// Puts a mark on the selection or takes it off. With only a caret the
    /// page's text stays as it is, and `false` says so.
    pub fn set_mark(&mut self, kind: MarkKind, on: bool) -> bool {
        if !self.takes_marks() {
            return false;
        }
        if !self.has_selection() {
            let mut stored = self.typing_marks();
            stored.retain(|other| !kind.excludes(other));
            if on {
                stored.push(kind);
            }
            self.stored = Some(stored);
            return false;
        }
        for (ix, range) in self.prose_ranges() {
            let marks = &mut self.block_mut(ix).marks;
            if on {
                marks.add(kind.clone(), range);
            } else {
                marks.remove(&kind, &range);
            }
        }
        true
    }

    /// Back to plain text. Comments and mentions say something, so they stay.
    pub fn clear_marks(&mut self) -> bool {
        let keep = |kind: &MarkKind| matches!(kind, MarkKind::Comment(_) | MarkKind::Mention(_));
        if self.has_selection() {
            for (ix, range) in self.prose_ranges() {
                self.block_mut(ix).marks.remove_where(&range, |kind| !keep(kind));
            }
            return true;
        }
        if !self.takes_marks() {
            return false;
        }
        let at = self.head();
        let around: Vec<_> = self
            .head_block()
            .marks
            .iter()
            .filter(|mark| !keep(&mark.kind))
            .filter(|mark| mark.range.start <= at.offset && at.offset <= mark.range.end)
            .cloned()
            .collect();
        let marks = &mut self.block_mut(at.block).marks;
        for mark in &around {
            marks.remove(&mark.kind, &mark.range);
        }
        self.stored = Some(Vec::new());
        !around.is_empty()
    }

    /// The link the caret or the start of the selection is on.
    pub fn link(&self) -> Option<(Range<usize>, SharedString)> {
        let (start, _) = self.ordered();
        if start.cell.is_some() {
            return None;
        }
        let mark = self.blocks[start.block]
            .marks
            .mark_at(start.offset, |kind| matches!(kind, MarkKind::Link(_)))?;
        match &mark.kind {
            MarkKind::Link(address) => Some((mark.range.clone(), address.clone())),
            _ => None,
        }
    }

    /// Links the selection, or changes the link under the caret. An empty
    /// address takes the link away.
    pub fn set_link(&mut self, address: &str) -> bool {
        let address = complete_address(address);
        let ranges = if self.has_selection() {
            self.prose_ranges()
        } else {
            let ix = self.head().block;
            self.link().map(|(range, _)| (ix, range)).into_iter().collect()
        };
        for (ix, range) in &ranges {
            let marks = &mut self.block_mut(*ix).marks;
            marks.remove_where(range, |kind| matches!(kind, MarkKind::Link(_)));
            if !address.is_empty() {
                marks.add(MarkKind::Link(address.clone().into()), range.clone());
            }
        }
        !ranges.is_empty()
    }
}

/// `example.com` as someone types it, as an address a browser opens.
fn complete_address(address: &str) -> String {
    let address = address.trim();
    let complete = address.is_empty()
        || address.contains("://")
        || address.starts_with("mailto:")
        || address.starts_with('#');
    if complete { address.to_string() } else { format!("https://{address}") }
}
