//! Small drawing helpers the page and the windows around it share.

use gpui_kit::assets::AllAssets;
use gpui_kit::component::{ActiveTheme as _, Icon, IconNamed};
use gpui_kit::{App, BoxShadow, Div, Hsla, Pixels, SharedString, Styled as _, div, point, px};

use super::theme::{ActiveEditorTheme as _, shadow_color};

/// The drawings the app is started with. The library's default bundle has only
/// the icons its own components use, and any other is left blank.
pub const ASSETS: AllAssets = AllAssets;

/// Every icon drawn by name. An icon that is not found is drawn as nothing,
/// without a word, so a debug build refuses names that are not listed here
/// and a test looks each of these up.
const ICONS: &[&str] = &[
    "at-sign", "bold", "book-open", "check", "chevron-down", "chevron-right", "clock",
    "code", "columns-2", "download", "ellipsis", "face-slightly-smiling", "file-plus",
    "file-text", "folder-open", "globe", "heading-1", "heading-2", "heading-3", "image",
    "image-off", "image-up", "info", "italic", "keyboard", "link", "list", "list-collapse",
    "list-ordered", "list-todo", "list-tree", "message-square", "minus", "moon", "palette",
    "panel-left", "play", "plus", "remove-formatting", "save", "square-code",
    "strikethrough", "subscript", "sun", "superscript", "table", "text-quote", "type",
    "underline", "user", "video", "x",
];

fn icon_path(name: &str) -> SharedString {
    debug_assert!(ICONS.contains(&name), "add the icon {name:?} to ICONS");
    format!("icons/{name}.svg").into()
}

/// A Lucide icon by its name. The library's own list of icons is a short one;
/// every Lucide drawing is in its assets all the same.
#[derive(Clone, Copy, Debug)]
pub struct Lucide(pub &'static str);

impl IconNamed for Lucide {
    fn path(self) -> SharedString {
        icon_path(self.0)
    }
}

pub fn icon(name: &str, size: Pixels, color: Hsla) -> Icon {
    Icon::empty()
        .path(icon_path(name))
        .size(size)
        .flex_none()
        .text_color(color)
}

/// The panel menus and small boxes float on.
pub fn popover_surface(cx: &App) -> Div {
    let theme = cx.editor_theme();
    div()
        .bg(cx.theme().popover)
        .text_color(cx.theme().popover_foreground)
        .text_size(theme.ui_text_size)
        .border_1()
        .border_color(theme.border)
        .rounded(theme.radius)
        .shadow(vec![BoxShadow {
            color: shadow_color(theme.is_dark()),
            offset: point(px(0.), px(4.)),
            blur_radius: px(16.),
            spread_radius: px(0.),
            inset: false,
        }])
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::AssetSource as _;

    #[test]
    fn every_icon_is_in_the_assets() {
        for name in ICONS {
            let found = ASSETS.load(&icon_path(name));
            assert!(found.is_ok_and(|drawing| drawing.is_some()), "no icon is named {name}");
        }
    }
}
