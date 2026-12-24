//! The menus that hang under the caret: commands, emoji and people. What is
//! typed after their sign filters them, and stays in the text until an item
//! takes its place.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement as _, MouseButton, ParentElement as _,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    Window, div,
};
use gpui_kit::component::ActiveTheme as _;

use super::super::block::{BlockAttrs, BlockContent, table_content, types};
use super::super::history::Step;
use super::super::mark::MarkKind;
use super::super::page::{Page, Position};
use super::super::theme::ActiveEditorTheme as _;
use super::super::ui::{icon, popover_surface};
use super::RifflyEditor;
use super::paint::{Place, Popover};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MenuKind {
    Command,
    Emoji,
    Mention,
}

impl MenuKind {
    fn sign(self) -> &'static str {
        match self {
            MenuKind::Command => "/",
            MenuKind::Emoji => ":",
            MenuKind::Mention => "@",
        }
    }
}

pub(super) struct Menu {
    kind: MenuKind,
    /// Where the sign stands.
    start: Position,
    /// The menu put a space before the sign to part it from the text.
    spaced: bool,
    query: String,
    items: Vec<Item>,
    chosen: usize,
    scroll: ScrollHandle,
}

impl Menu {
    /// An emoji menu on a bare `:` would come up at every colon.
    fn is_shown(&self) -> bool {
        self.kind != MenuKind::Emoji || !self.query.is_empty()
    }
}

