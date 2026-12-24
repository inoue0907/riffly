//! Copying and pasting. Other programs get text or markdown; the editor
//! itself also remembers the blocks, so that marks survive a trip.

use super::edit::part;
use super::{BlockContent, Cover, MarkKind, Page, types};
use crate::editor::mark::{MarkList, ThreadId};
use crate::editor::{inline, markdown};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    pub text: String,
    blocks: Vec<BlockContent>,
    /// From inside one paragraph, so it goes into the text it is pasted in.
    inline: bool,
}

impl Page {
    /// The selection as text and as blocks; `None` when there is none.
    pub fn copy(&self) -> Option<Clip> {
        if !self.has_selection() {
            return None;
        }
        let (start, end) = self.ordered();
        if start.same_text(&end) && (start.cell.is_some() || self.blocks[start.block].has_text()) {
            let range = start.offset..end.offset;
            let content = match start.cell {
                Some(_) => BlockContent::paragraph(&self.text_at(start)[range]),
                None => {
                    let part = part(&self.blocks[start.block], range);
                    BlockContent::paragraph(part.text).with_marks(part.marks)
                }
            };
            return Some(Clip {
                text: content.text.clone(),
                blocks: vec![content],
                inline: true,
            });
        }
        let last = if start.block < end.block { self.hidden_after(end.block) } else { end.block + 1 };
        let blocks = (start.block..last)
            .map(|ix| match self.cover(ix) {
                Some(Cover::Text(None, range)) => part(&self.blocks[ix], range),
                _ => self.blocks[ix].content.clone(),
            })
            .collect();
        Some(self.clip(start.block, blocks))
    }

    /// The touched paragraphs whole, whatever of them is selected.
    pub fn copy_paragraphs(&self) -> Clip {
        let touched = self.touched();
        let blocks = touched.clone().map(|ix| self.blocks[ix].content.clone()).collect();
        self.clip(touched.start, blocks)
    }

    fn clip(&self, first: usize, blocks: Vec<BlockContent>) -> Clip {
        let numbers = self.numbers();
        let text = blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| !block.is_empty_paragraph())
            .map(|(ix, block)| markdown::block_text(block, numbers[first + ix]))
            .collect::<Vec<_>>()
            .join("\n\n");
        // The system's clipboard cannot hold nothing.
        let text = if text.is_empty() { "\n".to_string() } else { text };
        Clip { text, blocks, inline: false }
    }

    /// Pastes text in place of the selection. `clip` is what this editor
    /// copied last; it is used only if the text is still the same.
    pub fn paste(&mut self, text: &str, clip: Option<&Clip>) -> bool {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let (start, _) = self.ordered();
        if start.cell.is_some() || self.blocks[start.block].is(types::CODE_BLOCK) {
            return self.insert_marked(&text, &[]);
        }
        if let Some(clip) = clip.filter(|clip| clip.text == text) {
            return self.paste_clip(clip);
        }
        let line = text.strip_suffix('\n').unwrap_or(&text);
        if !line.contains('\n') {
            let (read, marks) = inline::parse(line);
            if marks.is_empty() {
                return self.insert_text(line);
            }
            self.cut_out();
            self.insert_with(&read, &marks);
            return true;
        }
        let blocks = markdown::parse(&text)
            .into_iter()
            .flat_map(|block| {
                // In a file these lines are one paragraph; pasted, each is one.
                if !block.is(types::PARAGRAPH) {
                    return vec![block];
                }
                let mut start = 0;
                let lines = block.text.split('\n').map(|line| {
                    let range = start..start + line.len();
                    start = range.end + 1;
                    part(&block, range)
                });
                lines.collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        self.insert_blocks(blocks)
    }

    fn paste_clip(&mut self, clip: &Clip) -> bool {
        let marks = self.typing_marks();
        self.cut_out();
        // A thread stays on one stretch of text: it comes along when that
        // was cut, not when it was copied.
        let placed: Vec<ThreadId> = self.placed_threads().map(|(_, _, id)| id).collect();
        let mut blocks = clip.blocks.clone();
        for block in &mut blocks {
            let len = block.text.len();
            block.marks.remove_where(&(0..len), |kind| match kind {
                MarkKind::Comment(id) => placed.contains(id) || self.thread(*id).is_none(),
                _ => false,
            });
        }
        if !clip.inline {
            return self.insert_blocks(blocks);
        }
        let Some(content) = blocks.pop() else {
            return false;
        };
        // Plain text takes on the look of its new place, as typed text does.
        if content.marks.is_empty() {
            self.insert_marked(&content.text, &marks);
        } else {
            self.insert_with(&content.text, &content.marks);
        }
        true
    }

    /// Text at the caret with marks of its own, where marks can be.
    fn insert_with(&mut self, text: &str, marks: &MarkList) {
        let at = self.head();
        self.insert_marked(text, &[]);
        if at.cell.is_none() && self.blocks[at.block].is_prose() {
            self.block_mut(at.block).marks.append(marks, at.offset);
        }
    }
}
