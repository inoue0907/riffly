//! How the page looks: sizes that all follow one text size, and the colours.
//!
//! The component library's theme stays the source of the page, border,
//! selection, caret and accent colours. What a document needs beyond those is
//! worked out here once per theme change and kept in [`EditorTheme`], so the
//! painting code only reads fields.

use std::rc::Rc;

use anyhow::Context as _;
use gpui_kit::component::{Theme, ThemeMode, ThemeSet};
use gpui_kit::{App, BorrowAppContext as _, Global, Hsla, KeyBinding, Pixels, SharedString};
use gpui_kit::{actions, black, px, rgb};

use super::mark::{HighlightColor, TextColor};

actions!(riffly, [ToggleAppearance, ZoomIn, ZoomOut, ZoomReset]);

/// The text sizes zooming walks through, in pixels.
const ZOOM_STEPS: [f32; 7] = [13., 14., 16., 18., 20., 24., 28.];
const DEFAULT_SIZE: f32 = 16.;

/// One of the colour themes the app offers.
pub struct ColorTheme {
    pub id: &'static str,
    pub name: &'static str,
    source: &'static str,
}

pub static COLOR_THEMES: &[ColorTheme] = &[
    ColorTheme {
        id: "riffly",
        name: "Riffly",
        source: include_str!("../../assets/themes/riffly.json"),
    },
    ColorTheme {
        id: "github",
        name: "GitHub",
        source: include_str!("../../assets/themes/github.json"),
    },
    ColorTheme {
        id: "nord",
        name: "Nord",
        source: include_str!("../../assets/themes/nord.json"),
    },
    ColorTheme {
        id: "one",
        name: "One",
        source: include_str!("../../assets/themes/one.json"),
    },
    ColorTheme {
        id: "solarized",
        name: "Solarized",
        source: include_str!("../../assets/themes/solarized.json"),
    },
];

/// The theme of that id, or Riffly's own for one this version does not know.
pub fn color_theme(id: &str) -> &'static ColorTheme {
    COLOR_THEMES.iter().find(|theme| theme.id == id).unwrap_or(&COLOR_THEMES[0])
}

/// Whose document colours are in force.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Palette {
    /// No theme applied: the component library's own look.
    #[default]
    Kit,
    Riffly,
    /// One of the other themes, whose muted colour stands in for surfaces.
    Other,
}

impl Global for Palette {}

/// Everything the page is drawn with that the component theme does not say.
#[derive(Clone, Debug)]
pub struct EditorTheme {
    /// The body text size; every other size is a multiple of it.
    pub base: Pixels,
    pub radius: Pixels,
    pub ui_text_size: Pixels,
    pub font: SharedString,
    pub mono_font: SharedString,
    pub text: Hsla,
    pub muted: Hsla,
    pub background: Hsla,
    pub border: Hsla,
    pub selection: Hsla,
    pub caret: Hsla,
    pub accent: Hsla,
    pub link: Hsla,
    pub code_text: Hsla,
    pub code_fill: Hsla,
    pub code_block: Hsla,
    pub callout: Hsla,
    pub table_header: Hsla,
    pub quote_bar: Hsla,
    pub comment_fill: Hsla,
    pub comment_line: Hsla,
    /// Changes with every rebuild, so a kept layout knows it is out of date.
    pub(super) version: usize,
    dark: bool,
    palette: Palette,
}

impl Global for EditorTheme {}

impl EditorTheme {
    /// `count` times the body text size.
    pub fn rems(&self, count: f32) -> Pixels {
        self.base * count
    }

    pub fn is_dark(&self) -> bool {
        self.dark
    }

    pub fn text_color(&self, color: TextColor) -> Hsla {
        let kit = self.palette == Palette::Kit;
        let (light, dark) = match color {
            TextColor::Default => return self.text,
            TextColor::Gray => (0x787774, if kit { 0x9b9a97 } else { 0x9b9b9b }),
            TextColor::Brown => (0x9f6b53, 0xba856f),
            TextColor::Orange => (0xd9730d, 0xc77d48),
            TextColor::Yellow => (0xcb912f, 0xca9849),
            TextColor::Green => (0x448361, 0x529e72),
            TextColor::Blue => (0x337ea9, if kit { 0x5e87c9 } else { 0x379ad3 }),
            TextColor::Purple => (0x9065b0, 0x9d68d3),
            TextColor::Pink => (0xc14c8a, 0xd15796),
            TextColor::Red => (0xd44c47, 0xdf5452),
        };
        pick(self.dark, light, dark)
    }

