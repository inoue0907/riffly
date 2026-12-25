//! The editing rules, without a window.

use std::time::{Duration, Instant};

use super::*;
use crate::editor::block::{BlockAttrs, table_content};
use crate::editor::history::{History, Step};
use crate::editor::mark::MarkList;
use crate::editor::markdown;

fn page(blocks: &[(&'static str, &str)]) -> Page {
    Page::new(blocks.iter().map(|(ty, text)| BlockContent::new(*ty, *text)).collect())
}

fn paragraphs(texts: &[&str]) -> Page {
    Page::new(texts.iter().map(|text| BlockContent::paragraph(*text)).collect())
}

fn texts(page: &Page) -> Vec<&str> {
    page.blocks().iter().map(|block| block.text.as_str()).collect()
}

fn kinds(page: &Page) -> Vec<(&str, &str)> {
    page.blocks().iter().map(|block| (block.ty.as_ref(), block.text.as_str())).collect()
}

fn indents(page: &Page) -> Vec<usize> {
    page.blocks().iter().map(|block| block.indent).collect()
}

fn caret(page: &mut Page, block: usize, offset: usize) {
    page.place_caret(Position::new(block, offset));
}

fn select(page: &mut Page, from: (usize, usize), to: (usize, usize)) {
    page.select(Selection {
        anchor: Position::new(from.0, from.1),
        head: Position::new(to.0, to.1),
    });
}

/// Types as the keyboard does: a character, then whatever it completes.
fn type_in(page: &mut Page, text: &str) {
    for ch in text.chars() {
        page.insert_text(&ch.to_string());
        page.apply_shortcut();
    }
}

fn typed(text: &str) -> Page {
    let mut page = paragraphs(&[""]);
    type_in(&mut page, text);
    page
}

// ---- typing and deleting --------------------------------------------------

#[test]
fn an_empty_document_is_one_empty_paragraph() {
    let page = Page::new(Vec::new());
    assert!(page.is_empty());
    assert_eq!(page.len(), 1);
}

#[test]
fn delete_and_backspace_take_whole_characters_as_a_reader_sees_them() {
    let family = "👨‍👩‍👧";
    let mut page = paragraphs(&[&format!("日本{family}か\u{3099}")]);
    let end = page.text_end(0);
    page.place_caret(end);
    page.delete(Unit::Grapheme, false);
    assert_eq!(texts(&page), [format!("日本{family}")]);
    page.delete(Unit::Grapheme, false);
    assert_eq!(texts(&page), ["日本"]);
    caret(&mut page, 0, 0);
    page.delete(Unit::Grapheme, true);
    assert_eq!(texts(&page), ["本"]);
}

#[test]
fn moving_steps_over_an_emoji_and_across_paragraphs() {
    let mut page = paragraphs(&["a🇯🇵", "b"]);
    page.move_by(Unit::Grapheme, true, false);
    page.move_by(Unit::Grapheme, true, false);
    assert_eq!(page.head(), Position::new(0, 9));
    page.move_by(Unit::Grapheme, true, false);
    assert_eq!(page.head(), Position::new(1, 0));
    page.move_by(Unit::Grapheme, false, false);
    assert_eq!(page.head(), Position::new(0, 9));
}

#[test]
fn a_plain_arrow_leaves_the_selection_at_the_end_it_points_to() {
    let mut page = paragraphs(&["hello", "world"]);
    select(&mut page, (0, 1), (1, 3));
    page.move_by(Unit::Grapheme, false, false);
    assert_eq!(page.selection(), Selection::caret(Position::new(0, 1)));
    select(&mut page, (0, 1), (1, 3));
    page.move_by(Unit::Grapheme, true, false);
    assert_eq!(page.selection(), Selection::caret(Position::new(1, 3)));
}

#[test]
fn shift_and_an_arrow_cross_paragraphs_with_the_caret_at_the_moving_end() {
    let mut page = paragraphs(&["ab", "cd"]);
    caret(&mut page, 0, 1);
    for _ in 0..3 {
        page.move_by(Unit::Grapheme, true, true);
    }
    assert_eq!(page.selection().anchor, Position::new(0, 1));
    assert_eq!(page.head(), Position::new(1, 1));
    page.insert_text("X");
    assert_eq!(texts(&page), ["aXd"]);
    assert_eq!(page.head(), Position::new(0, 2));
}

#[test]
fn a_selection_made_backwards_is_replaced_whole_too() {
    let mut page = paragraphs(&["hello", "middle", "world"]);
    select(&mut page, (2, 2), (0, 3));
    assert_eq!(page.head(), Position::new(0, 3));
    page.insert_text("-");
    assert_eq!(texts(&page), ["hel-rld"]);
}

#[test]
fn deleting_from_a_heading_into_text_keeps_the_heading() {
    let mut page = page(&[(types::HEADING, "Title"), (types::PARAGRAPH, "body")]);
    select(&mut page, (0, 2), (1, 2));
    page.delete(Unit::Grapheme, false);
    assert_eq!(kinds(&page), [(types::HEADING, "Tidy")]);
}

#[test]
fn deleting_everything_leaves_an_empty_paragraph() {
    let mut page = page(&[(types::HEADING, "Title"), (types::BULLET_LIST, "item")]);
    page.select_all();
    page.delete(Unit::Grapheme, false);
    assert!(page.is_empty());
    assert_eq!(page.head(), Position::default());
}

#[test]
fn typing_over_a_rule_leaves_a_paragraph_with_the_text() {
    let mut page = page(&[
        (types::PARAGRAPH, "a"),
        (types::HORIZONTAL_RULE, ""),
        (types::PARAGRAPH, "b"),
    ]);
    caret(&mut page, 1, 0);
    assert!(page.has_selection());
    page.insert_text("x");
    assert_eq!(texts(&page), ["a", "x", "b"]);
    assert_eq!(page.blocks()[1].ty, types::PARAGRAPH);
}

#[test]
fn backspace_at_the_start_lifts_then_unstyles_then_joins() {
    let mut page = page(&[(types::BULLET_LIST, "one"), (types::BULLET_LIST, "two")]);
    caret(&mut page, 1, 0);
    page.nest(Nest::Deeper);
    page.delete(Unit::Grapheme, false);
    assert_eq!(indents(&page), [0, 0]);
    assert_eq!(page.blocks()[1].ty, types::BULLET_LIST);
    page.delete(Unit::Grapheme, false);
    assert_eq!(page.blocks()[1].ty, types::PARAGRAPH);
    page.delete(Unit::Grapheme, false);
    assert_eq!(kinds(&page), [(types::BULLET_LIST, "onetwo")]);
    assert_eq!(page.head(), Position::new(0, 3));
}

#[test]
fn backspace_and_delete_beside_a_rule_remove_it() {
    let blocks = [
        (types::PARAGRAPH, "a"),
        (types::HORIZONTAL_RULE, ""),
        (types::PARAGRAPH, "b"),
    ];
    let mut after = page(&blocks);
    caret(&mut after, 2, 0);
    after.delete(Unit::Grapheme, false);
    assert_eq!(texts(&after), ["a", "b"]);
    assert_eq!(after.head(), Position::new(1, 0));

    let mut before = page(&blocks);
    caret(&mut before, 0, 1);
    before.delete(Unit::Grapheme, true);
    assert_eq!(texts(&before), ["a", "b"]);
    before.delete(Unit::Grapheme, true);
    assert_eq!(texts(&before), ["ab"]);
}

#[test]
fn deleting_by_word_takes_the_word_before_the_caret() {
    let mut page = paragraphs(&["one two"]);
    caret(&mut page, 0, 7);
    page.delete(Unit::Word, false);
    assert_eq!(texts(&page), ["one "]);
    caret(&mut page, 0, 0);
    page.delete(Unit::Word, true);
    assert!(!texts(&page)[0].contains("one"));
}

// ---- Enter ----------------------------------------------------------------

#[test]
fn enter_splits_text_and_its_marks() {
    let mut page = paragraphs(&["hello world"]);
    select(&mut page, (0, 3), (0, 8));
    page.toggle_mark(MarkKind::Bold);
    caret(&mut page, 0, 5);
    page.split();
    assert_eq!(texts(&page), ["hello", " world"]);
    assert!(page.blocks()[0].marks.has(&MarkKind::Bold, &(3..5)));
    assert!(page.blocks()[1].marks.has(&MarkKind::Bold, &(0..3)));
}

#[test]
fn enter_goes_on_with_a_list_but_not_with_a_tick() {
    let mut page = page(&[(types::TASK_LIST, "done")]);
    page.flip(0);
    caret(&mut page, 0, 4);
    page.split();
    assert_eq!(page.blocks()[1].ty, types::TASK_LIST);
    assert!(page.blocks()[0].attrs.checked);
    assert!(!page.blocks()[1].attrs.checked);
    page.split();
    assert_eq!(page.blocks()[1].ty, types::PARAGRAPH);
    assert_eq!(page.len(), 2);
}

#[test]
fn enter_after_a_heading_starts_text_and_inside_one_makes_two() {
    let mut end = page(&[(types::HEADING, "Title")]);
    caret(&mut end, 0, 5);
    end.split();
    assert_eq!(kinds(&end), [(types::HEADING, "Title"), (types::PARAGRAPH, "")]);

    let mut middle = page(&[(types::HEADING, "Title")]);
    caret(&mut middle, 0, 2);
    middle.split();
    assert_eq!(kinds(&middle), [(types::HEADING, "Ti"), (types::HEADING, "tle")]);
}

#[test]
fn enter_replaces_a_selection_across_paragraphs() {
    let mut page = paragraphs(&["hello", "world"]);
    select(&mut page, (0, 2), (1, 3));
    page.split();
    assert_eq!(texts(&page), ["he", "ld"]);
    assert_eq!(page.head(), Position::new(1, 0));
}

#[test]
fn enter_twice_at_the_end_of_code_leaves_it() {
    let mut page = page(&[(types::CODE_BLOCK, "let a;")]);
    caret(&mut page, 0, 6);
    page.split();
    page.split();
    assert_eq!(page.len(), 1);
    page.split();
    assert_eq!(kinds(&page), [(types::CODE_BLOCK, "let a;"), (types::PARAGRAPH, "")]);
}

// ---- lists and whole paragraphs -------------------------------------------

#[test]
fn a_list_item_nests_one_level_below_the_one_above() {
    let mut page = page(&[
        (types::BULLET_LIST, "a"),
        (types::BULLET_LIST, "b"),
        (types::BULLET_LIST, "c"),
    ]);
    caret(&mut page, 0, 0);
    assert!(!page.nest(Nest::Deeper));
    caret(&mut page, 1, 0);
    assert!(page.nest(Nest::Deeper));
    assert!(!page.nest(Nest::Deeper));
    select(&mut page, (0, 0), (2, 1));
    page.nest(Nest::Out);
    assert_eq!(indents(&page), [0, 0, 0]);
    assert_eq!(page.blocks()[0].ty, types::PARAGRAPH);
    assert_eq!(page.blocks()[2].ty, types::PARAGRAPH);
}

#[test]
fn numbers_go_on_past_nested_items_and_start_where_told() {
    let mut page = page(&[
        (types::ORDERED_LIST, "a"),
        (types::ORDERED_LIST, "inner"),
        (types::ORDERED_LIST, "b"),
        (types::PARAGRAPH, "stop"),
        (types::ORDERED_LIST, "again"),
    ]);
    page.set_attrs(0, |attrs| attrs.start = Some(5));
    caret(&mut page, 1, 0);
    page.nest(Nest::Deeper);
    let numbers = page.numbers();
    assert_eq!([numbers[0], numbers[1], numbers[2], numbers[4]], [5, 1, 6, 1]);
}

#[test]
fn turning_into_the_same_type_turns_back() {
    let mut page = paragraphs(&["a", "b"]);
    select(&mut page, (0, 0), (1, 1));
    page.set_type(types::BULLET_LIST, 0);
    assert_eq!(kinds(&page), [(types::BULLET_LIST, "a"), (types::BULLET_LIST, "b")]);
    page.set_type(types::BULLET_LIST, 0);
    assert_eq!(kinds(&page), [(types::PARAGRAPH, "a"), (types::PARAGRAPH, "b")]);
    page.set_type(types::HEADING, 1);
    page.set_type(types::HEADING, 2);
    assert_eq!(page.blocks()[1].attrs.level, 2);
}

#[test]
fn whole_paragraphs_are_copied_moved_and_deleted_together() {
    let mut page = paragraphs(&["a", "b", "c"]);
    select(&mut page, (0, 1), (1, 0));
    page.duplicate();
    assert_eq!(texts(&page), ["a", "b", "a", "b", "c"]);
    assert_eq!(page.touched(), 2..4);
    page.move_paragraphs(true);
    assert_eq!(texts(&page), ["a", "b", "c", "a", "b"]);
    assert!(!page.move_paragraphs(true));
    page.move_paragraphs(false);
    page.move_paragraphs(false);
    assert_eq!(texts(&page), ["a", "a", "b", "b", "c"]);
    page.delete_paragraphs();
    assert_eq!(texts(&page), ["a", "b", "c"]);
    let mut ids: Vec<u64> = page.blocks().iter().map(|block| block.id.0).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 3);
}

#[test]
fn a_closed_toggle_hides_what_is_nested_and_the_caret_skips_it() {
    let mut page = page(&[
        (types::TOGGLE, "more"),
        (types::PARAGRAPH, "hidden"),
        (types::PARAGRAPH, "after"),
    ]);
    page.block_mut(1).indent = 1;
    caret(&mut page, 1, 3);
    page.flip(0);
    assert!(page.is_hidden(1));
    assert_eq!(page.head().block, 0);
    let end = page.text_end(0);
    page.place_caret(end);
    page.move_by(Unit::Grapheme, true, false);
    assert_eq!(page.head(), Position::new(2, 0));
}

#[test]
fn an_object_replaces_an_empty_paragraph_and_leaves_one_after() {
    let mut page = paragraphs(&["a", ""]);
    caret(&mut page, 0, 1);
    page.insert_object(BlockContent::new(types::HORIZONTAL_RULE, ""));
    assert_eq!(
        kinds(&page),
        [(types::PARAGRAPH, "a"), (types::HORIZONTAL_RULE, ""), (types::PARAGRAPH, "")]
    );
    assert_eq!(page.head(), Position::new(2, 0));
    page.insert_object(BlockContent::new(types::IMAGE, ""));
    assert_eq!(page.blocks()[2].ty, types::IMAGE);
    assert_eq!(page.len(), 4);
}

// ---- marks ----------------------------------------------------------------

#[test]
fn a_mark_goes_on_exactly_the_selection_and_off_only_when_all_has_it() {
    let mut page = paragraphs(&["hello", "world"]);
    select(&mut page, (0, 1), (0, 3));
    page.toggle_mark(MarkKind::Bold);
    select(&mut page, (0, 2), (1, 2));
    assert!(!page.is_marked(&MarkKind::Bold));
    page.toggle_mark(MarkKind::Bold);
    assert!(page.blocks()[0].marks.has(&MarkKind::Bold, &(1..5)));
    assert!(page.blocks()[1].marks.has(&MarkKind::Bold, &(0..2)));
    assert!(!page.blocks()[1].marks.has(&MarkKind::Bold, &(0..3)));
    page.toggle_mark(MarkKind::Bold);
    assert!(page.blocks()[0].marks.has(&MarkKind::Bold, &(1..2)));
    assert!(page.blocks()[1].marks.is_empty());
}

#[test]
fn a_mark_with_only_a_caret_is_for_what_is_typed_next() {
    let mut page = paragraphs(&["ab"]);
    caret(&mut page, 0, 1);
    assert!(!page.toggle_mark(MarkKind::Italic));
    page.insert_text("x");
    assert!(page.blocks()[0].marks.has(&MarkKind::Italic, &(1..2)));
    page.toggle_mark(MarkKind::Bold);
    caret(&mut page, 0, 3);
    page.insert_text("y");
    assert!(!page.blocks()[0].marks.has(&MarkKind::Bold, &(3..4)));
}

#[test]
fn clearing_keeps_comments_and_mentions() {
    let marks = MarkList::from_marks(vec![
        crate::editor::mark::Mark::new(MarkKind::Bold, 0..5),
        crate::editor::mark::Mark::new(MarkKind::Mention("Ada".into()), 0..2),
        crate::editor::mark::Mark::new(MarkKind::Comment(ThreadId(1)), 1..4),
    ]);
    let mut page = Page::new(vec![BlockContent::paragraph("hello").with_marks(marks)]);
    select(&mut page, (0, 0), (0, 5));
    page.clear_marks();
    let left: Vec<_> = page.blocks()[0].marks.iter().map(|mark| mark.kind.clone()).collect();
    assert_eq!(left.len(), 2);
    assert!(!left.contains(&MarkKind::Bold));
}

#[test]
fn a_link_gets_a_scheme_and_can_be_changed_from_inside_it() {
    let mut page = paragraphs(&["see here"]);
    select(&mut page, (0, 4), (0, 8));
    page.set_link("example.com");
    caret(&mut page, 0, 6);
    let (range, address) = page.link().unwrap();
    assert_eq!((range, address.as_ref()), (4..8, "https://example.com"));
    page.set_link("mailto:a@b.c");
    assert_eq!(page.link().unwrap().1.as_ref(), "mailto:a@b.c");
    page.set_link("");
    assert!(page.link().is_none());
}

// ---- typed shortcuts ------------------------------------------------------

#[test]
fn prefixes_become_blocks() {
    for (typed_text, ty) in [
        ("# a", types::HEADING),
        ("- a", types::BULLET_LIST),
        ("* a", types::BULLET_LIST),
        ("1. a", types::ORDERED_LIST),
        ("[] a", types::TASK_LIST),
        ("[ ] a", types::TASK_LIST),
        ("> a", types::BLOCKQUOTE),
    ] {
        assert_eq!(kinds(&typed(typed_text)), [(ty, "a")], "{typed_text}");
    }
    assert_eq!(typed("### a").blocks()[0].attrs.level, 3);
    assert_eq!(typed("7. a").blocks()[0].attrs.start, Some(7));
    assert!(typed("[x] a").blocks()[0].attrs.checked);
    assert_eq!(kinds(&typed("```rust ")), [(types::CODE_BLOCK, "")]);
    assert_eq!(typed("```rust ").blocks()[0].attrs.language.as_deref(), Some("rust"));
    assert_eq!(texts(&typed("a# b")), ["a# b"]);
}

#[test]
fn a_fence_and_enter_start_code() {
    let mut page = typed("```js");
    page.split();
    assert_eq!(kinds(&page), [(types::CODE_BLOCK, "")]);
    assert_eq!(page.blocks()[0].attrs.language.as_deref(), Some("js"));
}

#[test]
fn three_dashes_become_a_rule() {
    for text in ["---", "___", "***"] {
        let page = typed(text);
        assert_eq!(kinds(&page), [(types::HORIZONTAL_RULE, ""), (types::PARAGRAPH, "")], "{text}");
        assert_eq!(page.head(), Position::new(1, 0));
    }
}

#[test]
fn inline_delimiters_become_marks_and_plain_text_follows() {
    for (text, kind) in [
        ("a **bold** b", MarkKind::Bold),
        ("a __bold__ b", MarkKind::Bold),
        ("a *bold* b", MarkKind::Italic),
        ("a _bold_ b", MarkKind::Italic),
        ("a ~~bold~~ b", MarkKind::Strike),
        ("a `bold` b", MarkKind::Code),
        ("a ==bold== b", MarkKind::Highlight(None)),
    ] {
        let page = typed(text);
        assert_eq!(texts(&page), ["a bold b"], "{text}");
        let marks: Vec<_> = page.blocks()[0].marks.iter().cloned().collect();
        assert_eq!(marks, [crate::editor::mark::Mark::new(kind, 2..6)], "{text}");
    }
    assert_eq!(texts(&typed("2 * 3 * 4")), ["2 * 3 * 4"]);
    assert_eq!(texts(&typed("snake_case_name")), ["snake_case_name"]);
}

#[test]
fn symbols_are_replaced_as_typed_but_not_in_code() {
    assert_eq!(
        texts(&typed("(c) (r) (tm) ... <- -> != <= >= +/- a--b")),
        ["© ® ™ … ← → ≠ ≤ ≥ ± a–b"]
    );
    let mut page = page(&[(types::CODE_BLOCK, "")]);
    type_in(&mut page, "# a->b");
    assert_eq!(kinds(&page), [(types::CODE_BLOCK, "# a->b")]);
}

// ---- tables ---------------------------------------------------------------

fn table() -> Page {
    let mut content = vec![BlockContent::paragraph("before")];
    content.push(table_content(&[vec!["a", "b"], vec!["c", "d"]]));
    content.push(BlockContent::paragraph("after"));
    Page::new(content)
}

#[test]
fn tab_walks_the_cells_and_adds_a_row_at_the_end() {
    let mut page = table();
    page.place_caret(Position::in_cell(1, (0, 1), 0));
    assert!(!page.tab_cell(true));
    assert_eq!(page.cell(), Some((1, (1, 0))));
    page.tab_cell(true);
    assert!(page.tab_cell(true));
    assert_eq!(page.blocks()[1].rows.len(), 3);
    assert_eq!(page.cell(), Some((1, (2, 0))));
    page.tab_cell(false);
    assert_eq!(page.cell(), Some((1, (1, 1))));
}

#[test]
fn rows_and_columns_come_and_go_but_never_the_last() {
    let mut page = table();
    page.place_caret(Position::in_cell(1, (1, 1), 1));
    page.insert_row(1, 0);
    assert_eq!(page.blocks()[1].rows[0], ["a", "b"]);
    assert_eq!(page.cell(), Some((1, (2, 1))));
    page.insert_column(1, 0);
    assert_eq!(page.cell(), Some((1, (2, 2))));
    assert!(page.delete_row(1, 1));
    assert!(page.delete_row(1, 1));
    assert!(!page.delete_row(1, 0));
    assert!(page.delete_column(1, 0));
    assert!(page.delete_column(1, 0));
    assert!(!page.delete_column(1, 0));
    assert_eq!(page.blocks()[1].rows, [["b"]]);
}

#[test]
fn a_cell_keeps_its_own_text_while_edited() {
    let mut page = table();
    page.place_caret(Position::in_cell(1, (1, 0), 0));
    assert!(!page.delete(Unit::Grapheme, false));
    page.move_by(Unit::Grapheme, true, false);
    page.split();
    page.insert_text("x");
    assert_eq!(page.blocks()[1].rows[1][0], "c\nx");
}

#[test]
fn a_selection_that_leaves_a_table_takes_all_of_it() {
    let mut page = table();
    page.select(Selection {
        anchor: Position::new(0, 3),
        head: Position::in_cell(1, (0, 1), 1),
    });
    page.delete(Unit::Grapheme, false);
    assert_eq!(texts(&page), ["bef", "after"]);
}

// ---- clipboard ------------------------------------------------------------

#[test]
fn copying_across_paragraphs_gives_markdown_with_its_ends_cut() {
    let mut page = paragraphs(&["Hello world", "", "middle", "Goodbye now"]);
    select(&mut page, (0, 6), (3, 7));
    assert_eq!(page.copy().unwrap().text, "world\n\nmiddle\n\nGoodbye");
    select(&mut page, (0, 6), (0, 11));
    assert_eq!(page.copy().unwrap().text, "world");
    caret(&mut page, 0, 6);
    assert!(page.copy().is_none());
    assert_eq!(page.copy_paragraphs().text, "Hello world");
}

#[test]
fn a_table_is_copied_as_markdown() {
    let mut page = table();
    select(&mut page, (0, 0), (2, 5));
    assert_eq!(
        page.copy().unwrap().text,
        "before\n\n| a | b |\n| --- | --- |\n| c | d |\n\nafter"
    );
}

#[test]
fn one_pasted_line_goes_into_the_text_and_several_become_paragraphs() {
    let mut page = paragraphs(&["ab"]);
    caret(&mut page, 0, 1);
    page.paste("X\r\n", None);
    assert_eq!(texts(&page), ["aXb"]);
    page.paste("one\n- two\nthree", None);
    assert_eq!(
        kinds(&page),
        [(types::PARAGRAPH, "aXone"), (types::BULLET_LIST, "two"), (types::PARAGRAPH, "threeb")]
    );
    assert_eq!(page.head(), Position::new(2, 5));
}

#[test]
fn marks_spelled_in_pasted_text_are_read() {
    let mut page = paragraphs(&["ab"]);
    caret(&mut page, 0, 1);
    page.paste("x **y**", None);
    assert_eq!(texts(&page), ["ax yb"]);
    assert!(page.blocks()[0].marks.has(&MarkKind::Bold, &(3..4)));
    assert!(!page.blocks()[0].marks.has(&MarkKind::Bold, &(4..5)));
    assert_eq!(page.head(), Position::new(0, 4));

    let mut page = paragraphs(&[""]);
    page.paste("one\n*two* three", None);
    assert_eq!(texts(&page), ["one", "two three"]);
    assert!(page.blocks()[0].marks.is_empty());
    assert!(page.blocks()[1].marks.has(&MarkKind::Italic, &(0..3)));

    let mut page = table();
    page.place_caret(Position::in_cell(1, (0, 0), 1));
    page.paste("**y**", None);
    assert_eq!(page.blocks()[1].rows[0][0], "a**y**");
}

#[test]
fn pasting_in_code_and_cells_keeps_the_text_as_it_is() {
    let mut code = page(&[(types::CODE_BLOCK, "")]);
    code.paste("# a\n- b", None);
    assert_eq!(kinds(&code), [(types::CODE_BLOCK, "# a\n- b")]);
    let mut page = table();
    page.place_caret(Position::in_cell(1, (0, 0), 1));
    page.paste("# x\ny", None);
    assert_eq!(page.blocks()[1].rows[0][0], "a# x\ny");
}

#[test]
fn marks_and_types_survive_a_copy_within_the_editor() {
    let mut page = page(&[(types::PARAGRAPH, "bold"), (types::TOGGLE, "more"), (types::PARAGRAPH, "")]);
    select(&mut page, (0, 0), (0, 4));
    page.toggle_mark(MarkKind::Bold);
    select(&mut page, (0, 0), (1, 4));
    let clip = page.copy().unwrap();
    caret(&mut page, 2, 0);
    page.paste(&clip.text.clone(), Some(&clip));
    assert_eq!(page.len(), 4);
    assert!(page.blocks()[2].marks.has(&MarkKind::Bold, &(0..4)));
    assert_eq!(page.blocks()[3].ty, types::TOGGLE);
}

// ---- comments -------------------------------------------------------------

#[test]
fn a_thread_follows_its_text_through_edits() {
    let mut page = paragraphs(&["some words here"]);
    select(&mut page, (0, 5), (0, 10));
    let id = page.start_thread().unwrap();
    page.post(id, "why?".into());
    assert_eq!(page.thread(id).unwrap().quote, "words");
    caret(&mut page, 0, 0);
    page.insert_text("x");
    assert_eq!(page.thread_place(id), Some((0, 6..11)));
    caret(&mut page, 0, 8);
    page.split();
    assert_eq!(page.thread_place(id), Some((0, 6..8)));
    assert_eq!(page.thread_at(Position::new(1, 1)), Some(id));
    page.delete(Unit::Grapheme, false);
    assert_eq!(page.thread_place(id), Some((0, 6..11)));
    page.move_paragraphs(false);
    page.resolve_thread(id);
    assert_eq!(page.thread_place(id), None);
    assert!(page.thread(id).unwrap().resolved);
    page.delete_thread(id);
    assert!(page.thread(id).is_none());
}

#[test]
fn a_comment_goes_with_cut_text_but_not_with_a_copy() {
    let mut page = paragraphs(&["words", ""]);
    select(&mut page, (0, 0), (0, 5));
    let id = page.start_thread().unwrap();
    page.post(id, "?".into());
    let clip = page.copy().unwrap();
    caret(&mut page, 1, 0);
    page.paste("words", Some(&clip));
    assert!(page.blocks()[1].marks.is_empty());
    select(&mut page, (0, 0), (0, 5));
    page.delete_selection();
    page.paste("words", Some(&clip));
    assert_eq!(page.thread_place(id), Some((0, 0..5)));
}

#[test]
fn stepping_through_threads_wraps() {
    let mut page = paragraphs(&["one two", "three"]);
    select(&mut page, (1, 0), (1, 5));
    let last = page.start_thread().unwrap();
    select(&mut page, (0, 0), (0, 3));
    let first = page.start_thread().unwrap();
    assert_eq!(page.neighbour_thread(Some(first), true), Some(last));
    assert_eq!(page.neighbour_thread(Some(last), true), Some(first));
    assert_eq!(page.neighbour_thread(Some(first), false), Some(last));
    caret(&mut page, 0, 5);
    assert_eq!(page.neighbour_thread(None, true), Some(last));
    assert_eq!(page.neighbour_thread(None, false), Some(first));
}

// ---- undo -----------------------------------------------------------------

#[test]
fn quick_typing_is_one_step_and_a_pause_starts_another() {
    let mut page = paragraphs(&[""]);
    let mut history = History::default();
    let start = Instant::now();
    for (ch, ms) in [("a", 0), ("b", 100), ("c", 900)] {
        let before = page.clone();
        page.insert_text(ch);
        history.record(before, Step::Typing, start + Duration::from_millis(ms));
    }
    assert!(history.undo(&mut page));
    assert_eq!(texts(&page), ["ab"]);
    assert!(history.undo(&mut page));
    assert!(page.is_empty());
    assert!(!history.undo(&mut page));
    history.redo(&mut page);
    history.redo(&mut page);
    assert_eq!(texts(&page), ["abc"]);
    assert_eq!(page.head(), Position::new(0, 3));
}

#[test]
fn an_edit_after_undo_forgets_what_was_undone() {
    let mut page = paragraphs(&["a"]);
    let mut history = History::default();
    let before = page.clone();
    page.split();
    history.record(before, Step::Whole, Instant::now());
    history.undo(&mut page);
    let before = page.clone();
    page.insert_text("x");
    history.record(before, Step::Typing, Instant::now());
    assert!(!history.redo(&mut page));
}

// ---- files ----------------------------------------------------------------

#[test]
fn a_saved_page_reads_back_the_same() {
    let source = "# Title\n\nText with\na break\n\n- one\n\n    - nested\n\n- [x] done\n\n\
                  1. first\n\n2. second\n\n> quote\n\n> [!NOTE]\n> careful\n\n\
                  ```rust\nfn main() {}\n\n```\n\n---\n\n![alt](a.png)\n\n\
                  | a | b |\n| --- | --- |\n| c | d |\n";
    let page = Page::new(markdown::parse(source));
    let written = markdown::write(&page);
    assert_eq!(written, source);
    let again = Page::new(markdown::parse(&written));
    let contents = |page: &Page| -> Vec<BlockContent> {
        page.blocks().iter().map(|block| block.content.clone()).collect()
    };
    assert_eq!(contents(&again), contents(&page));
}

#[test]
fn an_item_added_to_a_list_is_spaced_like_the_list() {
    for (source, saved) in [("- a\n- b\n", "- a\n- x\n- b\n"), ("- a\n\n- b\n", "- a\n\n- x\n\n- b\n")] {
        let mut page = Page::new(markdown::parse(source));
        caret(&mut page, 0, 1);
        page.split();
        page.insert_text("x");
        assert_eq!(markdown::write(&page), saved);
    }
}

#[test]
fn a_list_of_another_type_keeps_its_spacing() {
    let mut page = Page::new(markdown::parse("- a\n\n- b\n- c\n"));
    select(&mut page, (0, 0), (2, 1));
    page.set_type(types::ORDERED_LIST, 0);
    assert_eq!(markdown::write(&page), "1. a\n\n2. b\n3. c\n");
}

#[test]
fn attributes_survive_a_change_of_text_only() {
    let mut page = Page::new(vec![
        BlockContent::new(types::CODE_BLOCK, "a").with_attrs(BlockAttrs::language("rust")),
    ]);
    caret(&mut page, 0, 1);
    page.insert_text("b");
    assert_eq!(page.blocks()[0].attrs.language.as_deref(), Some("rust"));
}
