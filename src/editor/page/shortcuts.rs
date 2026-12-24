//! What typed characters turn into: `# ` a heading, `**a**` bold, `->` an
//! arrow. Called after the last character is in the text, so that undoing
//! the shortcut leaves what was typed.

use super::{BlockContent, MarkKind, Page, Position, types};
use crate::editor::block::BlockAttrs;

const REPLACEMENTS: [(&str, &str); 11] = [
    ("(tm)", "™"),
    ("(c)", "©"),
    ("(r)", "®"),
    ("+/-", "±"),
    ("...", "…"),
    ("<-", "←"),
    ("->", "→"),
    ("--", "–"),
    ("!=", "≠"),
    ("<=", "≤"),
    (">=", "≥"),
];

impl Page {
    /// Applies whatever the character just typed completes.
    pub fn apply_shortcut(&mut self) -> bool {
        let at = self.head();
        if self.has_selection() || at.cell.is_some() || !self.head_block().is_prose() {
            return false;
        }
        let typed = &self.head_block().text[..at.offset];
        match typed.chars().next_back() {
            Some(' ') => self.block_prefix(at) || self.fence(at, at.offset - 1),
            Some(_) => self.rule(at) || self.inline_mark(at) || self.symbol(at),
            None => false,
        }
    }

    fn block_prefix(&mut self, at: Position) -> bool {
        let block = &self.blocks[at.block];
        let prefix = &block.text[..at.offset - 1];
        let (ty, attrs) = match prefix {
            "-" | "+" | "*" => (types::BULLET_LIST, BlockAttrs::default()),
            "[]" | "[ ]" => (types::TASK_LIST, BlockAttrs::default()),
            "[x]" | "[X]" => {
                (types::TASK_LIST, BlockAttrs { checked: true, ..Default::default() })
            }
            ">" => (types::BLOCKQUOTE, BlockAttrs::default()),
            "#" | "##" | "###" | "####" | "#####" | "######" => {
                (types::HEADING, BlockAttrs::level(prefix.len() as u8))
            }
            _ => {
                let Some(start) = prefix
                    .strip_suffix('.')
                    .filter(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))
                    .and_then(|digits| digits.parse().ok())
                else {
                    return false;
                };
                // Starting at one is what a list does anyway.
                let start = (start != 1).then_some(start);
                (types::ORDERED_LIST, BlockAttrs { start, ..Default::default() })
            }
        };
        if block.is(ty) && (ty != types::HEADING || block.attrs.level == attrs.level) {
            return false;
        }
        self.splice(at, 0..at.offset, "");
        self.retype(at.block, ty, attrs);
        self.place_caret(Position::new(at.block, 0));
        true
    }

    /// A code fence and its language, up to `end`, at the block's start.
    fn fence(&mut self, at: Position, end: usize) -> bool {
        let text = &self.blocks[at.block].text;
        let line = &text[..end];
        let Some(language) = line.strip_prefix("```").or_else(|| line.strip_prefix("~~~")) else {
            return false;
        };
        if language.contains(|c: char| c.is_whitespace() || c == '`' || c == '~') {
            return false;
        }
        let attrs = if language.is_empty() {
            BlockAttrs::default()
        } else {
            BlockAttrs::language(language.to_string())
        };
        self.splice(at, 0..at.offset, "");
        self.retype(at.block, types::CODE_BLOCK, attrs);
        self.place_caret(Position::new(at.block, 0));
        true
    }

    /// Enter after a fence, before Enter means anything else.
    pub(super) fn fence_on_enter(&mut self) -> bool {
        let at = self.head();
        at.cell.is_none()
            && self.head_block().is_prose()
            && at.offset == self.head_block().text.len()
            && self.fence(at, at.offset)
    }

    fn rule(&mut self, at: Position) -> bool {
        let block = &self.blocks[at.block];
        // The first two dashes have become one long one by the third.
        if !matches!(block.text.as_str(), "---" | "–-" | "___" | "***") || at.offset < 3 {
            return false;
        }
        let indent = block.indent;
        let rule = self.fresh(BlockContent::new(types::HORIZONTAL_RULE, "").with_indent(indent));
        self.blocks.insert(at.block, rule);
        self.splice(Position::new(at.block + 1, 0), 0..at.offset, "");
        self.retype(at.block + 1, types::PARAGRAPH, BlockAttrs::default());
        self.place_caret(Position::new(at.block + 1, 0));
        true
    }

    fn inline_mark(&mut self, at: Position) -> bool {
        let text = &self.blocks[at.block].text[..at.offset];
        let rules = [
            ("**", MarkKind::Bold),
            ("__", MarkKind::Bold),
            ("~~", MarkKind::Strike),
            ("==", MarkKind::Highlight(None)),
            ("*", MarkKind::Italic),
            ("_", MarkKind::Italic),
            ("`", MarkKind::Code),
        ];
        let found = rules
            .into_iter()
            .find_map(|(mark, kind)| Some((delimited(text, mark)?, mark.len(), kind)));
        let Some((open, width, kind)) = found else {
            return false;
        };
        let inner = open + width..at.offset - width;
        if self.blocks[at.block].marks.has(&MarkKind::Code, &inner) {
            return false;
        }
        let length = inner.len();
        self.splice(at, inner.end..at.offset, "");
        self.splice(at, open..open + width, "");
        self.block_mut(at.block).marks.add(kind, open..open + length);
        self.place_caret(Position::new(at.block, open + length));
        self.stored = Some(Vec::new());
        true
    }

    fn symbol(&mut self, at: Position) -> bool {
        let text = &self.blocks[at.block].text[..at.offset];
        let Some((typed, symbol)) = REPLACEMENTS.iter().find(|(typed, _)| text.ends_with(typed))
        else {
            return false;
        };
        let range = at.offset - typed.len()..at.offset;
        let marks = &self.blocks[at.block].marks;
        if marks.mark_at(range.start, |kind| *kind == MarkKind::Code).is_some_and(|mark| {
            mark.range.end >= range.end
        }) {
            return false;
        }
        let kinds = self.typing_marks();
        self.replace_range(range, symbol, &kinds);
        true
    }
}

/// Where the opening delimiter is that the end of the text closes.
fn delimited(text: &str, mark: &str) -> Option<usize> {
    let before = text.strip_suffix(mark)?;
    let sign = mark.chars().next()?;
    if before.ends_with(|c: char| c == sign || c.is_whitespace()) {
        return None;
    }
    let open = before.rfind(mark)?;
    let inner = &before[open + mark.len()..];
    let starts_text = !inner.is_empty() && !inner.starts_with(char::is_whitespace);
    // Also refuses `**a*`, a bold not finished yet, as an italic `*a*`.
    let begins_word = before[..open].chars().next_back().is_none_or(char::is_whitespace);
    (starts_text && begins_word).then_some(open)
}
