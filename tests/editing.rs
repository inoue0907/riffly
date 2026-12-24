//! The editor driven through a real window, page by page of `docs/editor`:
//! keys, input methods, the pointer, menus, comments and what is on screen.

use std::ops::Range;

use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, ClipboardItem, Context, Entity,
    EntityInputHandler as _, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, ScrollDelta, TestAppContext, Window, point, px, size,
};
use riffly::editor::block::types::{
    BULLET_LIST, CALLOUT, CODE_BLOCK, HEADING, HORIZONTAL_RULE, IMAGE, ORDERED_LIST, PARAGRAPH,
    TABLE, TASK_LIST, TOGGLE,
};
use riffly::editor::block::{BlockAttrs, BlockContent, table_content};
use riffly::editor::mark::MarkKind;
use riffly::editor::theme::{self, ActiveEditorTheme as _, ZoomIn, ZoomOut, ZoomReset};
use riffly::editor::{self, RifflyEditor, html, markdown};

struct Harness {
    editor: Entity<RifflyEditor>,
    window: AnyWindowHandle,
}

fn open_sized(
    cx: &mut TestAppContext,
    content: Vec<BlockContent>,
    width: f32,
    height: f32,
) -> Harness {
    cx.update(gpui_kit::init);
    cx.update(editor::init);
    let mut editor = None;
    let handle = cx.open_window(size(px(width), px(height)), |window, cx| {
        let view = cx.new(|cx| RifflyEditor::with_content(content, window, cx));
        editor = Some(view.clone());
        Root::new(view, window, cx)
    });
    let harness = Harness { editor: editor.unwrap(), window: handle.into() };
    harness.edit(cx, |editor, window, cx| editor.focus_document(window, cx));
    harness
}

fn open(cx: &mut TestAppContext, source: &str) -> Harness {
    open_sized(cx, markdown::parse(source), 1100., 800.)
}

fn empty(cx: &mut TestAppContext) -> Harness {
    open_sized(cx, vec![BlockContent::paragraph("")], 1100., 800.)
}

impl Harness {
    fn ui<R>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&Entity<RifflyEditor>, &mut Window, &mut App) -> R,
    ) -> R {
        let editor = self.editor.clone();
        let result = cx
            .update_window(self.window, |_, window, cx| {
                window.render_frame(cx);
                let result = f(&editor, window, cx);
                window.render_frame(cx);
                result
            })
            .unwrap();
        cx.run_until_parked();
        // Focus given back in an effect is drawn a frame later.
        cx.update_window(self.window, |_, window, cx| window.render_frame(cx)).unwrap();
        result
    }

    fn edit<R>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut RifflyEditor, &mut Window, &mut Context<RifflyEditor>) -> R,
    ) -> R {
        self.ui(cx, |editor, window, cx| editor.update(cx, |editor, cx| f(editor, window, cx)))
    }

    fn read<R>(&self, cx: &mut TestAppContext, f: impl FnOnce(&RifflyEditor) -> R) -> R {
        self.editor.read_with(cx, |editor, _| f(editor))
    }

    fn press(&self, cx: &mut TestAppContext, keys: &str) {
        for key in keys.split(' ') {
            self.ui(cx, |_, window, cx| window.press(key, cx));
        }
    }

    fn write(&self, cx: &mut TestAppContext, text: &str) {
        self.ui(cx, |_, window, cx| window.input(text, cx));
    }

    fn click(&self, cx: &mut TestAppContext, id: &'static str) {
        self.ui(cx, |_, window, cx| window.click(id, cx));
    }

    fn shown(&self, cx: &mut TestAppContext, id: &'static str) -> bool {
        self.ui(cx, |_, window, _| window.try_find(id).is_some())
    }

    fn select(&self, cx: &mut TestAppContext, ix: usize, range: Range<usize>) {
        self.edit(cx, |editor, window, cx| editor.select_text_in_block(ix, range, window, cx));
    }

    fn caret_to(&self, cx: &mut TestAppContext, ix: usize, offset: usize) {
        self.select(cx, ix, offset..offset);
    }

    fn markdown(&self, cx: &mut TestAppContext) -> String {
        self.editor.read_with(cx, |editor, cx| editor.to_markdown(cx))
    }

    fn texts(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.read(cx, |editor| editor.page().blocks().iter().map(|b| b.text.clone()).collect())
    }

    fn types(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.read(cx, |editor| editor.page().blocks().iter().map(|b| b.ty.to_string()).collect())
    }

    /// Paragraph and offset of the moving end of the selection.
    fn head(&self, cx: &mut TestAppContext) -> (usize, usize) {
        self.read(cx, |editor| (editor.page().head().block, editor.page().head().offset))
    }

    fn anchor(&self, cx: &mut TestAppContext) -> (usize, usize) {
        self.read(cx, |editor| {
            let anchor = editor.page().selection().anchor;
            (anchor.block, anchor.offset)
        })
    }

    fn caret(&self, cx: &mut TestAppContext) -> Bounds<Pixels> {
        self.ui(cx, |_, _, _| {});
        self.read(cx, |editor| editor.caret()).expect("the caret is laid out")
    }

    /// The middle of the caret's place before a character.
    fn spot(&self, cx: &mut TestAppContext, ix: usize, offset: usize) -> Point<Pixels> {
        self.caret_to(cx, ix, offset);
        let caret = self.caret(cx);
        point(caret.left() + px(0.5), caret.center().y)
    }

    fn block(&self, cx: &mut TestAppContext, ix: usize) -> Bounds<Pixels> {
        self.read(cx, |editor| editor.block_bounds(ix)).expect("the block is laid out")
    }

    fn marked(&self, cx: &mut TestAppContext, ix: usize, range: Range<usize>, kind: MarkKind) -> bool {
        self.read(cx, |editor| editor.page().blocks()[ix].marks.has(&kind, &range))
    }

    /// Paragraph and text of each comment highlight, in order.
    fn threads(&self, cx: &mut TestAppContext) -> Vec<(usize, String)> {
        self.read(cx, |editor| {
            let mut found = Vec::new();
            for (ix, block) in editor.page().blocks().iter().enumerate() {
                for mark in block.marks.iter() {
                    if matches!(mark.kind, MarkKind::Comment(_)) {
                        found.push((ix, block.text[mark.range.clone()].to_owned()));
                    }
                }
            }
            found
        })
    }

    fn compose(&self, cx: &mut TestAppContext, text: &str) {
        self.edit(cx, |editor, window, cx| {
            editor.replace_and_mark_text_in_range(None, text, None, window, cx)
        });
    }

    fn commit(&self, cx: &mut TestAppContext, text: &str) {
        self.edit(cx, |editor, window, cx| {
            editor.replace_text_in_range(None, text, window, cx)
        });
    }

    fn mouse(
        &self,
        cx: &mut TestAppContext,
        button: MouseButton,
        at: Point<Pixels>,
        clicks: usize,
        shift: bool,
    ) {
        let modifiers = Modifiers { shift, ..Default::default() };
        self.ui(cx, |_, window, cx| {
            for click_count in 1..=clicks {
                window.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button,
                        position: at,
                        modifiers,
                        click_count,
                        first_mouse: false,
                    }),
                    cx,
                );
                window.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button,
                        position: at,
                        modifiers,
                        click_count,
                    }),
                    cx,
                );
            }
        });
    }

    fn click_text(&self, cx: &mut TestAppContext, at: Point<Pixels>) {
        self.mouse(cx, MouseButton::Left, at, 1, false);
    }

    fn drag(&self, cx: &mut TestAppContext, from: Point<Pixels>, to: Point<Pixels>) {
        self.ui(cx, |_, window, cx| window.drag(from, to, cx));
    }

    fn copied(&self, cx: &mut TestAppContext) -> String {
        cx.update(|cx| cx.read_from_clipboard()).and_then(|item| item.text()).unwrap_or_default()
    }

    fn paste(&self, cx: &mut TestAppContext, text: &str) {
        let item = ClipboardItem::new_string(text.to_owned());
        cx.update(|cx| cx.write_to_clipboard(item));
        self.press(cx, "secondary-v");
    }
}

