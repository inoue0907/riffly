//! The marks inside a paragraph, as Markdown spells them.
//!
//! Marks Markdown has a sign for are written with it: `**bold**`, `*italic*`,
//! `~~struck~~`, `` `code` ``, `[link](address)` and `==highlight==`. The rest,
//! and any mark whose sign would not be read back in its place, are written as
//! HTML tags, which Markdown lets through. Comments are not written.
//!
//! Whatever [`write`] spells is read back before it is handed out, twice: by
//! the rules CommonMark sets for where a sign may stand, and by the looser
//! ones used here for text in Chinese, Japanese and Korean, which puts no
//! spaces round its words. Only a spelling both agree on is used.

use std::cmp::Reverse;
use std::ops::Range;

use super::mark::{HighlightColor, Mark, MarkKind, MarkList, TextColor};

/// The characters a backslash takes the meaning from.
const SPECIAL: &[u8] = b"\\*_~=`[]<!$";

/// Reads a paragraph's source: its text, and the marks on it.
pub fn parse(source: &str) -> (String, MarkList) {
    let mut text = String::with_capacity(source.len());
    let mut marks = MarkList::default();
    let mut copied = 0;
    for part in passages(source, &[], &[]) {
        text.push_str(&source[copied..part.start]);
        let read = read(&source[part.clone()], false);
        marks.append(&read.marks, text.len());
        text.push_str(&read.text);
        copied = part.end;
    }
    text.push_str(&source[copied..]);
    (text, marks)
}

/// Spells a paragraph so that [`parse`] reads the same text and marks.
///
/// The character at each of `guards` is escaped whatever it stands for, and
/// no mark is carried over the line starts in `cuts`.
pub fn write(text: &str, marks: &MarkList, guards: &[usize], cuts: &[usize]) -> String {
    if marks.is_empty() && guards.is_empty() && !text.bytes().any(|byte| SPECIAL.contains(&byte)) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut copied = 0;
    for part in passages(text, guards, cuts) {
        out.push_str(&text[copied..part.start]);
        let guards: Vec<usize> =
            guards.iter().filter(|at| part.contains(at)).map(|at| at - part.start).collect();
        out.push_str(&write_passage(&text[part.clone()], &marks.slice(part.clone()), &guards).0);
        copied = part.end;
    }
    out.push_str(&text[copied..]);
    out
}

/// The stretches marks live in: lines in a row, without the blank lines and
/// the fenced code between them. A guarded fence is not one.
fn passages(text: &str, guards: &[usize], cuts: &[usize]) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        lines.push(start..start + line.len());
        start += line.len() + 1;
    }
    let fence = |line: &Range<usize>| {
        text[line.clone()].starts_with("```") && !guards.contains(&line.start)
    };
    let mut parts = Vec::new();
    let mut open: Option<Range<usize>> = None;
    let mut ix = 0;
    while let Some(line) = lines.get(ix) {
        if fence(line)
            && let Some(len) = lines[ix + 1..].iter().position(fence)
        {
            parts.extend(open.take());
            ix += len + 2;
            continue;
        }
        if text[line.clone()].trim().is_empty() {
            parts.extend(open.take());
        } else {
            if cuts.contains(&line.start) {
                parts.extend(open.take());
            }
            open = Some(open.map_or(line.start, |part| part.start)..line.end);
        }
        ix += 1;
    }
    parts.extend(open);
    parts
}

// Reading.

struct Read {
    text: String,
    marks: MarkList,
    /// The stretches of the source that were signs, not text.
    syntax: Vec<Range<usize>>,
}

enum Item {
    Text(String),
    /// Signs that may open or close a mark; `left` are those still unused.
    Run { sign: u8, left: Range<usize>, len: usize, open: bool, close: bool },
    /// A bracket or a tag: text unless it found its partner.
    Token { source: Range<usize>, tag: bool, used: bool },
}

/// One side of an item: before it, or after it.
type Edge = (usize, bool);

#[derive(Default)]
struct Reader<'a> {
    source: &'a str,
    strict: bool,
    items: Vec<Item>,
    /// Whether the next text must not join the text before it.
    sealed: bool,
    /// The runs that may still be used, as places in `items`.
    runs: Vec<usize>,
    /// The open brackets: the item, the runs before it, and whether a link
    /// may still start there.
    brackets: Vec<(usize, usize, bool)>,
    tags: Vec<(usize, Tag)>,
    marks: Vec<(MarkKind, Edge, Edge)>,
    syntax: Vec<Range<usize>>,
}

fn read(source: &str, strict: bool) -> Read {
    let mut reader = Reader { source, strict, ..Reader::default() };
    reader.scan();
    reader.pair_runs(0);
    reader.finish()
}

