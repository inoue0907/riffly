---
type: Specification
title: Menus
description: The command, emoji and mention menus, the selection toolbar and the right-click menu.
tags: [editor, menus]
sources:
  - id: riffly-behaviour
    resource: https://github.com/inoue0907/Riffly/tree/0ae2044
    title: Riffly at commit 0ae2044, whose observed behaviour this describes
generated: { by: "claude-code/claude-opus-5-6", at: "2026-12-24T11:05:46Z" }
---

Only one menu is open at a time. None of them covers the text it acts on.

# Command, emoji and mention menus

* All three hang under the caret and filter as you type, ignoring case. The query stays in the text until an item is chosen, which replaces it.
* Up, Down, Tab and Shift+Tab move through the items and wrap around. Enter or a click chooses. Escape closes the menu and leaves the text.
* A query that matches nothing closes the menu, and so does moving the caret out of the query.
* The command menu opens with Mod+/ only, which types a `/`, with a space before it where text would touch it. A typed `/` is just a character: `/head` and Enter is the text `/head` and a new line.
* `:` and `@` open the emoji and mention menus at the start or after whitespace. The emoji menu shows once there is a query.

| Group | Commands |
|---|---|
| Style | Text, Heading 1, Heading 2, Heading 3, Bullet List, Numbered List, To-do list, Blockquote, Code Block, Toggle list |
| Insert | Separator, Callout, Table (3 × 3), Mention, Emoji |
| Upload | Image |

A command is found by its title or by keywords (for example `h1`, `ul`, `todo`, `hr`).

The emoji are grinning, wink, heart eyes, thinking, raised hands, thumbs up, thumbs down, fire, rocket, check, cross, warning, bulb, memo, party, heart, bug and coffee. The people are Ada Lovelace, Alan Turing, Grace Hopper, Linus Torvalds and Barbara Liskov. Choosing one types `@Name` as a mention and a plain space.

# Selection toolbar

* It stands above the first selected line, its left edge within 2 px of the selected text's left edge, and moves under the selection where there is no room above.
* It shows for selected text once the mouse button is up. It hides while a menu, the link box, a comment or the right-click menu is open, and in code and table cells.
* It offers Turn into, bold, italic, underline, strike, code, Comment, Link, Color, and More with superscript, subscript and reset formatting. A button shows whether its mark is on.
* Pressing a button keeps the selection and the focus on the page.

# Right-click menu

* A right click outside the selection moves the caret there first; inside it, the selection stays.
* It offers Cut, Copy and Paste. In a table a Table submenu follows, with insert row above and below, insert column left and right, delete row and delete column. Elsewhere Comment, Color, Turn into and Reset formatting follow.
* It works from the keyboard: Down and Enter runs Cut. Escape closes it, and typing goes on where the click was.