// Typing and the model.

#[gpui_kit::test]
fn typing_and_enter_write_paragraphs(cx: &mut TestAppContext) {
    let page = empty(cx);
    page.write(cx, "Hello");
    page.press(cx, "enter");
    page.write(cx, "world");
    assert_eq!(page.texts(cx), ["Hello", "world"]);
    assert_eq!(page.markdown(cx), "Hello\n\nworld\n");
    assert_eq!(page.head(cx), (1, 5));
}

#[gpui_kit::test]
fn shift_enter_breaks_the_line_inside_the_paragraph(cx: &mut TestAppContext) {
    let page = empty(cx);
    page.write(cx, "one");
    page.press(cx, "shift-enter");
    page.write(cx, "two");
    assert_eq!(page.texts(cx), ["one\ntwo"]);
}

#[gpui_kit::test]
fn an_untouched_document_is_written_back_as_it_was(cx: &mut TestAppContext) {
    let source = "# Title\n\nSome **bold**, *italic*, `code` and [a link](https://example.com).\n\n\
                  - one\n  - inner\n- two\n\n- [ ] open\n- [x] done\n\n> quoted\n\n\
                  ```rust\nfn main() {}\n\n// end\n```\n\n---\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n\
                  日本語と絵文字 👨‍👩‍👧\n";
    let page = open(cx, source);
    let written = page.markdown(cx);
    let again = markdown::parse(&written);
    let loaded = page.read(cx, |editor| {
        editor.page().blocks().iter().map(|block| block.content.clone()).collect::<Vec<_>>()
    });
    assert_eq!(again.len(), loaded.len());
    for (left, right) in again.iter().zip(&loaded) {
        assert_eq!((&left.ty, &left.text, left.indent, &left.rows),
            (&right.ty, &right.text, right.indent, &right.rows));
    }
    for piece in ["**bold**", "*italic*", "`code`", "[a link](https://example.com)",
        "- [x] done", "> quoted", "```rust\nfn main() {}\n\n// end\n```", "👨‍👩‍👧"] {
        assert!(written.contains(piece), "{piece} is missing from\n{written}");
    }
}

#[gpui_kit::test]
fn html_carries_the_marks_and_types(cx: &mut TestAppContext) {
    let page = open(cx, "## Head\n\nSome bold text\n\n- item\n");
    page.select(cx, 1, 5..9);
    page.press(cx, "secondary-b");
    let written = page.editor.read_with(cx, |editor, cx| editor.to_html(cx));
    let blocks = html::parse(&written);
    assert_eq!(blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(),
        ["Head", "Some bold text", "item"]);
    assert!(blocks[1].marks.has(&MarkKind::Bold, &(5..9)));
    assert!(blocks[0].is(HEADING) && blocks[2].is(BULLET_LIST));
}

// Input methods.

#[gpui_kit::test]
fn composed_text_joins_the_document_only_when_committed(cx: &mut TestAppContext) {
    let page = open(cx, "ab");
    page.caret_to(cx, 0, 1);
    let before = page.caret(cx);
    page.compose(cx, "に");
    page.compose(cx, "にほん");
    assert_eq!(page.texts(cx), ["ab"]);
    assert_eq!(page.read(cx, |e| e.composed_text()).as_deref(), Some("にほん"));
    assert!(page.caret(cx).left() > before.left(), "the caret follows what is composed");
    page.commit(cx, "日本");
    assert_eq!(page.texts(cx), ["a日本b"]);
    assert_eq!(page.read(cx, |e| e.composed_text()), None);
    assert_eq!(page.head(cx), (0, 1 + "日本".len()));
}

#[gpui_kit::test]
fn composing_grows_the_paragraph_and_cancelling_gives_the_height_back(cx: &mut TestAppContext) {
    let page = open_sized(cx, markdown::parse("ab\n\nbelow"), 420., 700.);
    page.caret_to(cx, 0, 2);
    let (height, below) = (page.block(cx, 0).size.height, page.block(cx, 1).top());
    page.compose(cx, &"にほんご".repeat(20));
    assert!(page.block(cx, 0).size.height > height);
    assert!(page.block(cx, 1).top() > below);
    page.commit(cx, "");
    assert_eq!(page.texts(cx), ["ab", "below"]);
    assert_eq!(page.block(cx, 0).size.height, height);
    assert_eq!(page.block(cx, 1).top(), below);
}

#[gpui_kit::test]
fn composing_replaces_a_selection_across_paragraphs(cx: &mut TestAppContext) {
    let page = open(cx, "Hello world\n\nmiddle\n\nGoodbye now");
    page.caret_to(cx, 0, 6);
    page.press(cx, "shift-down shift-down");
    page.compose(cx, "に");
    page.commit(cx, "二");
    let texts = page.texts(cx);
    assert_eq!(texts.len(), 1);
    assert!(texts[0].starts_with("Hello 二"), "{texts:?}");
}

#[gpui_kit::test]
fn an_input_method_is_told_where_the_composition_is(cx: &mut TestAppContext) {
    let page = open(cx, "ab");
    page.caret_to(cx, 0, 2);
    page.compose(cx, "かな");
    let caret = page.caret(cx);
    let (range, bounds) = page.edit(cx, |editor, window, cx| {
        let range = editor.marked_text_range(window, cx).unwrap();
        let bounds = editor.bounds_for_range(range.clone(), Bounds::default(), window, cx);
        (range, bounds)
    });
    assert_eq!(range.len(), 2, "counted in UTF-16");
    let bounds = bounds.unwrap();
    assert!((bounds.top() - caret.top()).abs() < px(4.));
}

// Graphemes.

#[gpui_kit::test]
fn arrows_and_backspace_treat_an_emoji_family_as_one_character(cx: &mut TestAppContext) {
    let family = "👨‍👩‍👧";
    let page = empty(cx);
    page.commit(cx, &format!("日{family}本"));
    page.press(cx, "left left");
    assert_eq!(page.head(cx), (0, 3));
    page.press(cx, "right");
    assert_eq!(page.head(cx), (0, 3 + family.len()));
    page.press(cx, "backspace");
    assert_eq!(page.texts(cx), ["日本"]);
    page.press(cx, "delete");
    assert_eq!(page.texts(cx), ["日"]);
}

// Moving.

#[gpui_kit::test]
fn up_and_down_keep_the_horizontal_place_across_paragraphs(cx: &mut TestAppContext) {
    let page = open(cx, "a long first line of text\n\nab\n\na long third line of text");
    page.caret_to(cx, 0, 14);
    let x = page.caret(cx).left();
    page.press(cx, "down");
    assert_eq!(page.head(cx), (1, 2));
    page.press(cx, "down");
    assert_eq!(page.head(cx).0, 2);
    assert!((page.caret(cx).left() - x).abs() < px(8.));
    page.press(cx, "up up");
    assert_eq!(page.head(cx), (0, 14));
}

