//! The editor as it appears in a window: one text with one caret, drawn by
//! its own element.
//!
//! The document and every edit live in [`Page`]. This holds what a window
//! adds to it: focus, the last frame's geometry, scrolling, and whichever
//! menu or small box is open.

mod chrome;
mod comment_box;
mod frame;
mod input;
mod layout;
mod link_box;
mod menu;
mod paint;
mod pointer;
mod scroll;
mod toolbar;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::base::Scrollbar;
use gpui_kit::component::input as text_input;
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::{
    AnyElement, App, Bounds, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable, Global,
    InteractiveElement, IntoElement, ParentElement, Pixels, Render, SharedString, Styled,
    Subscription, Task, TestSupportExt, Window, div, px,
};

use self::chrome::Picture;
use self::comment_box::CommentBox;
use self::frame::{Frame, Laid};
use self::link_box::LinkBox;
use self::menu::{Menu, MenuKind};
use self::pointer::Drag;
use self::scroll::PageScroll;
use self::toolbar::ToolbarMenu;
pub(super) use self::toolbar::TYPES;
use super::actions::{self, ApplyColor, TurnInto};
use super::block::{BlockAttrs, BlockContent, BlockId, types};
use super::history::{History, Step};
use super::mark::MarkKind;
use super::page::{Clip, Nest, Page, Position, Selection, Unit};
use crate::video::VideoView;

/// How long the caret is shown, and then hidden.
const BLINK: Duration = Duration::from_millis(530);

/// Popovers lie over the scrollbar and over each other in the order opened.
pub(super) const OVERLAY_PRIORITY: usize = 1;

/// The document's text or formatting changed.
pub struct DocumentChanged;

/// A heading, as the workspace lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineItem {
    pub id: BlockId,
    pub level: u8,
    pub text: String,
}

#[derive(Clone, Copy, Debug)]
enum Reveal {
    /// Scrolls just enough to have the caret in view.
    Caret,
    /// Puts a block at the top.
    Top(BlockId),
}

struct Composed {
    text: SharedString,
    /// What the input method has selected in it, in bytes. The caret is at
    /// the end of that.
    selected: Range<usize>,
}

/// The last thing copied, with its formatting: tabs can paste each other's.
struct Copied(Clip);

impl Global for Copied {}

pub struct RifflyEditor {
    pub(super) page: Page,
    history: History,
    pub(super) focus: FocusHandle,

    frame: Frame,
    laid: HashMap<BlockId, Laid>,
    /// How many times a block has been laid out, see [`Self::layouts`].
    layouts: usize,
    /// Pictures are as tall as they turn out once loaded.
    object_heights: HashMap<BlockId, Pixels>,
    /// How far each wide table is scrolled sideways.
    table_x: HashMap<BlockId, Pixels>,
    videos: HashMap<BlockId, (SharedString, Entity<VideoView>)>,
    /// The pictures built for this frame, until they are placed.
    objects: HashMap<BlockId, (AnyElement, Pixels)>,
    pictures: HashMap<SharedString, Picture>,
    /// Where the input method was last told the caret is.
    ime_at: Option<Bounds<Pixels>>,
    scroll: PageScroll,
    reveal: Option<Reveal>,

    /// At a soft wrap one offset is two places: the end of the upper row
    /// when this is set, else the start of the lower.
    upstream: bool,
    /// The x the caret keeps to while it moves up and down.
    goal_x: Option<Pixels>,
    composed: Option<Composed>,
    caret_shown: bool,
    blink: Option<Task<()>>,

    drag: Option<Drag>,
    hovered: Option<BlockId>,

    menu: Option<Menu>,
    link_box: Option<LinkBox>,
    comment_box: Option<CommentBox>,
    toolbar_menu: Option<ToolbarMenu>,
    /// The open popup menu, and the box of the page it hangs from.
    pub(super) context_menu: Option<(Bounds<Pixels>, Entity<PopupMenu>)>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DocumentChanged> for RifflyEditor {}

impl Focusable for RifflyEditor {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl RifflyEditor {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_content(Vec::new(), window, cx)
    }

