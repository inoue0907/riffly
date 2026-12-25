//! Documents on disk are markdown: [`parse`] turns a file into blocks, and
//! [`RifflyEditor::to_markdown`] writes them back.
//!
//! The format is the one the clipboard already speaks (`page/clipboard.rs`),
//! with the node types it has no syntax for spelled the way common markdown
//! dialects spell them: an image is `![alt](src)` and a callout is a GitHub
//! alert, `> [!NOTE]`. Marks inside a paragraph are spelled by `inline.rs`.
//! Comments are not written.

use gpui_kit::App;

use super::block::{BlockAttrs, BlockContent, table_content, types};
use super::inline;
use super::page::Page;
use super::view::RifflyEditor;

/// The callout marker, a GitHub alert.
const CALLOUT_PREFIX: &str = "[!NOTE]";

impl RifflyEditor {
    /// The whole document as markdown.
    pub fn to_markdown(&self, _cx: &App) -> String {
        write(self.page())
    }
}

/// A page as a file's text.
pub fn write(page: &Page) -> String {
    let blocks = page.blocks().iter().map(|block| &block.content);
    let mut text = join(blocks.zip(page.numbers()));
    text.push('\n');
    text
}

/// Blocks as markdown, each with the number it shows. A blank line stands
/// between two blocks, except between list items that are not spaced.
pub fn join<'a>(blocks: impl IntoIterator<Item = (&'a BlockContent, u64)>) -> String {
    let mut text = String::new();
    let mut above: Option<&BlockContent> = None;
    // An empty paragraph is not written, but it does part two lists.
    let mut parted = false;
    for (block, number) in blocks {
        if block.is_empty_paragraph() {
            parted = true;
            continue;
        }
        if let Some(above) = above {
            let tight = !parted && follows_closely(above, block, number);
            text.push_str(if tight { "\n" } else { "\n\n" });
        }
        text.push_str(&block_text(block, number));
        above = Some(block);
        parted = false;
    }
    text
}

/// Whether an item is written right under the item above it.
fn follows_closely(above: &BlockContent, block: &BlockContent, number: u64) -> bool {
    let is_item = |block: &BlockContent| block.is_list_item() || block.is(types::TOGGLE);
    // A nested list that begins empty or not at 1 would be read as more of the
    // text above it, and a second line is read as a paragraph after its item.
    let read_as_text = block.indent > above.indent
        && (block.text.is_empty() || block.is(types::ORDERED_LIST) && number != 1);
    is_item(above)
        && is_item(block)
        && !block.attrs.spaced
        && !above.text.contains('\n')
        && !read_as_text
}

/// One block as markdown; `number` is what a numbered item shows.
pub fn block_text(block: &BlockContent, number: u64) -> String {
    let indent = "    ".repeat(block.indent);
    let text = &spelled(block);
    match block.ty.as_ref() {
        types::HEADING => {
            format!("{} {text}", "#".repeat(block.attrs.level.clamp(1, 6) as usize))
        }
        // Markdown has no toggle. A bullet keeps its text, and what is nested
        // under it nested.
        types::BULLET_LIST | types::TOGGLE => {
            // Dashes after a dash are a rule.
            let first = text.lines().next().unwrap_or_default();
            let bullet = if is_rule(&format!("- {first}")) { '*' } else { '-' };
            format!("{indent}{bullet} {text}")
        }
        types::ORDERED_LIST => format!("{indent}{number}. {text}"),
        types::TASK_LIST => {
            format!("{indent}- [{}] {text}", if block.attrs.checked { "x" } else { " " })
        }
        types::BLOCKQUOTE => quote_lines(text),
        types::CALLOUT => format!("> {CALLOUT_PREFIX}\n{}", quote_lines(text)),
        types::CODE_BLOCK => {
            format!("```{}\n{text}\n```", block.attrs.language.as_deref().unwrap_or_default())
        }
        types::HORIZONTAL_RULE => "---".to_string(),
        types::IMAGE => {
            let src = block.attrs.src.clone().unwrap_or_default();
            let alt = block.attrs.alt.clone().unwrap_or_default();
            format!("![{alt}]({src})")
        }
        types::TABLE => table_text(&block.rows),
        _ => format!("{indent}{text}"),
    }
}