impl Reader<'_> {
    fn text(&mut self, text: &str) {
        match self.items.last_mut() {
            Some(Item::Text(last)) if !self.sealed => last.push_str(text),
            _ => self.items.push(Item::Text(text.to_string())),
        }
        self.sealed = false;
    }

    fn token(&mut self, source: Range<usize>, tag: bool) -> usize {
        self.items.push(Item::Token { source, tag, used: false });
        self.items.len() - 1
    }

    fn use_token(&mut self, ix: usize) {
        if let Item::Token { source, used, .. } = &mut self.items[ix] {
            *used = true;
            self.syntax.push(source.clone());
        }
    }

    fn scan(&mut self) {
        let source = self.source;
        let bytes = source.as_bytes();
        let mut at = 0;
        while let Some(char) = source[at..].chars().next() {
            if let Some(end) = verbatim(source, at) {
                self.text(&source[at..end]);
                at = end;
                continue;
            }
            let byte = bytes[at];
            let same = bytes[at..].iter().take_while(|next| **next == byte).count();
            match byte {
                b'\\' => {
                    let end = at + same;
                    if !bytes.get(end).is_some_and(|next| SPECIAL.contains(next)) {
                        self.text(&source[at..end]);
                        at = end;
                        continue;
                    }
                    self.syntax.push(at..end);
                    self.text(&source[at..at + same / 2]);
                    at = end;
                    if same % 2 == 1 {
                        self.text(&source[at..at + 1]);
                        at += 1;
                    }
                }
                b'`' => match closing_ticks(source, at + same, same) {
                    Some(end) => {
                        let mut inner = &source[at + same..end];
                        if inner.len() > 1
                            && inner.starts_with(' ')
                            && inner.ends_with(' ')
                            && inner.bytes().any(|byte| byte != b' ')
                        {
                            inner = &inner[1..inner.len() - 1];
                        }
                        self.syntax.extend([at..at + same, end..end + same]);
                        self.sealed = true;
                        self.text(inner);
                        self.sealed = true;
                        let ix = self.items.len() - 1;
                        self.marks.push((MarkKind::Code, (ix, false), (ix, true)));
                        at = end + same;
                    }
                    None => {
                        self.text(&source[at..at + same]);
                        at += same;
                    }
                },
                b'*' | b'_' => {
                    self.run(at, same);
                    at += same;
                }
                b'~' | b'=' => {
                    if same == 2 {
                        self.run(at, same);
                    } else {
                        self.text(&source[at..at + same]);
                    }
                    at += same;
                }
                b'[' => {
                    let ix = self.token(at..at + 1, false);
                    self.brackets.push((ix, self.runs.len(), true));
                    at += 1;
                }
                b']' => at = self.close_bracket(at),
                b'<' => match tag(&source[at..]) {
                    Some((tag, len)) => {
                        self.tag(tag, at..at + len);
                        at += len;
                    }
                    None => {
                        self.text("<");
                        at += 1;
                    }
                },
                _ => {
                    let len = char.len_utf8();
                    self.text(&source[at..at + len]);
                    at += len;
                }
            }
        }
    }

    fn run(&mut self, at: usize, len: usize) {
        let sign = self.source.as_bytes()[at];
        let before = self.source[..at].chars().next_back();
        let after = self.source[at + len..].chars().next();
        let (open, close) = flanks(sign, before, after, self.strict);
        self.items.push(Item::Run { sign, left: at..at + len, len, open, close });
        if open || close {
            self.runs.push(self.items.len() - 1);
        }
    }

    fn close_bracket(&mut self, at: usize) -> usize {
        let Some((opener, runs, active)) = self.brackets.pop() else {
            self.token(at..at + 1, false);
            return at + 1;
        };
        let filled = opener + 1 < self.items.len();
        let address = if active && filled { address(self.source, at + 1) } else { None };
        let Some((address, end)) = address else {
            self.token(at..at + 1, false);
            return at + 1;
        };
        self.pair_runs(runs);
        let closer = self.token(at..end, false);
        self.use_token(opener);
        self.use_token(closer);
        let kind = MarkKind::Link(address.into());
        self.marks.push((kind, (opener, true), (closer, false)));
        // A link holds no link.
        for bracket in &mut self.brackets {
            bracket.2 = false;
        }
        end
    }

    fn tag(&mut self, tag: Tag, source: Range<usize>) {
        let ix = self.token(source, true);
        if tag.kind.is_some() {
            self.tags.push((ix, tag));
            return;
        }
        let Some(open) = self.tags.iter().rposition(|(_, open)| open.name == tag.name) else {
            return;
        };
        let start = self.tags[open].0;
        let filled =
            self.items[start + 1..ix].iter().any(|item| !matches!(item, Item::Token { tag: true, .. }));
        if !filled {
            return;
        }
        if let (_, Tag { kind: Some(kind), .. }) = self.tags.remove(open) {
            self.use_token(start);
            self.use_token(ix);
            self.marks.push((kind, (start, true), (ix, false)));
        }
    }

    /// Pairs the runs from `first` on, each closing one with the nearest
    /// before it that it can close, and is done with them.
    fn pair_runs(&mut self, first: usize) {
        let mut at = first;
        while at < self.runs.len() {
            let closer = self.runs[at];
            let Item::Run { sign, ref left, len, open, close } = self.items[closer] else {
                unreachable!("only runs are kept");
            };
            let unused = left.len();
            let partner = (first..at).rev().find(|before| {
                let Item::Run { sign: other, len: other_len, open: opens, close: closes, .. } =
                    self.items[self.runs[*before]]
                else {
                    return false;
                };
                // CommonMark's rule of three, which reads `*a**b*` as one
                // mark round two signs.
                let ambiguous = matches!(sign, b'*' | b'_')
                    && (closes || open)
                    && (len + other_len) % 3 == 0
                    && len % 3 != 0;
                other == sign && opens && !ambiguous
            });
            let Some(partner) = partner.filter(|_| close) else {
                if open {
                    at += 1;
                } else {
                    self.runs.remove(at);
                }
                continue;
            };
            let opener = self.runs[partner];
            let Item::Run { left, .. } = &mut self.items[opener] else {
                unreachable!("only runs are kept");
            };
            let used = if unused >= 2 && left.len() >= 2 { 2 } else { 1 };
            left.end -= used;
            let spent = left.start == left.end;
            self.syntax.push(left.end..left.end + used);
            let Item::Run { left, .. } = &mut self.items[closer] else {
                unreachable!("only runs are kept");
            };
            left.start += used;
            let done = left.start == left.end;
            self.syntax.push(left.start - used..left.start);
            let kind = match (sign, used) {
                (b'~', _) => MarkKind::Strike,
                (b'=', _) => MarkKind::Highlight(None),
                (_, 2) => MarkKind::Bold,
                _ => MarkKind::Italic,
            };
            self.marks.push((kind, (opener, true), (closer, false)));
            if done {
                self.runs.remove(at);
            }
            self.runs.drain(partner + usize::from(!spent)..at);
            at = partner + usize::from(!spent);
        }
        self.runs.truncate(first);
    }

    fn finish(self) -> Read {
        let mut text = String::with_capacity(self.source.len());
        let mut sides = Vec::with_capacity(self.items.len());
        for item in &self.items {
            let start = text.len();
            match item {
                Item::Text(part) => text.push_str(part),
                Item::Run { left, .. } => text.push_str(&self.source[left.clone()]),
                Item::Token { used: true, .. } => {}
                Item::Token { source, .. } => text.push_str(&self.source[source.clone()]),
            }
            sides.push((start, text.len()));
        }
        let place = |(ix, after): Edge| if after { sides[ix].1 } else { sides[ix].0 };
        let mut found: Vec<Mark> = self
            .marks
            .into_iter()
            .map(|(kind, start, end)| Mark::new(kind, place(start)..place(end)))
            .filter(|mark| !mark.range.is_empty())
            .collect();
        // Of marks that exclude each other the inner one shows.
        found.sort_by_key(|mark| (mark.range.start, Reverse(mark.range.end)));
        let mut marks = MarkList::default();
        for mark in found {
            marks.add(mark.kind, mark.range);
        }
        Read { text, marks, syntax: self.syntax }
    }
}