    pub fn with_content(content: Vec<BlockContent>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let subscriptions = vec![
            cx.on_focus(&focus, window, |this, _, cx| this.start_blinking(cx)),
            cx.on_blur(&focus, window, |this, _, cx| {
                this.blink = None;
                cx.notify();
            }),
        ];
        Self {
            page: Page::new(content),
            history: History::default(),
            focus,
            frame: Frame::default(),
            laid: HashMap::new(),
            layouts: 0,
            object_heights: HashMap::new(),
            table_x: HashMap::new(),
            videos: HashMap::new(),
            scroll: PageScroll::default(),
            reveal: None,
            upstream: false,
            goal_x: None,
            composed: None,
            caret_shown: true,
            blink: None,
            drag: None,
            hovered: None,
            menu: None,
            objects: HashMap::new(),
            pictures: HashMap::new(),
            ime_at: None,
            link_box: None,
            comment_box: None,
            toolbar_menu: None,
            context_menu: None,
            _subscriptions: subscriptions,
        }
    }

    // ---- what the rest of the app asks -----------------------------------

    pub fn page(&self) -> &Page {
        &self.page
    }

    pub fn focus_document(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn block_count(&self) -> usize {
        self.page.len()
    }

    pub fn block_is_empty_paragraph(&self, ix: usize) -> bool {
        self.page.blocks().get(ix).is_some_and(|block| block.is_empty_paragraph())
    }

    pub fn block_id_at(&self, ix: usize) -> Option<BlockId> {
        self.page.blocks().get(ix).map(|block| block.id)
    }

    pub fn outline(&self) -> Vec<OutlineItem> {
        self.page
            .blocks()
            .iter()
            .filter(|block| block.is(types::HEADING))
            .map(|block| OutlineItem {
                id: block.id,
                level: block.attrs.level,
                text: block.text.to_string(),
            })
            .collect()
    }

    pub fn current_heading(&self) -> Option<BlockId> {
        self.page.current_heading()
    }

    /// Puts the caret in a block and the block at the top of the window.
    pub fn reveal_block(&mut self, id: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.page.index_of(id) else { return };
        self.close_popovers(cx);
        self.page.place_caret(self.page.text_start(ix));
        self.moved(cx);
        self.reveal = Some(Reveal::Top(id));
        self.focus_document(window, cx);
    }

    pub fn select_text_in_block(
        &mut self,
        ix: usize,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select(Position::new(ix, range.start), Position::new(ix, range.end), window, cx);
    }

    /// Selects from one place to another, which gets the caret.
    pub fn select(
        &mut self,
        anchor: Position,
        head: Position,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.page.select(Selection { anchor, head });
        self.moved(cx);
        self.focus_document(window, cx);
    }

    /// Puts text at the caret, as an edit of its own.
    pub fn insert_content(&mut self, text: &str, _window: &mut Window, cx: &mut Context<Self>) {
        self.edit(Step::Whole, cx, |page| page.insert_text(text));
    }

    pub fn insert_block(
        &mut self,
        ix: usize,
        content: BlockContent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> BlockId {
        self.edit(Step::Whole, cx, |page| page.insert_at(ix, content))
    }

    pub fn remove_block(&mut self, id: BlockId, cx: &mut Context<Self>) {
        if let Some(ix) = self.page.index_of(id) {
            self.edit(Step::Whole, cx, |page| page.remove_at(ix));
        }
    }

    pub fn focus_last_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.page.place_caret(self.page.text_end(self.page.last_shown()));
        self.moved(cx);
        self.focus_document(window, cx);
    }

    /// Where a place is in the window, for whatever was on screen in the
    /// last frame.
    pub fn caret_at(&self, at: Position) -> Option<Bounds<Pixels>> {
        self.caret_bounds(at, false)
    }

    /// Where the caret itself is.
    pub fn caret(&self) -> Option<Bounds<Pixels>> {
        self.caret_bounds(self.page.head(), self.upstream)
    }

    /// The box of a block in the window.
    pub fn block_bounds(&self, ix: usize) -> Option<Bounds<Pixels>> {
        self.slot_of(ix).map(|slot| self.block_box(slot))
    }

    /// How far down the page is scrolled.
    pub fn scrolled(&self) -> Pixels {
        self.scroll.y()
    }

    /// What an input method is composing at the caret.
    pub fn composed_text(&self) -> Option<SharedString> {
        self.composed.as_ref().map(|composed| composed.text.clone())
    }

    // ---- changing the page -----------------------------------------------

    /// Runs an edit, and if it changed anything makes it an undo step and
    /// tells everybody.
    fn edit<R>(&mut self, step: Step, cx: &mut Context<Self>, change: impl FnOnce(&mut Page) -> R) -> R {
        let before = self.page.clone();
        let result = change(&mut self.page);
        if self.changed_since(&before) {
            self.history.record(before, step, Instant::now());
            self.after_change(cx);
        } else {
            self.moved(cx);
        }
        result
    }

    fn changed_since(&self, before: &Page) -> bool {
        let (old, new) = (before.blocks(), self.page.blocks());
        old.len() != new.len() || old.iter().zip(new).any(|(old, new)| !Arc::ptr_eq(old, new))
    }

    fn after_change(&mut self, cx: &mut Context<Self>) {
        self.composed = None;
        self.goal_x = None;
        self.upstream = false;
        self.toolbar_menu = None;
        self.reveal = Some(Reveal::Caret);
        self.start_blinking(cx);
        self.follow_menu();
        cx.emit(DocumentChanged);
        cx.notify();
    }

    /// The caret or the selection moved without an edit.
    fn moved(&mut self, cx: &mut Context<Self>) {
        self.history.pause();
        self.goal_x = None;
        self.upstream = false;
        if self.page.has_selection() {
            self.composed = None;
        }
        self.toolbar_menu = None;
        self.reveal = Some(Reveal::Caret);
        self.start_blinking(cx);
        self.follow_menu();
        cx.notify();
    }

    /// Text typed at the caret, which may complete a shortcut.
    fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.edit(Step::Typing, cx, |page| page.insert_text(text));
        let before = self.page.clone();
        // A step of its own, so undo gives back what was typed.
        if self.menu.is_none() && self.page.apply_shortcut() {
            self.history.record(before, Step::Whole, Instant::now());
            self.after_change(cx);
        }
    }