/// A block's text with its marks spelled, and with what would be read as
/// another block at the start of a line kept from it.
fn spelled(block: &BlockContent) -> String {
    let text = &block.text;
    if !block.is_prose() {
        return text.clone();
    }
    let mut guards = Vec::new();
    let mut cuts = Vec::new();
    let mut start = 0;
    for (ix, line) in text.split('\n').enumerate() {
        let first = start + line.len() - line.trim_start().len();
        match block.ty.as_ref() {
            types::BLOCKQUOTE => {
                if ix == 0 && line.starts_with(CALLOUT_PREFIX) {
                    guards.push(start);
                }
            }
            types::CALLOUT => {}
            types::BULLET_LIST | types::TOGGLE if ix == 0 => {
                let item = format!("- {line}");
                if list_item(&item).is_some_and(|(ty, ..)| ty == types::TASK_LIST) {
                    guards.push(start);
                }
            }
            types::HEADING | types::ORDERED_LIST | types::TASK_LIST if ix == 0 => {}
            ty => {
                let starts = starts_block(line.trim_start());
                // Backslashes are only read before some characters, so the
                // others still start a block, which no mark reaches into.
                if starts && b"*_`!".contains(&text.as_bytes()[first]) {
                    guards.push(first);
                } else if starts {
                    cuts.push(start);
                }
                // These are one line in a file: what follows is a paragraph.
                if ix == 1 && ty != types::PARAGRAPH {
                    cuts.push(start);
                }
            }
        }
        start += line.len() + 1;
    }
    cuts.dedup();
    inline::write(text, &block.marks, &guards, &cuts)
}

/// Whether a line of a paragraph would be read as a block of its own.
fn starts_block(line: &str) -> bool {
    line.starts_with("```")
        || line.starts_with('>')
        || heading(line).is_some()
        || is_rule(line)
        || image(line).is_some()
        || list_item(line).is_some()
}

fn table_text(rows: &[Vec<String>]) -> String {
    // A row is one line, so a break inside a cell can only be a space.
    let line = |row: &Vec<String>| format!("| {} |", row.join(" | ").replace('\n', " "));
    let mut lines: Vec<String> = rows.iter().map(line).collect();
    lines.insert(1, format!("|{}", " --- |".repeat(rows[0].len())));
    lines.join("\n")
}

