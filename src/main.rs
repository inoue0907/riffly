// A release build is a windowed app: no console window opens beside it.
// Debug builds keep the console, where `eprintln!` diagnostics go.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use riffly::editor::block::{BlockAttrs, BlockContent, types};
use riffly::editor::mark::{HighlightColor, Mark, MarkKind, MarkList};
use riffly::editor::{self, RifflyEditor};
use riffly::workspace::{self, Workspace};
use gpui_kit::component::{Root, Theme, ThemeMode, TitleBar};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Pixels, Window, WindowAppearance, WindowBounds,
    WindowOptions, px, size,
};

/// `text` with one mark on the first place `part` stands.
fn marked(text: &str, part: &str, kind: MarkKind) -> BlockContent {
    let start = text.find(part).unwrap_or_default();
    let mark = Mark::new(kind, start..start + part.len());
    BlockContent::paragraph(text).with_marks(MarkList::from_marks(vec![mark]))
}

/// What the first run opens: a short tour of what a page can hold.
fn demo_document() -> Vec<BlockContent> {
    let heading = |level: u8, text: &str| {
        BlockContent::new(types::HEADING, text).with_attrs(BlockAttrs::level(level))
    };
    vec![
        BlockContent::new(types::HEADING, "Welcome to Riffly").with_attrs(BlockAttrs::level(1)),
        BlockContent::paragraph(
            "Riffly is a block editor for quickly reading, reviewing and fixing \
             markdown, like the files an AI just wrote. Open one with Ctrl+O, \
             split the window with Ctrl+\\ and press F1 for every shortcut.",
        ),
        heading(2, "Writing"),
        marked(
            "Select some words to style them, or type the markdown for it.",
            "Select some words",
            MarkKind::Highlight(Some(HighlightColor::Yellow)),
        ),
        marked(
            "Press Ctrl+/ for everything that can be inserted.",
            "Ctrl+/",
            MarkKind::Code,
        ),
        BlockContent::new(types::TASK_LIST, "Open a file of your own"),
        BlockContent::new(types::TASK_LIST, "Tick this with Ctrl+Enter"),
        heading(2, "Reviewing"),
        marked(
            "Leave a comment on a passage and step through them with the keyboard.",
            "comment",
            MarkKind::Bold,
        ),
        BlockContent::new(types::BLOCKQUOTE, "Comments stay in this window; they are not saved."),
        BlockContent::new(types::CODE_BLOCK, "fn main() {\n    println!(\"Hello\");\n}")
            .with_attrs(BlockAttrs::language("rust")),
        BlockContent::paragraph(""),
    ]
}

/// Development aid: `RIFFLY_DEMO=toolbar` or `RIFFLY_DEMO=slash` starts the
/// welcome page in that state, so it can be looked at without driving the
/// mouse. `focus`, `caret` (at byte `RIFFLY_CARET` of the first paragraph),
/// `comment` and `empty` (around a paragraph saying `RIFFLY_LINE`) are others.
fn open_demo_state(editor: &mut RifflyEditor, window: &mut Window, cx: &mut Context<RifflyEditor>) {
    if std::env::var("RIFFLY_DEMO").is_ok() {
        editor.focus_document(window, cx);
    }
    match std::env::var("RIFFLY_DEMO").as_deref() {
        Ok("toolbar") => editor.select_text_in_block(1, 0..6, window, cx),
        Ok("caret") => {
            let at: usize = std::env::var("RIFFLY_CARET")
                .ok()
                .and_then(|at| at.parse().ok())
                .unwrap_or_default();
            editor.select_text_in_block(1, at..at, window, cx);
        }
        Ok("comment") => {
            editor.select_text_in_block(1, 0..6, window, cx);
            editor.add_comment(window, cx);
        }
        // The caret in an empty line between two paragraphs.
        Ok("empty") => {
            for ix in (4..editor.block_count()).rev() {
                if let Some(id) = editor.block_id_at(ix) {
                    editor.remove_block(id, cx);
                }
            }
            let line = std::env::var("RIFFLY_LINE").unwrap_or_default();
            editor.insert_block(2, BlockContent::paragraph(line), window, cx);
            editor.insert_block(3, BlockContent::paragraph(""), window, cx);
            editor.select_text_in_block(3, 0..0, window, cx);
        }
        Ok("slash") => {
            editor.focus_last_block(window, cx);
            editor.open_slash_menu(window, cx);
        }
        _ => {}
    }
}

/// The saved place as window bounds, fitted onto today's screens.
fn restore_bounds(placement: workspace::settings::Placement, cx: &App) -> Option<WindowBounds> {
    let screens: Vec<Bounds<Pixels>> = cx
        .displays()
        .iter()
        .map(|display| display.visible_bounds())
        .collect();
    let bounds = placement.fit(&screens)?;
    Some(if placement.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    })
}

/// A first window: 1100 × 860, or smaller on a smaller screen, centred.
fn default_bounds(cx: &App) -> WindowBounds {
    let (width, height) = cx
        .primary_display()
        .map(|display| {
            let area = display.visible_bounds();
            (f32::from(area.size.width) * 0.9, f32::from(area.size.height) * 0.9)
        })
        .unwrap_or((1100., 860.));
    WindowBounds::centered(size(px(width.min(1100.)), px(height.min(860.))), cx)
}

