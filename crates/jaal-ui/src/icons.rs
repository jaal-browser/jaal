//! The icon set from docs/design/jaal.html: 16 px outlines, one stroke
//! weight. GPUI draws an SVG as a mask in the element's text color, so every
//! icon takes the color of the text beside it.

use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

pub const BACK: &str = "icons/back.svg";
pub const FORWARD: &str = "icons/forward.svg";
pub const RELOAD: &str = "icons/reload.svg";
pub const PLUS: &str = "icons/plus.svg";
pub const CLOSE: &str = "icons/close.svg";
pub const SEARCH: &str = "icons/search.svg";
pub const SITE: &str = "icons/site.svg";
pub const SPACE: &str = "icons/space.svg";
pub const LINK: &str = "icons/link.svg";
pub const LOCK: &str = "icons/lock.svg";
pub const PIN: &str = "icons/pin.svg";
pub const EXTENSION: &str = "icons/extension.svg";
pub const FOLDER: &str = "icons/folder.svg";
pub const SPACES: &str = "icons/spaces.svg";
pub const CHEVRON: &str = "icons/chevron.svg";
pub const UP: &str = "icons/up.svg";
pub const SIDEBAR: &str = "icons/sidebar.svg";
pub const DOWNLOAD: &str = "icons/download.svg";
pub const FILE: &str = "icons/file.svg";
pub const DOWN: &str = "icons/down.svg";
pub const STAR: &str = "icons/space-star.svg";
pub const WINDOW_MINIMIZE: &str = "icons/window-minimize.svg";
pub const WINDOW_MAXIMIZE: &str = "icons/window-maximize.svg";
pub const WINDOW_RESTORE: &str = "icons/window-restore.svg";
pub const WINDOW_CLOSE: &str = "icons/window-close.svg";

/// The design's space icons, by the names sidebar::SPACE_ICONS uses.
pub fn space_icon(name: &str) -> &'static str {
    match name {
        "code" => "icons/space-code.svg",
        "book" => "icons/space-book.svg",
        "home" => "icons/space-home.svg",
        "star" => STAR,
        "heart" => "icons/space-heart.svg",
        "music" => "icons/space-music.svg",
        "bag" => "icons/space-bag.svg",
        "plane" => "icons/space-plane.svg",
        "leaf" => "icons/space-leaf.svg",
        "briefcase" => "icons/space-briefcase.svg",
        "flask" => "icons/space-flask.svg",
        "moon" => "icons/space-moon.svg",
        _ => SPACE,
    }
}

