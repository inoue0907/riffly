//! The right-click menu: what it offers, and how that becomes the component
//! library's popup menu.
//!
//! What it offers is plain data, so it can be read and tested without a
//! window. Everything in it is an action the page already answers to.

use gpui_kit::component::input::{Copy, Cut, Paste};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::{
    Action, Bounds, Context, DismissEvent, Entity, FocusHandle, Focusable as _,
    MouseDownEvent, ParentElement as _, Pixels, Styled as _, Window, div, point, px, size,
};

use super::RifflyEditor;
use super::actions::{
    AddComment, ApplyColor, ClearMarks, CommentAtCaret, DeleteColumn, DeleteRow, InsertColumnLeft,
    InsertColumnRight, InsertRowAbove, InsertRowBelow, TurnInto,
};
use super::mark::{HighlightColor, TextColor};
use super::theme::ActiveEditorTheme as _;
use super::view::TYPES;

/// What the click was on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Cell,
    Text,
    Selection,
}

enum Entry {
    Command(&'static str, Box<dyn Action>),
    /// A command that shows the colour it gives.
    Color(ApplyColor),
    Title(&'static str),
    Line,
    More(&'static str, Vec<Entry>),
}

impl Clone for Entry {
    fn clone(&self) -> Self {
        match self {
            Self::Command(label, action) => Self::Command(label, action.boxed_clone()),
            Self::Color(color) => Self::Color(*color),
            Self::Title(label) => Self::Title(label),
            Self::Line => Self::Line,
            Self::More(label, entries) => Self::More(label, entries.clone()),
        }
    }
}

fn command(label: &'static str, action: impl Action) -> Entry {
    Entry::Command(label, Box::new(action))
}

fn entries(place: Place) -> Vec<Entry> {
    let mut found =
        vec![command("Cut", Cut), command("Copy", Copy), command("Paste", Paste), Entry::Line];
    let comment = match place {
        Place::Cell => {
            found.push(Entry::More(
                "Table",
                vec![
                    command("Insert row above", InsertRowAbove),
                    command("Insert row below", InsertRowBelow),
                    command("Insert column left", InsertColumnLeft),
                    command("Insert column right", InsertColumnRight),
                    Entry::Line,
                    command("Delete row", DeleteRow),
                    command("Delete column", DeleteColumn),
                ],
            ));
            return found;
        }
        Place::Text => command("Comment", CommentAtCaret),
        Place::Selection => command("Comment", AddComment),
    };
    let mut colors = vec![Entry::Title("Text color")];
    colors.extend(TextColor::ALL.map(|color| Entry::Color(ApplyColor::Text(color))));
    colors.push(Entry::Title("Highlight color"));
    colors.extend(HighlightColor::ALL.map(|color| Entry::Color(ApplyColor::Highlight(color))));
    let types = TYPES.map(|(label, _, ty, level)| command(label, TurnInto { ty, level }));
    found.extend([
        comment,
        Entry::More("Color", colors),
        Entry::More("Turn into", types.into()),
        command("Reset formatting", ClearMarks),
    ]);
    found
}

/// Add the entries to a menu whose actions go to the page behind `page`.
fn fill(
    menu: PopupMenu,
    entries: &[Entry],
    page: &FocusHandle,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    entries.iter().fold(menu.action_context(page.clone()), |menu, entry| match entry {
        Entry::Command(label, action) => menu.menu(*label, action.boxed_clone()),
        Entry::Color(color) => menu.item(color_item(*color)),
        Entry::Title(label) => menu.label(*label),
        Entry::Line => menu.separator(),
        Entry::More(label, inside) => {
            let (inside, page) = (inside.clone(), page.clone());
            menu.submenu(*label, window, cx, move |menu, window, cx| {
                let menu = fill(menu, &inside, &page, window, cx);
                // The colours are more than a small window is high.
                menu.max_h(px(360.)).scrollable(true)
            })
        }
    })
}

fn color_item(color: ApplyColor) -> PopupMenuItem {
    PopupMenuItem::element(move |_, cx| {
        let theme = cx.editor_theme();
        let (label, shade) = match color {
            ApplyColor::Text(color) => (color.label(), theme.text_color(color)),
            ApplyColor::Highlight(color) => (color.label(), theme.highlight(color)),
        };
        let swatch = div()
            .size(theme.rems(0.875))
            .rounded_full()
            .border_1()
            .border_color(theme.border)
            .bg(shade);
        div().flex().items_center().gap(theme.rems(0.5)).child(swatch).child(label)
    })
    .action(Box::new(color))
}

impl RifflyEditor {
    pub fn context_menu_is_open(&self) -> bool {
        self.context_menu.is_some()
    }

    pub(super) fn on_page_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.prevent_default();
        self.aim_at(event.position, window, cx);
        let place = if self.page.cell().is_some() {
            Place::Cell
        } else if self.page.has_selection() {
            Place::Selection
        } else {
            Place::Text
        };
        let page = self.focus.clone();
        let menu = PopupMenu::build(window, cx, move |menu, window, cx| {
            fill(menu, &entries(place), &page, window, cx)
        });
        // It hangs from the line, not from the pointer, which is on the text.
        let mut beside = Bounds::new(event.position, size(px(0.), px(0.)));
        if let Some(line) = self
            .position_at_point(event.position)
            .and_then(|(at, upstream)| self.caret_bounds(at, upstream))
        {
            beside.origin = point(event.position.x, line.top());
            beside.size.height = line.size.height;
        }
        self.open_popup(beside, menu, window, cx);
    }

    /// Show a popup menu under a box of the page, and give it the keys.
    pub(super) fn open_popup(
        &mut self,
        beside: Bounds<Pixels>,
        menu: Entity<PopupMenu>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&menu.focus_handle(cx), cx);
        cx.subscribe(&menu, |this, menu, _: &DismissEvent, cx| {
            // A right click elsewhere may have opened the next one already.
            if this.context_menu.as_ref().is_some_and(|(_, open)| *open == menu) {
                this.context_menu = None;
                cx.notify();
            }
        })
        .detach();
        self.context_menu = Some((beside, menu));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::block::types;

    fn labels(entries: &[Entry]) -> Vec<&'static str> {
        entries
            .iter()
            .map(|entry| match entry {
                Entry::Command(label, _) | Entry::Title(label) | Entry::More(label, _) => *label,
                Entry::Color(ApplyColor::Text(color)) => color.label(),
                Entry::Color(ApplyColor::Highlight(color)) => color.label(),
                Entry::Line => "-",
            })
            .collect()
    }

    fn inside(place: Place, name: &str) -> Vec<Entry> {
        let found = entries(place).into_iter().find_map(|entry| match entry {
            Entry::More(label, inside) if label == name => Some(inside),
            _ => None,
        });
        found.expect("the submenu is there")
    }

    fn runs(place: Place, name: &str, action: &dyn Action) -> bool {
        entries(place).iter().any(
            |entry| matches!(entry, Entry::Command(label, it) if *label == name && it.partial_eq(action)),
        )
    }

    #[test]
    fn text_offers_comment_color_type_and_reset() {
        let expected = [
            "Cut", "Copy", "Paste", "-", "Comment", "Color", "Turn into", "Reset formatting",
        ];
        assert_eq!(labels(&entries(Place::Text)), expected);
        assert_eq!(labels(&entries(Place::Selection)), expected);
        assert!(runs(Place::Text, "Comment", &CommentAtCaret));
        assert!(runs(Place::Selection, "Comment", &AddComment));
    }

    #[test]
    fn a_cell_offers_its_table_instead() {
        assert_eq!(labels(&entries(Place::Cell)), ["Cut", "Copy", "Paste", "-", "Table"]);
        assert_eq!(
            labels(&inside(Place::Cell, "Table")),
            [
                "Insert row above", "Insert row below", "Insert column left",
                "Insert column right", "-", "Delete row", "Delete column",
            ]
        );
    }

    #[test]
    fn every_color_and_type_is_offered() {
        let colors = inside(Place::Text, "Color");
        assert_eq!(colors.len(), TextColor::ALL.len() + HighlightColor::ALL.len() + 2);
        let headings = inside(Place::Text, "Turn into");
        assert_eq!(headings.len(), TYPES.len());
        let second = TurnInto { ty: types::HEADING, level: 2 };
        assert!(headings.iter().any(
            |entry| matches!(entry, Entry::Command("Heading 2", it) if it.partial_eq(&second)),
        ));
    }
}