/// `--register` puts Riffly on the right-click menu and the "Open with" and
/// Default apps lists for Markdown, HTML and PDF files (this user only);
/// `--unregister` takes it all back out. Both exit without opening a window.
fn shell_command() -> Option<i32> {
    let flag = std::env::args().nth(1)?;
    let result = match flag.as_str() {
        "--register" => std::env::current_exe()
            .map_err(anyhow::Error::from)
            .and_then(|exe| riffly::shell::register(&exe))
            .map(|()| {
                if std::env::args().any(|arg| arg == "--open-settings") {
                    riffly::shell::open_default_apps_settings();
                }
            }),
        "--unregister" => riffly::shell::unregister(),
        _ => return None,
    };
    Some(match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("riffly {flag}: {error:#}");
            1
        }
    })
}

fn main() {
    if let Some(code) = shell_command() {
        std::process::exit(code);
    }
    // An update leaves the executable it replaced beside the new one; it is
    // not running now, so it can go.
    riffly::update::clean_up();

    gpui_kit::application().with_assets(editor::ui::ASSETS).run(|cx: &mut App| {
        gpui_kit::init(cx);
        editor::init(cx);

        // For trying things out: `RIFFLY_THEME` (`dark` or `light`) overrides
        // the remembered palette, and `RIFFLY_FONT_SIZE` the text size in pixels.
        // With neither, last time's palette is used, or the system's at first.
        let config_dir = workspace::default_config_dir();
        let saved = workspace::settings::Settings::load(config_dir.as_deref()).appearance;
        let dark = match std::env::var("RIFFLY_THEME").as_deref() {
            Ok("dark") => true,
            Ok(_) => false,
            Err(_) => match saved {
                Some(workspace::settings::Appearance::Dark) => true,
                Some(workspace::settings::Appearance::Light) => false,
                None => matches!(
                    cx.window_appearance(),
                    WindowAppearance::Dark | WindowAppearance::VibrantDark
                ),
            },
        };
        let mode = if dark { ThemeMode::Dark } else { ThemeMode::Light };
        Theme::change(mode, None, cx);
        if let Ok(size) = std::env::var("RIFFLY_FONT_SIZE")
            && let Ok(size) = size.parse::<f32>()
        {
            editor::theme::set_text_size(px(size), cx);
        }
        workspace::init(cx);
        riffly::pdf::init(cx);

        // Files named on the command line open in tabs; with none, the
        // welcome document does the first time and an empty page after.
        let files: Vec<std::path::PathBuf> = std::env::args_os()
            .skip(1)
            .map(std::path::PathBuf::from)
            .collect();
        // The colours are the theme picked last time, unless a review run
        // asks for the framework's: `RIFFLY_PALETTE=kit`.
        let color_theme = workspace::settings::Settings::load(config_dir.as_deref())
            .color_theme
            .unwrap_or_else(|| "riffly".into());
        if std::env::var("RIFFLY_PALETTE").as_deref() != Ok("kit")
            && let Err(error) = editor::theme::apply_color_theme(&color_theme, cx)
        {
            eprintln!("riffly: colour theme {color_theme}: {error:#}");
        }

        // Where the window was last time, if that is still on a screen. On
        // Windows the system's own record of it is put back once the window
        // exists (it knows each monitor's scale); the window opens hidden
        // until then so it does not jump.
        let placement = workspace::settings::Settings::load(config_dir.as_deref()).window;
        riffly::log::write(format!(
            "start {} from {:?}; settings {:?}; saved place {:?}",
            env!("CARGO_PKG_VERSION"),
            std::env::current_exe().ok(),
            config_dir,
            placement.and_then(|p| p.native)
        ));
        let native = placement
            .and_then(|placement| placement.native)
            .filter(riffly::placement::is_on_a_monitor);
        let window_bounds = placement
            .and_then(|placement| restore_bounds(placement, cx))
            .unwrap_or_else(|| default_bounds(cx));
        let options = WindowOptions {
            window_bounds: Some(window_bounds),
            show: native.is_none(),
            titlebar: Some(TitleBar::title_bar_options()),
            ..Default::default()
        };
        cx.spawn(async move |cx| {
            cx.open_window(options, |window, cx| {
                let workspace = cx.new(|cx| {
                    let mut workspace = Workspace::new(config_dir.clone(), cx);
                    let first_run = workspace.take_first_run();
                    if files.is_empty() && (first_run || std::env::var("RIFFLY_DEMO").is_ok()) {
                        let editor = workspace.add_tab(demo_document(), None, window, cx);
                        editor.update(cx, |editor, cx| open_demo_state(editor, window, cx));
                    } else if files.is_empty() {
                        workspace.new_tab(window, cx);
                    } else {
                        for file in files {
                            workspace.open_path(file, window, cx);
                        }
                    }
                    workspace.guard_window_close(window, cx);
                    workspace
                });
                // Shown by putting it in place; if that fails, show it anyway.
                if let Some(native) = native {
                    let applied = riffly::placement::apply(window, &native);
                    riffly::log::write(format!("restored place {native:?}: {applied}"));
                    if !applied {
                        window.activate_window();
                    }
                }
                cx.new(|cx| Root::new(workspace, window, cx))
            })
            .expect("the window should open");
        })
        .detach();
        cx.activate(true);
    });
}