#[gpui_kit::test]
fn up_and_down_go_row_by_row_in_a_wrapped_paragraph(cx: &mut TestAppContext) {
    let page = open_sized(cx, vec![BlockContent::paragraph("word ".repeat(60))], 420., 700.);
    page.caret_to(cx, 0, 0);
    let top = page.caret(cx).top();
    page.press(cx, "down");
    assert_eq!(page.head(cx).0, 0);
    assert!(page.head(cx).1 > 0);
    assert!(page.caret(cx).top() > top);
    let row = page.head(cx).1;
    page.press(cx, "end");
    let end = page.head(cx).1;
    assert!(end > row && end < 300, "End stops at the end of the row");
    page.press(cx, "home");
    assert_eq!(page.head(cx).1, row);
}

#[gpui_kit::test]
fn left_and_right_cross_paragraphs_and_collapse_a_selection(cx: &mut TestAppContext) {
    let page = open(cx, "one\n\ntwo");
    page.caret_to(cx, 0, 3);
    page.press(cx, "right");
    assert_eq!(page.head(cx), (1, 0));
    page.press(cx, "left");
    assert_eq!(page.head(cx), (0, 3));
    page.select(cx, 0, 1..3);
    page.press(cx, "left");
    assert_eq!((page.anchor(cx), page.head(cx)), ((0, 1), (0, 1)));
    page.select(cx, 0, 1..3);
    page.press(cx, "right");
    assert_eq!((page.anchor(cx), page.head(cx)), ((0, 3), (0, 3)));
}

#[gpui_kit::test]
fn down_from_the_last_block_adds_one_paragraph(cx: &mut TestAppContext) {
    let page = open(cx, "text");
    page.press(cx, "secondary-end down");
    assert_eq!(page.texts(cx), ["text", ""]);
    page.press(cx, "down");
    assert_eq!(page.texts(cx), ["text", ""]);
}

#[gpui_kit::test]
fn the_ends_of_the_document_and_words(cx: &mut TestAppContext) {
    let page = open(cx, "one two\n\nthree four");
    page.press(cx, "secondary-end");
    assert_eq!(page.head(cx), (1, 10));
    let left = if cfg!(target_os = "macos") { "alt-left" } else { "ctrl-left" };
    page.press(cx, left);
    assert_eq!(page.head(cx), (1, 6));
    page.press(cx, "secondary-backspace");
    assert_eq!(page.texts(cx)[1], "four");
    page.press(cx, "secondary-home");
    assert_eq!(page.head(cx), (0, 0));
}

// Selecting.

#[gpui_kit::test]
fn shift_arrows_across_paragraphs_keep_the_caret_at_the_moving_end(cx: &mut TestAppContext) {
    let page = open(cx, "Hello world\n\nmiddle\n\nGoodbye now");
    page.caret_to(cx, 0, 6);
    let start = page.caret(cx);
    page.press(cx, "shift-down shift-down");
    assert_eq!(page.anchor(cx), (0, 6));
    assert_eq!(page.head(cx).0, 2);
    let caret = page.caret(cx);
    assert!(caret.top() > start.bottom(), "the caret is drawn where the selection ends");
    assert!(page.block(cx, 2).top() <= caret.top() + px(1.));

    // Back up past where it began, the caret leads the other way.
    page.press(cx, "shift-up shift-up shift-left");
    assert_eq!((page.anchor(cx), page.head(cx)), ((0, 6), (0, 5)));
}

#[gpui_kit::test]
fn typing_replaces_a_selection_across_paragraphs(cx: &mut TestAppContext) {
    let page = open(cx, "Hello world\n\nmiddle\n\nGoodbye now");
    page.caret_to(cx, 0, 6);
    page.press(cx, "shift-down shift-down shift-home");
    page.press(cx, "shift-right shift-right shift-right shift-right");
    assert_eq!(page.head(cx), (2, 4));
    page.write(cx, "X");
    assert_eq!(page.texts(cx), ["Hello Xbye now"]);
    assert_eq!(page.head(cx), (0, 7));
    page.press(cx, "secondary-z");
    assert_eq!(page.texts(cx), ["Hello world", "middle", "Goodbye now"]);
    assert_eq!((page.anchor(cx), page.head(cx)), ((0, 6), (2, 4)));
}

#[gpui_kit::test]
fn dragging_across_paragraphs_selects_from_character_to_character(cx: &mut TestAppContext) {
    let page = open(cx, "Hello world\n\nmiddle\n\nGoodbye now");
    let (from, to) = (page.spot(cx, 0, 6), page.spot(cx, 2, 4));
    page.drag(cx, from, to);
    assert_eq!((page.anchor(cx), page.head(cx)), ((0, 6), (2, 4)));
    let caret = page.caret(cx);
    assert!((caret.left() - to.x).abs() < px(2.) && caret.top() < to.y && caret.bottom() > to.y);
    page.write(cx, "日");
    assert_eq!(page.texts(cx), ["Hello 日bye now"]);
}

#[gpui_kit::test]
fn dragging_upwards_puts_the_caret_at_the_top(cx: &mut TestAppContext) {
    let page = open(cx, "Hello world\n\nmiddle\n\nGoodbye now");
    let (from, to) = (page.spot(cx, 2, 4), page.spot(cx, 0, 0));
    page.drag(cx, from, to);
    assert_eq!((page.anchor(cx), page.head(cx)), ((2, 4), (0, 0)));
    assert!((page.caret(cx).center().y - to.y).abs() < px(2.));
    page.press(cx, "backspace");
    assert_eq!(page.texts(cx), ["bye now"]);
}

#[gpui_kit::test]
fn clicks_place_extend_and_take_words_and_paragraphs(cx: &mut TestAppContext) {
    let page = open(cx, "Hello world\n\nsecond line");
    let (word, below) = (page.spot(cx, 0, 8), page.spot(cx, 1, 3));
    page.click_text(cx, word);
    assert_eq!((page.anchor(cx), page.head(cx)), ((0, 8), (0, 8)));
    page.mouse(cx, MouseButton::Left, below, 1, true);
    assert_eq!((page.anchor(cx), page.head(cx)), ((0, 8), (1, 3)));
    page.mouse(cx, MouseButton::Left, word, 2, false);
    assert_eq!((page.anchor(cx), page.head(cx)), ((0, 6), (0, 11)));
    page.mouse(cx, MouseButton::Left, word, 3, false);
    assert_eq!((page.anchor(cx), page.head(cx)), ((0, 0), (0, 11)));
}

#[gpui_kit::test]
fn clicking_below_the_text_goes_to_a_last_paragraph(cx: &mut TestAppContext) {
    let page = open(cx, "text");
    page.click(cx, "trailing-space");
    assert_eq!(page.texts(cx), ["text", ""]);
    assert_eq!(page.head(cx), (1, 0));
    page.click(cx, "trailing-space");
    assert_eq!(page.texts(cx), ["text", ""]);
}

#[gpui_kit::test]
fn escape_drops_the_selection_and_never_takes_the_paragraph(cx: &mut TestAppContext) {
    let page = open(cx, "some text");
    page.select(cx, 0, 0..4);
    page.press(cx, "escape");
    assert_eq!((page.anchor(cx), page.head(cx)), ((0, 4), (0, 4)));
    page.press(cx, "escape");
    assert!(!page.read(cx, |e| e.page().has_selection()));
}

