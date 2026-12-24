//! The menu under a right click: the clipboard, then what the text or table
//! under the pointer can become.
//!
//! It acts on the selection when the click lands inside it, and otherwise
//! moves the caret to the click first, as a word processor does.

use gpui_kit::component::input;
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::{
    Anchor, AnyElement, Context, DismissEvent, FocusHandle, Focusable as _, IntoElement as _,
    MouseButton, MouseDownEvent, ParentElement as _, Pixels, Point, Window, deferred,
};

use super::actions;
use super::mark::{HighlightColor, TextColor};
use super::theme::ActiveEditorTheme as _;
use super::toolbar::OVERLAY_PRIORITY;
use super::view::{Caret, RifflyEditor};

impl RifflyEditor {
    pub fn context_menu_is_open(&self) -> bool {
        self.context_menu.is_some()
    }

    pub(crate) fn on_page_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Right {
            return;
        }
        self.aim_at(event.position, window, cx);
        self.open_context_menu(event.position, window, cx);
        cx.stop_propagation();
    }

    /// Put the caret where the pointer is, unless it is over the selection.
    fn aim_at(&mut self, point: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.position_at_point(point, cx) else {
            return;
        };
        let Some(ix) = self.index_of(at.block) else {
            return;
        };
        let cell = self.grids.get(&at.block).and_then(|grid| {
            grid.positions().into_iter().find(|position| {
                grid.cell(*position)
                    .map(|cell| cell.state().read(cx).input_bounds())
                    .is_some_and(|bounds| bounds.contains(&point))
            })
        });
        if self.has_block_selection() {
            let selected = self.selected_slices().into_iter().any(|(slice, range)| {
                slice == ix
                    && (!self.is_textual(ix, cx)
                        || (range.start <= at.offset && at.offset <= range.end))
            });
            if selected {
                return;
            }
        } else if let Some((id, range)) = self.selection(cx)
            && id == at.block
            && cell.is_none()
            && !range.is_empty()
            && range.start <= at.offset
            && at.offset <= range.end
        {
            return;
        }
        self.drop_span(cx);
        match cell {
            Some(cell) if self.focused_cell() == Some((at.block, cell)) => {}
            Some(cell) => self.focus_cell(at.block, cell, window, cx),
            None if self.is_textual(ix, cx) => {
                self.focus_block(at.block, Caret::At(at.offset), window, cx)
            }
            None => self.select_block_as_node(at.block, window, cx),
        }
    }

    fn open_context_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = window.focused(cx).unwrap_or_else(|| self.focus_handle(cx));
        let in_table = self.focused_cell().is_some();
        let menu = PopupMenu::build(window, cx, move |menu, window, cx| {
            let menu = menu
                .action_context(focus.clone())
                .menu("Cut", Box::new(input::Cut))
                .menu("Copy", Box::new(input::Copy))
                .menu("Paste", Box::new(input::Paste))
                .separator();
            if in_table {
                return menu.submenu("Table", window, cx, move |menu, _, _| {
                    menu.action_context(focus.clone())
                        .menu("Insert row above", Box::new(actions::InsertRowAbove))
                        .menu("Insert row below", Box::new(actions::InsertRowBelow))
                        .menu("Insert column left", Box::new(actions::InsertColumnLeft))
                        .menu("Insert column right", Box::new(actions::InsertColumnRight))
                        .separator()
                        .menu("Delete row", Box::new(actions::DeleteRow))
                        .menu("Delete column", Box::new(actions::DeleteColumn))
                });
            }
            let colors = focus.clone();
            let types = focus.clone();
            menu.menu("Comment", Box::new(actions::AddComment))
                .submenu("Color", window, cx, move |menu, _, _| {
                    color_menu(colors.clone(), menu)
                })
                .submenu("Turn into", window, cx, move |menu, _, _| {
                    menu.action_context(types.clone())
                        .menu("Text", Box::new(actions::SetParagraph))
                        .menu("Heading 1", Box::new(actions::SetHeading1))
                        .menu("Heading 2", Box::new(actions::SetHeading2))
                        .menu("Heading 3", Box::new(actions::SetHeading3))
                        .menu("Bulleted list", Box::new(actions::ToggleBulletList))
                        .menu("Numbered list", Box::new(actions::ToggleOrderedList))
                        .menu("To-do list", Box::new(actions::ToggleTaskList))
                        .menu("Blockquote", Box::new(actions::ToggleBlockquote))
                        .menu("Code block", Box::new(actions::ToggleCodeBlock))
                })
                .menu("Reset formatting", Box::new(actions::ClearMarks))
        });
        menu.focus_handle(cx).focus(window, cx);
        cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, _, cx| {
            this.context_menu = None;
            this.repaint_focused_selection(cx);
            cx.notify();
        })
        .detach();
        self.context_menu = Some((position, menu));
        self.repaint_focused_selection(cx);
        cx.notify();
    }

    /// The menu takes the focus, and an input without it paints no selection.
    fn repaint_focused_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.focused {
            self.apply_decorations(id, cx);
        }
    }

    pub(crate) fn render_context_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (position, menu) = self.context_menu.as_ref()?;
        Some(
            deferred(
                gpui_kit::base::Positioner::corner(Anchor::TopLeft, *position)
                    .margin(cx.editor_theme().rems(0.5))
                    .occlude()
                    .child(menu.clone()),
            )
            .with_priority(OVERLAY_PRIORITY)
            .into_any_element(),
        )
    }
}

fn color_menu(focus: FocusHandle, menu: PopupMenu) -> PopupMenu {
    let mut menu = menu.action_context(focus).label("Text color");
    for color in TextColor::ALL {
        menu = menu.menu(color.label(), Box::new(actions::ApplyColor::Text(color)));
    }
    menu = menu.separator().label("Highlight color");
    for color in HighlightColor::ALL {
        menu = menu.menu(
            color.label(),
            Box::new(actions::ApplyColor::Highlight(color)),
        );
    }
    menu
}
