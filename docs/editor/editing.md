---
type: Specification
title: Editing
description: What typing, deleting, moving, selecting, copying and undoing do.
tags: [editor, editing, selection]
sources:
  - id: riffly-behaviour
    resource: https://github.com/inoue0907/Riffly/tree/0ae2044
    title: Riffly at commit 0ae2044, whose observed behaviour this describes
generated: { by: "claude-code/claude-opus-5-6", at: "2026-12-24T13:23:02Z" }
---

The rules below apply to every text paragraph: paragraph, heading, list item, quote, callout and toggle. [Special paragraphs](blocks.md) lists what code, tables and images do differently.

# Enter

* Enter replaces the selection, if any, and splits the paragraph at the caret. The marks on each side stay with their text.
* A list item splits into two of the same list and indent; a new to-do is unticked.
* At the end of a heading the new line is a paragraph. In its middle both halves stay headings.
* A quote continues as a quote.
* In an empty list item, quote, callout or toggle, Enter adds nothing: it lifts an indented item one level, and otherwise turns it into a paragraph.
* Shift+Enter puts a line break inside the paragraph.
* Mod+Enter ticks or unticks a to-do, and opens or closes a toggle.

# Backspace and Delete

* With a selection both delete it.
* Backspace at the start of a paragraph lifts it if it is indented; otherwise turns anything but a paragraph into a paragraph; otherwise joins it to the text above, with the caret at the join. If what is above has no text (an image, a rule, a table), that is deleted.
* Delete at the end pulls the next text up, or deletes a next block without text.
* Both remove whole grapheme clusters.

# Moving

* Up and Down move by visual row and keep the horizontal position across rows and paragraphs. Left at the start goes to the end of the text above; Right at the end goes to the start of the text below.
* A plain arrow with a selection collapses it: Left to its start, Right to its end.
* Home and End go to the ends of the visual row. Word movement stops at word boundaries.
* Down from the last block adds a paragraph below, unless the last block is already an empty paragraph.
* Clicking puts the caret at the nearest character. Clicking in an empty paragraph puts it there. Clicking below the text puts it in the last paragraph, adding one if the document does not end in an empty paragraph.

# Selecting

* A selection runs from character to character across any number of paragraphs. Shift with a movement key extends it, and the end of a paragraph counts as one step.
* Dragging selects, including from the first character. Shift+click extends. A double click takes the word, a triple click the paragraph.
* Mod+A selects the document.
* Text blocks show the selected characters; an empty selected line shows a sliver 4 px wide. A selected image, rule or table is tinted.
* Typing, pasting and composing replace the selection. Deleting it joins what is left of the first and the last paragraph and removes everything between. Replacing only blocks without text leaves an empty paragraph, and so does deleting everything.
* Escape closes, in order: the comment box, the link box, a menu. With none open it drops the selection to the caret. In a table cell it selects the table. It never selects the paragraph the caret is in.

# Acting on whole paragraphs

Turn into, duplicate, delete, move up and move down act on every paragraph the selection touches, or the one with the caret.

* Turning paragraphs into the type they already all have turns them back into paragraphs.
* Duplicating puts the copies below the originals and selects them.
* Moving keeps the selection on the same text.

# Indentation

* Tab nests a list item, at most one level below the list item above it. The first item of a list cannot nest.
* Shift+Tab lifts it. At the outermost level it becomes a paragraph.
* Both act on every selected list item.

# Clipboard

* Copying within one paragraph gives its plain text.
* Copying across paragraphs gives markdown, [marks](formatting.md) included, with a blank line between blocks, except inside a [list](blocks.md#lists) that has none: `world\n\nmiddle\n\nGoodbye`. The first and last block give only their selected part. Tables come out as markdown tables.
* Pasting one line inserts it at the caret. Pasting several lines makes a paragraph of each, reading the markdown line prefixes. Marks spelled in the pasted text are read too. In a code block and in a table cell the text is inserted as it is.

# Undo

* Undo and redo cover the whole document. Typing within 500 ms joins one step; every structural change is a step of its own.
* Each step restores the text, the caret and the comment threads. A new edit clears what could be redone.
* Loading a document is not a step.

# Placeholders

* "Start writing…" shows only while the page is one empty paragraph, and returns when the page is empty again. Any other empty paragraph shows nothing, wherever the caret is.
* An empty heading shows "Heading 1" to "Heading 6". Others show "List", "To-do", "Empty quote", "Callout" and "Toggle".