#[gpui_kit::test]
fn deleting_everything_leaves_an_empty_paragraph(cx: &mut TestAppContext) {
    let page = open(cx, "# Title\n\n- one\n\n---\n\n| a | b |\n| --- | --- |\n| 1 | 2 |");
    page.press(cx, "secondary-a backspace");
    assert_eq!(page.types(cx), [PARAGRAPH]);
    assert_eq!(page.texts(cx), [""]);
    page.write(cx, "again");
    assert_eq!(page.texts(cx), ["again"]);
}

// Backspace, Delete, Enter.

#[gpui_kit::test]
fn backspace_and_delete_join_paragraphs(cx: &mut TestAppContext) {
    let page = open(cx, "one\n\ntwo\n\nthree");
    page.caret_to(cx, 1, 0);
    page.press(cx, "backspace");
    assert_eq!(page.texts(cx), ["onetwo", "three"]);
    assert_eq!(page.head(cx), (0, 3));
    page.press(cx, "end delete");
    assert_eq!(page.texts(cx), ["onetwothree"]);
}

#[gpui_kit::test]
fn backspace_deletes_a_rule_above(cx: &mut TestAppContext) {
    let page = open(cx, "one\n\n---\n\ntwo");
    page.caret_to(cx, 2, 0);
    page.press(cx, "backspace");
    assert_eq!(page.texts(cx), ["one", "two"]);
}

#[gpui_kit::test]
fn enter_after_a_heading_is_a_paragraph_and_inside_it_two_headings(cx: &mut TestAppContext) {
    let page = open(cx, "# Heading");
    page.caret_to(cx, 0, 7);
    page.press(cx, "enter");
    page.write(cx, "text");
    assert_eq!(page.types(cx), [HEADING, PARAGRAPH]);
    page.caret_to(cx, 0, 4);
    page.press(cx, "enter");
    assert_eq!(page.types(cx), [HEADING, HEADING, PARAGRAPH]);
    assert_eq!(page.texts(cx), ["Head", "ing", "text"]);
}

// Lists.

#[gpui_kit::test]
fn enter_continues_a_list_and_ends_it_in_an_empty_item(cx: &mut TestAppContext) {
    let page = empty(cx);
    page.write(cx, "- one");
    page.press(cx, "enter");
    page.write(cx, "two");
    page.press(cx, "enter tab");
    assert_eq!(page.types(cx), [BULLET_LIST; 3]);
    assert_eq!(page.read(cx, |e| e.page().blocks()[2].indent), 1);
    page.press(cx, "enter");
    assert_eq!(page.read(cx, |e| e.page().blocks()[2].indent), 0);
    page.press(cx, "enter");
    assert_eq!(page.types(cx), [BULLET_LIST, BULLET_LIST, PARAGRAPH]);
}

#[gpui_kit::test]
fn a_click_on_the_box_ticks_a_to_do(cx: &mut TestAppContext) {
    let page = open(cx, "- [ ] one\n- [ ] two");
    let id = page.read(cx, |e| e.block_id_at(1)).unwrap();
    page.ui(cx, |_, window, cx| window.within(("block", id.0)).click("check", cx));
    assert!(page.markdown(cx).contains("- [x] two"));
    page.caret_to(cx, 0, 0);
    page.press(cx, "secondary-enter");
    assert!(page.markdown(cx).contains("- [x] one"));
}

#[gpui_kit::test]
fn a_closed_toggle_hides_what_is_in_it(cx: &mut TestAppContext) {
    let content = vec![
        BlockContent::new(TOGGLE, "toggle"),
        BlockContent::paragraph("inside").with_indent(1),
        BlockContent::paragraph("after"),
    ];
    let page = open_sized(cx, content, 1100., 800.);
    let was = page.read(cx, |e| e.block_bounds(1)).is_some_and(|b| b.size.height > px(0.));
    page.caret_to(cx, 0, 0);
    page.press(cx, "secondary-enter");
    let now = page.read(cx, |e| e.block_bounds(1)).is_some_and(|b| b.size.height > px(0.));
    assert_ne!(was, now);
    if now {
        page.press(cx, "secondary-enter");
    }
    page.press(cx, "end down");
    assert_eq!(page.head(cx).0, 2, "the caret passes over what is hidden");
}

// Whole paragraphs.

#[gpui_kit::test]
fn duplicate_move_and_delete_act_on_the_selected_paragraphs(cx: &mut TestAppContext) {
    let page = open(cx, "one\n\ntwo\n\nthree");
    page.caret_to(cx, 0, 1);
    page.press(cx, "shift-down secondary-shift-down");
    assert_eq!(page.texts(cx), ["three", "one", "two"]);
    assert_eq!((page.anchor(cx).0, page.head(cx).0), (1, 2));
    page.press(cx, "secondary-d");
    assert_eq!(page.texts(cx), ["three", "one", "two", "one", "two"]);
    assert_eq!((page.anchor(cx).0, page.head(cx).0), (3, 4));
    page.press(cx, "secondary-shift-backspace");
    assert_eq!(page.texts(cx), ["three", "one", "two"]);
}

#[gpui_kit::test]
fn type_keys_turn_paragraphs_and_back(cx: &mut TestAppContext) {
    let page = open(cx, "one\n\ntwo");
    page.press(cx, "secondary-a secondary-shift-7");
    assert_eq!(page.types(cx), [ORDERED_LIST; 2]);
    page.press(cx, "secondary-shift-7");
    assert_eq!(page.types(cx), [PARAGRAPH; 2]);
    page.press(cx, "secondary-alt-2");
    assert_eq!(page.types(cx), [HEADING; 2]);
    page.press(cx, "secondary-alt-0");
    assert_eq!(page.types(cx), [PARAGRAPH; 2]);
}

// Undo.

#[gpui_kit::test]
fn undo_and_redo_restore_text_and_caret(cx: &mut TestAppContext) {
    let page = open(cx, "start");
    page.press(cx, "secondary-z");
    assert_eq!(page.texts(cx), ["start"], "loading is not a step");
    page.press(cx, "secondary-end");
    page.write(cx, " more");
    page.press(cx, "enter");
    page.write(cx, "next");
    page.press(cx, "secondary-z");
    assert_eq!(page.texts(cx), ["start more", ""]);
    page.press(cx, "secondary-z");
    assert_eq!(page.texts(cx), ["start more"]);
    assert_eq!(page.head(cx), (0, 10));
    page.press(cx, "secondary-z");
    assert_eq!(page.texts(cx), ["start"]);
    page.press(cx, "secondary-shift-z secondary-y secondary-y");
    assert_eq!(page.texts(cx), ["start more", "next"]);
    page.press(cx, "secondary-z");
    page.write(cx, "x");
    page.press(cx, "secondary-y");
    assert_eq!(page.texts(cx), ["start more", "x"], "a new edit clears the redo");
}

// Typed shortcuts and marks.

