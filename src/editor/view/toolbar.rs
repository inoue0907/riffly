//! The toolbar over selected text. Its buttons act on the press alone, so the
//! selection and the focus stay on the page.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Bounds, Context, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    SharedString, Size, StatefulInteractiveElement, Styled as _, TestSupportExt as _, Window, div,
    px, size,
};

use super::super::actions::ApplyColor;
use super::super::block::types;
use super::super::mark::{HighlightColor, MarkKind, TextColor};
use super::super::theme::{ActiveEditorTheme as _, EditorTheme};
use super::super::ui::{icon, popover_surface};
use super::RifflyEditor;
use super::paint::{Place, Popover, corner_of};

/// The list open under one of the buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ToolbarMenu {
    TurnInto,
    Color,
    More,
}

/// What a block can be turned into: name, icon, type and heading level.
pub(in crate::editor) const TYPES: [(&str, &str, &str, u8); 11] = [
    ("Text", "type", types::PARAGRAPH, 0),
    ("Heading 1", "heading-1", types::HEADING, 1),
    ("Heading 2", "heading-2", types::HEADING, 2),
    ("Heading 3", "heading-3", types::HEADING, 3),
    ("Bulleted list", "list", types::BULLET_LIST, 0),
    ("Numbered list", "list-ordered", types::ORDERED_LIST, 0),
    ("To-do list", "list-todo", types::TASK_LIST, 0),
    ("Toggle list", "list-collapse", types::TOGGLE, 0),
    ("Blockquote", "text-quote", types::BLOCKQUOTE, 0),
    ("Callout", "info", types::CALLOUT, 0),
    ("Code block", "square-code", types::CODE_BLOCK, 0),
];

