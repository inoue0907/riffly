---
type: Specification
title: Appearance
description: Sizes, spacing and colours, and how zoom and themes change them.
tags: [editor, theme]
sources:
  - id: riffly-behaviour
    resource: https://github.com/inoue0907/Riffly/tree/0ae2044
    title: Riffly at commit 0ae2044, whose observed behaviour this describes
generated: { by: "claude-code/claude-opus-5-6", at: "2026-12-24T11:05:46Z" }
---

Every size is a multiple of the theme's font size, written here in rem, so zooming scales the page as a whole. The steps are 13, 14, 16, 18, 20, 24 and 28 px, 16 by default. Zooming moves to the neighbour of the nearest step. Changing between light and dark keeps the size.

# Sizes

| Part | Value |
|---|---|
| Body | 1 rem, line height 1.6 |
| Headings 1, 2, 3, 4 and deeper | 1.5, 1.25, 1.125, 1 rem; line height 1.3 |
| Heading weight | bold, bold, semibold, semibold |
| Space above headings | 3, 2.5, 2, 2 times their size; none for the first block. Below: 0.125 times |
| Code block | 0.875 rem, line height 1.5 |
| Table | 0.9375 rem, line height 1.5 |
| Interface text, small text | 0.875, 0.6875 rem |
| Page | 44.25 rem wide, 3 rem at the sides, 17.5 rem below, less at the sides in a narrow window |
| Between blocks; between items of one list | 1.25; 0.125 rem |
| Around rules, images, tables | 1.5 rem |
| Indent per level, marker column | 1.5 rem each |
| Padding in code blocks and callouts | 1 rem |
| Padding in table cells | 0.625 by 0.5 rem |
| Quote bar | 0.25 rem wide |

Inline code is drawn in the monospaced font on a tinted background.

# Colours

Page, border, selection, caret and accent come from the `gpui-component` theme. The editor adds the colours below, each as light/dark.

| Name | Text | Highlight |
|---|---|---|
| Gray | 787774/9b9a97 | e3e2e0/3a3a3a |
| Brown | 9f6b53/ba856f | |
| Orange | d9730d/c77d48 | |
| Yellow | cb912f/ca9849 | fef3c0/5c4d1a |
| Green | 448361/529e72 | d3f0e0/1f4a33 |
| Blue | 337ea9/5e87c9 | d3e5ef/1e3a5c |
| Purple | 9065b0/9d68d3 | e8deee/3f2b56 |
| Pink | c14c8a/d15796 | f5e0e9/522038 |
| Red | d44c47/df5452 | fbe4e4/5c2323 |

Commented text has the fill fdf0d5/4a3a12 and the underline d9880f/d9a441. Without a Riffly theme, code text is eb5757/ff8a80, code blocks and callouts sit on the theme's muted colour at 0.7/0.45 opacity, and table headers on it at 0.6/0.35.

# Themes

Five themes ship in `assets/themes`, each with a light and a dark side: Riffly, GitHub, Nord, One and Solarized. Applying one installs both sides as the application's theme, keeps the current side and text size, and survives switching between light and dark.

Every one of them sets the text palette with gray 787774/9b9b9b and blue 337ea9/379ad3 and the rest as above, and these highlights: yellow fbf3db/564328, green edf3ec/243d30, blue e7f3f8/143a4e, purple f6f3f9/3c2d49, pink faf1f5/4e2c3c, red fdebec/522e2a, gray f1f1ef/2f2f2f. The quote bar is the text colour at 85 %.

| Surface | Riffly's own theme | The others |
|---|---|---|
| Inline code | eb5757/ff7369 on 878378 at 0.15/0.2 | text colour on muted |
| Code block | f7f6f3/202020 | muted |
| Callout | f1f1ef/252525 | muted |
| Table header | f7f6f3/202020 | muted |