    pub fn highlight(&self, color: HighlightColor) -> Hsla {
        let (light, dark) = if self.palette == Palette::Kit {
            match color {
                HighlightColor::Gray => (0xe3e2e0, 0x3a3a3a),
                HighlightColor::Yellow => (0xfef3c0, 0x5c4d1a),
                HighlightColor::Green => (0xd3f0e0, 0x1f4a33),
                HighlightColor::Blue => (0xd3e5ef, 0x1e3a5c),
                HighlightColor::Purple => (0xe8deee, 0x3f2b56),
                HighlightColor::Pink => (0xf5e0e9, 0x522038),
                HighlightColor::Red => (0xfbe4e4, 0x5c2323),
            }
        } else {
            match color {
                HighlightColor::Gray => (0xf1f1ef, 0x2f2f2f),
                HighlightColor::Yellow => (0xfbf3db, 0x564328),
                HighlightColor::Green => (0xedf3ec, 0x243d30),
                HighlightColor::Blue => (0xe7f3f8, 0x143a4e),
                HighlightColor::Purple => (0xf6f3f9, 0x3c2d49),
                HighlightColor::Pink => (0xfaf1f5, 0x4e2c3c),
                HighlightColor::Red => (0xfdebec, 0x522e2a),
            }
        };
        pick(self.dark, light, dark)
    }

    fn build(theme: &Theme, palette: Palette, version: usize) -> Self {
        let dark = theme.is_dark();
        let muted = theme.muted;
        let (code_text, code_fill, code_block, callout, table_header) = match palette {
            Palette::Kit => {
                let surface = muted.opacity(if dark { 0.45 } else { 0.7 });
                let header = muted.opacity(if dark { 0.35 } else { 0.6 });
                (pick(dark, 0xeb5757, 0xff8a80), muted, surface, surface, header)
            }
            Palette::Riffly => (
                pick(dark, 0xeb5757, 0xff7369),
                pick(dark, 0x878378, 0x878378).opacity(if dark { 0.2 } else { 0.15 }),
                pick(dark, 0xf7f6f3, 0x202020),
                pick(dark, 0xf1f1ef, 0x252525),
                pick(dark, 0xf7f6f3, 0x202020),
            ),
            Palette::Other => (theme.foreground, muted, muted, muted, muted),
        };
        Self {
            base: theme.font_size,
            radius: theme.radius,
            ui_text_size: theme.font_size * 0.875,
            font: theme.font_family.clone(),
            mono_font: theme.mono_font_family.clone(),
            text: theme.foreground,
            muted: theme.muted_foreground,
            background: theme.background,
            border: theme.border,
            selection: theme.selection,
            caret: theme.caret,
            accent: theme.accent,
            link: theme.link,
            code_text,
            code_fill,
            code_block,
            callout,
            table_header,
            quote_bar: match palette {
                Palette::Kit => theme.border,
                _ => theme.foreground.opacity(0.85),
            },
            comment_fill: pick(dark, 0xfdf0d5, 0x4a3a12),
            comment_line: pick(dark, 0xd9880f, 0xd9a441),
            version,
            dark,
            palette,
        }
    }
}

fn pick(dark: bool, on_light: u32, on_dark: u32) -> Hsla {
    rgb(if dark { on_dark } else { on_light }).into()
}

pub trait ActiveEditorTheme {
    fn editor_theme(&self) -> &EditorTheme;
}

impl ActiveEditorTheme for App {
    fn editor_theme(&self) -> &EditorTheme {
        self.global::<EditorTheme>()
    }
}

pub(super) fn init(cx: &mut App) {
    if !cx.has_global::<Palette>() {
        cx.set_global(Palette::default());
    }
    rebuild(cx);
    // Whoever changes the component theme (the app, a test, the system's
    // light/dark switch) changes the page with it.
    cx.observe_global::<Theme>(rebuild).detach();
}

fn rebuild(cx: &mut App) {
    let version = cx.try_global::<EditorTheme>().map_or(0, |theme| theme.version + 1);
    let theme = EditorTheme::build(Theme::global(cx), *cx.global::<Palette>(), version);
    cx.set_global(theme);
}

