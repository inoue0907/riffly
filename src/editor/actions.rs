//! What the keys, the menus and the toolbars ask of the editor, and the keys.
//!
//! The clipboard's three actions are the component library's own
//! (`component::input::{Cut, Copy, Paste}`), so one menu serves the page and
//! the text fields beside it.

use gpui_kit::component::input;
use gpui_kit::{Action, App, KeyBinding, actions};

use super::mark::{HighlightColor, TextColor};

/// Key context of the page itself.
pub const CONTEXT: &str = "RifflyEditor";
/// Key context of the small boxes over it, which have text fields of their
/// own: only the comment keys reach the document from there.
pub const BOX_CONTEXT: &str = "RifflyEditorBox";

actions!(
    riffly,
    [
        ToggleBold,
        ToggleItalic,
        ToggleUnderline,
        ToggleStrike,
        ToggleCode,
        ToggleHighlight,
        ToggleSuperscript,
        ToggleSubscript,
        ClearMarks,
        EditLink,
        AddComment,
        CommentAtCaret,
        NextComment,
        PreviousComment,
        ResolveComment,
        DeleteComment,
        OpenCommandMenu,
        OpenEmojiMenu,
        OpenMentionMenu,
        InsertImage,
        InsertRule,
        SetParagraph,
        SetHeading1,
        SetHeading2,
        SetHeading3,
        ToggleBulletList,
        ToggleOrderedList,
        ToggleTaskList,
        ToggleBlockquote,
        ToggleCodeBlock,
        DuplicateParagraph,
        DeleteParagraph,
        MoveParagraphUp,
        MoveParagraphDown,
        CopyParagraph,
        Enter,
        LineBreak,
        Flip,
        Nest,
        Lift,
        InsertRowAbove,
        InsertRowBelow,
        InsertColumnLeft,
        InsertColumnRight,
        DeleteRow,
        DeleteColumn,
        MoveLeft,
        MoveRight,
        MoveUp,
        MoveDown,
        MoveWordLeft,
        MoveWordRight,
        MoveRowStart,
        MoveRowEnd,
        MovePageStart,
        MovePageEnd,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectWordLeft,
        SelectWordRight,
        SelectRowStart,
        SelectRowEnd,
        SelectPageStart,
        SelectPageEnd,
        PageUp,
        PageDown,
        SelectAll,
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteWordRight,
        Undo,
        Redo,
        Escape,
    ]
);

/// Colour the selected characters, or what is typed next.
#[derive(Clone, Copy, Debug, PartialEq, Action)]
#[action(namespace = riffly, no_json)]
pub enum ApplyColor {
    Text(TextColor),
    Highlight(HighlightColor),
}

/// Turn the selected blocks into another type, a heading with its level.
#[derive(Clone, Copy, Debug, PartialEq, Action)]
#[action(namespace = riffly, no_json)]
pub struct TurnInto {
    pub ty: &'static str,
    pub level: u8,
}

