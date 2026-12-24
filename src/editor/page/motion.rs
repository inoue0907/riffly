//! Moving the caret by characters and words. Rows need the layout, so Up,
//! Down, Home and End are the view's.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::{Page, Position, Selection, types};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Grapheme,
    Word,
}

impl Page {
    pub fn text_start(&self, ix: usize) -> Position {
        Position::new(ix, 0)
    }

    pub fn text_end(&self, ix: usize) -> Position {
        Position::new(ix, self.blocks[ix].text.len())
    }

    /// Where the caret lands on a block entered from above, or from below.
    /// A selection takes a table as one thing; a caret goes into its cells.
    pub fn enter(&self, ix: usize, from_above: bool, extend: bool) -> Position {
        let block = &self.blocks[ix];
        if block.is(types::TABLE) && !extend {
            if from_above {
                return Position::in_cell(ix, (0, 0), 0);
            }
            let cell = (block.rows.len() - 1, block.rows[0].len() - 1);
            return self.cell_end(ix, cell);
        }
        if from_above { self.text_start(ix) } else { self.text_end(ix) }
    }

    pub fn cell_end(&self, ix: usize, cell: (usize, usize)) -> Position {
        let offset = self.blocks[ix].rows[cell.0][cell.1].len();
        Position::in_cell(ix, cell, offset)
    }

    pub fn after(&self, at: Position, unit: Unit, extend: bool) -> Position {
        let text = self.text_at(at);
        if at.offset < text.len() {
            return Position { offset: next_stop(text, at.offset, unit), ..at };
        }
        if let Some(cell) = at.cell {
            if extend {
                return Position::new(at.block, 0);
            }
            if let Some(next) = self.neighbour_cell(at.block, cell, true) {
                return Position::in_cell(at.block, next, 0);
            }
        }
        match self.next_shown(at.block) {
            Some(next) => self.enter(next, true, extend),
            None => at,
        }
    }

    pub fn before(&self, at: Position, unit: Unit, extend: bool) -> Position {
        if at.offset > 0 {
            return Position { offset: previous_stop(self.text_at(at), at.offset, unit), ..at };
        }
        if let Some(cell) = at.cell {
            if extend {
                return Position::new(at.block, 0);
            }
            if let Some(previous) = self.neighbour_cell(at.block, cell, false) {
                return self.cell_end(at.block, previous);
            }
        }
        match self.previous_shown(at.block) {
            Some(previous) => self.enter(previous, false, extend),
            None => at,
        }
    }

    pub fn neighbour_cell(
        &self,
        ix: usize,
        (row, column): (usize, usize),
        forward: bool,
    ) -> Option<(usize, usize)> {
        let rows = &self.blocks[ix].rows;
        let width = rows[0].len();
        let at = row * width + column;
        let to = if forward { at + 1 } else { at.checked_sub(1)? };
        (to < rows.len() * width).then_some((to / width, to % width))
    }

    /// Left and Right. A plain arrow only drops a selection, to the side it
    /// points at.
    pub fn move_by(&mut self, unit: Unit, forward: bool, extend: bool) {
        let head = self.head();
        if self.has_selection() && !extend && self.selection().anchor != head {
            let (start, end) = self.ordered();
            self.place_caret(if forward { end } else { start });
            return;
        }
        let to = if forward {
            self.after(head, unit, extend)
        } else {
            self.before(head, unit, extend)
        };
        self.move_head(to, extend);
    }

    pub fn page_start(&self, extend: bool) -> Position {
        self.enter(0, true, extend)
    }

    pub fn page_end(&self, extend: bool) -> Position {
        self.enter(self.last_shown(), false, extend)
    }

    pub fn select_all(&mut self) {
        let (anchor, head) = (self.page_start(true), self.page_end(true));
        self.select(Selection { anchor, head });
    }

    pub fn select_word(&mut self, at: Position) {
        let word = word_around(self.text_at(at), at.offset);
        self.select(Selection {
            anchor: Position { offset: word.start, ..at },
            head: Position { offset: word.end, ..at },
        });
    }

    pub fn select_paragraph(&mut self, at: Position) {
        let end = self.text_at(at).len();
        self.select(Selection {
            anchor: Position { offset: 0, ..at },
            head: Position { offset: end, ..at },
        });
    }

    /// Escape with nothing open: the whole table from inside a cell, or else
    /// just the caret.
    pub fn escape(&mut self) {
        let head = self.head();
        if head.cell.is_some() {
            self.place_caret(Position::new(head.block, 0));
        } else if self.selection().anchor != head {
            self.place_caret(head);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Script {
    Space,
    Han,
    Hiragana,
    Word,
    Other,
}

fn script_of(piece: &str) -> Script {
    let first = piece.chars().next().unwrap_or(' ');
    if piece.chars().all(char::is_whitespace) {
        Script::Space
    } else if matches!(first, '\u{3041}'..='\u{309f}') {
        Script::Hiragana
    } else if matches!(first, '\u{3400}'..='\u{9fff}' | '々' | '\u{f900}'..='\u{faff}') {
        Script::Han
    } else if first.is_alphanumeric() || first == '_' {
        Script::Word
    } else {
        Script::Other
    }
}

/// The text's words and what is between them. Unicode's rules break between
/// every two kanji or hiragana, having no dictionary; a run of either is a
/// better guess at a word than one character.
fn pieces(text: &str) -> Vec<(Range<usize>, Script)> {
    let mut pieces: Vec<(Range<usize>, Script)> = Vec::new();
    for (start, piece) in text.split_word_bound_indices() {
        let script = script_of(piece);
        let range = start..start + piece.len();
        match pieces.last_mut() {
            Some((last, kind))
                if *kind == script && matches!(script, Script::Han | Script::Hiragana) =>
            {
                last.end = range.end;
            }
            _ => pieces.push((range, script)),
        }
    }
    pieces
}

/// The word at an offset, the one before it at the end of the text.
pub fn word_around(text: &str, offset: usize) -> Range<usize> {
    let pieces = pieces(text);
    pieces
        .iter()
        .find(|(range, script)| range.contains(&offset) && *script != Script::Space)
        .or_else(|| pieces.iter().find(|(range, _)| range.end == offset))
        .or_else(|| pieces.iter().find(|(range, _)| range.contains(&offset)))
        .map_or(offset..offset, |(range, _)| range.clone())
}

pub(super) fn next_stop(text: &str, offset: usize, unit: Unit) -> usize {
    match unit {
        Unit::Grapheme => text[offset..]
            .graphemes(true)
            .next()
            .map_or(offset, |cluster| offset + cluster.len()),
        Unit::Word => pieces(text)
            .into_iter()
            .find(|(range, script)| {
                range.end > offset && !matches!(script, Script::Space | Script::Other)
            })
            .map_or(text.len(), |(range, _)| range.end),
    }
}

pub(super) fn previous_stop(text: &str, offset: usize, unit: Unit) -> usize {
    match unit {
        Unit::Grapheme => text[..offset]
            .graphemes(true)
            .next_back()
            .map_or(0, |cluster| offset - cluster.len()),
        Unit::Word => pieces(text)
            .into_iter()
            .rev()
            .find(|(range, script)| {
                range.start < offset && !matches!(script, Script::Space | Script::Other)
            })
            .map_or(0, |(range, _)| range.start),
    }
}
