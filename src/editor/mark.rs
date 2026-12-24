//! Inline formatting: marks over byte ranges of one block's text, and the
//! arithmetic that keeps them on their text while it is edited.

use std::ops::Range;

use gpui_kit::SharedString;

/// A comment thread's identity, carried by the mark that anchors it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ThreadId(pub u64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HighlightColor {
    /// Also the colour of a highlight that names none.
    #[default]
    Yellow,
    Green,
    Blue,
    Purple,
    Pink,
    Red,
    Gray,
}

impl HighlightColor {
    pub const ALL: [Self; 7] = [
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Red,
        Self::Gray,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Pink => "Pink",
            Self::Red => "Red",
            Self::Gray => "Gray",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextColor {
    Default,
    Gray,
    Brown,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Pink,
    Red,
}

impl TextColor {
    pub const ALL: [Self; 10] = [
        Self::Default,
        Self::Gray,
        Self::Brown,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Red,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Gray => "Gray",
            Self::Brown => "Brown",
            Self::Orange => "Orange",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Pink => "Pink",
            Self::Red => "Red",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MarkKind {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Link(SharedString),
    /// `None` is the default yellow.
    Highlight(Option<HighlightColor>),
    TextColor(TextColor),
    Superscript,
    Subscript,
    Mention(SharedString),
    Comment(ThreadId),
}

impl MarkKind {
    /// Whether text typed at the mark's end is in it too.
    pub fn continues(&self) -> bool {
        !matches!(self, Self::Code | Self::Link(_) | Self::Mention(_) | Self::Comment(_))
    }

    /// Whether the two cannot be on one character: a second colour or
    /// address replaces the first, and text is raised or lowered, not both.
    /// Comments may overlap, being about the text rather than how it looks.
    pub fn excludes(&self, other: &Self) -> bool {
        use MarkKind::*;
        matches!(
            (self, other),
            (Link(_), Link(_))
                | (Highlight(_), Highlight(_))
                | (TextColor(_), TextColor(_))
                | (Mention(_), Mention(_))
                | (Superscript, Subscript)
                | (Subscript, Superscript)
        ) || self == other
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub kind: MarkKind,
    pub range: Range<usize>,
}

impl Mark {
    pub fn new(kind: MarkKind, range: Range<usize>) -> Self {
        Self { kind, range }
    }
}

/// One block's marks, ordered by where they start. Ranges of one kind never
/// touch: they would be one range.
///
/// Every edit is made of one step, [`MarkList::copy`]: the marks on a stretch
/// of one text are painted onto a place in another. Typing over a range, say,
/// is copying what was before it and what was after it into an empty list.
/// Painting joins what meets, so no edit has to tidy up after itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkList {
    marks: Vec<Mark>,
}

impl MarkList {
    pub fn from_marks(marks: Vec<Mark>) -> Self {
        let mut list = Self::default();
        for mark in marks {
            list.paint(mark.kind, mark.range);
        }
        list
    }

    /// Puts a range in, taking up those of its kind that it meets.
    fn paint(&mut self, kind: MarkKind, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        let meets = |mark: &Mark| {
            mark.kind == kind && mark.range.start <= range.end && range.start <= mark.range.end
        };
        let joined = self.marks.iter().filter(|mark| meets(mark)).fold(range.clone(), |all, mark| {
            all.start.min(mark.range.start)..all.end.max(mark.range.end)
        });
        // One that only grows keeps its place among those starting with it.
        let grown = self.marks.iter().position(|mark| meets(mark) && mark.range.start == joined.start);
        let ix = grown.unwrap_or_else(|| {
            self.marks.partition_point(|mark| mark.range.start <= joined.start)
        });
        self.marks.insert(ix, Mark::new(kind.clone(), joined));
        let mut at = 0;
        self.marks.retain(|mark| {
            at += 1;
            at - 1 == ix || !meets(mark)
        });
    }

    /// Paints the marks `from` has on a part of its text, those `keep`
    /// accepts, onto this list with the part's start at `to`.
    fn copy(&mut self, from: &Self, part: Range<usize>, to: usize, keep: impl Fn(&MarkKind) -> bool) {
        for mark in from.marks.iter().filter(|mark| keep(&mark.kind)) {
            let start = mark.range.start.clamp(part.start, part.end.max(part.start));
            let end = mark.range.end.clamp(start, part.end.max(start));
            self.paint(mark.kind.clone(), start - part.start + to..end - part.start + to);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Mark> {
        self.marks.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    /// Whether all of a range has the mark; no characters have none.
    pub fn has(&self, kind: &MarkKind, range: &Range<usize>) -> bool {
        range.start < range.end
            && self.marks.iter().any(|mark| {
                mark.kind == *kind && mark.range.start <= range.start && mark.range.end >= range.end
            })
    }

    /// The first mark on the character at an offset, or ending there, that
    /// the test accepts. This is what "the link under the caret" means.
    pub fn mark_at(&self, offset: usize, accept: impl Fn(&MarkKind) -> bool) -> Option<&Mark> {
        let on = |mark: &&Mark| mark.range.contains(&offset) && accept(&mark.kind);
        let before = |mark: &&Mark| mark.range.end == offset && accept(&mark.kind);
        self.marks.iter().find(on).or_else(|| self.marks.iter().find(before))
    }

    /// The text cut wherever a mark begins or ends, each stretch with every
    /// mark on it. Covers `0..len` without gaps, which is what shaping needs.
    pub fn runs(&self, len: usize) -> Vec<(Range<usize>, Vec<&MarkKind>)> {
        let mut cuts: Vec<usize> = vec![0, len];
        for mark in &self.marks {
            cuts.push(mark.range.start.min(len));
            cuts.push(mark.range.end.min(len));
        }
        cuts.sort_unstable();
        cuts.dedup();
        cuts.windows(2)
            .map(|cut| {
                let kinds = self
                    .marks
                    .iter()
                    .filter(|mark| mark.range.start <= cut[0] && mark.range.end >= cut[1])
                    .map(|mark| &mark.kind)
                    .collect();
                (cut[0]..cut[1], kinds)
            })
            .collect()
    }

    /// Puts a mark on a range, in place of any it excludes.
    pub fn add(&mut self, kind: MarkKind, range: Range<usize>) {
        self.remove_where(&range, |other| other.excludes(&kind) && *other != kind);
        self.paint(kind, range);
    }

    pub fn remove(&mut self, kind: &MarkKind, range: &Range<usize>) {
        self.remove_where(range, |other| other == kind);
    }

    /// Takes the marks a test picks off a range; what sticks out stays.
    pub fn remove_where(&mut self, range: &Range<usize>, pick: impl Fn(&MarkKind) -> bool) {
        if range.is_empty() {
            return;
        }
        let old = std::mem::take(self);
        self.copy(&old, 0..range.start, 0, |_| true);
        self.copy(&old, range.clone(), range.start, |kind| !pick(kind));
        self.copy(&old, range.end..usize::MAX, range.end, |_| true);
    }

    /// Follows a replacement of `range` by `len` new bytes. The new text is
    /// in a mark that reached around it on both sides and in no other.
    pub fn splice(&mut self, range: Range<usize>, len: usize) {
        let old = std::mem::take(self);
        let end = range.start + len;
        self.copy(&old, 0..range.start, 0, |_| true);
        self.copy(&old, range.end..usize::MAX, end, |_| true);
        for mark in &old.marks {
            if mark.range.start < range.start && range.end < mark.range.end {
                self.paint(mark.kind.clone(), range.start..end);
            }
        }
    }

    /// The marks on a part of the text, counted from the part's start.
    pub fn slice(&self, range: Range<usize>) -> Self {
        let mut part = Self::default();
        part.copy(self, range, 0, |_| true);
        part
    }

    /// Adds the marks of text that was put at `offset`.
    pub fn append(&mut self, other: &Self, offset: usize) {
        self.copy(other, 0..usize::MAX, offset, |_| true);
    }

    /// The marks newly typed text takes at an offset: those around it, and
    /// those ending there that continue.
    pub fn typed_at(&self, offset: usize) -> Vec<MarkKind> {
        self.marks
            .iter()
            .filter(|mark| {
                mark.range.start < offset
                    && (mark.range.end > offset
                        || (mark.range.end == offset && mark.kind.continues()))
            })
            .map(|mark| mark.kind.clone())
            .collect()
    }
}

// A list holding one range is what these tests compare, not a slip for the
// numbers in it.
#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    fn bold(ranges: &[Range<usize>]) -> MarkList {
        MarkList::from_marks(
            ranges.iter().map(|range| Mark::new(MarkKind::Bold, range.clone())).collect(),
        )
    }

    #[test]
    fn touching_ranges_of_one_mark_are_one_range() {
        assert_eq!(bold(&[0..2, 2..4, 6..8]), bold(&[0..4, 6..8]));
        let mut marks = bold(&[0..2]);
        marks.add(MarkKind::Bold, 1..5);
        assert_eq!(marks, bold(&[0..5]));
    }

    #[test]
    fn removing_the_middle_leaves_both_ends() {
        let mut marks = bold(&[0..9]);
        marks.remove(&MarkKind::Bold, &(3..6));
        assert_eq!(marks, bold(&[0..3, 6..9]));
    }

    #[test]
    fn a_splice_keeps_marks_on_their_text() {
        // Before, inside, at the end, across the start, over all of it.
        let cases = [
            (0..0, 2, vec![4..8]),
            (3..3, 2, vec![2..8]),
            (6..6, 2, vec![2..6]),
            (1..3, 1, vec![2..5]),
            (0..8, 3, vec![]),
            (4..8, 0, vec![2..4]),
            (2..2, 1, vec![3..7]),
        ];
        for (range, len, expected) in cases {
            let mut marks = bold(&[2..6]);
            marks.splice(range.clone(), len);
            assert_eq!(marks, bold(&expected), "{range:?} by {len}");
        }
    }

    #[test]
    fn a_second_colour_replaces_the_first_where_they_meet() {
        let red = MarkKind::TextColor(TextColor::Red);
        let blue = MarkKind::TextColor(TextColor::Blue);
        let mut marks = MarkList::from_marks(vec![Mark::new(red.clone(), 0..6)]);
        marks.add(blue.clone(), 2..4);
        assert!(marks.has(&red, &(0..2)) && marks.has(&red, &(4..6)) && marks.has(&blue, &(2..4)));
        assert!(!marks.has(&red, &(1..3)));

        let mut marks = MarkList::from_marks(vec![Mark::new(MarkKind::Superscript, 0..4)]);
        marks.add(MarkKind::Subscript, 0..4);
        assert_eq!(marks.iter().count(), 1);
    }

    #[test]
    fn runs_cover_the_text_without_gaps() {
        let marks = MarkList::from_marks(vec![
            Mark::new(MarkKind::Bold, 1..4),
            Mark::new(MarkKind::Italic, 3..6),
        ]);
        let runs: Vec<(Range<usize>, usize)> =
            marks.runs(8).into_iter().map(|(range, kinds)| (range, kinds.len())).collect();
        assert_eq!(runs, [(0..1, 0), (1..3, 1), (3..4, 2), (4..6, 1), (6..8, 0)]);
    }

    #[test]
    fn a_link_does_not_continue_but_bold_does() {
        let marks = MarkList::from_marks(vec![
            Mark::new(MarkKind::Bold, 0..4),
            Mark::new(MarkKind::Link("x".into()), 0..4),
        ]);
        assert_eq!(marks.typed_at(4), [MarkKind::Bold]);
        assert_eq!(marks.typed_at(2).len(), 2);
        assert!(marks.typed_at(0).is_empty());
    }

    /// The same marks kept the simple way: every byte with its own kinds.
    #[derive(Clone)]
    struct Bytes(Vec<Vec<MarkKind>>);

    impl Bytes {
        fn add(&mut self, kind: &MarkKind, range: Range<usize>) {
            for byte in &mut self.0[range] {
                byte.retain(|other| !other.excludes(kind));
                byte.push(kind.clone());
            }
        }

        fn splice(&mut self, range: Range<usize>, len: usize) {
            // In a mark only if the bytes on both sides are, and all between.
            let around: Vec<MarkKind> = if range.start == 0 || range.end == self.0.len() {
                Vec::new()
            } else {
                let mut kinds = self.0[range.start - 1].clone();
                kinds.retain(|kind| self.0[range.start..=range.end].iter().all(|b| b.contains(kind)));
                kinds
            };
            self.0.splice(range, vec![around; len]);
        }
    }

    fn check(marks: &MarkList, bytes: &Bytes, step: &str) {
        for (at, kinds) in bytes.0.iter().enumerate() {
            let on: Vec<&MarkKind> =
                marks.iter().filter(|m| m.range.contains(&at)).map(|m| &m.kind).collect();
            assert!(
                on.len() == kinds.len() && kinds.iter().all(|kind| on.contains(&kind)),
                "byte {at} after {step}: {on:?} instead of {kinds:?}"
            );
        }
        let list: Vec<&Mark> = marks.iter().collect();
        assert!(list.is_sorted_by_key(|mark| mark.range.start), "order after {step}: {list:?}");
        for (ix, mark) in list.iter().enumerate() {
            assert!(!mark.range.is_empty() && mark.range.end <= bytes.0.len(), "{step}: {mark:?}");
            for other in &list[ix + 1..] {
                assert!(
                    other.kind != mark.kind || other.range.start > mark.range.end,
                    "{mark:?} meets {other:?} after {step}"
                );
            }
        }
    }

    #[test]
    fn random_edits_agree_with_marks_kept_byte_by_byte() {
        let kinds = [
            MarkKind::Bold,
            MarkKind::Code,
            MarkKind::Link("a".into()),
            MarkKind::Link("b".into()),
            MarkKind::Highlight(None),
            MarkKind::TextColor(TextColor::Red),
            MarkKind::TextColor(TextColor::Blue),
            MarkKind::Superscript,
            MarkKind::Subscript,
        ];
        for seed in 1..=300u64 {
            // Xorshift: the same numbers on every run, so a failure repeats.
            let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut below = move |limit: usize| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 16) as usize % limit
            };
            let mut marks = MarkList::default();
            let mut bytes = Bytes(vec![Vec::new(); 12]);
            for _ in 0..60 {
                let len = bytes.0.len();
                let (a, b) = (below(len + 1), below(len + 1));
                let range = a.min(b)..a.max(b);
                let kind = kinds[below(kinds.len())].clone();
                let op = below(8);
                let step = format!("seed {seed}, op {op} on {range:?} with {kind:?}");
                match op {
                    0..=2 => {
                        marks.add(kind.clone(), range.clone());
                        bytes.add(&kind, range);
                    }
                    3 => {
                        marks.remove(&kind, &range);
                        bytes.0[range].iter_mut().for_each(|byte| byte.retain(|k| *k != kind));
                    }
                    4 => {
                        marks.remove_where(&range, MarkKind::continues);
                        bytes.0[range].iter_mut().for_each(|byte| byte.retain(|k| !k.continues()));
                    }
                    5 | 6 => {
                        // Short replacements, or the text would soon be gone.
                        let range = range.start..range.end.min(range.start + 3);
                        let new = below(5);
                        marks.splice(range.clone(), new);
                        bytes.splice(range, new);
                    }
                    // Cut in two and joined the other way round.
                    _ => {
                        let mut turned = marks.slice(a..len);
                        turned.append(&marks.slice(0..a), len - a);
                        marks = turned;
                        bytes.0.rotate_left(a);
                    }
                }
                check(&marks, &bytes, &step);
            }
        }
    }
}