/// Whether signs between these two characters may open and close a mark.
fn flanks(sign: u8, before: Option<char>, after: Option<char>, strict: bool) -> (bool, bool) {
    let blank = |char: Option<char>| char.is_none_or(char::is_whitespace);
    let sticks = |char: Option<char>| {
        char.is_some_and(|char| !char.is_alphanumeric() && !char.is_whitespace())
    };
    let left = !blank(after) && (!sticks(after) || blank(before) || sticks(before));
    let right = !blank(before) && (!sticks(before) || blank(after) || sticks(after));
    if sign == b'_' {
        return (left && (!right || sticks(before)), right && (!left || sticks(after)));
    }
    let (mut open, mut close) = (left, right);
    if !strict && (before.is_some_and(is_cjk) || after.is_some_and(is_cjk)) {
        (open, close) = (!blank(after), !blank(before));
    }
    if sign == b'=' {
        // `a==b` compares.
        let word = |char: Option<char>| {
            char.is_some_and(|char| char.is_alphanumeric() && !is_cjk(char))
        };
        open &= !word(before);
        close &= !word(after);
    }
    (open, close)
}

fn is_cjk(char: char) -> bool {
    matches!(u32::from(char),
        0x1100..=0x11FF | 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF
        | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

/// Where the next run of exactly `len` backticks starts.
fn closing_ticks(source: &str, from: usize, len: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut at = from;
    while at < bytes.len() {
        let ticks = bytes[at..].iter().take_while(|byte| **byte == b'`').count();
        if ticks == len {
            return Some(at);
        }
        at += ticks.max(1);
    }
    None
}

/// The address in brackets at `at`, and where it ends. One with a title is
/// left alone, as there is no place to keep the title.
fn address(source: &str, at: usize) -> Option<(String, usize)> {
    let inner = source.get(at..)?.strip_prefix('(')?;
    let (inner, angled) = match inner.strip_prefix('<') {
        Some(inner) => (inner, true),
        None => (inner, false),
    };
    let start = source.len() - inner.len();
    let mut address = String::new();
    let mut depth = 0;
    let mut chars = inner.char_indices().peekable();
    while let Some((ix, char)) = chars.next() {
        let end = start + ix;
        match char {
            '\\' => match chars.next_if(|(_, next)| "()<>\\".contains(*next)) {
                Some((_, next)) => address.push(next),
                None => address.push('\\'),
            },
            '>' if angled => {
                let closed = source[end + 1..].starts_with(')') && !address.is_empty();
                return closed.then_some((address, end + 2));
            }
            ')' if !angled && depth == 0 => {
                return (!address.is_empty()).then_some((address, end + 1));
            }
            '\n' => return None,
            _ if angled => address.push(char),
            _ if char.is_whitespace() => return None,
            _ => {
                depth += i32::from(char == '(') - i32::from(char == ')');
                address.push(char);
            }
        }
    }
    None
}

fn write_address(address: &str) -> String {
    let mut depth = 0;
    let balanced = address.chars().all(|char| {
        depth += i32::from(char == '(') - i32::from(char == ')');
        depth >= 0
    }) && depth == 0;
    let plain = balanced && !address.contains(|char: char| char.is_whitespace() || "<>".contains(char));
    let mut out = String::from(if plain { "(" } else { "(<" });
    let mut chars = address.chars().peekable();
    while let Some(char) = chars.next() {
        let escaped = match char {
            '\\' => chars.peek().is_none_or(|next| "()<>\\".contains(*next)),
            _ => "<>".contains(char),
        };
        if escaped {
            out.push('\\');
        }
        out.push(char);
    }
    out.push_str(if plain { ")" } else { ">)" });
    out
}

/// Source that is not prose, so its signs are no marks: formulas, bare web
/// addresses and images. Returns where it ends.
fn verbatim(source: &str, at: usize) -> Option<usize> {
    let rest = &source[at..];
    let before = source[..at].chars().next_back();
    if before == Some('\\') {
        return None;
    }
    if let Some(inner) = rest.strip_prefix("$$") {
        let len = inner.find("$$").filter(|len| *len > 0)?;
        return is_formula(&rest[2..2 + len]).then_some(at + len + 4);
    }
    if rest.starts_with('$') {
        let line = &rest[1..rest.find('\n').unwrap_or(rest.len())];
        if line.starts_with(char::is_whitespace) {
            return None;
        }
        let len = line.match_indices('$').map(|(ix, _)| ix).find(|ix| {
            let (inner, after) = (&line[..*ix], &line[ix + 1..]);
            !inner.is_empty()
                && !inner.ends_with(|char: char| char.is_whitespace() || char == '\\')
                && !after.starts_with(char::is_alphanumeric)
        })?;
        return is_formula(&line[..len]).then_some(at + len + 2);
    }
    if let Some(inner) = rest.strip_prefix("\\(") {
        let len = inner.find("\\)")?;
        return is_formula(&rest[2..2 + len]).then_some(at + len + 4);
    }
    if rest.starts_with("\\[") && matches!(before, None | Some('\n')) {
        let len = rest[2..].find("\\]")?;
        let end = at + len + 4;
        let closes = source[end..].is_empty() || source[end..].starts_with('\n');
        return (closes && is_formula(&rest[2..2 + len])).then_some(end);
    }
    if rest.starts_with("http://") || rest.starts_with("https://") {
        if before.is_some_and(|char| char.is_ascii_alphanumeric()) {
            return None;
        }
        let ends = |char: char| !char.is_ascii_graphic() || "<>()[]\"*~\\`".contains(char);
        let address = &rest[..rest.find(ends).unwrap_or(rest.len())];
        return Some(at + address.trim_end_matches(|char| "_=.,;:!?'".contains(char)).len());
    }
    if rest.starts_with("![") {
        let bytes = source.as_bytes();
        let mut depth = 1;
        let mut end = at + 2;
        while depth > 0 {
            match bytes.get(end)? {
                b'\\' => end += 1,
                b'[' => depth += 1,
                b']' => depth -= 1,
                b'<' if tag(&source[end..]).is_some() => return None,
                _ => {}
            }
            end += 1;
        }
        return source.is_char_boundary(end).then(|| address(source, end))?.map(|(_, end)| end);
    }
    None
}

/// Whether what stands between the signs of a formula can be one, rather
/// than prose with a price at both ends.
fn is_formula(inner: &str) -> bool {
    const PROSE: [&str; 10] = ["**", "`", "](", "</", "\\*", "\\~", "\\=", "\\<", "\\!", "~~"];
    !PROSE.iter().any(|sign| inner.contains(sign))
        && !inner.match_indices('<').any(|(ix, _)| tag(&inner[ix..]).is_some())
}

/// An HTML tag that spells a mark; without a kind it is a closing one.
struct Tag {
    name: &'static str,
    kind: Option<MarkKind>,
}

const TAGS: [(&str, MarkKind); 11] = [
    ("strong", MarkKind::Bold),
    ("b", MarkKind::Bold),
    ("em", MarkKind::Italic),
    ("i", MarkKind::Italic),
    ("u", MarkKind::Underline),
    ("s", MarkKind::Strike),
    ("del", MarkKind::Strike),
    ("code", MarkKind::Code),
    ("mark", MarkKind::Highlight(None)),
    ("sup", MarkKind::Superscript),
    ("sub", MarkKind::Subscript),
];

/// The tag `source` starts with, and its length. Only the forms written here
/// and the bare names are known; others stay in the text as they are.
fn tag(source: &str) -> Option<(Tag, usize)> {
    let inner = source.strip_prefix('<')?;
    let inner = &inner[..inner.find(['>', '\n'])?];
    if !source[inner.len() + 1..].starts_with('>') {
        return None;
    }
    let len = inner.len() + 2;
    let (closing, name) = match inner.strip_prefix('/') {
        Some(name) => (true, name),
        None => (false, inner),
    };
    if closing && name == "span" {
        return Some((Tag { name: "span", kind: None }, len));
    }
    if let Some((name, kind)) = TAGS.into_iter().find(|(known, _)| *known == name) {
        return Some((Tag { name, kind: (!closing).then_some(kind) }, len));
    }
    let value = |start: &str| inner.strip_prefix(start)?.strip_suffix('"');
    let (name, kind) = if let Some(color) = value("mark style=\"background-color: ") {
        let color = HighlightColor::ALL.into_iter().find(|known| css_highlight(*known) == color)?;
        ("mark", MarkKind::Highlight(Some(color)))
    } else if let Some(color) = value("span style=\"color: ") {
        let color = TextColor::ALL.into_iter().find(|known| css_text(*known) == color)?;
        ("span", MarkKind::TextColor(color))
    } else {
        let name = value("span class=\"mention\" data-mention=\"")?;
        ("span", MarkKind::Mention(read_attribute(name).into()))
    };
    Some((Tag { name, kind: Some(kind) }, len))
}

fn css_highlight(color: HighlightColor) -> String {
    color.label().to_lowercase()
}

fn css_text(color: TextColor) -> String {
    match color {
        TextColor::Default => "initial".to_string(),
        color => color.label().to_lowercase(),
    }
}

/// Characters that end an attribute, a tag or a line, or that would make the
/// tag part of a formula or of code, go in by number.
fn write_attribute(value: &str) -> String {
    let mut out = String::new();
    for char in value.chars() {
        if char.is_control() || "&<>\"$`\\*~[]".contains(char) {
            out.push_str(&format!("&#{};", u32::from(char)));
        } else {
            out.push(char);
        }
    }
    out
}

fn read_attribute(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some(at) = rest.find("&#") {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let number = rest.find(';').and_then(|end| {
            let char = char::from_u32(rest[2..end].parse().ok()?)?;
            Some((char, end + 1))
        });
        let (char, len) = number.unwrap_or(('&', 1));
        out.push(char);
        rest = &rest[len..];
    }
    out + rest
}

// Writing.

/// How a passage came to be spelled.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Spelling {
    Signs,
    Tags,
    /// Its marks could not be spelled.
    Plain,
}

fn write_passage(text: &str, marks: &MarkList, guards: &[usize]) -> (String, Spelling) {
    let marks = writable(text, marks);
    let none = MarkList::default();
    for (spelling, marks) in
        [(Spelling::Signs, &marks), (Spelling::Tags, &marks), (Spelling::Plain, &none)]
    {
        let mut writer = Writer::new(text, marks, guards, spelling == Spelling::Tags);
        if let Some(out) = writer.settle(marks) {
            return (out, spelling);
        }
    }
    (text.to_string(), Spelling::Plain)
}

/// The marks a file can hold.
fn writable(text: &str, marks: &MarkList) -> MarkList {
    let mut kept = Vec::new();
    for mark in marks.iter() {
        let Mark { mut kind, mut range } = mark.clone();
        match &mut kind {
            MarkKind::Comment(_) => continue,
            MarkKind::Link(address) if address.contains(char::is_control) => {
                *address = address.replace(char::is_control, "").into();
            }
            // Blanks look the same bold, and the signs may not touch them.
            MarkKind::Bold | MarkKind::Italic => {
                let inner = &text[range.clone()];
                range.end = range.start + inner.trim_end().len();
                range.start = range.end.min(range.start + inner.len() - inner.trim_start().len());
            }
            _ => {}
        }
        let nowhere = matches!(&kind, MarkKind::Link(address) if address.is_empty());
        if !range.is_empty() && !nowhere {
            kept.push(Mark::new(kind, range));
        }
    }
    MarkList::from_marks(kept)
}

fn in_order(marks: &MarkList) -> Vec<Mark> {
    let mut marks: Vec<Mark> = marks.iter().cloned().collect();
    marks.sort_by_cached_key(|mark| (mark.range.start, mark.range.end, format!("{:?}", mark.kind)));
    marks
}

struct Writer<'a> {
    text: &'a str,
    marks: Vec<Mark>,
    /// Which marks are written as tags.
    tags: Vec<bool>,
    /// Which bytes of the text get a backslash before them.
    escaped: Vec<bool>,
}

