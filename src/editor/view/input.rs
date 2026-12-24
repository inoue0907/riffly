//! Typing, and text composed with an input method.
//!
//! The platform sees one text: the paragraph (or cell) the caret is in, with
//! what is being composed in its place. Its offsets are in UTF-16.

use std::ops::Range;

use gpui_kit::{
    Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window,
};

use super::{Composed, RifflyEditor};
use crate::editor::history::Step;
use crate::editor::page::Position;

fn to_utf16(text: &str, offset: usize) -> usize {
    text[..offset].encode_utf16().count()
}

/// The byte a UTF-16 offset is at, or the start of the character it is in.
fn from_utf16(text: &str, offset: usize) -> usize {
    let mut units = 0;
    for (at, letter) in text.char_indices() {
        units += letter.len_utf16();
        if units > offset {
            return at;
        }
    }
    text.len()
}

fn range_from_utf16(text: &str, range: &Range<usize>) -> Range<usize> {
    let start = from_utf16(text, range.start);
    start..from_utf16(text, range.end).max(start)
}

impl RifflyEditor {
    /// The text the platform sees, and where in it the composed text is.
    fn input_text(&self) -> (String, Range<usize>) {
        let head = self.page.head();
        let mut text = self.page.text_at(head).to_string();
        let composed = self.composed.as_ref().map_or("", |composed| composed.text.as_ref());
        let at = head.offset.min(text.len());
        text.insert_str(at, composed);
        (text, at..at + composed.len())
    }

    /// The same place in the paragraph without the composed text.
    fn without_composed(&self, offset: usize) -> usize {
        let at = self.page.head().offset;
        let len = self.composed.as_ref().map_or(0, |composed| composed.text.len());
        if offset <= at { offset } else { offset.saturating_sub(len).max(at) }
    }

    fn select_utf16(&mut self, range: &Range<usize>) {
        let (text, _) = self.input_text();
        let range = range_from_utf16(&text, range);
        let head = self.page.head();
        let start = self.without_composed(range.start);
        let end = self.without_composed(range.end);
        self.composed = None;
        self.page.place_caret(Position { offset: start, ..head });
        self.page.move_head(Position { offset: end, ..head }, true);
    }

    fn commit(&mut self, text: &str, cx: &mut Context<Self>) {
        self.composed = None;
        if text.is_empty() {
            cx.notify();
            return;
        }
        self.edit(Step::Typing, cx, |page| page.insert_text(text));
    }
}

impl EntityInputHandler for RifflyEditor {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let (text, _) = self.input_text();
        let range = range_from_utf16(&text, &range);
        *actual = Some(to_utf16(&text, range.start)..to_utf16(&text, range.end));
        Some(text[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let (text, composed) = self.input_text();
        let (range, reversed) = if let Some(state) = &self.composed {
            let start = composed.start + state.selected.start;
            (start..composed.start + state.selected.end, false)
        } else {
            let selection = self.page.selection();
            let (anchor, head) = (selection.anchor, selection.head);
            // Of a selection across paragraphs only this one's part shows.
            if anchor.same_text(&head) {
                (anchor.offset.min(head.offset)..anchor.offset.max(head.offset), head < anchor)
            } else {
                (head.offset..head.offset, false)
            }
        };
        Some(UTF16Selection {
            range: to_utf16(&text, range.start)..to_utf16(&text, range.end),
            reversed,
        })
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.composed.as_ref()?;
        let (text, composed) = self.input_text();
        Some(to_utf16(&text, composed.start)..to_utf16(&text, composed.end))
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(composed) = self.composed.take() {
            self.commit(&composed.text, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if self.composed.is_some() {
            // What replaces the composed text ends the composition. An empty
            // text is how Windows says it was given up.
            self.commit(&text, cx);
            return;
        }
        if let Some(range) = range {
            self.select_utf16(&range);
        } else if text.is_empty() {
            return;
        }
        if text.is_empty() {
            self.edit(Step::Whole, cx, |page| page.delete_selection());
            return;
        }
        self.type_text(&text, cx);
        self.open_typed_menu(&text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composed.is_none() {
            if let Some(range) = range {
                self.select_utf16(&range);
            }
            if text.is_empty() {
                return;
            }
            if self.page.has_selection() {
                self.edit(Step::Whole, cx, |page| page.delete_selection());
            }
            // Nothing to compose in: typing makes a paragraph next to it.
            if !self.page.blocks()[self.page.head().block].has_text() && self.page.cell().is_none() {
                self.edit(Step::Whole, cx, |page| page.split());
            }
        }
        if text.is_empty() {
            self.composed = None;
        } else {
            let selected = selected
                .map_or(text.len()..text.len(), |selected| range_from_utf16(text, &selected));
            self.composed = Some(Composed { text: text.to_string().into(), selected });
        }
        self.menu = None;
        self.reveal = Some(super::Reveal::Caret);
        self.start_blinking(cx);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _element: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (text, _) = self.input_text();
        let range = range_from_utf16(&text, &range);
        let (layout, corner) = self.text_of(self.page.head())?;
        // The frame may be older than the text.
        let start = layout.text().floor_char_boundary(range.start.min(layout.text().len()));
        let end = layout.text().floor_char_boundary(range.end.min(layout.text().len()));
        let from = layout.caret(start, false);
        let to = layout.caret(end, true);
        let width = if to.y == from.y { (to.x - from.x).max(gpui_kit::px(0.)) } else { gpui_kit::px(0.) };
        Some(Bounds::new(corner + from, gpui_kit::size(width, layout.line_height)))
    }

    fn character_index_for_point(
        &mut self,
        at: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let (layout, corner) = self.text_of(self.page.head())?;
        let (offset, _) = layout.offset_at(at - corner);
        Some(to_utf16(layout.text(), offset))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_count_an_emoji_as_two() {
        let text = "aあ👍b";
        assert_eq!(to_utf16(text, 4), 2);
        assert_eq!(to_utf16(text, 8), 4);
        assert_eq!(from_utf16(text, 2), 4);
        assert_eq!(from_utf16(text, 3), 4);
        assert_eq!(from_utf16(text, 4), 8);
        assert_eq!(from_utf16(text, 99), text.len());
    }
}