    fn close_popovers(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.link_box = None;
        self.toolbar_menu = None;
        self.context_menu = None;
        self.close_comment_box(cx);
        cx.notify();
    }

    fn start_blinking(&mut self, cx: &mut Context<Self>) {
        self.caret_shown = true;
        self.blink = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK).await;
                let still_here = this.update(cx, |this, cx| {
                    this.caret_shown = !this.caret_shown;
                    cx.notify();
                });
                if still_here.is_err() {
                    break;
                }
            }
        }));
    }

    // ---- moving the caret ------------------------------------------------

    fn step_caret(&mut self, unit: Unit, forward: bool, extend: bool, cx: &mut Context<Self>) {
        self.page.move_by(unit, forward, extend);
        self.moved(cx);
    }

    fn go_to(&mut self, at: Position, extend: bool, cx: &mut Context<Self>) {
        self.page.move_head(at, extend);
        self.moved(cx);
    }

    /// Home and End, on the row the caret is in.
    fn row_edge(&mut self, end: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        let head = self.page.head();
        self.lay(head.block, window, cx);
        let Some((text, _)) = self.text_of(head) else { return };
        let row = text.row_of(head.offset, self.upstream);
        let range = text.row_range(row);
        let wrapped = text.row_is_wrapped(row);
        let offset = if end { range.end } else { range.start };
        self.go_to(Position { offset, ..head }, extend, cx);
        self.upstream = end && wrapped;
    }

    /// Up and Down, one row on screen at a time.
    fn vertical(&mut self, down: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Without Shift a selection is left from the edge on that side.
        let (start, end) = self.page.ordered();
        let from = if extend || !self.page.has_selection() {
            self.page.head()
        } else if down {
            end
        } else {
            start
        };
        self.lay(from.block, window, cx);
        let caret = self.caret_bounds(from, self.upstream && from == self.page.head());
        let x = self.goal_x.or(caret.map(|caret| caret.left())).unwrap_or(self.frame.left);

        let mut target = None;
        if let Some((text, corner)) = self.text_of(from) {
            let row = text.row_of(from.offset, self.upstream && from == self.page.head());
            let next = if down { Some(row + 1) } else { row.checked_sub(1) };
            if let Some(next) = next.filter(|next| *next < text.rows()) {
                let (offset, upstream) = text.offset_in_row(next, x - corner.x);
                target = Some((Position { offset, ..from }, upstream));
            }
        }
        // Out of a cell: the one above or below it, before leaving the table.
        if target.is_none()
            && let Some((row, column)) = from.cell
        {
            let rows = self.page.blocks()[from.block].rows.len();
            let next = if down { Some(row + 1) } else { row.checked_sub(1) };
            target = next.filter(|row| *row < rows).map(|row| {
                let at = Position::in_cell(from.block, (row, column), 0);
                self.at_edge_row(at, down, x)
            });
        }
        if target.is_none() {
            let next = if down { self.page.next_shown(from.block) } else { self.page.previous_shown(from.block) };
            match next {
                Some(next) => {
                    self.lay(next, window, cx);
                    let mut at = self.page.enter(next, down, extend);
                    if at.cell.is_some()
                        && let Some(slot) = self.slot_of(next).copied()
                    {
                        let row = if down { 0 } else { self.page.blocks()[next].rows.len() - 1 };
                        let point = gpui_kit::point(x, self.frame.bounds.top());
                        let column = self.cell_at(&slot, point).map_or(0, |cell| cell.1);
                        at = Position::in_cell(next, (row, column), 0);
                    }
                    target = Some(self.at_edge_row(at, down, x));
                }
                None if down && !extend => {
                    self.edit(Step::Whole, cx, |page| page.add_last_paragraph());
                    return;
                }
                None => {
                    let edge = if down { self.page.page_end(extend) } else { self.page.page_start(extend) };
                    target = Some((edge, false));
                }
            }
        }
        if let Some((at, upstream)) = target {
            self.page.move_head(at, extend);
            self.moved(cx);
            self.goal_x = Some(x);
            self.upstream = upstream;
        }
    }

    /// The place at an x in the first or last row of a text.
    fn at_edge_row(&self, at: Position, first: bool, x: Pixels) -> (Position, bool) {
        let Some((text, corner)) = self.text_of(at) else { return (at, false) };
        let row = if first { 0 } else { text.rows() - 1 };
        let (offset, upstream) = text.offset_in_row(row, x - corner.x);
        (Position { offset, ..at }, upstream)
    }

    fn page_by(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.frame.bounds.size.height * 0.85;
        let Some(caret) = self.caret() else { return };
        let x = self.goal_x.unwrap_or(caret.left());
        let y = caret.center().y + if down { view } else { -view };
        let Some(slot) = self.slot_at(y) else { return };
        self.lay(slot.ix, window, cx);
        let Some((at, upstream)) = self.position_at_point(gpui_kit::point(x, y)) else { return };
        self.scroll.set_y(self.scroll.y() + if down { view } else { -view });
        self.go_to(at, false, cx);
        self.goal_x = Some(x);
        self.upstream = upstream;
    }

    // ---- the clipboard ---------------------------------------------------

    fn copy(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(clip) = self.page.copy() else { return false };
        cx.write_to_clipboard(ClipboardItem::new_string(clip.text.clone()));
        cx.set_global(Copied(clip));
        true
    }

    fn cut(&mut self, cx: &mut Context<Self>) {
        if self.copy(cx) {
            self.edit(Step::Whole, cx, |page| page.delete_selection());
        }
    }

    fn copy_paragraphs(&mut self, cx: &mut Context<Self>) {
        let clip = self.page.copy_paragraphs();
        cx.write_to_clipboard(ClipboardItem::new_string(clip.text.clone()));
        cx.set_global(Copied(clip));
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return };
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let clip = cx.try_global::<Copied>().map(|copied| copied.0.clone());
        // Only if nothing else has been copied since, here or elsewhere.
        let clip = clip.filter(|clip| clip.text.replace("\r\n", "\n") == text);
        self.edit(Step::Whole, cx, |page| page.paste(&text, clip.as_ref()));
    }

    // ---- keys ------------------------------------------------------------

    fn travel(&mut self, back: bool, cx: &mut Context<Self>) {
        self.close_popovers(cx);
        let went =
            if back { self.history.undo(&mut self.page) } else { self.history.redo(&mut self.page) };
        if went {
            self.after_change(cx);
        }
    }

    fn escape(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() || self.toolbar_menu.take().is_some() {
            cx.notify();
            return;
        }
        self.page.escape();
        self.moved(cx);
    }

    fn erase(&mut self, unit: Unit, forward: bool, cx: &mut Context<Self>) {
        let step = if self.page.has_selection() { Step::Whole } else { Step::Erasing };
        self.edit(step, cx, |page| page.delete(unit, forward));
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.choose_from_menu(window, cx) {
            self.edit(Step::Whole, cx, |page| page.split());
        }
    }

    fn tab(&mut self, deeper: bool, cx: &mut Context<Self>) {
        if self.step_menu(deeper, cx) {
            return;
        }
        self.edit(Step::Whole, cx, |page| {
            if page.cell().is_some() {
                page.tab_cell(deeper);
            } else {
                page.nest(if deeper { Nest::Deeper } else { Nest::Out });
            }
        });
    }

    fn flip(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.edit(Step::Whole, cx, |page| page.flip(ix));
    }

    /// Switches a mark. With only a caret nothing changes yet, but the next
    /// character has it.
    fn toggle_mark(&mut self, kind: MarkKind, cx: &mut Context<Self>) {
        self.edit_keeping_toolbar(cx, |page| {
            page.toggle_mark(kind);
        });
    }

    fn edit_keeping_toolbar(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Page)) {
        let menu = self.toolbar_menu;
        self.edit(Step::Whole, cx, change);
        self.toolbar_menu = menu;
    }

    fn set_type(&mut self, ty: &'static str, level: u8, cx: &mut Context<Self>) {
        self.edit(Step::Whole, cx, |page| page.set_type(ty, level));
    }

    fn insert_object(&mut self, content: BlockContent, cx: &mut Context<Self>) -> usize {
        self.edit(Step::Whole, cx, |page| page.insert_object(content))
    }

    fn in_table(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Page, usize, (usize, usize))) {
        if let Some((ix, cell)) = self.page.cell() {
            self.edit(Step::Whole, cx, |page| change(page, ix, cell));
        }
    }
}