/// One spelling of a passage.
#[derive(Default)]
struct Draft {
    out: String,
    /// For each byte, the byte of the text it is.
    origin: Vec<Option<usize>>,
    /// The signs, with the mark each is for.
    tokens: Vec<(usize, Range<usize>)>,
    /// Marks whose sign would run into the one before it, or into their text.
    clashing: Vec<usize>,
    /// Where the last closing sign ended.
    closed: Option<usize>,
}

impl Draft {
    fn open(&mut self, mark: usize, sign: &str) {
        if self.closed == Some(self.out.len())
            && !sign.starts_with(['<', '['])
            && self.out.ends_with(&sign[..1])
        {
            self.clashing.push(mark);
        }
        self.sign(mark, sign);
    }

    fn close(&mut self, mark: usize, sign: &str) {
        self.sign(mark, sign);
        self.closed = Some(self.out.len());
    }

    fn sign(&mut self, mark: usize, sign: &str) {
        let start = self.out.len();
        self.out.push_str(sign);
        self.origin.resize(self.out.len(), None);
        self.tokens.push((mark, start..self.out.len()));
    }

    fn plain(&mut self, text: &str) {
        self.out.push_str(text);
        self.origin.resize(self.out.len(), None);
    }
}

impl<'a> Writer<'a> {
    fn new(text: &'a str, marks: &MarkList, guards: &[usize], tags: bool) -> Self {
        let marks = in_order(marks);
        // A backslash means nothing in code, so what must be escaped is not
        // put between backticks.
        let guarded = |mark: &Mark| {
            mark.kind == MarkKind::Code && guards.iter().any(|at| mark.range.contains(at))
        };
        let tags =
            marks.iter().map(|mark| tags || pair(&mark.kind).is_none() || guarded(mark)).collect();
        let mut escaped = vec![false; text.len()];
        for at in guards {
            escaped[*at] = true;
        }
        Self { text, marks, tags, escaped }
    }