#[gpui_kit::test]
fn typed_shortcuts_make_blocks_and_marks(cx: &mut TestAppContext) {
    for (typed, ty, text) in [
        ("## Head", HEADING, "Head"),
        ("1. first", ORDERED_LIST, "first"),
        ("[ ] do", TASK_LIST, "do"),
        ("> said", "blockquote", "said"),
    ] {
        let page = empty(cx);
        page.write(cx, typed);
        assert_eq!(page.types(cx), [ty], "{typed}");
        assert_eq!(page.texts(cx), [text], "{typed}");
    }
    let page = empty(cx);
    page.write(cx, "a **bold** and `code` b");
    assert_eq!(page.texts(cx), ["a bold and code b"]);
    assert!(page.marked(cx, 0, 2..6, MarkKind::Bold));
    assert!(page.marked(cx, 0, 11..15, MarkKind::Code));
    assert!(!page.marked(cx, 0, 16..17, MarkKind::Code));
}

#[gpui_kit::test]
fn mark_keys_work_on_a_selection_and_on_what_is_typed_next(cx: &mut TestAppContext) {
    let page = open(cx, "plain words");
    page.select(cx, 0, 0..5);
    page.press(cx, "secondary-b secondary-i");
    assert!(page.marked(cx, 0, 0..5, MarkKind::Bold) && page.marked(cx, 0, 0..5, MarkKind::Italic));
    page.press(cx, "secondary-r");
    assert!(!page.marked(cx, 0, 0..5, MarkKind::Bold));
    page.press(cx, "secondary-end secondary-u");
    page.write(cx, "!");
    assert!(page.marked(cx, 0, 11..12, MarkKind::Underline));
    assert!(!page.marked(cx, 0, 10..11, MarkKind::Underline));
}

#[gpui_kit::test]
fn the_link_box_completes_and_removes_an_address(cx: &mut TestAppContext) {
    let page = open(cx, "see here");
    page.select(cx, 0, 4..8);
    page.press(cx, "secondary-shift-k");
    assert!(page.shown(cx, "link-box"));
    page.write(cx, "example.com");
    page.press(cx, "enter");
    assert!(!page.shown(cx, "link-box"));
    assert!(page.marked(cx, 0, 4..8, MarkKind::Link("https://example.com".into())));
    page.select(cx, 0, 4..8);
    page.press(cx, "secondary-shift-k secondary-a backspace enter");
    assert_eq!(page.markdown(cx), "see here\n");
    page.select(cx, 0, 4..8);
    page.press(cx, "secondary-shift-k");
    page.write(cx, "other.com");
    page.press(cx, "escape");
    assert_eq!(page.markdown(cx), "see here\n");
    page.write(cx, "x");
    assert_eq!(page.texts(cx), ["see x"], "the page has the focus and its selection again");
}

// Clipboard.

#[gpui_kit::test]
fn copying_gives_plain_text_inside_and_markdown_across(cx: &mut TestAppContext) {
    let page = open(cx, "Hello world\n\nmiddle\n\nGoodbye now");
    page.select(cx, 0, 6..11);
    page.press(cx, "secondary-c");
    assert_eq!(page.copied(cx), "world");
    page.caret_to(cx, 0, 6);
    page.press(cx, "shift-down shift-down shift-home");
    for _ in 0..7 {
        page.press(cx, "shift-right");
    }
    page.press(cx, "secondary-c");
    let copied = page.copied(cx);
    assert!(copied == "world\n\nmiddle\n\nGoodbye", "{copied:?}");
    page.press(cx, "secondary-x");
    assert_eq!(page.texts(cx), ["Hello  now"]);
    page.press(cx, "secondary-z");
    assert_eq!(page.texts(cx).len(), 3);
}

#[gpui_kit::test]
fn pasting_one_line_is_inline_and_several_are_paragraphs(cx: &mut TestAppContext) {
    let page = open(cx, "ab");
    page.caret_to(cx, 0, 1);
    page.paste(cx, "日本");
    assert_eq!(page.texts(cx), ["a日本b"]);
    let page = empty(cx);
    page.paste(cx, "# Title\r\n- item\r\nplain");
    assert_eq!(page.types(cx), [HEADING, BULLET_LIST, PARAGRAPH]);
    assert_eq!(page.texts(cx), ["Title", "item", "plain"]);
}

#[gpui_kit::test]
fn a_copied_paragraph_pastes_with_its_type(cx: &mut TestAppContext) {
    let page = open(cx, "## Head\n\ntext\n");
    page.caret_to(cx, 0, 2);
    page.press(cx, "secondary-shift-c");
    assert_eq!(page.copied(cx).trim_end(), "## Head");
}

// Menus.

#[gpui_kit::test]
fn the_command_menu_filters_and_turns_the_paragraph(cx: &mut TestAppContext) {
    let page = open(cx, "text");
    page.press(cx, "secondary-end secondary-/");
    assert_eq!(page.texts(cx), ["text /"], "a space keeps it off the text");
    assert!(page.shown(cx, "menu"));
    let (menu, caret) = (page.ui(cx, |_, w, _| w.find("menu").bounds()), page.caret(cx));
    assert!(menu.top() >= caret.bottom(), "it hangs under the caret");
    page.write(cx, "H1");
    page.press(cx, "enter");
    assert!(!page.shown(cx, "menu"));
    assert_eq!(page.types(cx), [HEADING]);
    assert_eq!(page.texts(cx)[0].trim_end(), "text");
}

#[gpui_kit::test]
fn a_typed_slash_is_a_character(cx: &mut TestAppContext) {
    let page = empty(cx);
    page.write(cx, "/head");
    assert!(!page.shown(cx, "menu"));
    page.press(cx, "enter");
    assert_eq!(page.texts(cx), ["/head", ""]);
}

#[gpui_kit::test]
fn a_menu_closes_on_escape_no_match_and_a_moved_caret(cx: &mut TestAppContext) {
    let page = open(cx, "above\n\n");
    page.press(cx, "secondary-end enter secondary-/ escape");
    assert!(!page.shown(cx, "menu"));
    assert_eq!(page.texts(cx).last().unwrap(), "/");
    page.press(cx, "backspace secondary-/");
    page.write(cx, "zzz");
    assert!(!page.shown(cx, "menu"));
    page.press(cx, "enter secondary-/");
    assert!(page.shown(cx, "menu"));
    page.press(cx, "left");
    assert!(!page.shown(cx, "menu"));
}

#[gpui_kit::test]
fn the_emoji_and_mention_menus_insert_what_is_chosen(cx: &mut TestAppContext) {
    let page = empty(cx);
    page.write(cx, "go :");
    assert!(!page.shown(cx, "menu"), "a colon alone shows nothing");
    page.write(cx, "rocket");
    page.press(cx, "enter");
    assert_eq!(page.texts(cx)[0].trim_end(), "go 🚀");
    let page = empty(cx);
    page.write(cx, "@");
    assert!(page.shown(cx, "menu"));
    page.press(cx, "down enter");
    assert_eq!(page.texts(cx), ["@Alan Turing "]);
    page.press(cx, "secondary-a backspace");
    page.write(cx, "me@");
    assert!(!page.shown(cx, "menu"), "not inside a word");
}

#[gpui_kit::test]
fn the_table_command_leaves_a_paragraph_after_it(cx: &mut TestAppContext) {
    let page = empty(cx);
    page.press(cx, "secondary-/");
    page.write(cx, "table");
    page.press(cx, "enter");
    assert_eq!(page.types(cx), [TABLE, PARAGRAPH]);
    assert_eq!(page.read(cx, |e| {
        let rows = &e.page().blocks()[0].rows;
        (rows.len(), rows[0].len())
    }), (3, 3));
}