pub(super) fn bind_keys(cx: &mut App) {
    let page = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("secondary-b", ToggleBold, page),
        KeyBinding::new("secondary-i", ToggleItalic, page),
        KeyBinding::new("secondary-u", ToggleUnderline, page),
        KeyBinding::new("secondary-shift-s", ToggleStrike, page),
        KeyBinding::new("secondary-e", ToggleCode, page),
        KeyBinding::new("secondary-shift-h", ToggleHighlight, page),
        KeyBinding::new("secondary-.", ToggleSuperscript, page),
        KeyBinding::new("secondary-,", ToggleSubscript, page),
        KeyBinding::new("secondary-r", ClearMarks, page),
        KeyBinding::new("secondary-shift-k", EditLink, page),
        KeyBinding::new("secondary-/", OpenCommandMenu, page),
        KeyBinding::new("secondary-shift-e", OpenEmojiMenu, page),
        KeyBinding::new("secondary-shift-2", OpenMentionMenu, page),
        KeyBinding::new("secondary-shift-i", InsertImage, page),
        KeyBinding::new("secondary-alt-0", SetParagraph, page),
        KeyBinding::new("secondary-alt-1", SetHeading1, page),
        KeyBinding::new("secondary-alt-2", SetHeading2, page),
        KeyBinding::new("secondary-alt-3", SetHeading3, page),
        KeyBinding::new("secondary-shift-8", ToggleBulletList, page),
        KeyBinding::new("secondary-shift-7", ToggleOrderedList, page),
        KeyBinding::new("secondary-shift-9", ToggleTaskList, page),
        KeyBinding::new("secondary-shift-b", ToggleBlockquote, page),
        KeyBinding::new("secondary-alt-c", ToggleCodeBlock, page),
        KeyBinding::new("secondary-alt-h", InsertRule, page),
        KeyBinding::new("secondary-d", DuplicateParagraph, page),
        KeyBinding::new("secondary-shift-backspace", DeleteParagraph, page),
        KeyBinding::new("secondary-shift-up", MoveParagraphUp, page),
        KeyBinding::new("secondary-shift-down", MoveParagraphDown, page),
        KeyBinding::new("secondary-shift-c", CopyParagraph, page),
    ]);
    cx.bind_keys([
        KeyBinding::new("enter", Enter, page),
        KeyBinding::new("shift-enter", LineBreak, page),
        KeyBinding::new("secondary-enter", Flip, page),
        KeyBinding::new("tab", Nest, page),
        KeyBinding::new("shift-tab", Lift, page),
        KeyBinding::new("secondary-alt-enter", InsertRowBelow, page),
        KeyBinding::new("secondary-alt-shift-enter", InsertRowAbove, page),
        KeyBinding::new("secondary-alt-]", InsertColumnRight, page),
        KeyBinding::new("secondary-alt-[", InsertColumnLeft, page),
        KeyBinding::new("secondary-alt-backspace", DeleteRow, page),
        KeyBinding::new("secondary-alt-shift-backspace", DeleteColumn, page),
        KeyBinding::new("left", MoveLeft, page),
        KeyBinding::new("right", MoveRight, page),
        KeyBinding::new("up", MoveUp, page),
        KeyBinding::new("down", MoveDown, page),
        KeyBinding::new("home", MoveRowStart, page),
        KeyBinding::new("end", MoveRowEnd, page),
        KeyBinding::new("pageup", PageUp, page),
        KeyBinding::new("pagedown", PageDown, page),
        KeyBinding::new("shift-left", SelectLeft, page),
        KeyBinding::new("shift-right", SelectRight, page),
        KeyBinding::new("shift-up", SelectUp, page),
        KeyBinding::new("shift-down", SelectDown, page),
        KeyBinding::new("shift-home", SelectRowStart, page),
        KeyBinding::new("shift-end", SelectRowEnd, page),
        KeyBinding::new("secondary-home", MovePageStart, page),
        KeyBinding::new("secondary-end", MovePageEnd, page),
        KeyBinding::new("secondary-shift-home", SelectPageStart, page),
        KeyBinding::new("secondary-shift-end", SelectPageEnd, page),
        KeyBinding::new("backspace", Backspace, page),
        KeyBinding::new("shift-backspace", Backspace, page),
        KeyBinding::new("delete", Delete, page),
        KeyBinding::new("secondary-backspace", DeleteWordLeft, page),
        KeyBinding::new("secondary-delete", DeleteWordRight, page),
        KeyBinding::new("secondary-a", SelectAll, page),
        KeyBinding::new("secondary-c", input::Copy, page),
        KeyBinding::new("secondary-x", input::Cut, page),
        KeyBinding::new("secondary-v", input::Paste, page),
        KeyBinding::new("secondary-z", Undo, page),
        KeyBinding::new("secondary-shift-z", Redo, page),
        KeyBinding::new("secondary-y", Redo, page),
        KeyBinding::new("escape", Escape, page),
    ]);
    let word = if cfg!(target_os = "macos") { "alt" } else { "ctrl" };
    cx.bind_keys([
        KeyBinding::new(&format!("{word}-left"), MoveWordLeft, page),
        KeyBinding::new(&format!("{word}-right"), MoveWordRight, page),
        KeyBinding::new(&format!("{word}-shift-left"), SelectWordLeft, page),
        KeyBinding::new(&format!("{word}-shift-right"), SelectWordRight, page),
    ]);
    for context in [CONTEXT, BOX_CONTEXT] {
        cx.bind_keys([
            KeyBinding::new("secondary-shift-m", AddComment, Some(context)),
            KeyBinding::new("secondary-alt-m", CommentAtCaret, Some(context)),
            KeyBinding::new("secondary-alt-n", NextComment, Some(context)),
            KeyBinding::new("secondary-alt-p", PreviousComment, Some(context)),
            KeyBinding::new("secondary-alt-r", ResolveComment, Some(context)),
            KeyBinding::new("secondary-alt-shift-m", DeleteComment, Some(context)),
        ]);
    }
}