    /// Adds backslashes, and turns signs into tags, until the passage reads
    /// back as it should. Neither is ever taken back, so this ends.
    fn settle(&mut self, wanted: &MarkList) -> Option<String> {
        let wanted = in_order(wanted);
        loop {
            let draft = self.draft();
            if self.part_neighbours(&draft) {
                continue;
            }
            let mut agreed = true;
            let mut changed = false;
            for strict in [false, true] {
                let read = read(&draft.out, strict);
                if read.text == self.text && in_order(&read.marks) == wanted {
                    continue;
                }
                agreed = false;
                changed = self.defuse(&draft, &read) || changed;
            }
            if agreed {
                return Some(draft.out);
            }
            // The last resort is a backslash before every sign.
            if !changed && !self.escape_all(0..self.text.len(), &SPECIAL[1..]) {
                return None;
            }
        }
    }

    fn escape(&mut self, at: usize) -> bool {
        !std::mem::replace(&mut self.escaped[at], true)
    }

    fn escape_all(&mut self, range: Range<usize>, signs: &[u8]) -> bool {
        let text = self.text.as_bytes();
        let mut changed = false;
        for at in range.filter(|at| signs.contains(&text[*at])) {
            changed = self.escape(at) || changed;
        }
        changed
    }

    /// Keeps signs apart from the same characters beside them.
    fn part_neighbours(&mut self, draft: &Draft) -> bool {
        let mut changed = false;
        for mark in &draft.clashing {
            changed = !std::mem::replace(&mut self.tags[*mark], true) || changed;
        }
        let bytes = draft.out.as_bytes();
        for (_, token) in &draft.tokens {
            let first = bytes[token.start];
            if let Some(before) = token.start.checked_sub(1)
                && let Some(at) = draft.origin[before]
                && ((bytes[before] == first && b"*~=`".contains(&first))
                    || (bytes[before] == b'!' && first == b'['))
            {
                changed = self.escape(at) || changed;
            }
            let last = bytes[token.end - 1];
            if let Some(Some(at)) = draft.origin.get(token.end)
                && bytes[token.end] == last
                && b"*~=`".contains(&last)
            {
                changed = self.escape(*at) || changed;
            }
        }
        changed
    }

