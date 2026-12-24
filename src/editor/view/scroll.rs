//! How far the page is scrolled, shared with the scrollbar beside it.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::ScrollbarHandle;
use gpui_kit::{Bounds, Pixels, Point, Size, point, px, size};

#[derive(Clone, Copy, Default)]
struct State {
    y: Pixels,
    view: Bounds<Pixels>,
    height: Pixels,
}

#[derive(Clone, Default)]
pub(super) struct PageScroll(Rc<Cell<State>>);

impl PageScroll {
    pub fn y(&self) -> Pixels {
        self.0.get().y
    }

    pub fn set_y(&self, y: Pixels) {
        let mut state = self.0.get();
        let most = (state.height - state.view.size.height).max(px(0.));
        // Whole pixels, or the text blurs.
        state.y = y.clamp(px(0.), most).round();
        self.0.set(state);
    }

    pub fn set_sizes(&self, view: Bounds<Pixels>, height: Pixels) {
        let mut state = self.0.get();
        state.view = view;
        state.height = height;
        self.0.set(state);
        self.set_y(state.y);
    }
}

impl ScrollbarHandle for PageScroll {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.0.get().view
    }

    fn offset(&self) -> Point<Pixels> {
        point(px(0.), -self.y())
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.set_y(-offset.y);
    }

    fn content_size(&self) -> Size<Pixels> {
        let state = self.0.get();
        size(state.view.size.width, state.height)
    }
}