// Toolbar.

#[gpui_kit::test]
fn the_toolbar_stands_over_the_selection_and_keeps_it(cx: &mut TestAppContext) {
    let page = open(cx, "first\n\nsecond\n\nthird\n\nsome text to mark");
    assert!(!page.shown(cx, "toolbar"));
    page.select(cx, 3, 5..9);
    let bar = page.ui(cx, |_, window, _| window.find("toolbar").bounds());
    let left = page.read(cx, |e| e.caret_at(e.page().selection().anchor)).unwrap();
    assert!(bar.bottom() <= left.top());
    assert!((bar.left() - left.left()).abs() <= px(2.));
    page.click(cx, "mark-bold");
    assert!(page.marked(cx, 3, 5..9, MarkKind::Bold));
    assert_eq!((page.anchor(cx), page.head(cx)), ((3, 5), (3, 9)));
    page.write(cx, "x");
    assert_eq!(page.texts(cx)[3], "some x to mark", "the page still has the focus");
}

#[gpui_kit::test]
fn the_toolbar_goes_below_without_room_and_away_for_a_box(cx: &mut TestAppContext) {
    let page = open(cx, "some text\n\n```\ncode\n```");
    page.select(cx, 0, 0..4);
    let bar = page.ui(cx, |_, window, _| window.find("toolbar").bounds());
    let caret = page.caret(cx);
    assert!(bar.bottom() <= caret.top() || bar.top() >= caret.bottom());
    assert!(bar.top() >= px(0.));
    page.click(cx, "link");
    assert!(page.shown(cx, "link-box") && !page.shown(cx, "toolbar"));
    page.press(cx, "escape");
    page.select(cx, 1, 0..4);
    assert!(!page.shown(cx, "toolbar"), "not in code");
}

#[gpui_kit::test]
fn the_toolbar_stays_on_the_page_when_all_of_it_is_selected(cx: &mut TestAppContext) {
    let source = vec!["a line of text"; 80].join("\n\n");
    let page = open_sized(cx, markdown::parse(&source), 900., 500.);
    let on_page = |cx: &mut TestAppContext, id: &'static str| {
        let found = page.ui(cx, |_, window, _| window.find(id).bounds());
        assert!(found.top() >= px(0.) && found.bottom() <= px(500.), "{id}: {found:?}");
        found
    };
    page.press(cx, "secondary-end secondary-a");
    on_page(cx, "toolbar");
    for button in ["turn-into", "color", "more"] {
        page.click(cx, button);
        let (bar, list) = (on_page(cx, "toolbar"), on_page(cx, "toolbar-list"));
        assert!(list.top() >= bar.bottom() || list.bottom() <= bar.top(), "{button}");
        page.click(cx, button);
    }
}

#[gpui_kit::test]
fn the_toolbar_turns_and_colors(cx: &mut TestAppContext) {
    let page = open(cx, "some text");
    page.select(cx, 0, 0..4);
    page.click(cx, "turn-into");
    assert!(page.shown(cx, "toolbar-list"));
    page.press(cx, "escape");
    page.select(cx, 0, 0..4);
    page.click(cx, "more");
    page.click(cx, "mark-superscript");
    assert!(page.marked(cx, 0, 0..4, MarkKind::Superscript));
}

// The right-click menu.

#[gpui_kit::test]
fn a_right_click_moves_the_caret_and_its_menu_works_by_keys(cx: &mut TestAppContext) {
    let page = open(cx, "one two\n\nthree");
    let (inside, other) = (page.spot(cx, 0, 2), page.spot(cx, 1, 5));
    page.select(cx, 0, 0..4);
    page.mouse(cx, MouseButton::Right, inside, 1, false);
    assert!(page.read(cx, |e| e.context_menu_is_open()));
    assert_eq!((page.anchor(cx), page.head(cx)), ((0, 0), (0, 4)));
    page.press(cx, "down enter");
    assert_eq!(page.texts(cx), ["two", "three"]);
    assert_eq!(page.copied(cx), "one ");
    page.mouse(cx, MouseButton::Right, other, 1, false);
    page.press(cx, "escape");
    assert!(!page.read(cx, |e| e.context_menu_is_open()));
    page.write(cx, "!");
    assert_eq!(page.texts(cx), ["two", "three!"]);
}

#[gpui_kit::test]
fn the_right_click_menu_opens_its_submenus_by_keys(cx: &mut TestAppContext) {
    let page = open(cx, "one two");
    let at = page.spot(cx, 0, 2);
    page.mouse(cx, MouseButton::Right, at, 1, false);
    // Turn into is the sixth command, Heading 1 its second.
    page.press(cx, "down down down down down down right down enter");
    assert_eq!(page.types(cx), [HEADING]);
    assert!(!page.read(cx, |e| e.context_menu_is_open()));
    page.write(cx, "!");
    assert_eq!(page.texts(cx), ["on!e two"], "the page has the focus again");
}

// Comments.

#[gpui_kit::test]
fn a_comment_is_posted_and_opened_again_by_a_click(cx: &mut TestAppContext) {
    let page = open(cx, "read this part\n\nmore");
    let (inside, outside) = (page.spot(cx, 0, 7), page.spot(cx, 1, 2));
    page.select(cx, 0, 5..9);
    page.press(cx, "secondary-shift-m");
    assert!(page.shown(cx, "comment-box") && !page.shown(cx, "toolbar"));
    page.write(cx, "why?");
    page.press(cx, "enter");
    assert!(page.shown(cx, "comment-box"), "posting keeps it open");
    assert!(page.ui(cx, |_, w, _| w.try_find(("comment-message", 0usize)).is_some()));
    assert_eq!(page.threads(cx), [(0, "this".to_owned())]);
    page.click_text(cx, outside);
    assert!(!page.shown(cx, "comment-box"));
    page.click_text(cx, inside);
    assert!(page.shown(cx, "comment-box"));
    page.click(cx, "resolve-thread");
    assert!(!page.shown(cx, "comment-box"));
    assert_eq!(page.threads(cx), []);
    assert_eq!(page.markdown(cx), "read this part\n\nmore\n", "threads are not saved");
}

#[gpui_kit::test]
fn a_comment_without_a_message_is_discarded(cx: &mut TestAppContext) {
    let page = open(cx, "read this part");
    page.select(cx, 0, 5..9);
    page.press(cx, "secondary-shift-m escape");
    assert!(!page.shown(cx, "comment-box"));
    assert_eq!(page.threads(cx), []);
    assert_eq!((page.anchor(cx), page.head(cx)), ((0, 5), (0, 9)));
    page.write(cx, "that");
    assert_eq!(page.texts(cx), ["read that part"]);
}

#[gpui_kit::test]
fn next_and_previous_comment_wrap_and_threads_follow_the_text(cx: &mut TestAppContext) {
    let page = open(cx, "alpha\n\nbeta\n\ngamma");
    for ix in [0, 2] {
        page.select(cx, ix, 0..5);
        page.press(cx, "secondary-shift-m");
        page.write(cx, "note");
        page.press(cx, "enter escape");
    }
    page.caret_to(cx, 1, 0);
    page.press(cx, "secondary-alt-n");
    assert!(page.shown(cx, "comment-box"));
    let first = page.head(cx).0;
    page.press(cx, "secondary-alt-n");
    let second = page.head(cx).0;
    assert_ne!(first, second);
    page.press(cx, "secondary-alt-n");
    assert_eq!(page.head(cx).0, first, "it wraps around");
    page.press(cx, "secondary-alt-p");
    assert_eq!(page.head(cx).0, second);
    page.press(cx, "escape");
    page.caret_to(cx, 0, 2);
    page.press(cx, "enter");
    assert!(page.threads(cx).iter().any(|(ix, text)| *ix == 1 && text == "pha"));
    page.press(cx, "secondary-z");
    assert_eq!(page.threads(cx), [(0, "alpha".to_owned()), (2, "gamma".to_owned())]);
}