    /// Mends a draft that was misread: text taken for signs is escaped, and
    /// failing that, signs taken for text become tags.
    fn defuse(&mut self, draft: &Draft, read: &Read) -> bool {
        let bytes = draft.out.as_bytes();
        let mut used = vec![false; bytes.len()];
        let mut changed = false;
        for span in &read.syntax {
            for ix in span.clone() {
                used[ix] = true;
                if bytes[ix] == bytes[span.start]
                    && let Some(at) = draft.origin[ix]
                {
                    changed = self.escape(at) || changed;
                }
            }
        }
        if changed {
            return true;
        }
        for (mark, token) in &draft.tokens {
            if used[token.clone()].iter().all(|used| *used) {
                continue;
            }
            if !self.tags[*mark] {
                self.tags[*mark] = true;
                changed = true;
                continue;
            }
            let link = matches!(self.marks[*mark].kind, MarkKind::Link(_));
            let mistaken: &[u8] = if link { b"[]" } else { b"<" };
            changed = self.escape_all(self.marks[*mark].range.clone(), mistaken) || changed;
        }
        changed
    }

    fn draft(&self) -> Draft {
        let mut draft = Draft::default();
        let mut edges = vec![0, self.text.len()];
        edges.extend(self.marks.iter().flat_map(|mark| [mark.range.start, mark.range.end]));
        edges.sort_unstable();
        edges.dedup();
        let mut open: Vec<usize> = Vec::new();
        for edge in edges.windows(2) {
            let stretch = edge[0]..edge[1];
            let nested = self.nested(&stretch);
            let kept = open.iter().zip(&nested).take_while(|(a, b)| a == b).count();
            self.close(&mut draft, &mut open, kept);
            for mark in &nested[kept..] {
                if !self.is_ticked(*mark) {
                    self.open(&mut draft, *mark);
                }
                open.push(*mark);
            }
            let ticked = open.last().copied().filter(|mark| self.is_ticked(*mark));
            if let Some(mark) = ticked {
                // Nothing goes inside code, so its span ends with the stretch.
                open.pop();
                self.code(&mut draft, mark, &self.text[stretch]);
                continue;
            }
            for (at, char) in self.text[stretch.clone()].char_indices() {
                let at = stretch.start + at;
                if self.escaped[at] {
                    draft.plain("\\");
                }
                draft.out.push(char);
                draft.origin.push(Some(at));
                draft.origin.resize(draft.out.len(), None);
            }
        }
        self.close(&mut draft, &mut open, 0);
        draft
    }

    fn is_ticked(&self, mark: usize) -> bool {
        !self.tags[mark] && self.marks[mark].kind == MarkKind::Code
    }

    /// The marks on a stretch, outermost first. A link is never split: only
    /// marks on all of it go round it. Code goes inside everything.
    fn nested(&self, stretch: &Range<usize>) -> Vec<usize> {
        let covers = |outer: &Range<usize>, inner: &Range<usize>| {
            outer.start <= inner.start && inner.end <= outer.end
        };
        let mut nested: Vec<usize> =
            (0..self.marks.len()).filter(|ix| covers(&self.marks[*ix].range, stretch)).collect();
        let link = nested
            .iter()
            .map(|ix| &self.marks[*ix])
            .find(|mark| matches!(mark.kind, MarkKind::Link(_)));
        nested.sort_by_key(|ix| {
            let Mark { kind, range } = &self.marks[*ix];
            let depth = match kind {
                MarkKind::Code => 3,
                MarkKind::Link(_) => 1,
                _ if link.is_some_and(|link| covers(range, &link.range)) => 0,
                _ => 2,
            };
            (depth, range.start, Reverse(range.end), *ix)
        });
        nested
    }

    fn code(&self, draft: &mut Draft, mark: usize, text: &str) {
        let ticks = (1..).map(|len| "`".repeat(len)).find(|ticks| {
            closing_ticks(text, 0, ticks.len()).is_none()
        });
        let ticks = ticks.unwrap_or_default();
        if ticks.len() > 2 {
            // Three would open a fence.
            draft.clashing.push(mark);
        }
        let ticked = text.starts_with('`') || text.ends_with('`');
        let spaced = text.starts_with(' ') && text.ends_with(' ') && !text.trim().is_empty();
        let pad = if ticked || spaced { " " } else { "" };
        draft.open(mark, &ticks);
        draft.plain(pad);
        draft.plain(text);
        draft.plain(pad);
        draft.close(mark, &ticks);
    }

    fn open(&self, draft: &mut Draft, mark: usize) {
        let kind = &self.marks[mark].kind;
        match pair(kind) {
            Some(sign) if !self.tags[mark] => draft.open(mark, sign),
            _ => draft.open(mark, &open_tag(kind)),
        }
    }

    fn close(&self, draft: &mut Draft, open: &mut Vec<usize>, kept: usize) {
        for mark in open.drain(kept..).rev() {
            let kind = &self.marks[mark].kind;
            match (kind, pair(kind)) {
                (MarkKind::Link(address), _) => {
                    draft.close(mark, &format!("]{}", write_address(address)));
                }
                (_, Some(sign)) if !self.tags[mark] => draft.close(mark, sign),
                _ => draft.close(mark, close_tag(kind)),
            }
        }
    }
}

