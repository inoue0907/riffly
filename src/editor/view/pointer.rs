//! The mouse on the page: placing the caret, selecting, scrolling, and which
//! block's controls show.

use gpui_kit::{
    App, Context, CursorStyle, DispatchPhase, Entity, Hitbox, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollWheelEvent, Window, px,
};

use super::super::history::Step;
use super::super::mark::ThreadId;
use super::super::page::Position;
use super::super::theme::ActiveEditorTheme as _;
use super::RifflyEditor;
use super::frame::Slot;

/// The left button is down and what it covers is being selected.
pub(super) struct Drag {
    at: Point<Pixels>,
    /// The comment pressed on, which opens if this turns out to be a click.
    thread: Option<ThreadId>,
    /// A frame is already due that scrolls towards the pointer.
    scrolling: bool,
}

pub(super) fn listen(
    editor: &Entity<RifflyEditor>,
    hitbox: &Hitbox,
    window: &mut Window,
    _: &mut App,
) {
    window.set_cursor_style(CursorStyle::IBeam, hitbox);

    window.on_mouse_event({
        let (editor, hitbox) = (editor.clone(), hitbox.clone());
        move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                return;
            }
            editor.update(cx, |editor, cx| match event.button {
                MouseButton::Left => editor.press(event, window, cx),
                MouseButton::Right => editor.on_page_right_mouse_down(event, window, cx),
                _ => {}
            });
        }
    });
    // A drag goes on outside the page and over whatever lies on it, so
    // neither of these asks where the pointer is.
    window.on_mouse_event({
        let (editor, hitbox) = (editor.clone(), hitbox.clone());
        move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let over = hitbox.bounds.contains(&event.position);
            editor.update(cx, |editor, cx| {
                if editor.drag.is_some() {
                    if event.pressed_button == Some(MouseButton::Left) {
                        editor.drag_to(event.position, window, cx);
                    } else {
                        // Released where the window could not see it.
                        editor.release(window, cx);
                    }
                }
                editor.hover(event.position, over, cx);
            });
        }
    });
    window.on_mouse_event({
        let editor = editor.clone();
        move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                editor.update(cx, |editor, cx| editor.release(window, cx));
            }
        }
    });
    window.on_mouse_event({
        let (editor, hitbox) = (editor.clone(), hitbox.clone());
        move |event: &ScrollWheelEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window) {
                editor.update(cx, |editor, cx| editor.wheel(event, window, cx));
            }
        }
    });
}

impl RifflyEditor {
    /// Put the caret where the pointer is, unless it is over the selection.
    pub(in crate::editor) fn aim_at(&mut self, point: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.close_popovers(cx);
        if let Some(slot) = self.slot_at(point.y)
            && self.selected_boxes(slot.ix).iter().any(|part| part.contains(&point))
        {
            return;
        }
        if let Some((at, upstream)) = self.position_at_point(point) {
            self.page.place_caret(at);
            self.moved(cx);
            self.upstream = upstream;
            self.reveal = None;
        }
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The page takes the focus itself, whatever is around it.
        window.prevent_default();
        window.focus(&self.focus, cx);
        self.close_popovers(cx);

        let below = self
            .frame
            .slots
            .last()
            .is_none_or(|slot| event.position.y > self.block_box(slot).bottom());
        if below && !event.modifiers.shift && event.click_count == 1 {
            self.edit(Step::Whole, cx, |page| page.add_last_paragraph());
            self.drag = None;
            return;
        }
        let Some((at, upstream)) = self.position_at_point(event.position) else {
            return;
        };
        let thread = self.thread_under(event.position, at);
        match event.click_count {
            2 => self.page.select_word(at),
            3.. => self.page.select_paragraph(at),
            _ => self.page.move_head(at, event.modifiers.shift),
        }
        self.moved(cx);
        // A click aims at what is already in view.
        self.reveal = None;
        self.upstream = upstream && event.click_count == 1;
        self.drag = Some(Drag { at: event.position, thread, scrolling: false });
    }

    /// The comment whose text is really under the pointer, not just nearest.
    fn thread_under(&self, point: Point<Pixels>, at: Position) -> Option<ThreadId> {
        let id = self.page.thread_at(at)?;
        let (_, range) = self.page.thread_place(id)?;
        let (layout, corner) = self.text_of(at)?;
        let inside = layout
            .boxes(&range, false)
            .iter()
            .any(|part| part.contains(&(point - corner)));
        inside.then_some(id)
    }

    fn drag_to(&mut self, point: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        drag.at = point;
        self.extend_to(point, cx);
        self.scroll_towards_drag(window, cx);
    }

    fn extend_to(&mut self, point: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((at, upstream)) = self.position_at_point(point) else {
            return;
        };
        if at != self.page.head() {
            self.page.move_head(at, true);
            self.moved(cx);
            self.reveal = None;
            self.upstream = upstream;
        }
    }

    /// Held past the top or bottom, the page keeps scrolling: faster the
    /// further out the pointer is.
    fn scroll_towards_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.frame.bounds;
        let Some(drag) = &mut self.drag else {
            return;
        };
        let past = if drag.at.y < view.top() {
            drag.at.y - view.top()
        } else if drag.at.y > view.bottom() {
            drag.at.y - view.bottom()
        } else {
            return;
        };
        if std::mem::replace(&mut drag.scrolling, true) {
            return;
        }
        cx.on_next_frame(window, move |this, window, cx| {
            let Some(drag) = &mut this.drag else {
                return;
            };
            drag.scrolling = false;
            let at = drag.at;
            let before = this.scroll.y();
            this.scroll.set_y(before + (past * 0.25).clamp(px(-40.), px(40.)));
            this.extend_to(at, cx);
            if this.scroll.y() != before {
                cx.notify();
                this.scroll_towards_drag(window, cx);
            }
        });
    }

    fn release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        if let Some(thread) = drag.thread
            && !self.page.has_selection()
        {
            self.open_thread(thread, window, cx);
        }
        // The toolbar waited for the button to come up.
        cx.notify();
    }

    fn hover(&mut self, point: Point<Pixels>, over: bool, cx: &mut Context<Self>) {
        let reach = cx.editor_theme().rems(1.25);
        let near = |this: &Self, slot: &Slot| this.block_box(slot).dilate(reach).contains(&point);
        // The controls stand around their block, so leaving takes going past
        // them even where the next block is nearer.
        let kept = self
            .hovered
            .and_then(|id| self.frame.slots.iter().find(|slot| slot.id == id))
            .is_some_and(|slot| over && near(self, slot) && self.has_controls(slot.ix));
        if kept {
            return;
        }
        let found = self
            .slot_at(point.y)
            .filter(|slot| over && near(self, slot) && self.has_controls(slot.ix))
            .map(|slot| slot.id);
        if self.hovered != found {
            self.hovered = found;
            cx.notify();
        }
    }

    fn wheel(&mut self, event: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<Self>) {
        let line = cx.editor_theme().rems(1.6);
        let mut delta = event.delta.pixel_delta(line);
        if event.modifiers.shift && delta.x == px(0.) {
            delta = gpui_kit::point(delta.y, px(0.));
        }
        if delta.x.abs() > delta.y.abs() {
            let table = self.slot_at(event.position.y).map(|slot| slot.ix);
            if table.is_some_and(|ix| self.scroll_table(ix, -delta.x)) {
                cx.notify();
            }
            return;
        }
        let before = self.scroll.y();
        self.scroll.set_y(before - delta.y);
        if self.scroll.y() != before {
            self.reveal = None;
            window.invalidate_character_coordinates();
            cx.notify();
        }
    }
}
