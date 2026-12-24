//! The element the page is drawn with.
//!
//! It draws the text, the caret and the selection itself. Everything that is
//! pressed rather than typed in (check boxes, pictures, menus) is an
//! ordinary element laid on top, at a place this works out.

use std::panic::Location;

use gpui_kit::{
    AnyElement, App, AvailableSpace, BorderStyle, Bounds, ContentMask, Context, Element, ElementId,
    ElementInputHandler, Entity, GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId,
    IntoElement, LayoutId, Pixels, Point, SharedString, Size, Style, TextAlign, Window, fill, point,
    px, quad, relative, size,
};

use super::frame::{Body, Slot, indent_of};
use super::layout::{Look, TextLayout};
use super::{OVERLAY_PRIORITY, RifflyEditor};
use crate::editor::block::{Block, types};
use crate::editor::mark::{MarkKind, MarkList};
use crate::editor::page::{Cover, Position};
use crate::editor::theme::{ActiveEditorTheme, EditorTheme};

/// An element that has a place on the page.
pub(super) struct Placed {
    pub element: AnyElement,
    pub origin: Point<Pixels>,
    pub room: Size<AvailableSpace>,
}

/// Where a popover goes, once it is known how large it is.
pub(super) enum Place {
    Under(Bounds<Pixels>),
    /// Above, or under the second box where there is no room.
    Above(Bounds<Pixels>, Bounds<Pixels>),
}

pub(super) struct Popover {
    pub element: AnyElement,
    pub place: Place,
}

/// The corner of a popover. It keeps off the text it is about where one side
/// of that has room, and inside the page in any case.
pub(super) fn corner_of(
    place: &Place,
    popover: Size<Pixels>,
    page: Bounds<Pixels>,
) -> Point<Pixels> {
    let space = px(6.);
    let edge = px(4.);
    let within = |at: Pixels, low: Pixels, high: Pixels, length: Pixels| {
        at.min(high - edge - length).max(low + edge)
    };
    let under = |target: &Bounds<Pixels>| target.bottom() + space;
    let above = |target: &Bounds<Pixels>| target.top() - space - popover.height;
    let (left, wanted, second) = match place {
        Place::Under(target) => (target.left(), under(target), above(target)),
        Place::Above(target, otherwise) => (target.left(), above(target), under(otherwise)),
    };
    let inside = |y: Pixels| within(y, page.top(), page.bottom(), popover.height);
    let y = if inside(wanted) != wanted && inside(second) == second { second } else { inside(wanted) };
    point(within(left, page.left(), page.right(), popover.width), y)
}

/// A cell or a table with the lines at its right and its bottom, which lie
/// just outside it: neighbours share a line instead of drawing two.
fn with_last_line(area: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::new(area.origin, area.size + size(px(1.), px(1.)))
}

pub(super) struct EditorElement {
    editor: Entity<RifflyEditor>,
}

impl EditorElement {
    pub fn new(editor: Entity<RifflyEditor>) -> Self {
        Self { editor }
    }
}

impl IntoElement for EditorElement {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

pub(super) struct Prepared {
    hitbox: Hitbox,
    placed: Vec<Placed>,
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepared;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepared {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let mut placed = self.editor.update(cx, |editor, cx| {
            editor.objects.clear();
            editor.arrange(bounds, window, cx);
            editor.chrome(window, cx)
        });
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for Placed { element, origin, room } in &mut placed {
                element.prepaint_as_root(*origin, *room, window, cx);
            }
        });
        let popovers = self.editor.update(cx, |editor, cx| editor.popovers(window, cx));
        for Popover { mut element, place } in popovers {
            let room = size(AvailableSpace::MinContent, AvailableSpace::MinContent);
            let popover = element.layout_as_root(room, window, cx);
            let corner = corner_of(&place, popover, bounds);
            window.defer_draw(element, corner, OVERLAY_PRIORITY, None);
        }
        Prepared { hitbox, placed }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepared: &mut Prepared,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.editor.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.editor.clone()), cx);
        super::pointer::listen(&self.editor, &prepared.hitbox, window, cx);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.editor.update(cx, |editor, cx| editor.paint_page(window, cx));
            for placed in &mut prepared.placed {
                placed.element.paint(window, cx);
            }
            self.editor.update(cx, |editor, cx| editor.paint_over(window, cx));
        });
    }
}

