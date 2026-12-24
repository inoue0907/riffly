---
type: Specification
title: Formatting
description: Inline marks, typed shortcuts for formatting, and links.
tags: [editor, marks]
sources:
  - id: riffly-behaviour
    resource: https://github.com/inoue0907/Riffly/tree/0ae2044
    title: Riffly at commit 0ae2044, whose observed behaviour this describes
generated: { by: "claude-code/claude-opus-5-6", at: "2026-12-24T13:23:02Z" }
---

A mark covers a byte range of one block's text. Ranges of the same mark that touch are one range.

# Schema

| Mark | Carries | Continues when typing at its end |
|---|---|---|
| Bold, Italic, Underline, Strike | | yes |
| Superscript, Subscript | | yes; setting one removes the other |
| Highlight | one of 7 colours, or the default yellow | yes |
| Text colour | one of 10 colours | yes |
| Code | | no |
| Link | an address | no |
| Mention | a name | no |
| Comment | a thread id | no |

Highlight colours are Yellow, Green, Blue, Purple, Pink, Red and Gray. Text colours are Default, Gray, Brown, Orange, Yellow, Green, Blue, Purple, Pink and Red.

# Setting and clearing

* A command on a selection removes the mark only if all the selected text has it; otherwise it adds it to all of it. It changes exactly the selected characters, in every selected paragraph.
* With only a caret, the command decides how the next typed text looks. Moving the caret drops that choice.
* Clearing the formatting removes everything but comments and mentions. With only a caret, removing a mark removes the whole range around the caret.
* Code blocks and tables take no marks.
* Marks follow their text through typing, splitting, joining, moving, copying within the page and undo.

# Typed shortcuts

Typing the closing delimiter applies the mark and removes both delimiters; the text typed next is plain. The opening one must be at the start or after whitespace, and there must be text between them.

| Typed | Mark |
|---|---|
| `**a**`, `__a__` | bold |
| `*a*`, `_a_` | italic |
| `~~a~~` | strike |
| `==a==` | highlight |
| `` `a` `` | code |

At the start of a paragraph, outside code and tables, these prefixes change its type and disappear:

| Typed | Becomes |
|---|---|
| `#` to `######` and a space | heading 1 to 6 |
| `-`, `+` or `*` and a space | bulleted list |
| a number, `.` and a space | numbered list starting at that number |
| `[]`, `[ ]`, `[x]` or `[X]` and a space | to-do, ticked for the last two |
| `>` and a space | quote |
| ```` ``` ```` or `~~~`, a language if any, then a space or Enter | code block |
| `---`, `___` or `***` | rule, with the caret in a paragraph after it |

A prefix does nothing in a paragraph that already has that type.

Outside code these are replaced as they are typed: `(c)` ©, `(r)` ®, `(tm)` ™, `...` …, `<-` ←, `->` →, `--` –, `!=` ≠, `<=` ≤, `>=` ≥, `+/-` ±. A rule typed as `---` still works.

# In a Markdown file

| Mark | Written as |
|---|---|
| Bold | `**a**` |
| Italic | `*a*` |
| Strike | `~~a~~` |
| Code | `` `a` `` |
| Highlight, default | `==a==` |
| Link | `[a](address)` |
| Underline | `<u>a</u>` |
| Superscript, Subscript | `<sup>a</sup>`, `<sub>a</sub>` |
| Highlight in a colour | `<mark style="background-color: green">a</mark>` |
| Text colour | `<span style="color: red">a</span>` |
| Mention | `<span class="mention" data-mention="name">a</span>` |
| Comment | not written |

* A sign that would not be read back in its place gives way to a tag: `<strong>`, `<em>`, `<s>`, `<code>` or `<mark>`. Bold ending in `。` with a letter right after it is one such place.
* A character of the text that would be read as a sign gets a `\` in front.
* These are read back, and so are `__a__`, `_a_`, `<b>`, `<i>` and `<del>`. Any other tag stays in the text as it is.
* The source of code blocks and tables is taken as it is, both ways.

# Links

* The link box opens at the selection or, with only a caret, at the link under it. Its placeholder is "Paste a link...".
* Enter applies the address, an empty box removes the link, and Escape leaves it as it was. Each returns to the text.
* An address without `://`, `mailto:` or a leading `#` gets `https://` in front.
