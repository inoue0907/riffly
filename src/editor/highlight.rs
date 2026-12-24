//! The languages a code block can be in, and their colours.

use std::ops::Range;

use gpui_kit::component::highlighter::SyntaxHighlighter;
use gpui_kit::component::{ActiveTheme as _, Rope};
use gpui_kit::{App, HighlightStyle};

pub(super) const PLAIN_TEXT: &str = "plain text";

/// What the language menu offers.
pub(super) const LANGUAGES: [&str; 24] = [
    PLAIN_TEXT,
    "bash",
    "c",
    "cpp",
    "csharp",
    "css",
    "diff",
    "go",
    "graphql",
    "html",
    "java",
    "javascript",
    "json",
    "kotlin",
    "markdown",
    "php",
    "python",
    "ruby",
    "rust",
    "sql",
    "swift",
    "toml",
    "typescript",
    "yaml",
];

/// Colouring reads the whole text again after each typed character, so a
/// block longer than this is left in one colour.
const LONGEST: usize = 100_000;

pub(super) fn colours(
    language: Option<&str>,
    text: &str,
    cx: &App,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let Some(language) = language.filter(|name| *name != PLAIN_TEXT && !name.is_empty()) else {
        return Vec::new();
    };
    if text.is_empty() || text.len() > LONGEST {
        return Vec::new();
    }
    let mut highlighter = SyntaxHighlighter::new(language);
    highlighter.update(None, &Rope::from_str(text), None);
    highlighter.styles(&(0..text.len()), &*cx.theme().highlight_theme)
}