// Code, tables, images.

#[gpui_kit::test]
fn code_takes_text_as_it_is_and_two_empty_lines_leave_it(cx: &mut TestAppContext) {
    let page = empty(cx);
    page.press(cx, "secondary-alt-c");
    page.write(cx, "**a** :rocket");
    assert!(!page.shown(cx, "menu"));
    assert_eq!(page.texts(cx), ["**a** :rocket"]);
    page.press(cx, "home tab");
    assert!(page.texts(cx)[0].starts_with([' ', '\t']));
    page.press(cx, "shift-tab end enter");
    page.paste(cx, "# x\n- y");
    assert_eq!(page.texts(cx), ["**a** :rocket\n# x\n- y"]);
    page.press(cx, "enter enter enter");
    page.write(cx, "out");
    assert_eq!(page.types(cx), [CODE_BLOCK, PARAGRAPH]);
    assert_eq!(page.texts(cx), ["**a** :rocket\n# x\n- y", "out"]);
}

#[gpui_kit::test]
fn a_table_is_typed_in_cell_by_cell(cx: &mut TestAppContext) {
    let page = open(cx, "| a | b |\n| --- | --- |\n| 1 | 2 |\n\nafter");
    page.caret_to(cx, 1, 0);
    page.press(cx, "up");
    let cell = page.read(cx, |e| e.page().cell());
    assert_eq!(cell.map(|(ix, _)| ix), Some(0));
    page.press(cx, "shift-tab shift-tab shift-tab shift-tab end");
    page.write(cx, "A");
    page.press(cx, "tab end");
    page.write(cx, "B");
    page.press(cx, "enter");
    page.write(cx, "C");
    let rows = |page: &Harness, cx: &mut TestAppContext| {
        page.read(cx, |e| e.page().blocks()[0].rows.clone())
    };
    assert_eq!(rows(&page, cx)[0], ["aA", "bB\nC"]);
    page.press(cx, "tab home backspace");
    assert_eq!(rows(&page, cx)[1], ["1", "2"], "Backspace at a cell's start does nothing");
    page.press(cx, "tab tab");
    page.write(cx, "new");
    assert_eq!(rows(&page, cx).len(), 3);
    assert_eq!(rows(&page, cx)[2][0], "new");
    page.press(cx, "secondary-alt-]");
    assert_eq!(rows(&page, cx)[0].len(), 3);
    page.press(cx, "secondary-alt-shift-backspace secondary-alt-backspace");
    let left = rows(&page, cx);
    assert_eq!((left.len(), left[0].len()), (2, 2));
}

#[gpui_kit::test]
fn composing_in_a_cell_grows_its_row(cx: &mut TestAppContext) {
    let page = open_sized(cx, vec![table_content(&[["a", "b"], ["1", "2"]])], 420., 700.);
    page.edit(cx, |editor, window, cx| editor.focus_last_block(window, cx));
    page.press(cx, "secondary-home");
    if page.read(cx, |e| e.page().cell()).is_none() {
        page.press(cx, "down");
    }
    let height = page.block(cx, 0).size.height;
    page.compose(cx, &"かな".repeat(30));
    assert!(page.block(cx, 0).size.height > height);
    page.commit(cx, "漢字");
    assert!(page.markdown(cx).contains("漢字"));
    assert_eq!(page.block(cx, 0).size.height, height);
}

#[gpui_kit::test]
fn escape_in_a_cell_selects_the_table(cx: &mut TestAppContext) {
    let page = open(cx, "| a | b |\n| --- | --- |\n| 1 | 2 |\n\nafter");
    page.caret_to(cx, 1, 0);
    page.press(cx, "up escape backspace");
    assert!(!page.types(cx).iter().any(|ty| ty == TABLE));
    assert!(page.texts(cx).contains(&"after".to_owned()));
}

#[gpui_kit::test]
fn an_image_without_a_source_is_a_box_to_click(cx: &mut TestAppContext) {
    let page = empty(cx);
    page.press(cx, "secondary-shift-i");
    assert_eq!(page.types(cx), [IMAGE, PARAGRAPH]);
    let rem = page.editor.read_with(cx, |_, cx| cx.editor_theme().rems(1.));
    let id = page.read(cx, |e| e.block_id_at(0)).unwrap();
    let height = page.ui(cx, |_, window, _| {
        window.within(("block", id.0)).find("image-upload").bounds().size.height
    });
    assert_eq!(height, rem * 7.5);
}

#[gpui_kit::test]
fn a_page_with_a_picture_that_cannot_be_read_is_still_drawn_and_edited(cx: &mut TestAppContext) {
    let page = open(cx, "before\n\n![a cat](missing/cat.png)\n\nafter");
    assert_eq!(page.types(cx), [PARAGRAPH, IMAGE, PARAGRAPH]);
    let first = page.block(cx, 1);
    assert!(first.size.height > px(0.));
    page.caret_to(cx, 2, 5);
    page.write(cx, "!");
    assert_eq!(page.texts(cx)[2], "after!");
    assert_eq!(page.block(cx, 1), first, "the picture stays where it was");
    assert!(page.block(cx, 2).top() >= first.bottom());
}

#[gpui_kit::test]
fn a_rule_goes_after_a_paragraph_with_text(cx: &mut TestAppContext) {
    let page = open(cx, "text");
    page.press(cx, "secondary-end secondary-alt-h");
    assert_eq!(page.types(cx), [PARAGRAPH, HORIZONTAL_RULE, PARAGRAPH]);
    assert_eq!(page.head(cx).0, 2);
}

// Layout.

/// Every paragraph holds the last line of its text and none overlaps the next.
fn assert_holds_its_text(page: &Harness, cx: &mut TestAppContext, what: &str) {
    let count = page.read(cx, |e| e.block_count());
    for ix in 0..count {
        let len = page.texts(cx)[ix].len();
        page.caret_to(cx, ix, len);
        let (caret, bounds) = (page.caret(cx), page.block(cx, ix));
        assert!(
            caret.bottom() <= bounds.bottom() + px(0.5) && caret.top() >= bounds.top() - px(0.5),
            "{what}: the end of paragraph {ix} at {caret:?} is outside {bounds:?}"
        );
        if ix + 1 < count {
            let next = page.read(cx, |e| e.block_bounds(ix + 1)).unwrap();
            assert!(next.top() >= bounds.bottom(), "{what}: {ix} runs into the next");
        }
    }
}

fn mixed() -> Vec<BlockContent> {
    let long = "Some words to wrap 日本語の長い文章です。".repeat(4);
    vec![
        BlockContent::new(HEADING, &long).with_attrs(BlockAttrs::level(1)),
        BlockContent::paragraph(format!("   {long}")),
        BlockContent::new(BULLET_LIST, &long),
        BlockContent::new(BULLET_LIST, &long).with_indent(2),
        BlockContent::new(CALLOUT, &long),
        BlockContent::new(CODE_BLOCK, "fn main() {\n    let x = 1;\n}")
            .with_attrs(BlockAttrs::language("rust")),
        BlockContent::paragraph("end"),
    ]
}

