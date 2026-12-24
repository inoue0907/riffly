//! The box that sets the address of a link.

use gpui_kit::component::input::{self, Input, InputEvent, InputState};
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Styled as _, Subscription, TestSupportExt as _, Window, div,
};

use super::super::actions::BOX_CONTEXT;
use super::super::history::Step;
use super::super::theme::ActiveEditorTheme as _;
use super::super::ui::popover_surface;
use super::RifflyEditor;
use super::paint::{Place, Popover};

pub(super) struct LinkBox {
    input: Entity<InputState>,
    _pressed_enter: Subscription,
}

impl RifflyEditor {
    pub(super) fn open_link_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.page.link();
        if !self.page.takes_marks() || (link.is_none() && !self.page.has_selection()) {
            return;
        }
        self.close_popovers(cx);
        let address = link.map(|(_, address)| address).unwrap_or_default();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Paste a link...")
                .default_value(address)
        });
        let pressed = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.apply_link(window, cx);
            }
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.link_box = Some(LinkBox { input, _pressed_enter: pressed });
        cx.notify();
    }

    fn apply_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(link_box) = self.link_box.take() else {
            return;
        };
        let address = link_box.input.read(cx).value();
        self.edit(Step::Whole, cx, |page| page.set_link(address.trim()));
        window.focus(&self.focus, cx);
    }

    pub(super) fn link_popover(&mut self, cx: &mut Context<Self>) -> Option<Popover> {
        let input = self.link_box.as_ref()?.input.clone();
        let under = self.under_selection()?;
        let theme = cx.editor_theme().clone();
        let content = popover_surface(cx)
            .font_family(theme.font.clone())
            .occlude()
            .w(theme.rems(20.))
            .p(theme.rems(0.375))
            .child(
                div()
                    .id("link-box")
                    .test_support()
                    .key_context(BOX_CONTEXT)
                    // Bound keys go out as actions before any key listener,
                    // and the field has its own use for Escape.
                    .capture_action(cx.listener(|this, _: &input::Escape, window, cx| {
                        cx.stop_propagation();
                        this.link_box = None;
                        window.focus(&this.focus, cx);
                        cx.notify();
                    }))
                    .child(Input::new(&input)),
            );
        Some(Popover {
            element: content.into_any_element(),
            place: Place::Under(under),
        })
    }
}
