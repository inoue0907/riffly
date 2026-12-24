---
type: Reference
title: Interface
description: The Rust names the workspace, the viewers and the file formats use.
tags: [editor, api]
sources:
  - id: riffly-behaviour
    resource: https://github.com/inoue0907/Riffly/tree/0ae2044
    title: Riffly at commit 0ae2044, whose observed behaviour this describes
generated: { by: "claude-code/claude-opus-5-6", at: "2026-12-24T11:05:46Z" }
---

The rest of the app is written against these names, all under `riffly::editor`. The [document types](model.md) are plain data and can be used without a window.

# Schema

| Path | Names |
|---|---|
| `editor` | `RifflyEditor`, `init(cx)`, and the modules below |
| `block` | `BlockId(pub u64)`, `types::*` name constants, `BlockAttrs`, `BlockContent`, `table_content(rows)` |
| `mark` | `Mark { kind, range }`, `MarkKind`, `MarkList`, `HighlightColor`, `TextColor` |
| `view` | `RifflyEditor`, `DocumentChanged` |
| `actions` | the actions behind [the keys](keyboard.md), namespace `riffly` |
| `theme` | `ActiveEditorTheme` (gives `cx.editor_theme()`), `EditorTheme`, `ColorTheme`, `COLOR_THEMES`, `color_theme`, `apply_color_theme`, `apply_template_palette` (Riffly's own theme), `toggle_appearance`, `init_appearance_actions`, `ToggleAppearance`, `ZoomIn`, `ZoomOut`, `ZoomReset` |
| `ui` | `icon(name, size, color)`, `Lucide(name)` |
| `markdown`, `html` | `parse(source)` giving a list of `BlockContent` |

`BlockContent` has `ty`, `text`, `attrs`, `marks` and `indent`, made with `new(ty, text)` or `paragraph(text)` and the builders `with_attrs`, `with_marks` and `with_indent`. `BlockAttrs` has `level`, `checked`, `collapsed`, `start`, `language`, `src`, `alt` and `emoji`.

`RifflyEditor` offers `new`, `with_content`, `focus_document`, `block_count`, `block_is_empty_paragraph`, `outline`, `current_heading`, `reveal_block`, `to_html` and `to_markdown`, and for tests and the start-up aids `select_text_in_block`, `insert_content`, `insert_block`, `remove_block`, `block_id_at`, `focus_last_block`, `open_slash_menu` and `add_comment`. An outline item has the heading's `id`, `level` and `text`.

# Examples

```rust
let blocks = riffly::editor::markdown::parse("# Title\n\nSome text");
let editor = cx.new(|cx| RifflyEditor::with_content(blocks, window, cx));
```
