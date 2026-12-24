//! What stands on the page beside its text: check boxes, arrows, pictures,
//! table buttons, and the boxes floating over it.

use std::sync::Arc;

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, AvailableSpace, Bounds, Context, Div, ElementId, ExternalPaths,
    Image, ImageFormat, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Pixels, Point, SharedString, Size, Stateful,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, img, point,
    px, size,
};

use super::super::block::{BlockId, types};
use super::super::highlight::{LANGUAGES, PLAIN_TEXT};
use super::super::history::Step;
use super::super::page::Page;
use super::super::theme::{ActiveEditorTheme as _, EditorTheme};
use super::super::ui::icon;
use super::RifflyEditor;
use super::frame::{Body, Slot, indent_of};
use super::paint::{Place, Placed, Popover};
use crate::video::{VideoView, is_video, video_bytes};

/// A picture named by the document. One is loaded once, however many blocks
/// show it.
pub(super) enum Picture {
    Loading,
    /// The size is in pixels, and missing for a drawing that has none.
    Ready(Arc<Image>, Option<Size<Pixels>>),
    Failed,
}

fn load_picture(src: &str) -> Option<(Image, Option<Size<Pixels>>)> {
    let bytes = if src.starts_with("http://") || src.starts_with("https://") {
        ureq::get(src).call().ok()?.body_mut().read_to_vec().ok()?
    } else {
        video_bytes(src).ok()?
    };
    let Ok(format) = image::guess_format(&bytes) else {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_lowercase();
        return head
            .contains("<svg")
            .then(|| (Image::from_bytes(ImageFormat::Svg, bytes), None));
    };
    let format = match format {
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::WebP => ImageFormat::Webp,
        image::ImageFormat::Gif => ImageFormat::Gif,
        image::ImageFormat::Bmp => ImageFormat::Bmp,
        image::ImageFormat::Tiff => ImageFormat::Tiff,
        image::ImageFormat::Ico => ImageFormat::Ico,
        _ => return None,
    };
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    let natural = size(px(width as f32), px(height.max(1) as f32));
    Some((Image::from_bytes(format, bytes), Some(natural)))
}

/// A small button drawn on the page. It takes the press, so the caret and the
/// focus stay where they are.
fn small_button(id: impl Into<ElementId>, name: &str, theme: &EditorTheme) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme.radius)
        .cursor_pointer()
        .block_mouse_except_scroll()
        .child(icon(name, theme.rems(0.75), theme.muted))
}

impl RifflyEditor {
    /// Whether anything shows beside this block only under the pointer.
    pub(super) fn has_controls(&self, ix: usize) -> bool {
        self.page
            .blocks()
            .get(ix)
            .is_some_and(|block| block.is(types::TABLE) || block.is(types::CODE_BLOCK))
    }

    /// Forgets the players of videos that left the document. One merely
    /// scrolled away keeps playing.
    pub(super) fn keep_videos(&mut self) {
        let page = &self.page;
        self.videos.retain(|id, (src, _)| {
            page.index_of(*id)
                .is_some_and(|ix| page.blocks()[ix].attrs.src.as_ref() == Some(src))
        });
    }