fn quote_lines(text: &str) -> String {
    text.split('\n')
        .map(|line| {
            if line.is_empty() {
                ">".to_string()
            } else {
                format!("> {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// How deep a line is nested: four columns a level, or two when the file
/// indents by two.
fn indent_of(line: &str) -> (usize, &str) {
    let mut width = 0;
    let mut bytes = 0;
    for ch in line.chars() {
        match ch {
            ' ' => width += 1,
            '\t' => width += 4,
            _ => break,
        }
        bytes += ch.len_utf8();
    }
    let level = if width % 4 == 0 { width / 4 } else { width / 2 };
    (level, &line[bytes..])
}

fn is_rule(line: &str) -> bool {
    let marks: Vec<char> = line.chars().filter(|c| *c != ' ').collect();
    marks.len() >= 3
        && matches!(marks[0], '-' | '*' | '_')
        && marks.iter().all(|c| *c == marks[0])
}

fn is_table_rule(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with('|')
        && trimmed.contains('-')
        && trimmed
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

fn table_cells(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    let inner = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner.split('|').map(|cell| cell.trim().to_string()).collect()
}

fn heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &line[hashes..];
    if rest.is_empty() {
        return Some((hashes as u8, ""));
    }
    rest.strip_prefix(' ').map(|text| (hashes as u8, text.trim_end()))
}

fn image(line: &str) -> Option<(String, String)> {
    let rest = line.trim().strip_prefix("![")?;
    let (alt, rest) = rest.split_once("](")?;
    let src = rest.strip_suffix(')')?;
    Some((alt.to_string(), src.to_string()))
}

/// A list item's type, attributes and text, if the line is one.
fn list_item(line: &str) -> Option<(&'static str, BlockAttrs, &str)> {
    for bullet in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(bullet) {
            for (marker, checked) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
                if let Some(text) = rest.strip_prefix(marker) {
                    let attrs = BlockAttrs {
                        checked,
                        ..Default::default()
                    };
                    return Some((types::TASK_LIST, attrs, text));
                }
            }
            for (marker, checked) in [("[ ]", false), ("[x]", true), ("[X]", true)] {
                if rest == marker {
                    let attrs = BlockAttrs {
                        checked,
                        ..Default::default()
                    };
                    return Some((types::TASK_LIST, attrs, ""));
                }
            }
            return Some((types::BULLET_LIST, BlockAttrs::default(), rest));
        }
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        let rest = &line[digits..];
        for marker in [". ", ") "] {
            if let Some(text) = rest.strip_prefix(marker) {
                return Some((types::ORDERED_LIST, BlockAttrs::default(), text));
            }
        }
    }
    None
}

/// A block of prose, with the marks its source spells.
fn prose(ty: &'static str, source: &str) -> BlockContent {
    let (text, marks) = inline::parse(source);
    BlockContent::new(ty, text).with_marks(marks)
}

/// Read a markdown document into blocks.
pub fn parse(source: &str) -> Vec<BlockContent> {
    let lines: Vec<&str> = source.lines().collect();
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    // How deep the paragraph being gathered is nested: its first line's
    // indentation, kept so an indented paragraph stays indented.
    let mut paragraph_indent = 0;
    let mut ix = 0;

    let flush = |paragraph: &mut Vec<&str>, indent: usize, blocks: &mut Vec<BlockContent>| {
        if !paragraph.is_empty() {
            blocks.push(prose(types::PARAGRAPH, &paragraph.join("\n")).with_indent(indent));
            paragraph.clear();
        }
    };

    while ix < lines.len() {
        let raw = lines[ix];
        let (indent, line) = indent_of(raw);

        if line.trim().is_empty() {
            flush(&mut paragraph, paragraph_indent, &mut blocks);
            ix += 1;
            continue;
        }

        // A fenced code block runs to its closing fence, verbatim.
        if let Some(language) = line.strip_prefix("```") {
            flush(&mut paragraph, paragraph_indent, &mut blocks);
            let mut code = Vec::new();
            ix += 1;
            while ix < lines.len() && !lines[ix].trim_start().starts_with("```") {
                code.push(lines[ix]);
                ix += 1;
            }
            ix += 1; // the closing fence
            let language = language.trim();
            let attrs = if language.is_empty() {
                BlockAttrs::default()
            } else {
                BlockAttrs::language(language.to_string())
            };
            blocks.push(BlockContent::new(types::CODE_BLOCK, code.join("\n")).with_attrs(attrs));
            continue;
        }

        if let Some((level, text)) = heading(line) {
            flush(&mut paragraph, paragraph_indent, &mut blocks);
            blocks.push(prose(types::HEADING, text).with_attrs(BlockAttrs::level(level)));
            ix += 1;
            continue;
        }

        if is_rule(line) {
            flush(&mut paragraph, paragraph_indent, &mut blocks);
            blocks.push(BlockContent::new(types::HORIZONTAL_RULE, ""));
            ix += 1;
            continue;
        }

        if line.trim_start().starts_with('|')
            && lines.get(ix + 1).is_some_and(|next| is_table_rule(next))
        {
            flush(&mut paragraph, paragraph_indent, &mut blocks);
            let mut rows = vec![table_cells(line)];
            ix += 2;
            while ix < lines.len() && lines[ix].trim_start().starts_with('|') {
                rows.push(table_cells(lines[ix]));
                ix += 1;
            }
            let rows: Vec<Vec<&str>> = rows
                .iter()
                .map(|row| row.iter().map(String::as_str).collect())
                .collect();
            let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
            blocks.push(table_content(&rows));
            continue;
        }

        if let Some((alt, src)) = image(line) {
            flush(&mut paragraph, paragraph_indent, &mut blocks);
            let attrs = BlockAttrs {
                src: Some(src.into()),
                alt: Some(alt.into()),
                ..Default::default()
            };
            blocks.push(BlockContent::new(types::IMAGE, "").with_attrs(attrs));
            ix += 1;
            continue;
        }

        if line.starts_with('>') {
            flush(&mut paragraph, paragraph_indent, &mut blocks);
            let mut quoted = Vec::new();
            while ix < lines.len() {
                let (_, next) = indent_of(lines[ix]);
                let Some(rest) = next.strip_prefix('>') else {
                    break;
                };
                quoted.push(rest.strip_prefix(' ').unwrap_or(rest));
                ix += 1;
            }
            let (ty, quoted) = match quoted.first() {
                Some(first) if first.trim() == CALLOUT_PREFIX => (types::CALLOUT, &quoted[1..]),
                Some(first) if first.starts_with(CALLOUT_PREFIX) => {
                    // `> [!NOTE] text` on one line.
                    let mut rest = vec![first[CALLOUT_PREFIX.len()..].trim_start()];
                    rest.extend_from_slice(&quoted[1..]);
                    blocks.push(prose(types::CALLOUT, &rest.join("\n")));
                    continue;
                }
                _ => (types::BLOCKQUOTE, &quoted[..]),
            };
            blocks.push(prose(ty, &quoted.join("\n")));
            continue;
        }

        if let Some((ty, attrs, text)) = list_item(line) {
            flush(&mut paragraph, paragraph_indent, &mut blocks);
            let spaced = ix > 0 && lines[ix - 1].trim().is_empty();
            // The first item has none above it to be apart from. It takes
            // after the second, for the items that will be split off it.
            let items = blocks.iter().rev().take_while(|block| block.is_list_item()).count();
            if items == 1 && let Some(first) = blocks.last_mut() {
                first.attrs.spaced = spaced;
            }
            let attrs = BlockAttrs { spaced: spaced && items > 0, ..attrs };
            blocks.push(prose(ty, text).with_attrs(attrs).with_indent(indent));
            ix += 1;
            continue;
        }

        if paragraph.is_empty() {
            paragraph_indent = indent;
        }
        paragraph.push(line);
        ix += 1;
    }
    flush(&mut paragraph, paragraph_indent, &mut blocks);
    blocks
}

#[cfg(test)]
mod tests {
    use super::super::mark::{Mark, MarkKind, MarkList};
    use super::*;

    fn kinds(blocks: &[BlockContent]) -> Vec<(String, String)> {
        blocks
            .iter()
            .map(|b| (b.ty.to_string(), b.text.clone()))
            .collect()
    }

    #[test]
    fn reads_every_node_type() {
        let source = "# Title\n\nSome text\nover two lines\n\n## Lists\n\n- one\n    - nested\n1. first\n- [ ] todo\n- [x] done\n\n> quoted\n\n> [!NOTE]\n> a callout\n\n```rust\nfn main() {}\n```\n\n---\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n![cat](cat.png)\n";
        let blocks = parse(source);
        assert_eq!(
            kinds(&blocks),
            vec![
                ("heading".into(), "Title".into()),
                ("paragraph".into(), "Some text\nover two lines".into()),
                ("heading".into(), "Lists".into()),
                ("bulletList".into(), "one".into()),
                ("bulletList".into(), "nested".into()),
                ("orderedList".into(), "first".into()),
                ("taskList".into(), "todo".into()),
                ("taskList".into(), "done".into()),
                ("blockquote".into(), "quoted".into()),
                ("callout".into(), "a callout".into()),
                ("codeBlock".into(), "fn main() {}".into()),
                ("horizontalRule".into(), "".into()),
                ("table".into(), "".into()),
                ("image".into(), "".into()),
            ]
        );
        assert_eq!(blocks[0].attrs.level, 1);
        assert_eq!(blocks[2].attrs.level, 2);
        assert_eq!(blocks[4].indent, 1);
        assert!(!blocks[6].attrs.checked);
        assert!(blocks[7].attrs.checked);
        assert_eq!(blocks[10].attrs.language.as_deref(), Some("rust"));
        assert_eq!(blocks[13].attrs.src.as_deref(), Some("cat.png"));
    }

    #[test]
    fn a_heading_needs_its_space() {
        let blocks = parse("#hashtag");
        assert_eq!(kinds(&blocks), vec![("paragraph".into(), "#hashtag".into())]);
    }

    #[test]
    fn an_indented_paragraph_stays_indented() {
        let blocks = parse("Top\n\n  Nested two\n\n    Nested four\n");
        let indents: Vec<usize> = blocks.iter().map(|block| block.indent).collect();
        assert_eq!(indents, [0, 1, 1]);
        assert_eq!(blocks[1].text, "Nested two");
    }

    fn saved(block: BlockContent) -> String {
        block_text(&block, 1)
    }

    fn bold(ty: &'static str, text: &str) -> BlockContent {
        let marks = MarkList::from_marks(vec![Mark::new(MarkKind::Bold, 0..text.len())]);
        BlockContent::new(ty, text).with_marks(marks)
    }

    #[test]
    fn marks_are_kept_in_every_block_of_prose() {
        let source = "# A **b**\n\nSome *text*\nand `code`\n\n- [one](two.md)\n\n    1. ~~three~~\n\n\
            - [x] ==four==\n\n> five **six**\n> *seven*\n\n> [!NOTE]\n> <u>eight</u>\n";
        let blocks = parse(source);
        assert!(blocks.iter().all(|block| !block.marks.is_empty()), "{blocks:?}");
        assert_eq!(blocks[1].text, "Some text\nand code");
        assert_eq!(write(&Page::new(blocks)), source);
    }

    #[test]
    fn a_list_keeps_its_spacing() {
        for source in [
            "- one\n- two\n    - nested\n- three\n",
            "- one\n\n- two\n\n- three\n",
            "- one\n- two\n\n- another\n- list\n",
            "1. one\n2. two\n\ntext\n\n- [ ] three\n- [x] four\n\n- \n- five\n",
        ] {
            assert_eq!(write(&Page::new(parse(source))), source);
        }
    }

    #[test]
    fn new_items_are_written_without_blank_lines() {
        let item = |text: &str| BlockContent::new(types::BULLET_LIST, text);
        let blocks = vec![item("a"), item("b"), BlockContent::paragraph(""), item("c")];
        assert_eq!(write(&Page::new(blocks)), "- a\n- b\n\n- c\n");
    }

    #[test]
    fn an_item_that_would_be_read_as_text_keeps_its_blank_line() {
        let start = BlockAttrs { start: Some(3), ..Default::default() };
        let numbered = BlockContent::new(types::ORDERED_LIST, "b").with_attrs(start);
        let item = |text: &str| BlockContent::new(types::BULLET_LIST, text);
        let page = Page::new(vec![item("a"), numbered.with_indent(1)]);
        assert_eq!(write(&page), "- a\n\n    3. b\n");
        let page = Page::new(vec![item("a"), item("").with_indent(1)]);
        assert_eq!(write(&page), "- a\n\n    - \n");
        assert_eq!(write(&Page::new(vec![item("a\nb"), item("c")])), "- a\nb\n\n- c\n");
    }

    #[test]
    fn code_and_tables_are_not_read_for_marks() {
        let source = "```\n**a** \\*\n```\n\n| **b** |\n| --- |\n| `c` |\n";
        let blocks = parse(source);
        assert_eq!(blocks[0].text, "**a** \\*");
        assert_eq!(blocks[1].rows[0][0], "**b**");
        assert_eq!(write(&Page::new(blocks)), source);
    }

    #[test]
    fn text_does_not_turn_into_another_block() {
        for text in ["* a", "***", "a\n_ _ _", "```\nb", "![a](b)", "a\n* b"] {
            let file = saved(BlockContent::paragraph(text));
            assert_eq!(kinds(&parse(&file)), [("paragraph".into(), text.into())], "{file}");
        }
        let item = saved(BlockContent::new(types::BULLET_LIST, "[ ] a"));
        assert_eq!(item, "- \\[ ] a");
        assert_eq!(kinds(&parse(&item)), [("bulletList".into(), "[ ] a".into())]);
        let quote = saved(BlockContent::new(types::BLOCKQUOTE, "[!NOTE] a"));
        assert_eq!(kinds(&parse(&quote)), [("blockquote".into(), "[!NOTE] a".into())]);
    }

    #[test]
    fn a_file_saved_again_reads_the_same() {
        let pieces = ["a", "b c", "*", "_", "`", "```", "- ", "1. ", "# ", "> ", "[ ] ", "[!NOTE]",
            "![a](b)", "---", "\\", "~~", "==", "<", "$", "\nd", "\n- ", "\n* ", "\n# ", "日本"];
        let kinds = [types::PARAGRAPH, types::HEADING, types::BULLET_LIST, types::ORDERED_LIST,
            types::TASK_LIST, types::BLOCKQUOTE, types::CALLOUT];
        let marks = [MarkKind::Bold, MarkKind::Italic, MarkKind::Code, MarkKind::Underline];
        let mut state = 7u64;
        let mut next = |below: usize| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) as usize % below
        };
        for round in 0..20_000 {
            let text: String = (0..1 + next(6)).map(|_| pieces[next(pieces.len())]).collect();
            let text = text.trim();
            let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
            if ends.is_empty() {
                continue;
            }
            let (a, b) = (ends[next(ends.len())], ends[next(ends.len())]);
            let mark = Mark::new(marks[next(marks.len())].clone(), a.min(b)..a.max(b));
            let marks = if a == b { vec![] } else { vec![mark] };
            let block = BlockContent::new(kinds[next(kinds.len())], text)
                .with_marks(MarkList::from_marks(marks));
            let file = write(&Page::new(vec![block.clone()]));
            let again = write(&Page::new(parse(&file)));
            // Spaces at the ends of a text are not kept by every block.
            let content = |file: &str| -> Vec<(String, String, Vec<Mark>)> {
                let blocks = parse(file).into_iter();
                let read = blocks.map(|block| {
                    let marks = block.marks.iter().cloned().collect();
                    (block.ty.to_string(), block.text.trim().to_string(), marks)
                });
                read.filter(|(_, text, _)| !text.is_empty()).collect()
            };
            assert_eq!(content(&again), content(&file), "round {round}: {block:?}\n{file}{again}");
        }
    }

    #[test]
    fn a_mark_ends_where_a_file_starts_another_block() {
        let file = saved(bold(types::PARAGRAPH, "a\n- b"));
        assert_eq!(file, "**a**\n**- b**");
        let file = saved(bold(types::HEADING, "a\nb"));
        assert_eq!(file, "# **a**\n**b**");
        assert!(parse(&file).iter().all(|block| block.marks.iter().count() == 1));
    }

    #[test]
    fn an_empty_file_has_no_blocks() {
        assert!(parse("").is_empty());
        assert!(parse("\n\n").is_empty());
    }
}