/// Give both the light and the dark side the colours of that theme. Which of
/// the two shows, and the text size, stay as they are.
pub fn apply_color_theme(id: &str, cx: &mut App) -> anyhow::Result<()> {
    let chosen = color_theme(id);
    let set: ThemeSet = serde_json::from_str(chosen.source)
        .with_context(|| format!("reading the colour theme {}", chosen.id))?;
    let mut light = None;
    let mut dark = None;
    for config in set.themes {
        let side = if config.mode.is_dark() { &mut dark } else { &mut light };
        side.get_or_insert(config);
    }
    let light = light.with_context(|| format!("{} has no light side", chosen.id))?;
    let dark = dark.with_context(|| format!("{} has no dark side", chosen.id))?;

    let size = Theme::global(cx).font_size;
    let theme = Theme::global_mut(cx);
    theme.light_theme = Rc::new(light);
    theme.dark_theme = Rc::new(dark);
    let mode = theme.mode;
    cx.set_global(if chosen.id == "riffly" { Palette::Riffly } else { Palette::Other });
    set_text_size(size, cx);
    Theme::change(mode, None, cx);
    rebuild(cx);
    cx.refresh_windows();
    Ok(())
}

/// Riffly's own colours.
pub fn apply_template_palette(cx: &mut App) -> anyhow::Result<()> {
    apply_color_theme("riffly", cx)
}

/// Switch between light and dark.
pub fn toggle_appearance(cx: &mut App) {
    let mode = if Theme::global(cx).is_dark() { ThemeMode::Light } else { ThemeMode::Dark };
    let size = Theme::global(cx).font_size;
    set_text_size(size, cx);
    Theme::change(mode, None, cx);
    cx.refresh_windows();
}

/// Set the text size everything is measured in.
///
/// It goes into both sides' configuration too: changing between light and
/// dark applies the configuration again, and would bring the old size back.
pub fn set_text_size(size: Pixels, cx: &mut App) {
    cx.update_global::<Theme, _>(|theme, _| {
        theme.font_size = size;
        Rc::make_mut(&mut theme.light_theme).font_size = Some(size.into());
        Rc::make_mut(&mut theme.dark_theme).font_size = Some(size.into());
    });
    Theme::sync_base(cx);
    cx.refresh_windows();
}

/// The step `by` places from the one nearest to `size`.
fn zoomed(size: f32, by: isize) -> f32 {
    let nearest = (0..ZOOM_STEPS.len())
        .min_by(|a, b| (ZOOM_STEPS[*a] - size).abs().total_cmp(&(ZOOM_STEPS[*b] - size).abs()))
        .unwrap_or(0);
    ZOOM_STEPS[nearest.saturating_add_signed(by).min(ZOOM_STEPS.len() - 1)]
}

fn zoom(by: isize, cx: &mut App) {
    let size = zoomed(Theme::global(cx).font_size.into(), by);
    set_text_size(px(size), cx);
}

/// Light/dark and the text size work wherever the focus is.
pub fn init_appearance_actions(cx: &mut App) {
    cx.on_action(|_: &ToggleAppearance, cx| toggle_appearance(cx));
    cx.on_action(|_: &ZoomIn, cx| zoom(1, cx));
    cx.on_action(|_: &ZoomOut, cx| zoom(-1, cx));
    cx.on_action(|_: &ZoomReset, cx| set_text_size(px(DEFAULT_SIZE), cx));
    cx.bind_keys([
        KeyBinding::new("secondary-shift-l", ToggleAppearance, None),
        KeyBinding::new("secondary-=", ZoomIn, None),
        KeyBinding::new("secondary-+", ZoomIn, None),
        KeyBinding::new("secondary--", ZoomOut, None),
        KeyBinding::new("secondary-0", ZoomReset, None),
    ]);
}

/// The soft shadow under anything floating over the page.
pub(super) fn shadow_color(dark: bool) -> Hsla {
    black().opacity(if dark { 0.4 } else { 0.12 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooming_walks_the_steps_and_stops_at_the_ends() {
        assert_eq!(zoomed(16., 1), 18.);
        assert_eq!(zoomed(16., -1), 14.);
        assert_eq!(zoomed(28., 1), 28.);
        assert_eq!(zoomed(13., -1), 13.);
        // A size set by hand goes on from the step nearest to it.
        assert_eq!(zoomed(17.2, 1), 20.);
    }
}