#[gpui_kit::test]
fn a_paragraph_is_as_high_as_its_text_at_every_zoom_and_width(cx: &mut TestAppContext) {
    for width in [420., 1100.] {
        let page = open_sized(cx, mixed(), width, 2400.);
        page.ui(cx, |_, window, cx| window.dispatch_action(Box::new(ZoomReset), cx));
        for _ in 0..4 {
            page.ui(cx, |_, window, cx| window.dispatch_action(Box::new(ZoomOut), cx));
        }
        for step in 0..7 {
            assert_holds_its_text(&page, cx, &format!("{width} px, step {step}"));
            page.ui(cx, |_, window, cx| window.dispatch_action(Box::new(ZoomIn), cx));
        }
    }
}

#[gpui_kit::test]
fn a_paragraph_grows_with_each_character_typed(cx: &mut TestAppContext) {
    let content = vec![BlockContent::paragraph(""), BlockContent::paragraph("below")];
    let page = open_sized(cx, content, 420., 700.);
    page.caret_to(cx, 0, 0);
    let first = page.block(cx, 0).size.height;
    for character in "  typed words that wrap 日本語もここで折り返しますから長く".chars() {
        page.write(cx, &character.to_string());
        let (caret, bounds, next) = (page.caret(cx), page.block(cx, 0), page.block(cx, 1));
        assert!(caret.bottom() <= bounds.bottom() + px(0.5));
        assert!(next.top() >= bounds.bottom());
    }
    assert!(page.block(cx, 0).size.height > first);
}

#[gpui_kit::test]
fn drawing_again_moves_nothing(cx: &mut TestAppContext) {
    let page = open_sized(cx, mixed(), 600., 2400.);
    let places = |page: &Harness, cx: &mut TestAppContext| {
        page.ui(cx, |_, _, _| {});
        page.read(cx, |e| (0..e.block_count()).map(|ix| e.block_bounds(ix)).collect::<Vec<_>>())
    };
    let before = places(&page, cx);
    page.select(cx, 1, 0..10);
    assert_eq!(places(&page, cx), before);
}

#[gpui_kit::test]
fn the_caret_stays_in_view(cx: &mut TestAppContext) {
    let source = (0..200).map(|n| format!("line {n}\n\n")).collect::<String>();
    let page = open(cx, &source);
    assert_eq!(page.read(cx, |e| e.scrolled()), px(0.));
    page.press(cx, "secondary-end");
    let caret = page.caret(cx);
    assert!(caret.top() >= px(0.) && caret.bottom() <= px(800.), "{caret:?}");
    page.press(cx, "enter");
    page.write(cx, "typed");
    let caret = page.caret(cx);
    assert!(caret.top() >= px(0.) && caret.bottom() <= px(800.), "{caret:?}");
    page.press(cx, "secondary-home");
    let caret = page.caret(cx);
    assert!(caret.top() >= px(0.) && caret.bottom() <= px(800.), "{caret:?}");
}

#[gpui_kit::test]
fn the_wheel_scrolls_and_leaves_the_caret_where_it_is(cx: &mut TestAppContext) {
    let source = (0..200).map(|n| format!("line {n}\n\n")).collect::<String>();
    let page = open(cx, &source);
    page.caret_to(cx, 0, 0);
    page.ui(cx, |_, window, cx| {
        let down = ScrollDelta::Pixels(point(px(0.), px(-500.)));
        window.scroll("riffly-editor", down, cx);
    });
    assert_eq!(page.read(cx, |e| e.scrolled()).abs(), px(500.));
    assert_eq!(page.head(cx), (0, 0));
}

#[gpui_kit::test]
fn typing_in_a_document_of_thousands_of_paragraphs_lays_out_only_the_typed_one(
    cx: &mut TestAppContext,
) {
    let content = (0..5000)
        .map(|n| BlockContent::paragraph(format!("Paragraph {n} with a few words in it. ").repeat(4)))
        .collect();
    let page = open_sized(cx, content, 1100., 800.);
    page.caret_to(cx, 2500, 0);
    // The rest is laid out in spare time after opening; wait until it is.
    let mut before = usize::MAX;
    while before != page.read(cx, |e| e.layouts()) {
        before = page.read(cx, |e| e.layouts());
        page.ui(cx, |_, window, cx| window.render_frame(cx));
    }
    let started = std::time::Instant::now();
    for _ in 0..50 {
        page.write(cx, "x");
    }
    let per_key = started.elapsed() / 50;
    let laid_out = page.read(cx, |e| e.layouts()) - before;
    println!("before: {before}, for 50 keys: {laid_out}, one key: {per_key:?}");
    assert!(laid_out <= 100, "{laid_out} paragraphs laid out for 50 keys");
    assert!(page.texts(cx)[2500].starts_with(&"x".repeat(50)));
    // Several frames are drawn for each key here; a debug build on a busy
    // machine is still far under this unless all paragraphs are laid out.
    assert!(per_key < std::time::Duration::from_millis(250), "{per_key:?} for a key");
}

// Appearance.

#[gpui_kit::test]
fn zoom_steps_and_the_theme_keeps_the_size(cx: &mut TestAppContext) {
    let page = open(cx, "text");
    let look = |page: &Harness, cx: &mut TestAppContext| {
        page.editor.read_with(cx, |_, cx| (cx.editor_theme().rems(1.), cx.editor_theme().is_dark()))
    };
    page.press(cx, "secondary-0");
    let (normal, dark) = look(&page, cx);
    assert_eq!(normal, px(16.));
    page.press(cx, "secondary-= secondary-=");
    assert_eq!(look(&page, cx).0, px(20.));
    page.press(cx, "secondary-shift-l");
    assert_eq!(look(&page, cx), (px(20.), !dark));
    page.press(cx, "secondary--");
    assert_eq!(look(&page, cx).0, px(18.));
    for _ in 0..9 {
        page.press(cx, "secondary--");
    }
    assert_eq!(look(&page, cx).0, px(13.));
}

#[gpui_kit::test]
fn every_color_theme_can_be_applied(cx: &mut TestAppContext) {
    let page = open(cx, "# Head\n\n`code` and [link](https://example.com)");
    for scheme in theme::COLOR_THEMES {
        cx.update(|cx| theme::apply_color_theme(scheme.id, cx)).unwrap();
        page.ui(cx, |_, _, _| {});
    }
    assert_eq!(page.texts(cx).len(), 2);
}

// What the shell uses.

#[gpui_kit::test]
fn the_outline_follows_the_headings(cx: &mut TestAppContext) {
    let source = format!("# One\n\n{}\n\n## Two\n\nend", "text\n\n".repeat(80));
    let page = open(cx, &source);
    assert_eq!(page.read(cx, |e| e.outline().len()), 2);
    let last = page.read(cx, |e| e.block_count()) - 2;
    let id = page.read(cx, |e| e.block_id_at(last)).unwrap();
    page.edit(cx, |editor, window, cx| editor.reveal_block(id, window, cx));
    let bounds = page.block(cx, last);
    assert!(bounds.top() >= px(0.) && bounds.bottom() <= px(800.), "{bounds:?}");
}