/// `1.`, `a.`, `i.` and round again, by how deep the item is.
fn number_label(number: u64, depth: u8) -> String {
    match depth % 3 {
        0 => format!("{number}."),
        1 => {
            let mut rest = number;
            let mut letters = Vec::new();
            while rest > 0 {
                rest -= 1;
                letters.push((b'a' + (rest % 26) as u8) as char);
                rest /= 26;
            }
            letters.iter().rev().collect::<String>() + "."
        }
        _ => {
            const NUMERALS: [(u64, &str); 13] = [
                (1000, "m"),
                (900, "cm"),
                (500, "d"),
                (400, "cd"),
                (100, "c"),
                (90, "xc"),
                (50, "l"),
                (40, "xl"),
                (10, "x"),
                (9, "ix"),
                (5, "v"),
                (4, "iv"),
                (1, "i"),
            ];
            // Past this the numeral is only a long row of m's.
            if number >= 4000 {
                return format!("{number}.");
            }
            let mut rest = number;
            let mut numeral = String::new();
            for (value, letters) in NUMERALS {
                while rest >= value {
                    numeral.push_str(letters);
                    rest -= value;
                }
            }
            numeral + "."
        }
    }
}

/// What an empty block says it is.
fn placeholder(block: &Block, only: bool) -> Option<SharedString> {
    Some(match block.ty.as_ref() {
        types::HEADING => format!("Heading {}", block.attrs.level.max(1)).into(),
        types::BULLET_LIST | types::ORDERED_LIST => "List".into(),
        types::TASK_LIST => "To-do".into(),
        types::BLOCKQUOTE => "Empty quote".into(),
        types::CALLOUT => "Callout".into(),
        types::TOGGLE => "Toggle".into(),
        types::PARAGRAPH if only => "Start writing…".into(),
        _ => return None,
    })
}

fn paint_label(
    label: SharedString,
    look: &Look,
    color: Hsla,
    origin: impl FnOnce(Pixels) -> Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let mut run = look.run(label.len());
    run.color = color;
    run.strikethrough = None;
    let line = window.text_system().shape_line(label, look.size, &[run], None);
    let origin = origin(line.width());
    // A label that cannot be drawn is only missing decoration.
    let _ = line.paint(origin, look.line_height, TextAlign::Left, None, window, cx);
}

/// The boxes behind marked text: code, highlights and comments.
fn paint_marks(
    marks: &MarkList,
    text: &TextLayout,
    corner: Point<Pixels>,
    theme: &EditorTheme,
    window: &mut Window,
) {
    for (range, kinds) in marks.runs(text.text().len()) {
        for kind in kinds {
            let (color, round) = match kind {
                MarkKind::Code => (theme.code_fill, px(4.)),
                MarkKind::Highlight(color) => {
                    (theme.highlight(color.unwrap_or_default()), px(2.))
                }
                MarkKind::Comment(_) => (theme.comment_fill, px(0.)),
                _ => continue,
            };
            let inset = text.line_height * 0.1;
            for part in text.boxes(&range, false) {
                let part = Bounds::new(
                    corner + part.origin + point(px(0.), inset),
                    size(part.size.width, part.size.height - inset * 2.),
                );
                window.paint_quad(fill(part, color).corner_radii(round));
            }
        }
    }
}