#[derive(Clone, Copy)]
enum Item {
    Command(&'static Command),
    Emoji(&'static str, &'static str),
    Person(&'static str),
}

struct Command {
    group: &'static str,
    title: &'static str,
    icon: &'static str,
    keywords: &'static str,
    act: Act,
}

#[derive(Clone, Copy)]
enum Act {
    Type(&'static str, u8),
    Rule,
    Table,
    Image,
    Menu(MenuKind),
}

const fn command(
    group: &'static str,
    title: &'static str,
    icon: &'static str,
    keywords: &'static str,
    act: Act,
) -> Command {
    Command { group, title, icon, keywords, act }
}

static COMMANDS: [Command; 16] = [
    command("Style", "Text", "type", "paragraph plain p", Act::Type(types::PARAGRAPH, 0)),
    command("Style", "Heading 1", "heading-1", "h1 title", Act::Type(types::HEADING, 1)),
    command("Style", "Heading 2", "heading-2", "h2 subtitle", Act::Type(types::HEADING, 2)),
    command("Style", "Heading 3", "heading-3", "h3", Act::Type(types::HEADING, 3)),
    command("Style", "Bullet List", "list", "ul unordered point", Act::Type(types::BULLET_LIST, 0)),
    command("Style", "Numbered List", "list-ordered", "ol ordered", Act::Type(types::ORDERED_LIST, 0)),
    command("Style", "To-do list", "list-todo", "todo task check", Act::Type(types::TASK_LIST, 0)),
    command("Style", "Blockquote", "text-quote", "quote citation", Act::Type(types::BLOCKQUOTE, 0)),
    command("Style", "Code Block", "square-code", "pre program", Act::Type(types::CODE_BLOCK, 0)),
    command("Style", "Toggle list", "list-collapse", "details fold", Act::Type(types::TOGGLE, 0)),
    command("Insert", "Separator", "minus", "hr rule divider line", Act::Rule),
    command("Insert", "Callout", "info", "note tip warning", Act::Type(types::CALLOUT, 0)),
    command("Insert", "Table", "table", "grid cells", Act::Table),
    command("Insert", "Mention", "at-sign", "person user", Act::Menu(MenuKind::Mention)),
    command("Insert", "Emoji", "face-slightly-smiling", "face icon", Act::Menu(MenuKind::Emoji)),
    command("Upload", "Image", "image", "picture photo img video", Act::Image),
];

const EMOJI: [(&str, &str); 18] = [
    ("\u{1F600}", "grinning"),
    ("\u{1F609}", "wink"),
    ("\u{1F60D}", "heart eyes"),
    ("\u{1F914}", "thinking"),
    ("\u{1F64C}", "raised hands"),
    ("\u{1F44D}", "thumbs up"),
    ("\u{1F44E}", "thumbs down"),
    ("\u{1F525}", "fire"),
    ("\u{1F680}", "rocket"),
    ("\u{2705}", "check"),
    ("\u{274C}", "cross"),
    ("\u{26A0}\u{FE0F}", "warning"),
    ("\u{1F4A1}", "bulb"),
    ("\u{1F4DD}", "memo"),
    ("\u{1F389}", "party"),
    ("\u{2764}\u{FE0F}", "heart"),
    ("\u{1F41B}", "bug"),
    ("\u{2615}", "coffee"),
];

const PEOPLE: [&str; 5] = [
    "Ada Lovelace",
    "Alan Turing",
    "Grace Hopper",
    "Linus Torvalds",
    "Barbara Liskov",
];

fn matches(kind: MenuKind, query: &str) -> Vec<Item> {
    // A space right after the sign is the next word, not a query.
    if query.starts_with(char::is_whitespace) {
        return Vec::new();
    }
    let query = query.to_lowercase();
    let fits = |name: &str| name.to_lowercase().contains(&query);
    match kind {
        MenuKind::Command => COMMANDS
            .iter()
            .filter(|command| {
                fits(command.title)
                    || command.keywords.split(' ').any(|word| word.starts_with(&query))
            })
            .map(Item::Command)
            .collect(),
        MenuKind::Emoji => EMOJI
            .iter()
            .filter(|(_, name)| fits(name))
            .map(|(emoji, name)| Item::Emoji(emoji, name))
            .collect(),
        MenuKind::Mention => PEOPLE
            .into_iter()
            .filter(|name| fits(name))
            .map(Item::Person)
            .collect(),
    }
}

impl RifflyEditor {
    /// Types the command sign and opens its menu, as Mod+/ does.
    pub fn open_slash_menu(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.open_menu(MenuKind::Command, cx);
    }

    fn takes_menus(&self) -> bool {
        self.page.cell().is_none()
            && !self.page.head_block().is(types::CODE_BLOCK)
    }

    pub(super) fn open_menu(&mut self, kind: MenuKind, cx: &mut Context<Self>) {
        // The menu is about what comes at the caret, not about replacing.
        let head = self.page.head();
        self.page.place_caret(head);
        if !self.takes_menus() {
            return;
        }
        self.close_popovers(cx);
        let before = &self.page.text_at(head)[..head.offset];
        let spaced = before.chars().next_back().is_some_and(|last| !last.is_whitespace());
        let typed = format!("{}{}", if spaced { " " } else { "" }, kind.sign());
        self.edit(Step::Typing, cx, |page| page.insert_text(&typed));
        self.hang_menu(kind, spaced, cx);
    }

    /// Opens the menu whose sign ends at the caret.
    fn hang_menu(&mut self, kind: MenuKind, spaced: bool, cx: &mut Context<Self>) {
        let mut start = self.page.head();
        start.offset -= kind.sign().len();
        self.menu = Some(Menu {
            kind,
            start,
            spaced,
            query: String::new(),
            items: matches(kind, ""),
            chosen: 0,
            scroll: ScrollHandle::new(),
        });
        cx.notify();
    }

    /// `:` and `@` open their menus as they are typed.
    pub(super) fn open_typed_menu(&mut self, typed: &str, cx: &mut Context<Self>) {
        let kind = match typed {
            ":" => MenuKind::Emoji,
            "@" => MenuKind::Mention,
            _ => return,
        };
        let head = self.page.head();
        if self.menu.is_some() || self.page.has_selection() || !self.takes_menus() {
            return;
        }
        let Some(before) = self.page.text_at(head)[..head.offset].strip_suffix(typed) else {
            return;
        };
        if before.chars().next_back().is_none_or(char::is_whitespace) {
            self.hang_menu(kind, false, cx);
        }
    }

    /// Filters by what now stands between the sign and the caret, and closes
    /// once the caret is not in there any more.
    pub(super) fn follow_menu(&mut self) {
        let Some(menu) = &mut self.menu else {
            return;
        };
        let head = self.page.head();
        let from = menu.start.offset + menu.kind.sign().len();
        let query = (head.same_text(&menu.start) && !self.page.has_selection())
            .then(|| self.page.text_at(head))
            .filter(|text| {
                text.get(menu.start.offset..)
                    .is_some_and(|rest| rest.starts_with(menu.kind.sign()))
            })
            .and_then(|text| text.get(from..head.offset));
        let Some(query) = query else {
            self.menu = None;
            return;
        };
        if menu.query != query {
            menu.query = query.to_string();
            menu.items = matches(menu.kind, query);
            menu.chosen = 0;
            menu.scroll = ScrollHandle::new();
            if menu.items.is_empty() {
                self.menu = None;
            }
        }
    }

    pub(super) fn menu_is_shown(&self) -> bool {
        self.menu.as_ref().is_some_and(Menu::is_shown)
    }

    pub(super) fn step_menu(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.menu.as_mut().filter(|menu| menu.is_shown()) else {
            return false;
        };
        let count = menu.items.len();
        menu.chosen = (menu.chosen + if forward { 1 } else { count - 1 }) % count;
        menu.scroll.scroll_to_item(row_of(&menu.items, menu.chosen));
        cx.notify();
        true
    }

    pub(super) fn choose_from_menu(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.menu_is_shown() {
            return false;
        }
        let Some(menu) = self.menu.take() else {
            return false;
        };
        let end = self.page.head().offset;
        let start = menu.start.offset;
        match menu.items[menu.chosen] {
            Item::Emoji(emoji, _) => self.edit(Step::Whole, cx, |page| {
                page.replace_range(start..end, emoji, &[]);
            }),
            Item::Person(name) => self.edit(Step::Whole, cx, |page| {
                let mention = MarkKind::Mention(SharedString::from(name));
                page.replace_range(start..end, &format!("@{name}"), &[mention]);
                let after = page.head().offset;
                page.replace_range(after..after, " ", &[]);
            }),
            Item::Command(Command { act: Act::Menu(kind), .. }) => {
                self.edit(Step::Whole, cx, |page| {
                    page.replace_range(start..end, kind.sign(), &[]);
                });
                self.hang_menu(*kind, menu.spaced, cx);
            }
            Item::Command(command) => {
                let start = start - usize::from(menu.spaced);
                self.edit(Step::Whole, cx, |page| {
                    page.replace_range(start..end, "", &[]);
                    act(page, command.act);
                });
            }
        }
        true
    }

    pub(super) fn menu_popover(&mut self, cx: &mut Context<Self>) -> Option<Popover> {
        let menu = self.menu.as_ref().filter(|menu| menu.is_shown())?;
        let under = self.caret()?;
        let theme = cx.editor_theme().clone();
        let (accent, accent_text) = (cx.theme().accent, cx.theme().accent_foreground);
        let mut list = div()
            .id("menu")
            .test_support()
            .occlude()
            .flex()
            .flex_col()
            .p(theme.rems(0.25))
            .max_h(theme.rems(20.))
            .overflow_y_scroll()
            .track_scroll(&menu.scroll);
        let mut group = "";
        for (ix, item) in menu.items.iter().enumerate() {
            if let Item::Command(command) = item
                && command.group != group
            {
                group = command.group;
                list = list.child(
                    div()
                        .flex_none()
                        .px(theme.rems(0.5))
                        .py(theme.rems(0.25))
                        .text_size(theme.rems(0.6875))
                        .text_color(theme.muted)
                        .child(group),
                );
            }
            let (sign, label) = match item {
                Item::Command(command) => (
                    icon(command.icon, theme.rems(1.), theme.muted).into_any_element(),
                    command.title,
                ),
                Item::Emoji(emoji, name) => (div().child(*emoji).into_any_element(), *name),
                Item::Person(name) => {
                    (icon("user", theme.rems(1.), theme.muted).into_any_element(), *name)
                }
            };
            list = list.child(
                div()
                    .id(("menu-item", ix))
                    .test_support()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(theme.rems(0.5))
                    .px(theme.rems(0.5))
                    .py(theme.rems(0.25))
                    .rounded(theme.radius)
                    .cursor_pointer()
                    .when(ix == menu.chosen, |this| this.bg(accent).text_color(accent_text))
                    .hover(|style| style.bg(accent))
                    .child(sign)
                    .child(label)
                    // The press must not reach the page and move the caret.
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(menu) = &mut this.menu {
                            menu.chosen = ix;
                        }
                        this.choose_from_menu(window, cx);
                    })),
            );
        }
        Some(Popover {
            element: popover_surface(cx)
                .font_family(theme.font.clone())
                .w(theme.rems(15.))
                .child(list)
                .into_any_element(),
            place: Place::Under(under),
        })
    }
}