/// The drawing inside each icon's `<svg>`, in a 16 by 16 box. The window
/// buttons use the design's 10 by 10 glyphs with a 1 px stroke.
fn body(path: &str) -> Option<(&'static str, &'static str, &'static str)> {
    let outline = |drawing| Some(("0 0 16 16", "1.4", drawing));
    let caption = |drawing| Some(("0 0 10 10", "1", drawing));
    match path {
        BACK => outline(r#"<path d="M9.5 3.5 5 8l4.5 4.5"/>"#),
        FORWARD => outline(r#"<path d="M6.5 3.5 11 8l-4.5 4.5"/>"#),
        RELOAD => {
            outline(r#"<path d="M12.5 8a4.5 4.5 0 1 1-1.4-3.25"/><path d="M12.7 2.8v2.7H10"/>"#)
        }
        PLUS => outline(r#"<path d="M8 3.5v9M3.5 8h9"/>"#),
        UP => outline(r#"<path d="M4.5 9.8 8 6.3l3.5 3.5"/>"#),
        DOWNLOAD => outline(r#"<path d="M8 3v7m0 0L5.2 7.3M8 10l2.8-2.7M3.5 12.5h9"/>"#),
        FILE => outline(r#"<path d="M4.5 2.5H9l3 3v8H4.5zM9 2.5v3h3"/>"#),
        SIDEBAR => {
            outline(r#"<rect x="2" y="3" width="12" height="10" rx="2.5"/><path d="M6.2 3v10"/>"#)
        }
        DOWN => outline(r#"<path d="M4.5 6.2 8 9.7l3.5-3.5"/>"#),
        CLOSE => outline(r#"<path d="m4.8 4.8 6.4 6.4m0-6.4-6.4 6.4"/>"#),
        SEARCH => outline(r#"<circle cx="7" cy="7" r="4.2"/><path d="m10.2 10.2 3 3"/>"#),
        SITE => outline(
            r#"<path d="M3 5.5h4.5m3.5 0h2M3 10.5h2m3.5 0H13"/><circle cx="9.3" cy="5.5" r="1.6"/><circle cx="6.7" cy="10.5" r="1.6"/>"#,
        ),
        SPACE => outline(r#"<path d="m6 4.5-3.5 3.5L6 11.5M10 4.5 13.5 8 10 11.5"/>"#),
        LINK => outline(
            r#"<path d="M7 9a2.5 2.5 0 0 0 3.5 0l2-2A2.5 2.5 0 0 0 9 3.5l-.8.8"/><path d="M9 7a2.5 2.5 0 0 0-3.5 0l-2 2A2.5 2.5 0 0 0 7 12.5l.8-.8"/>"#,
        ),
        LOCK => outline(
            r#"<rect x="3.5" y="7" width="9" height="6.5" rx="1.5"/><path d="M5.5 7V5.2a2.5 2.5 0 0 1 5 0V7"/>"#,
        ),
        PIN => outline(r#"<path d="M6 2.5h4M7 2.5v4L4.5 9h7L9 6.5v-4M8 9v4.5"/>"#),
        EXTENSION => outline(
            r#"<path d="M3.5 5.5h2.2a1.6 1.6 0 1 1 3.1 0h2.7v2.7a1.6 1.6 0 1 1 0 3.1v2.2h-8z"/>"#,
        ),
        FOLDER => outline(
            r#"<path d="M2.5 5A1.5 1.5 0 0 1 4 3.5h2.3L7.7 5H12a1.5 1.5 0 0 1 1.5 1.5V11a1.5 1.5 0 0 1-1.5 1.5H4A1.5 1.5 0 0 1 2.5 11z"/>"#,
        ),
        SPACES => {
            outline(r#"<path d="m8 2.8 5.3 2.9L8 8.6 2.7 5.7z"/><path d="m2.7 9 5.3 2.9L13.3 9"/>"#)
        }
        CHEVRON => outline(r#"<path d="m6 4 4 4-4 4"/>"#),
        "icons/space-code.svg" => {
            outline(r#"<path d="m6 4.5-3.5 3.5L6 11.5M10 4.5 13.5 8 10 11.5"/>"#)
        }
        "icons/space-book.svg" => outline(
            r#"<path d="M8 4.5C6.8 3.6 5 3.3 2.5 3.5V12c2.5-.2 4.3.1 5.5 1 1.2-.9 3-1.2 5.5-1V3.5C11 3.3 9.2 3.6 8 4.5zM8 4.5V13"/>"#,
        ),
        "icons/space-home.svg" => outline(r#"<path d="M2.5 7.5 8 3l5.5 4.5M4 6.5V13h8V6.5"/>"#),
        STAR => outline(
            r#"<path d="m8 2.5 1.7 3.5 3.8.5-2.8 2.7.7 3.8L8 11.2 4.6 13l.7-3.8-2.8-2.7 3.8-.5z"/>"#,
        ),
        "icons/space-heart.svg" => outline(
            r#"<path d="M8 13S2.5 9.8 2.5 6.3A2.8 2.8 0 0 1 8 5a2.8 2.8 0 0 1 5.5 1.3C13.5 9.8 8 13 8 13z"/>"#,
        ),
        "icons/space-music.svg" => outline(
            r#"<path d="M6 11.5V4l6.5-1.5V10"/><circle cx="4.5" cy="11.5" r="1.5"/><circle cx="11" cy="10" r="1.5"/>"#,
        ),
        "icons/space-bag.svg" => {
            outline(r#"<path d="M3.5 5.5h9l-.7 7.5H4.2zM6 5.5v-1a2 2 0 0 1 4 0v1"/>"#)
        }
        "icons/space-plane.svg" => {
            outline(r#"<path d="M13.5 2.5 2.5 7l4.2 1.8L8.5 13zM6.7 8.8l6.8-6.3"/>"#)
        }
        "icons/space-leaf.svg" => {
            outline(r#"<path d="M3.5 12.5c0-6 3.5-9 9-9 0 5.5-3 9-9 9zM3.5 12.5l5-5"/>"#)
        }
        "icons/space-briefcase.svg" => outline(
            r#"<rect x="2.5" y="5.5" width="11" height="7.5" rx="1.5"/><path d="M6 5.5V4.3a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.2M2.5 9h11"/>"#,
        ),
        "icons/space-flask.svg" => outline(
            r#"<path d="M6.5 2.5h3M7 2.5v4L3.6 12a1 1 0 0 0 .9 1.5h7a1 1 0 0 0 .9-1.5L9 6.5v-4"/>"#,
        ),
        "icons/space-moon.svg" => outline(r#"<path d="M12.5 9.5a5 5 0 0 1-6-6 5 5 0 1 0 6 6z"/>"#),
        WINDOW_MINIMIZE => caption(r#"<path d="M0 5.5h10"/>"#),
        WINDOW_MAXIMIZE => caption(r#"<rect x=".5" y=".5" width="9" height="9"/>"#),
        WINDOW_RESTORE => {
            caption(r#"<rect x=".5" y="2.5" width="7" height="7"/><path d="M2.5 2.5v-2h7v7h-2"/>"#)
        }
        WINDOW_CLOSE => caption(r#"<path d="m0 0 10 10M10 0 0 10"/>"#),
        _ => None,
    }
}

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(body(path).map(|(view_box, stroke_width, drawing)| {
            Cow::Owned(
                format!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view_box}" fill="none" stroke="#000" stroke-width="{stroke_width}" stroke-linecap="round" stroke-linejoin="round">{drawing}</svg>"##
                )
                .into_bytes(),
            )
        }))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_named_icon_loads_as_an_svg() {
        for path in [
            BACK,
            FORWARD,
            RELOAD,
            PLUS,
            CLOSE,
            SEARCH,
            SITE,
            SPACE,
            LINK,
            WINDOW_MINIMIZE,
            WINDOW_MAXIMIZE,
            WINDOW_RESTORE,
            WINDOW_CLOSE,
            FOLDER,
            SPACES,
            CHEVRON,
        ]
        .into_iter()
        .chain(
            crate::sidebar::SPACE_ICONS
                .iter()
                .map(|name| space_icon(name)),
        ) {
            let bytes = Icons
                .load(path)
                .unwrap()
                .unwrap_or_else(|| panic!("{path} is missing"));
            let text = String::from_utf8(bytes.into_owned()).unwrap();
            assert!(
                text.starts_with("<svg ") && text.ends_with("</svg>"),
                "{path}: {text}"
            );
        }
    }

    #[test]
    fn every_space_icon_has_its_own_drawing() {
        let paths: std::collections::HashSet<_> = crate::sidebar::SPACE_ICONS
            .iter()
            .map(|name| space_icon(name))
            .collect();
        assert_eq!(paths.len(), crate::sidebar::SPACE_ICONS.len());
        assert!(!paths.contains(SPACE));
    }

    #[test]
    fn an_unknown_path_is_not_an_asset() {
        assert!(Icons.load("icons/nope.svg").unwrap().is_none());
    }
}