/// The sign that stands on both sides of a mark, if Markdown has one.
fn pair(kind: &MarkKind) -> Option<&'static str> {
    match kind {
        MarkKind::Bold => Some("**"),
        MarkKind::Italic => Some("*"),
        MarkKind::Strike => Some("~~"),
        MarkKind::Highlight(None) => Some("=="),
        MarkKind::Code => Some("`"),
        _ => None,
    }
}

fn open_tag(kind: &MarkKind) -> String {
    let tag = match kind {
        MarkKind::Link(_) => "[",
        MarkKind::Bold => "<strong>",
        MarkKind::Italic => "<em>",
        MarkKind::Underline => "<u>",
        MarkKind::Strike => "<s>",
        MarkKind::Code => "<code>",
        MarkKind::Highlight(None) => "<mark>",
        MarkKind::Superscript => "<sup>",
        MarkKind::Subscript => "<sub>",
        MarkKind::Highlight(Some(color)) => {
            return format!("<mark style=\"background-color: {}\">", css_highlight(*color));
        }
        MarkKind::TextColor(color) => {
            return format!("<span style=\"color: {}\">", css_text(*color));
        }
        MarkKind::Mention(name) => {
            let name = write_attribute(name);
            return format!("<span class=\"mention\" data-mention=\"{name}\">");
        }
        MarkKind::Comment(_) => "",
    };
    tag.to_string()
}