/// Where an item is in the list, whose groups have a line of their own.
fn row_of(items: &[Item], ix: usize) -> usize {
    let group = |item: &Item| match item {
        Item::Command(command) => command.group,
        _ => "",
    };
    let mut last = "";
    let mut titles = 0;
    for item in &items[..=ix] {
        if group(item) != last {
            last = group(item);
            titles += 1;
        }
    }
    ix + titles
}

fn act(page: &mut Page, act: Act) {
    match act {
        // Choosing what the paragraph already is leaves it so.
        Act::Type(ty, level) => {
            if !page.is_type(ty, level) {
                page.set_type(ty, level);
            }
        }
        Act::Rule => {
            page.insert_object(BlockContent::new(types::HORIZONTAL_RULE, ""));
        }
        Act::Table => {
            let blank = ["", "", ""];
            page.insert_object(table_content(&[blank, blank, blank]));
        }
        Act::Image => {
            page.insert_object(
                BlockContent::new(types::IMAGE, "").with_attrs(BlockAttrs::default()),
            );
        }
        Act::Menu(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(query: &str) -> Vec<&'static str> {
        matches(MenuKind::Command, query)
            .into_iter()
            .filter_map(|item| match item {
                Item::Command(command) => Some(command.title),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_command_is_found_by_title_or_keyword_in_any_case() {
        assert_eq!(titles("HEAD"), ["Heading 1", "Heading 2", "Heading 3"]);
        assert_eq!(titles("h1"), ["Heading 1"]);
        assert_eq!(titles("ul"), ["Bullet List"]);
        assert_eq!(titles("todo"), ["To-do list"]);
        assert_eq!(titles("hr"), ["Separator"]);
        assert!(titles("nothing like it").is_empty());
        assert!(titles(" ").is_empty());
        assert_eq!(titles("").len(), COMMANDS.len());
    }

    #[test]
    fn a_name_is_found_across_its_space() {
        assert_eq!(matches(MenuKind::Mention, "ada lo").len(), 1);
        assert_eq!(matches(MenuKind::Emoji, "thumbs").len(), 2);
    }

    #[test]
    fn rows_count_the_group_titles_before_them() {
        let all = matches(MenuKind::Command, "");
        assert_eq!(row_of(&all, 0), 1);
        assert_eq!(row_of(&all, 10), 12);
        assert_eq!(row_of(&matches(MenuKind::Mention, ""), 3), 3);
    }
}