impl RifflyEditor {
    fn paint_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theme = cx.editor_theme().clone();
        let numbers = self.page.numbers();
        for slot in self.visible() {
            let slot = self.frame.slots[slot];
            let block = self.page.blocks()[slot.ix].clone();
            self.paint_block(&slot, &block, numbers[slot.ix], &theme, window, cx);
        }
    }

    fn paint_block(
        &self,
        slot: &Slot,
        block: &Block,
        number: u64,
        theme: &EditorTheme,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(laid) = self.laid.get(&slot.id) else { return };
        let corner = self.corner(slot);
        let indent = indent_of(block, theme);
        let area = Bounds::new(
            corner + point(indent, px(0.)),
            size(self.frame.width - indent, slot.height),
        );
        match &laid.body {
            Body::Object => {
                if block.is(types::HORIZONTAL_RULE) {
                    let line = Bounds::new(
                        point(area.left(), area.center().y.floor()),
                        size(area.size.width, px(1.)),
                    );
                    window.paint_quad(fill(line, theme.border));
                }
            }
            Body::Table(cells) => {
                window.with_content_mask(Some(ContentMask { bounds: with_last_line(area) }), |window| {
                    let corner = self.table_corner(slot);
                    let columns = block.rows.first().map_or(0, Vec::len);
                    for row in 0..block.rows.len() {
                        for column in 0..columns {
                            let mut cell = cells.cell_box((row, column));
                            cell.origin += corner;
                            if row == 0 {
                                window.paint_quad(fill(cell, theme.table_header));
                            }
                            window.paint_quad(quad(
                                with_last_line(cell),
                                px(0.),
                                gpui_kit::transparent_black(),
                                px(1.),
                                theme.border,
                                BorderStyle::Solid,
                            ));
                        }
                    }
                    self.paint_selection(slot, theme, window);
                    for (row, texts) in cells.texts.iter().enumerate() {
                        for (column, text) in texts.iter().enumerate() {
                            let at = Position::in_cell(slot.ix, (row, column), 0);
                            if let Some((_, corner)) = self.text_of(at) {
                                text.paint(corner, window, cx);
                            }
                        }
                    }
                });
            }
            Body::Text(text, from) => {
                let look = Look::of(block, false, theme);
                let origin = corner + *from;
                let ground = match block.ty.as_ref() {
                    types::CODE_BLOCK => Some(theme.code_block),
                    types::CALLOUT => Some(theme.callout),
                    _ => None,
                };
                if let Some(ground) = ground {
                    window.paint_quad(fill(area, ground).corner_radii(theme.radius));
                }
                self.paint_marker(block, number, area, origin, &look, theme, window, cx);

                let composing = self.composed.as_ref().filter(|_| self.page.head().block == slot.ix);
                if let Some(composed) = composing {
                    let mut marks = block.marks.clone();
                    let at = self.page.head().offset;
                    marks.splice(at..at, composed.text.len());
                    paint_marks(&marks, text, origin, theme, window);
                } else {
                    paint_marks(&block.marks, text, origin, theme, window);
                }
                self.paint_selection(slot, theme, window);
                if text.text().is_empty()
                    && let Some(label) = placeholder(block, self.page.len() == 1)
                {
                    paint_label(label, &look, theme.muted.opacity(0.7), |_| origin, window, cx);
                }
                text.paint(origin, window, cx);
            }
        }
    }

    #[expect(clippy::too_many_arguments, reason = "everything about one block, used once")]
    fn paint_marker(
        &self,
        block: &Block,
        number: u64,
        area: Bounds<Pixels>,
        origin: Point<Pixels>,
        look: &Look,
        theme: &EditorTheme,
        window: &mut Window,
        cx: &mut App,
    ) {
        let color = theme.text;
        match block.ty.as_ref() {
            types::BULLET_LIST => {
                let bullet = ["•", "◦", "▪"][block.indent % 3];
                let center = origin.x - theme.rems(0.8);
                let place = |width: Pixels| point(center - width / 2., origin.y);
                paint_label(bullet.into(), look, color, place, window, cx);
            }
            types::ORDERED_LIST => {
                let label = number_label(number, block.indent as u8);
                let right = origin.x - theme.rems(0.4);
                let place = |width: Pixels| point(right - width, origin.y);
                paint_label(label.into(), look, color, place, window, cx);
            }
            types::BLOCKQUOTE => {
                let bar = Bounds::new(area.origin, size(theme.rems(0.25), area.size.height));
                window.paint_quad(fill(bar, theme.quote_bar).corner_radii(px(2.)));
            }
            types::CALLOUT => {
                let emoji = block.attrs.emoji.clone().unwrap_or_else(|| "💡".into());
                let place = |_| point(area.left() + theme.rems(1.), origin.y);
                paint_label(emoji, look, color, place, window, cx);
            }
            _ => {}
        }
    }

    fn paint_selection(&self, slot: &Slot, theme: &EditorTheme, window: &mut Window) {
        for part in self.selected_boxes(slot.ix) {
            window.paint_quad(fill(part, theme.selection));
        }
    }

    /// What goes over the pictures and controls: the tint of whole selected
    /// blocks, and the caret.
    fn paint_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theme = cx.editor_theme();
        for slot in self.visible() {
            let slot = self.frame.slots[slot];
            if self.page.cover(slot.ix) == Some(Cover::Whole) {
                let mut area = self.block_box(&slot);
                let indent = indent_of(&self.page.blocks()[slot.ix], theme);
                area.origin.x += indent;
                area.size.width -= indent;
                window.paint_quad(fill(area, theme.selection).corner_radii(px(2.)));
            }
        }
        if !self.focus.is_focused(window) || !window.is_window_active() {
            return;
        }
        let head = self.page.head();
        let Some(caret) = self.caret_bounds(head, self.upstream) else { return };
        if self.ime_at != Some(caret) {
            self.ime_at = Some(caret);
            // The candidate window of an input method follows the caret.
            window.invalidate_character_coordinates();
        }
        if !self.caret_shown {
            return;
        }
        let inset = caret.size.height * 0.12;
        let caret = Bounds::new(
            caret.origin + point(px(0.), inset),
            size(caret.size.width, caret.size.height - inset * 2.),
        );
        let column = Bounds::new(
            point(self.frame.left - px(2.), self.frame.bounds.top()),
            size(self.frame.width + px(4.), self.frame.bounds.size.height),
        );
        if caret.intersects(&column) {
            window.paint_quad(fill(caret, theme.caret));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::view::frame::Cells;

    #[test]
    fn numbers_turn_into_letters_and_numerals_with_depth() {
        assert_eq!(number_label(3, 0), "3.");
        assert_eq!(number_label(1, 1), "a.");
        assert_eq!(number_label(26, 1), "z.");
        assert_eq!(number_label(27, 1), "aa.");
        assert_eq!(number_label(4, 2), "iv.");
        assert_eq!(number_label(19, 2), "xix.");
        assert_eq!(number_label(2, 3), "2.");
    }

    #[test]
    fn a_popover_stays_off_its_text_and_on_the_page() {
        let page = Bounds::new(point(px(0.), px(0.)), size(px(400.), px(300.)));
        let popover = size(px(100.), px(80.));
        let line = |x: f32, y: f32| Bounds::new(point(px(x), px(y)), size(px(50.), px(20.)));
        assert_eq!(corner_of(&Place::Under(line(10., 20.)), popover, page), point(px(10.), px(46.)));
        // No room below, so above.
        assert_eq!(
            corner_of(&Place::Under(line(10., 250.)), popover, page),
            point(px(10.), px(164.))
        );
        // No room to the right, so moved left.
        assert_eq!(corner_of(&Place::Under(line(380., 20.)), popover, page).x, px(296.));
        let place = Place::Above(line(10., 20.), line(10., 60.));
        assert_eq!(corner_of(&place, popover, page), point(px(10.), px(86.)));
            // The whole page is selected: over the text, but all of it in view.
        let place = Place::Above(line(10., 2.), line(10., 270.));
        assert_eq!(corner_of(&place, popover, page), point(px(10.), px(4.)));
        let place = Place::Under(Bounds::new(point(px(10.), px(2.)), size(px(9.), px(290.))));
        assert_eq!(corner_of(&place, popover, page), point(px(10.), px(216.)));
    }

    #[test]
    fn a_table_shows_all_of_its_outer_lines() {
        let tops = vec![px(0.), px(36.), px(90.5)];
        let cells = Cells { column: px(120.), tops, texts: Vec::new(), padding: Point::default() };
        let shown = with_last_line(Bounds::new(Point::default(), size(px(360.), px(90.5))));
        let all = (0..2)
            .flat_map(|row| (0..3).map(move |column| (row, column)))
            .map(|cell| with_last_line(cells.cell_box(cell)))
            .reduce(|all, cell| all.union(&cell))
            .unwrap();
        assert_eq!(all, shown, "nothing of the border is cut off");
    }
}