fn close_tag(kind: &MarkKind) -> &'static str {
    match kind {
        MarkKind::Bold => "</strong>",
        MarkKind::Italic => "</em>",
        MarkKind::Underline => "</u>",
        MarkKind::Strike => "</s>",
        MarkKind::Code => "</code>",
        MarkKind::Highlight(_) => "</mark>",
        MarkKind::Superscript => "</sup>",
        MarkKind::Subscript => "</sub>",
        MarkKind::TextColor(_) | MarkKind::Mention(_) => "</span>",
        MarkKind::Link(_) | MarkKind::Comment(_) => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(text: &str, marks: &[(MarkKind, &str)]) -> (String, MarkList) {
        let marks = marks.iter().map(|(kind, on)| {
            let start = text.find(on).unwrap();
            Mark::new(kind.clone(), start..start + on.len())
        });
        (text.to_string(), MarkList::from_marks(marks.collect()))
    }

    /// Checks a spelling, and that it reads back.
    fn spells(text: &str, marks: &[(MarkKind, &str)], source: &str) {
        let page = marked(text, marks);
        assert_eq!(write(&page.0, &page.1, &[], &[]), source);
        let read = parse(source);
        assert_eq!((read.0, in_order(&read.1)), (page.0, in_order(&page.1)));
    }

    fn link(address: &str) -> MarkKind {
        MarkKind::Link(address.to_string().into())
    }

    #[test]
    fn each_mark_has_a_spelling() {
        use MarkKind::*;
        spells("a word here", &[(Bold, "word")], "a **word** here");
        spells("a word here", &[(Italic, "word")], "a *word* here");
        spells("a word here", &[(Strike, "word")], "a ~~word~~ here");
        spells("a word here", &[(Code, "word")], "a `word` here");
        spells("a word here", &[(Highlight(None), "word")], "a ==word== here");
        spells("a word here", &[(link("https://a.b/c"), "word")], "a [word](https://a.b/c) here");
        spells("a word here", &[(Underline, "word")], "a <u>word</u> here");
        spells("H2O", &[(Subscript, "2")], "H<sub>2</sub>O");
        spells("x2", &[(Superscript, "2")], "x<sup>2</sup>");
        spells(
            "a word",
            &[(TextColor(super::TextColor::Red), "word")],
            "a <span style=\"color: red\">word</span>",
        );
        spells(
            "a word",
            &[(Highlight(Some(HighlightColor::Yellow)), "word")],
            "a <mark style=\"background-color: yellow\">word</mark>",
        );
        spells(
            "@Ann hi",
            &[(Mention("Ann \"A\"".into()), "@Ann")],
            "<span class=\"mention\" data-mention=\"Ann &#34;A&#34;\">@Ann</span> hi",
        );
    }

    #[test]
    fn marks_nest_and_overlap() {
        use MarkKind::*;
        spells("all of it", &[(Bold, "all of it"), (Italic, "of")], "**all *of* it**");
        spells("both", &[(Bold, "both"), (Italic, "both")], "***both***");
        spells("see it", &[(link("a"), "see it"), (Bold, "it")], "[see **it**](a)");
        let (text, marks) = marked("one two three", &[(Bold, "one two"), (Underline, "two three")]);
        let read = parse(&write(&text, &marks, &[], &[]));
        assert_eq!((read.0, in_order(&read.1)), (text, in_order(&marks)));
    }

    #[test]
    fn a_sign_that_could_not_stand_there_becomes_a_tag() {
        use MarkKind::*;
        spells("\u{592a}\u{5b57}\u{306f}", &[(Bold, "\u{592a}\u{5b57}")], "**\u{592a}\u{5b57}**\u{306f}");
        // Brackets inside, a word outside: CommonMark reads no bold here.
        spells(
            "\u{65e5}\u{300c}\u{8981}\u{300d}\u{3067}\u{3059}",
            &[(Bold, "\u{300c}\u{8981}\u{300d}")],
            "\u{65e5}<strong>\u{300c}\u{8981}\u{300d}</strong>\u{3067}\u{3059}",
        );
        // But a file that has it is read as it was meant.
        let (text, marks) = parse("\u{65e5}**\u{300c}\u{8981}\u{300d}**\u{3067}\u{3059}");
        assert_eq!(text, "\u{65e5}\u{300c}\u{8981}\u{300d}\u{3067}\u{3059}");
        assert!(!marks.is_empty());
    }

    #[test]
    fn code_is_kept_from_its_own_backticks() {
        use MarkKind::Code;
        spells("a `b` c", &[(Code, "`b`")], "a `` `b` `` c");
        spells("a * b_c \\ d", &[(Code, "* b_c \\")], "a `* b_c \\` d");
        spells("x `a``b y", &[(Code, "`a``b")], "x <code>`a``b</code> y");
    }

    #[test]
    fn text_that_looks_like_a_mark_is_escaped() {
        for (text, source) in [
            ("**not bold**", "\\*\\*not bold\\*\\*"),
            ("`tick`", "\\`tick\\`"),
            ("[a](b)", "\\[a\\](b)"),
            ("<u>x</u>", "\\<u>x\\</u>"),
        ] {
            let out = write(text, &MarkList::default(), &[], &[]);
            assert_eq!(out, source);
            assert_eq!(parse(&out), (text.to_string(), MarkList::default()));
        }
    }

    #[test]
    fn text_that_only_has_the_characters_is_left_alone() {
        for text in [
            "2 * 3 * 4 and a_b_c",
            "if a == b and c == d",
            "if a==b, c==d",
            "a < b, ~5, [x] and foo[0]",
            r"C:\dir\file and \alpha",
            r"$a_1 * b_2 * c$ and \(x*y*z\)",
            r"\[ a_1 * b * c \]",
            "$$\na * b * c\n$$",
            "https://a.b/x_y_z?q=*a and more_",
            "![a *b* c](d.png) inline",
            "[a](b \"title\")",
            "costs $5 and $6",
            "```\n**raw** `x`\n```",
        ] {
            assert_eq!(parse(text), (text.to_string(), MarkList::default()), "{text}");
            assert_eq!(write(text, &MarkList::default(), &[], &[]), text);
        }
    }

    #[test]
    fn the_other_ways_to_write_a_mark_are_read() {
        let one = |source: &str| {
            let (text, marks) = parse(source);
            let marks = in_order(&marks);
            assert_eq!(marks.len(), 1, "{source}");
            (text, marks[0].kind.clone())
        };
        assert_eq!(one("__b__"), ("b".to_string(), MarkKind::Bold));
        assert_eq!(one("_i_"), ("i".to_string(), MarkKind::Italic));
        assert_eq!(one("<b>b</b>"), ("b".to_string(), MarkKind::Bold));
        assert_eq!(one("<del>s</del>"), ("s".to_string(), MarkKind::Strike));
        assert_eq!(one("[a](<b c>)"), ("a".to_string(), link("b c")));
        assert_eq!(one("[a](b(c))"), ("a".to_string(), link("b(c)")));
    }

    #[test]
    fn a_mark_does_not_cross_a_blank_line_or_a_cut() {
        let text = "one\n\ntwo";
        let marks = MarkList::from_marks(vec![Mark::new(MarkKind::Bold, 0..text.len())]);
        assert_eq!(write(text, &marks, &[], &[]), "**one**\n\n**two**");
        let marks = MarkList::from_marks(vec![Mark::new(MarkKind::Bold, 0..7)]);
        assert_eq!(write("one\ntwo", &marks, &[], &[4]), "**one**\n**two**");
    }

    #[test]
    fn comments_are_not_written_and_blanks_are_not_bold() {
        assert_eq!(parse("** a **").0, "** a **");
        let marks = MarkList::from_marks(vec![Mark::new(MarkKind::Bold, 1..4)]);
        assert_eq!(write("a b c", &marks, &[], &[]), "a **b** c");
    }

    /// Any text with any marks is read back as it was, by both rules.
    #[test]
    fn whatever_is_written_is_read_back() {
        const PIECES: [&str; 34] = [
            "a", "b", "word", " ", " ", "\n", "*", "**", "_", "~~", "=", "==", "`", "``", "[", "]",
            "(", ")", "](x)", "<", ">", "<u>", "</u>", "\\", "!", "$", "\u{65e5}", "\u{300c}",
            "\u{300d}", "\u{3002}", ".", "https://a.b", "\\(", "#",
        ];
        for seed in 1..=20_000u64 {
            let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut below = move |limit: usize| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 16) as usize % limit
            };
            let mut text = String::new();
            for _ in 0..1 + below(12) {
                text.push_str(PIECES[below(PIECES.len())]);
            }
            let places: Vec<usize> =
                (0..=text.len()).filter(|at| text.is_char_boundary(*at)).collect();
            let mut marks = MarkList::default();
            for _ in 0..below(5) {
                let (a, b) = (places[below(places.len())], places[below(places.len())]);
                let kind = match below(13) {
                    0 | 1 => MarkKind::Bold,
                    2 | 3 => MarkKind::Italic,
                    4 => MarkKind::Strike,
                    5 | 6 => MarkKind::Code,
                    7 => MarkKind::Highlight(None),
                    8 => MarkKind::Underline,
                    9 => link("a(b"),
                    10 => link("https://c.d/e_f"),
                    11 => MarkKind::TextColor(TextColor::Red),
                    _ => MarkKind::Mention("x&#38;<".into()),
                };
                marks.add(kind, a.min(b)..a.max(b));
            }
            for part in passages(&text, &[], &[]) {
                let (text, marks) = (&text[part.clone()], marks.slice(part));
                let (out, spelling) = write_passage(text, &marks, &[]);
                assert_ne!(spelling, Spelling::Plain, "seed {seed}: {text:?} {marks:?}");
                let wanted = in_order(&writable(text, &marks));
                for strict in [false, true] {
                    let read = read(&out, strict);
                    assert_eq!(read.text, *text, "seed {seed}: {out:?}");
                    assert_eq!(in_order(&read.marks), wanted, "seed {seed}: {out:?}");
                }
            }
        }
    }
}
