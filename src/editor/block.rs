//! The document's data: a page is a plain list of blocks. Nothing here knows
//! about windows, so a parser or a test can build one by hand.

use std::ops::{Deref, DerefMut};

use gpui_kit::SharedString;

use super::mark::MarkList;

/// The names a block's type goes by, in files and in code alike.
pub mod types {
    pub const PARAGRAPH: &str = "paragraph";
    pub const HEADING: &str = "heading";
    pub const BULLET_LIST: &str = "bulletList";
    pub const ORDERED_LIST: &str = "orderedList";
    pub const TASK_LIST: &str = "taskList";
    pub const BLOCKQUOTE: &str = "blockquote";
    pub const CODE_BLOCK: &str = "codeBlock";
    pub const HORIZONTAL_RULE: &str = "horizontalRule";
    pub const IMAGE: &str = "image";
    pub const CALLOUT: &str = "callout";
    pub const TOGGLE: &str = "details";
    pub const TABLE: &str = "table";
}

/// A block's identity for as long as the editor lives. Never reused, so a
/// position kept across an edit can go stale but never mean another block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub u64);

/// What a type may carry beside its text. Each type reads its own few fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockAttrs {
    /// Heading level, 1 to 6.
    pub level: u8,
    /// A to-do's tick.
    pub checked: bool,
    /// A toggle that hides what is nested under it.
    pub collapsed: bool,
    /// The number a numbered list begins at.
    pub start: Option<u64>,
    /// A list item its file keeps a blank line above, apart from the item
    /// before it. Kept so that saving does not respace a list.
    pub spaced: bool,
    pub language: Option<SharedString>,
    pub src: Option<SharedString>,
    pub alt: Option<SharedString>,
    pub emoji: Option<SharedString>,
}

impl BlockAttrs {
    pub fn level(level: u8) -> Self {
        Self { level, ..Self::default() }
    }

    pub fn language(language: impl Into<SharedString>) -> Self {
        Self { language: Some(language.into()), ..Self::default() }
    }
}

/// A block without an identity: what a file holds and what is inserted.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockContent {
    pub ty: SharedString,
    pub text: String,
    pub attrs: BlockAttrs,
    pub marks: MarkList,
    pub indent: usize,
    /// A table's cells, row by row and all rows equally long; empty otherwise.
    pub rows: Vec<Vec<String>>,
}

impl BlockContent {
    pub fn new(ty: impl Into<SharedString>, text: impl Into<String>) -> Self {
        Self {
            ty: ty.into(),
            text: text.into(),
            attrs: BlockAttrs::default(),
            marks: MarkList::default(),
            indent: 0,
            rows: Vec::new(),
        }
    }

    pub fn paragraph(text: impl Into<String>) -> Self {
        Self::new(types::PARAGRAPH, text)
    }

    pub fn with_attrs(mut self, attrs: BlockAttrs) -> Self {
        self.attrs = attrs;
        self
    }

    pub fn with_marks(mut self, marks: MarkList) -> Self {
        self.marks = marks;
        self
    }

    pub fn with_indent(mut self, indent: usize) -> Self {
        self.indent = indent;
        self
    }

    pub fn is(&self, ty: &str) -> bool {
        self.ty.as_ref() == ty
    }

    /// Whether a caret can stand in its own text. Rules, images and tables
    /// have none; a table's cells do, but they are not the block's text.
    pub fn has_text(&self) -> bool {
        !matches!(self.ty.as_ref(), types::HORIZONTAL_RULE | types::IMAGE | types::TABLE)
    }

    pub fn is_list_item(&self) -> bool {
        matches!(self.ty.as_ref(), types::BULLET_LIST | types::ORDERED_LIST | types::TASK_LIST)
    }

    pub fn is_empty_paragraph(&self) -> bool {
        self.is(types::PARAGRAPH) && self.text.is_empty()
    }

    /// Whether marks and typed shortcuts apply: everywhere text is prose.
    pub fn is_prose(&self) -> bool {
        self.has_text() && !self.is(types::CODE_BLOCK)
    }
}

/// A table from its cells, the first row being the header.
pub fn table_content<R, C>(rows: &[R]) -> BlockContent
where
    R: AsRef<[C]>,
    C: AsRef<str>,
{
    let width = rows.iter().map(|row| row.as_ref().len()).max().unwrap_or(0).max(1);
    let mut cells: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            let mut cells: Vec<String> =
                row.as_ref().iter().map(|cell| cell.as_ref().to_string()).collect();
            cells.resize(width, String::new());
            cells
        })
        .collect();
    if cells.is_empty() {
        cells.push(vec![String::new(); width]);
    }
    BlockContent { rows: cells, ..BlockContent::new(types::TABLE, "") }
}

/// A block on a page. Reads and writes go straight to its content.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub id: BlockId,
    pub content: BlockContent,
}

impl Deref for Block {
    type Target = BlockContent;

    fn deref(&self) -> &BlockContent {
        &self.content
    }
}

impl DerefMut for Block {
    fn deref_mut(&mut self) -> &mut BlockContent {
        &mut self.content
    }
}