/// Hangs the keyboard actions on the editor's element. They act on the
/// document's caret, so they are passed on while a small box has the focus.
macro_rules! keys {
    ($element:ident, $cx:ident, { $($action:path => $run:expr,)* }) => {
        $(let $element = $element.on_action($cx.listener(|this: &mut Self, _: &$action, window, cx| {
            if !this.focus.is_focused(window) {
                cx.propagate();
                return;
            }
            let run: fn(&mut Self, &mut Window, &mut Context<Self>) = $run;
            run(this, window, cx);
        }));)*
    };
}

impl Render for RifflyEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div()
            .id("riffly-editor")
            .test_support()
            .key_context(actions::CONTEXT)
            .track_focus(&self.focus);
        keys!(page, cx, {
            actions::ToggleBold => |this, _, cx| this.toggle_mark(MarkKind::Bold, cx),
            actions::ToggleItalic => |this, _, cx| this.toggle_mark(MarkKind::Italic, cx),
            actions::ToggleUnderline => |this, _, cx| this.toggle_mark(MarkKind::Underline, cx),
            actions::ToggleStrike => |this, _, cx| this.toggle_mark(MarkKind::Strike, cx),
            actions::ToggleCode => |this, _, cx| this.toggle_mark(MarkKind::Code, cx),
            actions::ToggleHighlight => |this, _, cx| this.toggle_mark(MarkKind::Highlight(None), cx),
            actions::ToggleSuperscript => |this, _, cx| this.toggle_mark(MarkKind::Superscript, cx),
            actions::ToggleSubscript => |this, _, cx| this.toggle_mark(MarkKind::Subscript, cx),
            actions::ClearMarks => |this, _, cx| {
                this.edit(Step::Whole, cx, |page| page.clear_marks());
            },
            actions::EditLink => |this, window, cx| this.open_link_box(window, cx),
            actions::OpenCommandMenu => |this, _, cx| this.open_menu(MenuKind::Command, cx),
            actions::OpenEmojiMenu => |this, _, cx| this.open_menu(MenuKind::Emoji, cx),
            actions::OpenMentionMenu => |this, _, cx| this.open_menu(MenuKind::Mention, cx),
            actions::InsertImage => |this, _, cx| {
                this.insert_object(BlockContent::new(types::IMAGE, ""), cx);
            },
            actions::InsertRule => |this, _, cx| {
                this.insert_object(BlockContent::new(types::HORIZONTAL_RULE, ""), cx);
            },
            actions::SetParagraph => |this, _, cx| this.set_type(types::PARAGRAPH, 0, cx),
            actions::SetHeading1 => |this, _, cx| this.set_type(types::HEADING, 1, cx),
            actions::SetHeading2 => |this, _, cx| this.set_type(types::HEADING, 2, cx),
            actions::SetHeading3 => |this, _, cx| this.set_type(types::HEADING, 3, cx),
            actions::ToggleBulletList => |this, _, cx| this.set_type(types::BULLET_LIST, 0, cx),
            actions::ToggleOrderedList => |this, _, cx| this.set_type(types::ORDERED_LIST, 0, cx),
            actions::ToggleTaskList => |this, _, cx| this.set_type(types::TASK_LIST, 0, cx),
            actions::ToggleBlockquote => |this, _, cx| this.set_type(types::BLOCKQUOTE, 0, cx),
            actions::ToggleCodeBlock => |this, _, cx| this.set_type(types::CODE_BLOCK, 0, cx),
            actions::DuplicateParagraph => |this, _, cx| this.edit(Step::Whole, cx, Page::duplicate),
            actions::DeleteParagraph => |this, _, cx| {
                this.edit(Step::Whole, cx, Page::delete_paragraphs);
            },
            actions::MoveParagraphUp => |this, _, cx| {
                this.edit(Step::Whole, cx, |page| page.move_paragraphs(false));
            },
            actions::MoveParagraphDown => |this, _, cx| {
                this.edit(Step::Whole, cx, |page| page.move_paragraphs(true));
            },
            actions::CopyParagraph => |this, _, cx| this.copy_paragraphs(cx),
            actions::Enter => |this, window, cx| this.enter(window, cx),
            actions::LineBreak => |this, _, cx| {
                this.edit(Step::Whole, cx, |page| page.insert_text("\n"));
            },
            actions::Flip => |this, _, cx| this.flip(this.page.head().block, cx),
            actions::Nest => |this, _, cx| this.tab(true, cx),
            actions::Lift => |this, _, cx| this.tab(false, cx),
            actions::InsertRowAbove => |this, _, cx| {
                this.in_table(cx, |page, ix, cell| page.insert_row(ix, cell.0));
            },
            actions::InsertRowBelow => |this, _, cx| {
                this.in_table(cx, |page, ix, cell| page.insert_row(ix, cell.0 + 1));
            },
            actions::InsertColumnLeft => |this, _, cx| {
                this.in_table(cx, |page, ix, cell| page.insert_column(ix, cell.1));
            },
            actions::InsertColumnRight => |this, _, cx| {
                this.in_table(cx, |page, ix, cell| page.insert_column(ix, cell.1 + 1));
            },
            actions::DeleteRow => |this, _, cx| {
                this.in_table(cx, |page, ix, cell| {
                    page.delete_row(ix, cell.0);
                });
            },
            actions::DeleteColumn => |this, _, cx| {
                this.in_table(cx, |page, ix, cell| {
                    page.delete_column(ix, cell.1);
                });
            },
            actions::MoveLeft => |this, _, cx| this.step_caret(Unit::Grapheme, false, false, cx),
            actions::MoveRight => |this, _, cx| this.step_caret(Unit::Grapheme, true, false, cx),
            actions::SelectLeft => |this, _, cx| this.step_caret(Unit::Grapheme, false, true, cx),
            actions::SelectRight => |this, _, cx| this.step_caret(Unit::Grapheme, true, true, cx),
            actions::MoveWordLeft => |this, _, cx| this.step_caret(Unit::Word, false, false, cx),
            actions::MoveWordRight => |this, _, cx| this.step_caret(Unit::Word, true, false, cx),
            actions::SelectWordLeft => |this, _, cx| this.step_caret(Unit::Word, false, true, cx),
            actions::SelectWordRight => |this, _, cx| this.step_caret(Unit::Word, true, true, cx),
            actions::MoveUp => |this, window, cx| {
                if !this.step_menu(false, cx) {
                    this.vertical(false, false, window, cx);
                }
            },
            actions::MoveDown => |this, window, cx| {
                if !this.step_menu(true, cx) {
                    this.vertical(true, false, window, cx);
                }
            },
            actions::SelectUp => |this, window, cx| this.vertical(false, true, window, cx),
            actions::SelectDown => |this, window, cx| this.vertical(true, true, window, cx),
            actions::MoveRowStart => |this, window, cx| this.row_edge(false, false, window, cx),
            actions::MoveRowEnd => |this, window, cx| this.row_edge(true, false, window, cx),
            actions::SelectRowStart => |this, window, cx| this.row_edge(false, true, window, cx),
            actions::SelectRowEnd => |this, window, cx| this.row_edge(true, true, window, cx),
            actions::MovePageStart => |this, _, cx| this.go_to(this.page.page_start(false), false, cx),
            actions::MovePageEnd => |this, _, cx| this.go_to(this.page.page_end(false), false, cx),
            actions::SelectPageStart => |this, _, cx| this.go_to(this.page.page_start(true), true, cx),
            actions::SelectPageEnd => |this, _, cx| this.go_to(this.page.page_end(true), true, cx),
            actions::PageUp => |this, window, cx| this.page_by(false, window, cx),
            actions::PageDown => |this, window, cx| this.page_by(true, window, cx),
            actions::SelectAll => |this, _, cx| {
                this.page.select_all();
                this.moved(cx);
                // The caret is at the end, which is no reason to go there.
                this.reveal = None;
            },
            actions::Backspace => |this, _, cx| this.erase(Unit::Grapheme, false, cx),
            actions::Delete => |this, _, cx| this.erase(Unit::Grapheme, true, cx),
            actions::DeleteWordLeft => |this, _, cx| this.erase(Unit::Word, false, cx),
            actions::DeleteWordRight => |this, _, cx| this.erase(Unit::Word, true, cx),
            actions::Undo => |this, _, cx| this.travel(true, cx),
            actions::Redo => |this, _, cx| this.travel(false, cx),
            actions::Escape => |this, _, cx| this.escape(cx),
            text_input::Copy => |this, _, cx| {
                this.copy(cx);
            },
            text_input::Cut => |this, _, cx| this.cut(cx),
            text_input::Paste => |this, _, cx| this.paste(cx),
        });
        // Colours and types carry a value, and comments work from their box as well.
        let page = page
            .on_action(cx.listener(|this, color: &ApplyColor, _, cx| this.apply_color(color, cx)))
            .on_action(cx.listener(|this, to: &TurnInto, _, cx| {
                // Choosing what it already is changes nothing.
                if !this.page.is_type(to.ty, to.level) {
                    this.set_type(to.ty, to.level, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &actions::AddComment, window, cx| {
                this.add_comment(window, cx)
            }))
            .on_action(cx.listener(|this, _: &actions::CommentAtCaret, window, cx| {
                this.open_comment_at_caret(window, cx)
            }))
            .on_action(cx.listener(|this, _: &actions::NextComment, window, cx| {
                this.go_to_comment(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &actions::PreviousComment, window, cx| {
                this.go_to_comment(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &actions::ResolveComment, window, cx| {
                this.finish_comment(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &actions::DeleteComment, window, cx| {
                this.finish_comment(true, window, cx)
            }));
        self.keep_videos();
        page.relative()
            .size_full()
            .overflow_hidden()
            .child(paint::EditorElement::new(cx.entity()))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .bottom_0()
                    .w(px(12.))
                    .child(Scrollbar::vertical(&self.scroll).id("page-scrollbar")),
            )
    }
}

impl RifflyEditor {
    fn apply_color(&mut self, color: &ApplyColor, cx: &mut Context<Self>) {
        let kind = match color {
            ApplyColor::Text(color) => MarkKind::TextColor(*color),
            ApplyColor::Highlight(color) => MarkKind::Highlight(Some(*color)),
        };
        self.toggle_mark(kind, cx);
    }

    fn set_attrs(&mut self, id: BlockId, cx: &mut Context<Self>, change: impl FnOnce(&mut BlockAttrs)) {
        if let Some(ix) = self.page.index_of(id) {
            self.edit(Step::Whole, cx, |page| page.set_attrs(ix, change));
        }
    }
}
