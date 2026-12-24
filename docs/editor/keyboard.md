---
type: Reference
title: Keyboard
description: Every key the editor binds.
tags: [editor, keyboard]
sources:
  - id: riffly-behaviour
    resource: https://github.com/inoue0907/Riffly/tree/0ae2044
    title: Riffly at commit 0ae2044, whose observed behaviour this describes
generated: { by: "claude-code/claude-opus-5-6", at: "2026-12-24T11:05:46Z" }
---

`Mod` is Ctrl on Windows and Linux and Cmd on a Mac. The bindings are in the key context `RifflyEditor`; the last group is global.

| Keys | Action |
|---|---|
| Mod+B, I, U | bold, italic, underline |
| Mod+Shift+S | strike |
| Mod+E | code |
| Mod+Shift+H | highlight |
| Mod+. and Mod+, | superscript, subscript |
| Mod+R | clear formatting |
| Mod+Shift+K | link |
| Mod+Shift+M, Mod+Alt+M | comment on the selection, comment at the caret |
| Mod+Alt+N, Mod+Alt+P | next, previous comment |
| Mod+Alt+R, Mod+Alt+Shift+M | resolve, delete the comment |
| Mod+/ | command menu |
| Mod+Shift+E, Mod+Shift+2 | emoji, mention |
| Mod+Shift+I | image |
| Mod+Alt+0 to 3 | paragraph, heading 1 to 3 |
| Mod+Shift+8, 7, 9 | bulleted, numbered, to-do list |
| Mod+Shift+B | quote |
| Mod+Alt+C | code block |
| Mod+Alt+H | rule |
| Mod+D | duplicate |
| Mod+Shift+Backspace | delete the paragraph |
| Mod+Shift+Up, Down | move the paragraph |
| Mod+Shift+C | copy the paragraph |
| Enter, Shift+Enter, Mod+Enter | see [Editing](editing.md) |
| Tab, Shift+Tab | nest, lift; next, previous cell |
| Mod+Alt+Enter, Mod+Alt+Shift+Enter | table row below, above |
| Mod+Alt+], Mod+Alt+[ | table column right, left |
| Mod+Alt+Backspace, Mod+Alt+Shift+Backspace | delete the table row, column |
| arrows, Home, End, with Shift | move, select |
| Ctrl+Left, Right (Alt on a Mac), with Shift | by word |
| Mod+Home, End, with Shift | to the ends of the document |
| Mod+Backspace, Mod+Delete | delete a word |
| Mod+A, C, X, V | select all, copy, cut, paste |
| Mod+Z; Mod+Shift+Z, Mod+Y | undo; redo |
| Escape | see [Editing](editing.md) |
| Mod+Shift+L | light or dark, everywhere in the app |
| Mod+=, Mod++, Mod+-, Mod+0 | larger, larger, smaller, default text, everywhere in the app |
