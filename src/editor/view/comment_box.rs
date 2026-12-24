//! Comments: the box that shows a thread, and the commands on threads.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{self, Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Subscription,
    TestSupportExt as _, Window, div,
};
use std::time::Instant;

use super::super::actions::BOX_CONTEXT;
use super::super::history::Step;
use super::super::mark::ThreadId;
use super::super::page::{Page, Selection};
use super::super::theme::ActiveEditorTheme as _;
use super::super::ui::popover_surface;
use super::paint::{Place, Popover};
use super::{DocumentChanged, Reveal, RifflyEditor};

const QUOTE_CHARS: usize = 80;

pub(super) struct CommentBox {
    thread: ThreadId,
    input: Entity<InputState>,
    /// The page as it was before a thread that has no message yet. Its first
    /// message makes the thread a step in the history.
    draft: Option<Page>,
    /// What was selected when the thread was started.
    selection: Option<Selection>,
    _pressed_enter: Subscription,
}

impl RifflyEditor {
    /// Comments on the selection, or opens the comment the caret is in.
    pub fn add_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.page.has_selection() {
            self.open_comment_at_caret(window, cx);
            return;
        }
        self.close_popovers(cx);
        let before = self.page.clone();
        let Some(thread) = self.page.start_thread() else {
            return;
        };
        let selection = before.selection();
        self.open_thread(thread, window, cx);
        if let Some(comment_box) = &mut self.comment_box {
            comment_box.selection = Some(selection);
            comment_box.draft = Some(before);
        }
    }

    pub(super) fn open_comment_at_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(thread) = self.page.thread_at(self.page.head()) {
            self.open_thread(thread, window, cx);
        }
    }

    pub(super) fn open_thread(
        &mut self,
        thread: ThreadId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_popovers(cx);
        let Some(shown) = self.page.thread(thread) else {
            return;
        };
        let hint = if shown.messages.is_empty() { "Add a comment…" } else { "Reply…" };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let pressed = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.post_comment(window, cx);
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.comment_box = Some(CommentBox {
            thread,
            input,
            draft: None,
            selection: None,
            _pressed_enter: pressed,
        });
        cx.notify();
    }

    fn post_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(comment_box) = &mut self.comment_box else {
            return;
        };
        let message = comment_box.input.read(cx).value().trim().to_string();
        if message.is_empty() {
            return;
        }
        let before = comment_box.draft.take().unwrap_or_else(|| self.page.clone());
        self.page.post(comment_box.thread, message);
        self.history.record(before, Step::Whole, Instant::now());
        comment_box.input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.set_placeholder("Reply…", window, cx);
        });
        cx.emit(DocumentChanged);
        cx.notify();
    }

    /// Closes the box. A thread nobody wrote in goes with it.
    pub(super) fn close_comment_box(&mut self, cx: &mut Context<Self>) {
        let Some(comment_box) = self.comment_box.take() else {
            return;
        };
        if comment_box.draft.is_some() {
            self.page.delete_thread(comment_box.thread);
            if let Some(selection) = comment_box.selection {
                self.page.select(selection);
            }
        }
        cx.notify();
    }

    /// Resolves or deletes the thread in the box, else the one at the caret.
    pub(super) fn finish_comment(
        &mut self,
        delete: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.comment_box.as_ref().map(|open| (open.thread, open.draft.is_some()));
        let thread = match open {
            Some((_, true)) => {
                // Nothing was said yet: there is a draft to drop, no thread.
                if delete {
                    self.close_comment_box(cx);
                    window.focus(&self.focus, cx);
                }
                return;
            }
            Some((thread, false)) => thread,
            None => match self.page.thread_at(self.page.head()) {
                Some(thread) => thread,
                None => return,
            },
        };
        self.comment_box = None;
        self.edit(Step::Whole, cx, |page| {
            if delete {
                page.delete_thread(thread)
            } else {
                page.resolve_thread(thread)
            }
        });
        window.focus(&self.focus, cx);
    }

    pub(super) fn go_to_comment(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from = self.comment_box.as_ref().map(|open| open.thread);
        self.close_popovers(cx);
        let Some(thread) = self.page.neighbour_thread(from, forward) else {
            window.focus(&self.focus, cx);
            return;
        };
        if let Some((ix, range)) = self.page.thread_place(thread) {
            self.page.place_caret(super::super::page::Position::new(ix, range.start));
            self.moved(cx);
            self.reveal = Some(Reveal::Caret);
        }
        self.open_thread(thread, window, cx);
    }

    pub(super) fn comment_popover(&mut self, cx: &mut Context<Self>) -> Option<Popover> {
        let open = self.comment_box.as_ref()?;
        let Some(thread) = self.page.thread(open.thread).cloned() else {
            // Undone or deleted along with its text.
            self.comment_box = None;
            return None;
        };
        let input = open.input.clone();
        let under = self
            .page
            .thread_place(open.thread)
            .and_then(|(ix, range)| {
                let start = super::super::page::Position::new(ix, range.start);
                let (layout, corner) = self.text_of(start)?;
                let boxes = layout.boxes(&range, false);
                let mut last = *boxes.last()?;
                last.origin += corner;
                Some(last)
            })
            .or_else(|| self.under_selection())?;
        let theme = cx.editor_theme().clone();
        let quote = if thread.quote.chars().count() > QUOTE_CHARS {
            thread.quote.chars().take(QUOTE_CHARS).chain(['…']).collect()
        } else {
            thread.quote.to_string()
        };
        let silent = thread.messages.is_empty();
        let messages = thread.messages.iter().enumerate().map(|(ix, message)| {
            div()
                .id(("comment-message", ix))
                .test_support()
                .flex_none()
                .child(
                    div()
                        .text_size(theme.rems(0.6875))
                        .text_color(theme.muted)
                        .child("You"),
                )
                .child(message.clone())
        });
        let content = div()
            .id("comment-box")
            .test_support()
            .key_context(BOX_CONTEXT)
            .capture_action(cx.listener(|this, _: &input::Escape, window, cx| {
                cx.stop_propagation();
                this.close_comment_box(cx);
                window.focus(&this.focus, cx);
            }))
            .flex()
            .flex_col()
            .gap(theme.rems(0.5))
            .child(
                div()
                    .pl(theme.rems(0.5))
                    .border_l_2()
                    .border_color(theme.comment_line)
                    .text_color(theme.muted)
                    .child(quote),
            )
            .when(!silent, |this| {
                this.child(
                    div()
                        .id("comment-messages")
                        .flex()
                        .flex_col()
                        .gap(theme.rems(0.375))
                        .max_h(theme.rems(12.))
                        .overflow_y_scroll()
                        .children(messages),
                )
            })
            .child(Input::new(&input))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.rems(0.375))
                    .child(
                        div().id("resolve-thread").test_support().child(
                            Button::new("resolve")
                                .small()
                                .ghost()
                                .label("Resolve")
                                .disabled(silent)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.finish_comment(false, window, cx)
                                })),
                        ),
                    )
                    .child(div().flex_1())
                    .child(
                        div().id("cancel-comment").test_support().child(
                            Button::new("cancel").small().ghost().label("Cancel").on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.close_comment_box(cx);
                                    window.focus(&this.focus, cx);
                                }),
                            ),
                        ),
                    )
                    .child(
                        div().id("post-comment").test_support().child(
                            Button::new("post").small().primary().label("Comment").on_click(
                                cx.listener(|this, _, window, cx| this.post_comment(window, cx)),
                            ),
                        ),
                    ),
            );
        Some(Popover {
            element: popover_surface(cx)
                .font_family(theme.font.clone())
                .occlude()
                .w(theme.rems(20.))
                .p(theme.rems(0.625))
                .child(content)
                .into_any_element(),
            place: Place::Under(under),
        })
    }
}
