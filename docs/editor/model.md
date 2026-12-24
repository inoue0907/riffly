---
type: Specification
title: Document and architecture
description: The document as one text, its data types, and how the editor is put together.
tags: [editor, architecture]
sources:
  - id: riffly-behaviour
    resource: https://github.com/inoue0907/Riffly/tree/0ae2044
    title: Riffly at commit 0ae2044, whose observed behaviour this describes
generated: { by: "claude-code/claude-opus-5-6", at: "2026-12-24T11:05:46Z" }
---

Riffly edits a page the way a word processor does. A page is one text with one caret and one selection, whatever kinds of paragraph it holds. Nothing on the page behaves as a separate box: no handles, no drag grips, no block that becomes "selected" because the caret is in it.

# Schema

The document is a plain list of blocks. It never holds widgets, focus handles or text-input entities.

| Type | Holds |
|---|---|
| Block | id (`u64`, never reused), type name, attributes, text, marks, indent level |
| Table | the same, with its cells as plain strings in rows and columns |
| Position | block id, optional table cell, byte offset on a character boundary |
| Selection | an anchor position and a head position; the caret is the head |

Type names: `paragraph`, `heading`, `bulletList`, `orderedList`, `taskList`, `blockquote`, `codeBlock`, `horizontalRule`, `image`, `callout`, `details` (a toggle) and `table`. Rules, images and tables carry no text of their own.

A document always has at least one block. An empty page is one empty paragraph.

# Architecture

* The editor is one entity with one focus handle. The same handle has the focus wherever the caret is, table cells included. Only popovers (link address, comment box, menus opened by a right click) take the focus elsewhere.
* One platform text-input handler serves the whole page, so the IME sees one text. The composed text is part of the layout before it is committed, but the document's text does not include it until then.
* The editor lays out and paints text itself. Each frame the text blocks are shaped and wrapped to the width they are drawn at, and their height comes from that same wrapping. Hit testing, the caret, the selection and the popovers all read the layout of the last frame.
* A selection is painted by the text it covers, not by neighbours or overlays that estimate its place.
* Editing is a set of functions over the plain list, testable without a window. The view turns input into those functions, records undo and asks for a redraw.
* Every change to the document emits `DocumentChanged`.

# Layout guarantees

These each cover a bug the previous editor had.

* A paragraph's height always holds its text: after every typed character, at every zoom step, at 420 px window width, and for lines that start with spaces.
* Drawing the same document twice moves nothing.
* Composed text wraps and grows its paragraph like committed text; cancelling it restores the height.
* The caret stays visible: when it moves out of view, the page scrolls to it.
* A selection across paragraphs keeps the caret at its head, not in the paragraph where it began.
