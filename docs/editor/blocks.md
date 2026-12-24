---
type: Specification
title: Special paragraphs
description: Lists, to-dos, code, tables, images, callouts and toggles.
tags: [editor, lists, tables, code]
sources:
  - id: riffly-behaviour
    resource: https://github.com/inoue0907/Riffly/tree/0ae2044
    title: Riffly at commit 0ae2044, whose observed behaviour this describes
generated: { by: "claude-code/claude-opus-5-6", at: "2026-12-24T11:05:46Z" }
---

These follow the general [editing rules](editing.md) except where stated here.

# Lists

* Bullets are •, ◦ and ▪ by indent level, repeating every three. Numbers are decimal, letters and roman in the same way.
* Numbering runs through neighbouring items of one level, continues past nested items, and starts at the first item's `start` value.
* A list keeps the spacing its file has: a blank line between two items stays, and none is added. A new item is spaced like the one it was split from, and a new list has no blank lines. An item gets one all the same where Markdown would otherwise read it as part of the text above it.
* Clicking a to-do's box ticks it. A ticked to-do is struck through at half opacity.

# Toggles and callouts

* A toggle has an arrow to click. Closed, it hides the blocks after it that are indented deeper. The caret never stays in hidden text.
* A callout shows its emoji, or a light bulb if it has none, beside the text.

# Code

* Code is monospaced and coloured by language. A language menu shows on hover, with 24 languages including "plain text".
* Enter adds a line. At the end, after two empty lines, it leaves the block for a paragraph below and removes those empty lines.
* Tab and Shift+Tab add and remove indentation. Typed shortcuts, marks and menus are off.
* Long lines wrap.

# Tables

* The first row is the header. Cells hold plain text. A row is as high as its tallest cell; cells never scroll, and are at least 7.5 rem wide.
* The caret moves through cells as through text. Tab and Shift+Tab go to the next and previous cell; Tab in the last one adds a row. Enter puts a line break in the cell. Backspace at the start of a cell does nothing.
* A selection that leaves the table covers the whole table. Dragging or Shift with an arrow inside one cell selects its text.
* Hovering shows controls that add a row at the bottom or a column at the right, and one per row and per column that deletes it. Their ids are `add-row`, `add-column`, `drop-row` and `drop-column`; the table's is `table`.
* Inserting above the header inserts below it. The last row and the last column cannot be deleted.
* Deleting the table while the caret is in it moves the caret to the text beside it.

# Images and rules

* An image without a source is a box 7.5 rem high saying "Click to upload or drag and drop". Clicking opens the system's file picker. A picked or dropped file gives the source and its name gives the alternative text.
* A source that is a video plays in place.
* Inserting an image, rule or table replaces an empty paragraph, goes after any other, and leaves a paragraph after it to type in.
* Clicking an image or a rule selects it. Delete, Backspace and typing then act on it as on any selection.