    /// Builds the picture of a block for this frame, and says how tall it is.
    pub(super) fn measure_image(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Pixels {
        let block = self.page.blocks()[ix].clone();
        if let Some((_, height)) = self.objects.get(&block.id) {
            return *height;
        }
        let theme = cx.editor_theme().clone();
        let room = (self.frame.width - indent_of(&block, &theme)).max(px(1.));
        let src = block.attrs.src.clone().filter(|src| !src.is_empty());
        let content = match src {
            None => self.empty_image(block.id, &theme, cx),
            Some(src) if is_video(&src) => {
                let known = self.videos.get(&block.id).filter(|(old, _)| *old == src);
                let view = match known {
                    Some((_, view)) => view.clone(),
                    None => {
                        let view = cx.new(|cx| VideoView::new(&src, cx));
                        self.videos.insert(block.id, (src, view.clone()));
                        view
                    }
                };
                div().w(room).child(view).into_any_element()
            }
            Some(src) => {
                let alt = block.attrs.alt.clone().unwrap_or_default();
                self.picture(src, alt, room, &theme, cx)
            }
        };
        let mut element = div()
            .id(("block", block.id.0))
            .test_support()
            .w(room)
            .font_family(theme.font.clone())
            .text_size(theme.ui_text_size)
            .text_color(theme.muted)
            .child(content)
            .into_any_element();
        let available = size(AvailableSpace::Definite(room), AvailableSpace::MinContent);
        let height = element.layout_as_root(available, window, cx).height;
        self.objects.insert(block.id, (element, height));
        height
    }

    fn picture(
        &mut self,
        src: SharedString,
        alt: SharedString,
        room: Pixels,
        theme: &EditorTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.pictures.contains_key(&src) {
            self.pictures.insert(src.clone(), Picture::Loading);
            let wanted = src.clone();
            let loading = cx
                .background_executor()
                .spawn(async move { load_picture(&wanted) });
            let key = src.clone();
            cx.spawn(async move |this, cx| {
                let found = match loading.await {
                    Some((image, natural)) => Picture::Ready(Arc::new(image), natural),
                    None => Picture::Failed,
                };
                this.update(cx, |this, cx| {
                    this.pictures.insert(key, found);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        let failed = match &self.pictures[&src] {
            Picture::Ready(image, Some(natural)) => {
                let width = natural.width.min(room);
                return img(image.clone())
                    .w(width)
                    .h(natural.height * (width / natural.width.max(px(1.))))
                    .rounded(theme.radius)
                    .into_any_element();
            }
            Picture::Ready(image, None) => {
                return img(image.clone()).max_w(room).into_any_element();
            }
            Picture::Failed => true,
            Picture::Loading => false,
        };
        let name = if alt.is_empty() && !src.starts_with("data:") { src } else { alt };
        image_box(theme)
            .child(icon(if failed { "image-off" } else { "image" }, theme.rems(1.25), theme.muted))
            .child(div().max_w(room * 0.8).truncate().child(name))
            .into_any_element()
    }

    fn empty_image(&self, id: BlockId, theme: &EditorTheme, cx: &mut Context<Self>) -> AnyElement {
        image_box(theme)
            .id("image-upload")
            .test_support()
            .cursor_pointer()
            .hover(|style| style.border_color(theme.accent))
            .child(icon("image-up", theme.rems(1.25), theme.muted))
            .child("Click to upload or drag and drop")
            // The press goes on to the page, which selects the picture.
            .on_click(cx.listener(move |this, _, _, cx| this.pick_image(id, cx)))
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                if let Some(path) = paths.paths().first() {
                    this.set_image(id, path, cx);
                }
            }))
            .into_any_element()
    }

    fn pick_image(&mut self, id: BlockId, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.first()
            {
                this.update(cx, |this, cx| this.set_image(id, path, cx)).ok();
            }
        })
        .detach();
    }

    fn set_image(&mut self, id: BlockId, path: &std::path::Path, cx: &mut Context<Self>) {
        let src: SharedString = path.to_string_lossy().into_owned().into();
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
        self.set_attrs(id, cx, |attrs| {
            attrs.src = Some(src);
            attrs.alt = name.map(Into::into);
        });
    }

    /// Everything on the page that is not text, for the blocks in view.
    pub(super) fn chrome(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<Placed> {
        let theme = cx.editor_theme().clone();
        let mut placed = Vec::new();
        let mut pictures = Vec::new();
        for slot in self.frame.slots[self.visible()].iter().copied() {
            let block = self.page.blocks()[slot.ix].clone();
            let left = self.corner(&slot) + point(indent_of(&block, &theme), px(0.));
            let first_line = theme.rems(1.6);
            let hovered = self.hovered == Some(slot.id);
            match block.ty.as_ref() {
                types::TASK_LIST => {
                    let size = theme.rems(1.);
                    let done = block.attrs.checked;
                    let ix = slot.ix;
                    let mark = div()
                        .id("check")
                        .test_support()
                        .size(size)
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(theme.rems(0.25))
                        .border_1()
                        .border_color(if done { theme.accent } else { theme.muted })
                        .when(done, |this| {
                            this.bg(theme.accent)
                                .child(icon("check", theme.rems(0.75), theme.background))
                        })
                        .cursor_pointer()
                        .block_mouse_except_scroll()
                        .on_click(cx.listener(move |this, _, _, cx| this.flip(ix, cx)));
                    placed.push(at(left + point(px(0.), (first_line - size) / 2.), slot.id, mark));
                }
                types::TOGGLE => {
                    let size = theme.rems(1.25);
                    let name = if block.attrs.collapsed { "chevron-right" } else { "chevron-down" };
                    let ix = slot.ix;
                    let arrow = small_button("toggle", name, &theme)
                        .test_support()
                        .size(size)
                        .hover(|style| style.bg(theme.code_block))
                        .on_click(cx.listener(move |this, _, _, cx| this.flip(ix, cx)));
                    placed.push(at(left + point(px(0.), (first_line - size) / 2.), slot.id, arrow));
                }
                types::CODE_BLOCK if hovered => {
                    let language = block.attrs.language.clone();
                    let name = language.unwrap_or_else(|| PLAIN_TEXT.into());
                    let id = slot.id;
                    let width = theme.rems(9.);
                    let button = small_button("code-language", "chevron-down", &theme)
                        .test_support()
                        .w(width)
                        .flex_row_reverse()
                        .justify_start()
                        .gap(theme.rems(0.25))
                        .child(name)
                        .on_click(cx.listener(move |this, event: &gpui_kit::ClickEvent, window, cx| {
                            this.open_languages(id, event.position(), window, cx)
                        }));
                    let edge = self.corner(&slot).x + self.frame.width;
                    let corner = point(edge - width - theme.rems(0.5), left.y + theme.rems(0.25));
                    placed.push(at(corner, slot.id, button));
                }
                types::IMAGE => {
                    if let Some((element, _)) = self.objects.remove(&slot.id) {
                        pictures.push(Placed {
                            element,
                            origin: left,
                            room: size(
                                AvailableSpace::Definite(
                                    self.frame.width - indent_of(&block, &theme),
                                ),
                                AvailableSpace::MinContent,
                            ),
                        });
                    }
                }
                types::TABLE => self.table_chrome(&slot, hovered, &theme, &mut placed, cx),
                _ => {}
            }
        }
        // The empty rest of the page is part of it: a click there writes on.
        if let Some(last) = self.frame.slots.last() {
            let below = self.block_box(last).bottom();
            let view = self.frame.bounds;
            if below < view.bottom() {
                let top = below.max(view.top());
                let rest = div()
                    .id("trailing-space")
                    .test_support()
                    .w(self.frame.width)
                    .h(view.bottom() - top);
                placed.push(loose(point(self.frame.left, top), rest));
            }
        }
        for item in &mut placed {
            // Nothing here inherits from the window, whose font is another.
            let element = std::mem::replace(&mut item.element, gpui_kit::Empty.into_any_element());
            item.element = div()
                .font_family(theme.font.clone())
                .text_size(theme.ui_text_size)
                .text_color(theme.muted)
                .child(element)
                .into_any_element();
        }
        // A picture was laid out to learn its height, which can happen only
        // once, so it can't go into another box now. It carries its own font.
        placed.append(&mut pictures);
        placed
    }

    fn table_chrome(
        &self,
        slot: &Slot,
        hovered: bool,
        theme: &EditorTheme,
        placed: &mut Vec<Placed>,
        cx: &mut Context<Self>,
    ) {
        let Some(Body::Table(cells)) = self.laid.get(&slot.id).map(|laid| &laid.body) else {
            return;
        };
        let (rows, columns) = (cells.texts.len(), cells.texts[0].len());
        let corner = self.table_corner(slot);
        let last = cells.cell_box((rows - 1, columns - 1));
        let extent = size(last.right(), last.bottom());
        let frame = Bounds::new(corner, extent);
        let table = div().id("table").test_support().w(extent.width).h(extent.height);
        placed.push(loose(corner, table));
        if !hovered {
            return;
        }
        let ix = slot.ix;
        let thick = theme.rems(1.);
        // A wide table runs out of the page; its buttons do not.
        let edge = self.frame.left + self.frame.width;
        let left = frame.left().max(self.frame.left);
        let right = frame.right().min(edge);

        for row in 0..rows {
            let cell = cells.cell_box((row, 0));
            let button = small_button("drop-row", "x", theme)
                .test_support()
                .size_full()
                .hover(|style| style.bg(theme.table_header))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_table(ix, cx, |page| {
                        page.delete_row(ix, row);
                    })
                }));
            let strip = div()
                .id(("table-row", row))
                .test_support()
                .w(thick)
                .h(cell.size.height)
                .child(button);
            placed.push(loose(point(left - thick, corner.y + cell.top()), strip));
        }
        for column in 0..columns {
            let cell = cells.cell_box((0, column));
            let start = corner.x + cell.left();
            if start < left - px(1.) || start + cell.size.width > edge + px(1.) {
                continue;
            }
            let button = small_button("drop-column", "x", theme)
                .test_support()
                .size_full()
                .hover(|style| style.bg(theme.table_header))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_table(ix, cx, |page| {
                        page.delete_column(ix, column);
                    })
                }));
            let strip = div()
                .id(("table-column", column))
                .test_support()
                .w(cell.size.width)
                .h(thick)
                .child(button);
            placed.push(loose(point(start, corner.y - thick), strip));
        }
        let add_row = small_button("add-row", "plus", theme)
            .test_support()
            .w(right - left)
            .h(thick)
            .hover(|style| style.bg(theme.table_header))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.change_table(ix, cx, |page| page.insert_row(ix, rows))
            }));
        placed.push(loose(point(left, frame.bottom()), add_row));
        let add_column = small_button("add-column", "plus", theme)
            .test_support()
            .w(thick)
            .h(extent.height)
            .hover(|style| style.bg(theme.table_header))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.change_table(ix, cx, |page| page.insert_column(ix, columns))
            }));
        placed.push(loose(point(right, corner.y), add_column));
    }

    fn change_table(&mut self, ix: usize, cx: &mut Context<Self>, change: impl FnOnce(&mut Page)) {
        if self.page.is_table(ix) {
            self.edit(Step::Whole, cx, change);
            // The table is under the pointer, wherever the caret is.
            self.reveal = None;
        }
    }

    fn open_languages(
        &mut self,
        id: BlockId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.page.index_of(id) else {
            return;
        };
        let current = self.page.blocks()[ix].attrs.language.clone();
        let current = current.unwrap_or_else(|| PLAIN_TEXT.into());
        let editor = cx.entity().downgrade();
        let menu = PopupMenu::build(window, cx, move |mut menu, _, _| {
            for language in LANGUAGES {
                let editor = editor.clone();
                let item = PopupMenuItem::new(language)
                    .checked(current == language)
                    .on_click(move |_, _, cx| {
                        editor
                            .update(cx, |editor, cx| {
                                editor.set_attrs(id, cx, |attrs| {
                                    attrs.language =
                                        (language != PLAIN_TEXT).then(|| language.into());
                                })
                            })
                            .ok();
                    });
                menu = menu.item(item);
            }
            menu.max_h(px(320.)).scrollable(true)
        });
        self.close_popovers(cx);
        let beside = Bounds::new(position, size(px(0.), px(0.)));
        self.open_popup(beside, menu, window, cx);
    }

    /// The boxes floating over the page, in the order they lie on each other.
    pub(super) fn popovers(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Popover> {
        let mut found = self.toolbar(window, cx);
        found.extend(self.menu_popover(cx));
        found.extend(self.link_popover(cx));
        found.extend(self.comment_popover(cx));
        found.extend(self.context_menu.as_ref().map(|(beside, menu)| Popover {
            element: menu.clone().into_any_element(),
            place: Place::Under(*beside),
        }));
        found
    }

    /// The first and the last line of the selection that are in view.
    pub(super) fn selected_lines(&self) -> Option<(Bounds<Pixels>, Bounds<Pixels>)> {
        // A block in view may have most of its lines out of it.
        let page = self.frame.bounds;
        let mut lines = self.frame.slots[self.visible()]
            .iter()
            .flat_map(|slot| self.selected_boxes(slot.ix))
            .filter(|line| line.bottom() > page.top() && line.top() < page.bottom());
        let first = lines.next()?;
        Some((first, lines.next_back().unwrap_or(first)))
    }

    /// Where a box about the selection hangs: under its last line, or under
    /// the caret.
    pub(super) fn under_selection(&self) -> Option<Bounds<Pixels>> {
        if self.page.has_selection() {
            let (first, last) = self.selected_lines()?;
            return Some(Bounds::from_corners(
                point(first.left(), last.top()),
                last.bottom_right().max(&point(first.left(), last.bottom())),
            ));
        }
        self.caret()
    }
}

/// A picture that is missing, loading or not chosen yet.
fn image_box(theme: &EditorTheme) -> Div {
    div()
        .w_full()
        .h(theme.rems(7.5))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(theme.rems(0.5))
        .rounded(theme.radius)
        .border_1()
        .border_dashed()
        .border_color(theme.border)
        .bg(theme.code_block)
}

/// A control of one block, named after it: a page has many check boxes.
fn at(origin: Point<Pixels>, block: BlockId, control: impl IntoElement) -> Placed {
    loose(origin, div().id(("block", block.0)).test_support().child(control))
}

fn loose(origin: Point<Pixels>, element: impl IntoElement) -> Placed {
    Placed {
        element: element.into_any_element(),
        origin,
        room: size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
    }
}
