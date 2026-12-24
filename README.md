# Riffly

[![CI](https://github.com/inoue0907/riffly/actions/workflows/ci.yml/badge.svg)](https://github.com/inoue0907/riffly/actions/workflows/ci.yml)

<img src="assets/icon/riffly.png" width="96" align="right" alt="">

A WYSIWYG editor for quickly reading, reviewing and fixing markdown — the kind of file an
AI just wrote. Open it, riffle through it, fix what needs fixing, save. Written in Rust on
[GPUI](https://www.gpui.rs) through [`gpui-kit`](https://github.com/longbridge/gpui-kit).

## Install

**Download** the Windows app from [Releases](https://github.com/inoue0907/riffly/releases/latest)
— unzip and run `Riffly.exe`, nothing to install. To open files from Explorer, run it
once with `--register` from where you keep it:

```bash
Riffly.exe --register --open-settings
```

That adds **Open in Riffly** to the right-click menu of `.md`, `.html` and `.pdf` files,
lists Riffly under "Open with", gives those files a page icon with Riffly's badge, and
offers Riffly in Settings › Default apps, which `--open-settings` opens so you can pick
it (Windows leaves that choice to you). It touches only your own user's settings; run
it again after moving the exe, and `Riffly.exe --unregister` removes it all. On
Windows 11 the right-click entry is under "Show more options".

Or build it yourself:

```bash
cargo run -- notes.md a.md   # open files in tabs
```

## What it does

- **Files**: Markdown (`.md`) opens as an editable document; documents can also be
  saved as HTML (Save as `.html`). Unsaved tabs are marked, and closing one (or the
  window) asks first.
- **HTML**: an HTML page opens as a browser shows it — its own CSS, images and layout —
  drawn by WebView2, the Edge engine Windows ships, and only while a page is open. The
  sidebar lists its headings. (Windows only.)
- **PDF**: a PDF opens read-only, page by page as printed, and you can pin comments
  anywhere on a page — double-click it. Comments are kept beside the file in
  `<name>.pdf.riffly-comments.json` and saved as you write them. (Windows only for
  now: pages are drawn by the system's own PDF engine.)
- **Tabs and panes**: every document is a tab; split the window into panes side by side,
  drag tabs between them, drag a divider to resize (double-click to equalize).
- **Sidebar**: the active document's outline (click a heading to jump to it) and the
  files opened lately. Both work from the keyboard too.
- **Colour themes**: Riffly's own, GitHub, Nord, One and Solarized, each light and dark —
  pick one from the palette button in the sidebar or cycle with `Ctrl+Alt+T`. Light or
  dark follows the system until you pick one; both choices are remembered.
- **Picks up where you left off**: the window opens where it was, at the size it was
  (maximized or not), unless that screen is gone.
- **Every action has a shortcut**: press `F1` for the full list.

## The editor

- **One continuous text**: a selection runs from character to character across paragraphs,
  headings and lists; type over it, delete it, copy it or format it as in any document.
- **Paragraph types**: headings, bulleted, numbered and to-do lists, quotes, callouts,
  toggles, coloured code, tables, images, video and rules.
- **Typed shortcuts**: `# `, `- `, `1. `, `[] `, `> `, ```` ``` ```` and `---` at the start of
  a paragraph; `**bold**`, `*italic*`, `~~strike~~`, `==highlight==` and `` `code` ``.
- **Menus**: `Mod+/` commands, `:` emoji, `@` mentions — one keyboard contract, filtered
  as you type.
- **Selection toolbar and right-click menu**: turn into, marks, links, colours and
  comments, and the row and column commands in a table.
- **Comments**: threads on a stretch of text, to reply to, resolve and step through.
- **Input methods**: Japanese and other composed text is typed in place.

A `.md` file keeps the document's structure, text and formatting: `**bold**` in the file
is shown as bold and saved as bold. Formatting Markdown has no sign for, such as
underline and colours, is written as HTML tags. Comments are not written, and code and
tables show and keep any markup as it stands.

### Keys

`Mod` is `Ctrl` on Windows and Linux and `Cmd` on a Mac. The most used ones are below, all
of the editor's are in [`docs/editor/keyboard.md`](docs/editor/keyboard.md), and `F1` in
the app lists the workspace's (files, tabs, panes, sidebar) as well.

| Keys | Does |
|---|---|
| `Enter` / `Shift+Enter` | new paragraph / line break inside it |
| `Backspace` at the start of a line | join with the text above, or turn it back into a paragraph |
| `Shift` with the arrows, `Home`, `End` | extend the selection, across paragraphs too · `Mod+A` selects the document |
| `Tab` / `Shift+Tab` | nest / lift; next / previous table cell |
| `Mod+B` `Mod+I` `Mod+U` `Mod+E` | bold, italic, underline, code |
| `Mod+Shift+K` | link |
| `Mod+Shift+M` | comment on the selection |
| `Mod+Alt+0` to `3` | paragraph, heading 1 to 3 |
| `Mod+D` / `Mod+Shift+Backspace` | duplicate / delete the paragraph or the selected ones |
| `Mod+Shift+↑` `Mod+Shift+↓` | move the paragraph or the selected ones |
| `Mod+/` | open the command menu · `Escape` closes menus, then drops the selection |
| `Mod+Shift+L` | light or dark |
| `Mod+=` `Mod+-` `Mod+0` | larger, smaller, default text |

## How it is built

```text
Workspace (Entity)               src/workspace/mod.rs
└── panes → tabs → RifflyEditor  one editor per open document

RifflyEditor (Entity)            src/editor/view/
├── Page                         src/editor/page/   the text, the selection, every edit
└── EditorElement                src/editor/view/   layout, painting, input
```

`page` knows nothing of windows, so every editing rule is a plain function with a unit
test. `view` lays out the paragraphs near the screen, paints them, and turns keys, the
mouse and the input method into edits. How the editor behaves is written down in
[`docs/editor`](docs/editor/index.md); read it before changing the editor, and keep it
true.

The document ships in Riffly's own palette — white and warm grays with one blue accent:
`editor::theme::apply_template_palette` installs
[`assets/themes/riffly.json`](assets/themes/riffly.json) as the theme's light and dark
configurations.

## Development

```bash
cargo test --locked
cargo clippy --all-targets --locked -- --deny warnings
```

`tests/editing.rs` and `tests/workspace.rs` drive the real UI headlessly with
`#[gpui_kit::test]`: they click, type, press keys and drag, then assert the document and
the tabs, panes and files. The unit tests of the document are beside it in `src/editor`.

A few environment variables help to look at a change:

```bash
RIFFLY_CONFIG_DIR=target/config cargo run   # leave your own settings alone
RIFFLY_THEME=dark RIFFLY_FONT_SIZE=18 cargo run
RIFFLY_PALETTE=kit cargo run     # the plain gpui-kit palette
RIFFLY_DEMO=toolbar cargo run    # start with the selection toolbar shown
RIFFLY_DEMO=comment cargo run    # … with a comment thread open (also: slash, focus, caret, empty)
```

## Icon

[`assets/icon/riffly.ico`](assets/icon/riffly.ico) is drawn by
[`tools/make_icon.py`](tools/make_icon.py) and embedded in the Windows executable by
[`build.rs`](build.rs), which is what puts it on the title bar and the taskbar.

## License

[MIT](LICENSE)
