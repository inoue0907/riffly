---
type: Specification
title: Comments
description: Comment threads anchored to text.
tags: [editor, comments]
sources:
  - id: riffly-behaviour
    resource: https://github.com/inoue0907/Riffly/tree/0ae2044
    title: Riffly at commit 0ae2044, whose observed behaviour this describes
generated: { by: "claude-code/claude-opus-5-6", at: "2026-12-24T11:05:46Z" }
---

A thread is a quote of the text it was made on, its messages and whether it is resolved. A comment [mark](formatting.md) carrying the thread's id ties it to the text. The author of every message is "You". Threads are not saved to files.

* Commenting on a selection opens a box under it. If the selection spans paragraphs, the thread is on its first part with text. With only a caret, the command opens the thread the caret is in.
* The box shows the quote, cut at 80 characters, the messages, and an input with the placeholder "Add a comment…", or "Reply…" once there is a message. Its buttons are Resolve, Cancel and Comment. Resolve is disabled until there is a message.
* Enter posts and keeps the box open. Closing a thread without messages discards it and brings the selection back.
* Resolving removes the highlight, keeps the thread and closes the box. Deleting removes both the thread and the highlight.
* Clicking commented text opens its thread; clicking anywhere else closes the box.
* Next and previous go through the open threads in document order and wrap around.
* A thread follows its text through splitting, joining, moving and undo.
