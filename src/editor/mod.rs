//! The rich text editor: a page that is one text with one selection, laid
//! out and painted by the editor itself.
//!
//! `page` is the document and everything editing does to it, without a
//! window; `view` draws it and turns keys and the mouse into those edits.

pub mod actions;
pub mod block;
mod context_menu;
mod highlight;
mod history;
pub mod html;
mod inline;
pub mod mark;
pub mod markdown;
mod page;
pub mod theme;
pub mod ui;
pub mod view;

pub use view::RifflyEditor;

use gpui_kit::App;

/// Set up the theme and the keys. Call once, after `gpui_kit::init`.
pub fn init(cx: &mut App) {
    theme::init(cx);
    theme::init_appearance_actions(cx);
    actions::bind_keys(cx);
}