fn marks() -> [(&'static str, &'static str, &'static str, MarkKind); 5] {
    [
        ("mark-bold", "bold", "Bold", MarkKind::Bold),
        ("mark-italic", "italic", "Italic", MarkKind::Italic),
        ("mark-underline", "underline", "Underline", MarkKind::Underline),
        ("mark-strike", "strikethrough", "Strikethrough", MarkKind::Strike),
        ("mark-code", "code", "Code", MarkKind::Code),
    ]
}

/// The height of the bar, which the list under a button has to clear.
const HEIGHT: f32 = 2.25;

fn button(
    id: &'static str,
    label: &'static str,
    on: bool,
    theme: &EditorTheme,
    cx: &Context<RifflyEditor>,
) -> impl StatefulInteractiveElement + ParentElement + IntoElement + use<> {
    let tint = cx.theme().accent;
    div()
        .id(id)
        .test_support()
        .flex()
        .items_center()
        .justify_center()
        .gap(theme.rems(0.125))
        .h(theme.rems(1.75))
        .min_w(theme.rems(1.75))
        .px(theme.rems(0.25))
        .rounded(theme.radius)
        .cursor_pointer()
        .when(on, |this| this.bg(tint))
        .hover(|style| style.bg(tint))
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
}

/// Where the list of a button goes, and how high it can be there. It keeps
/// off the bar, and off the selected text too if that leaves it `enough`.
fn beside_bar(
    first: Bounds<Pixels>,
    last: Bounds<Pixels>,
    bar: Size<Pixels>,
    enough: Pixels,
    page: Bounds<Pixels>,
) -> (Place, Pixels) {
    let bar = Bounds::new(corner_of(&Place::Above(first, last), bar, page), bar);
    let room = |above: &Bounds<Pixels>, below: &Bounds<Pixels>| {
        let most = (above.top() - page.top()).max(page.bottom() - below.bottom());
        // The gaps `corner_of` leaves, and the lines around the list.
        (most - px(12.)).max(px(0.))
    };
    let (above, below) = (first.union(&bar), last.union(&bar));
    // The bar is above the text or under it, never on both sides.
    let clear = room(&above, &below);
    if clear >= enough {
        (Place::Above(above, below), clear)
    } else {
        (Place::Above(bar, bar), room(&bar, &bar))
    }
}

impl RifflyEditor {
    fn toolbar_is_shown(&self, window: &Window) -> bool {
        self.page.has_selection()
            && self.page.takes_marks()
            && self.drag.is_none()
            && self.menu.is_none()
            && self.link_box.is_none()
            && self.comment_box.is_none()
            && self.context_menu.is_none()
            && self.composed.is_none()
            && self.focus.is_focused(window)
    }

    pub(super) fn toolbar(&mut self, window: &Window, cx: &mut Context<Self>) -> Vec<Popover> {
        if !self.toolbar_is_shown(window) {
            return Vec::new();
        }
        let Some((first, last)) = self.selected_lines() else {
            return Vec::new();
        };
        let theme = cx.editor_theme().clone();
        let current = TYPES
            .iter()
            .find(|(_, _, ty, level)| self.page.is_type(ty, *level))
            .map_or("Turn into", |(name, ..)| *name);
        let arrow = || icon("chevron-down", theme.rems(0.75), theme.muted);
        let ink = cx.theme().popover_foreground;
        let face = |name: &str| icon(name, theme.rems(1.), ink);
        let open = self.toolbar_menu;

        let mut bar = div()
            .id("toolbar")
            .test_support()
            .occlude()
            .flex()
            .items_center()
            .gap(theme.rems(0.125))
            .h(theme.rems(HEIGHT))
            .px(theme.rems(0.25))
            .child(
                button("turn-into", "Turn into", open == Some(ToolbarMenu::TurnInto), &theme, cx)
                    .child(current)
                    .child(arrow())
                    .on_click(Self::toggles(ToolbarMenu::TurnInto, cx)),
            );
        for (id, name, label, kind) in marks() {
            let on = self.page.is_marked(&kind);
            bar = bar.child(
                button(id, label, on, &theme, cx).child(face(name)).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let kind = kind.clone();
                        this.edit_keeping_toolbar(cx, |page| {
                            page.toggle_mark(kind);
                        });
                    },
                )),
            );
        }
        let linked = self.page.link().is_some();
        let bar = bar
            .child(
                button("comment", "Comment", false, &theme, cx)
                    .child(face("message-square"))
                    .on_click(cx.listener(|this, _, window, cx| this.add_comment(window, cx))),
            )
            .child(
                button("link", "Link", linked, &theme, cx)
                    .child(face("link"))
                    .on_click(cx.listener(|this, _, window, cx| this.open_link_box(window, cx))),
            )
            .child(
                button("color", "Color", open == Some(ToolbarMenu::Color), &theme, cx)
                    .child(face("palette"))
                    .child(arrow())
                    .on_click(Self::toggles(ToolbarMenu::Color, cx)),
            )
            .child(
                button("more", "More", open == Some(ToolbarMenu::More), &theme, cx)
                    .child(face("ellipsis"))
                    .on_click(Self::toggles(ToolbarMenu::More, cx)),
            );
        let mut found = vec![Popover {
            element: popover_surface(cx)
                .font_family(theme.font.clone())
                .child(bar)
                .into_any_element(),
            place: Place::Above(first, last),
        }];
        if let Some(open) = open {
            // The surface has a line above and below the bar.
            let bar = size(px(0.), theme.rems(HEIGHT) + px(2.));
            let (place, room) = beside_bar(first, last, bar, theme.rems(8.), self.frame.bounds);
            let tallest = room.min(theme.rems(20.));
            found.push(Popover { element: self.toolbar_list(open, tallest, &theme, cx), place });
        }
        found
    }

    fn toggles(
        menu: ToolbarMenu,
        cx: &mut Context<Self>,
    ) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static {
        cx.listener(move |this, _, _, cx| {
            this.toolbar_menu = (this.toolbar_menu != Some(menu)).then_some(menu);
            cx.notify();
        })
    }

    fn toolbar_list(
        &self,
        menu: ToolbarMenu,
        tallest: Pixels,
        theme: &EditorTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tint = cx.theme().accent;
        let text = cx.theme().popover_foreground;
        let row = |id: SharedString, on: bool| {
            div()
                .id(id)
                .test_support()
                .flex_none()
                .flex()
                .items_center()
                .gap(theme.rems(0.5))
                .px(theme.rems(0.5))
                .py(theme.rems(0.25))
                .rounded(theme.radius)
                .cursor_pointer()
                .when(on, |this| this.bg(tint))
                .hover(|style| style.bg(tint))
        };
        let title = |label: &'static str| {
            div()
                .flex_none()
                .px(theme.rems(0.5))
                .py(theme.rems(0.25))
                .text_size(theme.rems(0.6875))
                .text_color(theme.muted)
                .child(label)
        };
        let swatch = |color| {
            div().size(theme.rems(0.875)).rounded_full().border_1().border_color(theme.border).bg(color)
        };
        let mut list = div()
            .id("toolbar-list")
            .test_support()
            .occlude()
            .flex()
            .flex_col()
            .w(theme.rems(12.))
            .max_h(tallest)
            .overflow_y_scroll()
            .p(theme.rems(0.25));
        match menu {
            ToolbarMenu::TurnInto => {
                for (name, sign, ty, level) in TYPES {
                    let on = self.page.is_type(ty, level);
                    list = list.child(
                        row(format!("type-{name}").into(), on)
                            .child(icon(sign, theme.rems(1.), text))
                            .child(name)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                // Choosing what it already is changes nothing.
                                if on {
                                    this.toolbar_menu = None;
                                    cx.notify();
                                } else {
                                    this.set_type(ty, level, cx);
                                }
                            })),
                    );
                }
            }
            ToolbarMenu::Color => {
                list = list.child(title("Text color"));
                for color in TextColor::ALL {
                    let on = self.page.is_marked(&MarkKind::TextColor(color));
                    list = list.child(
                        row(format!("text-{}", color.label()).into(), on)
                            .child(swatch(theme.text_color(color)))
                            .child(color.label())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.apply_color(&ApplyColor::Text(color), cx)
                            })),
                    );
                }
                list = list.child(title("Highlight color"));
                for color in HighlightColor::ALL {
                    let on = self.page.is_marked(&MarkKind::Highlight(Some(color)));
                    list = list.child(
                        row(format!("highlight-{}", color.label()).into(), on)
                            .child(swatch(theme.highlight(color)))
                            .child(color.label())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.apply_color(&ApplyColor::Highlight(color), cx)
                            })),
                    );
                }
            }
            ToolbarMenu::More => {
                for (id, sign, name, kind) in [
                    ("mark-superscript", "superscript", "Superscript", MarkKind::Superscript),
                    ("mark-subscript", "subscript", "Subscript", MarkKind::Subscript),
                ] {
                    let on = self.page.is_marked(&kind);
                    list = list.child(
                        row(id.into(), on)
                            .child(icon(sign, theme.rems(1.), text))
                            .child(name)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_mark(kind.clone(), cx)
                            })),
                    );
                }
                list = list.child(
                    row("reset-formatting".into(), false)
                        .child(icon("remove-formatting", theme.rems(1.), text))
                        .child("Reset formatting")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.edit_keeping_toolbar(cx, |page| {
                                page.clear_marks();
                            });
                            this.toolbar_menu = None;
                        })),
                );
            }
        }
        popover_surface(cx).font_family(theme.font.clone()).child(list).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::point;

    #[test]
    fn the_list_is_on_the_page_and_off_the_bar_wherever_the_selection_is() {
        let bar = size(px(300.), px(38.));
        for height in [240., 400., 700., 1200.] {
            let page = Bounds::new(point(px(0.), px(50.)), size(px(600.), px(height)));
            for top in (50..50 + height as i32).step_by(7) {
                for bottom in (top + 20..70 + height as i32).step_by(7) {
                    let line = |y: i32| Bounds::new(point(px(9.), px(y as f32)), size(px(50.), px(20.)));
                    let (first, last) = (line(top), line(bottom - 20));
                    let (place, room) = beside_bar(first, last, bar, px(128.), page);
                    let list = size(px(192.), room.min(px(320.)) + px(2.));
                    let list = Bounds::new(corner_of(&place, list, page), list);
                    let bar = Bounds::new(corner_of(&Place::Above(first, last), bar, page), bar);
                    let case = format!("{top}..{bottom} of {height}");
                    assert!(list.top() >= page.top() && list.bottom() <= page.bottom(), "{case}");
                    assert!(bar.top() >= page.top() && bar.bottom() <= page.bottom(), "{case}");
                    assert!(list.bottom() <= bar.top() || list.top() >= bar.bottom(), "{case}");
                    assert!(list.size.height > px(80.), "{case}");
                }
            }
        }
    }
}
