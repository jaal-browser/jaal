//! A space's icon (docs/design/lokha.html › Space icon): a planet in the
//! space's accent hue, an emoji, or one of the line icons. Never a site's
//! icon. Saved in the space's `icon` as `planet:<kind>`, `emoji:<emoji>`, or
//! a line icon's name, which is what spaces held before planets.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    AnyElement, Image, ImageFormat, IntoElement, ParentElement, Rgba, Styled, div, img, px, svg,
};

use crate::icons;
use crate::theme::{argb, oklch};

/// The six kinds of planet, the ringed one first: it is the default.
pub const PLANETS: [&str; 6] = ["ring", "plain", "bands", "moon", "craters", "crescent"];
pub const DEFAULT: &str = "planet:ring";
pub const EMOJI: [&str; 28] = [
    "💼", "🏠", "📚", "🎓", "🎨", "🎧", "🎮", "✈️", "🌿", "🍋", "☕", "🧪", "🚀", "🌙", "⭐", "❤️",
    "🔥", "🌊", "🏔️", "🍕", "🐶", "🐱", "📷", "💡", "🛒", "💰", "🧘", "⚽",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind<'a> {
    Planet(&'a str),
    Emoji(&'a str),
    Glyph(&'a str),
}

pub fn parse(icon: &str) -> Kind<'_> {
    if let Some(kind) = icon.strip_prefix("planet:") {
        Kind::Planet(kind)
    } else if let Some(emoji) = icon.strip_prefix("emoji:") {
        Kind::Emoji(emoji)
    } else {
        Kind::Glyph(icon)
    }
}

fn hex(color: Rgba) -> String {
    format!("#{:06x}", argb(color) & 0x00ff_ffff)
}

/// The planet as an SVG, the design's drawing. It is drawn at 96 px and
/// shown smaller, so it stays sharp on any screen.
pub fn planet_svg(kind: &str, hue: f32) -> String {
    let (r, cx, cy) = if kind == "moon" {
        (5.6, 11., 13.)
    } else {
        (6.6, 12., 12.)
    };
    let c = |l: f32, chroma: f32| hex(oklch(l, chroma, hue, 1.));
    let sphere = format!(
        r#"<defs><radialGradient id="g" cx=".35" cy=".3" r=".85"><stop offset="0" stop-color="{}"/><stop offset=".5" stop-color="{}"/><stop offset="1" stop-color="{}"/></radialGradient><clipPath id="c"><circle cx="{cx}" cy="{cy}" r="{r}"/></clipPath><clipPath id="front"><rect x="0" y="12" width="24" height="12"/></clipPath></defs><circle cx="{cx}" cy="{cy}" r="{r}" fill="url(#g)"/>"#,
        c(0.94, 0.05),
        c(0.68, 0.14),
        c(0.38, 0.1),
    );
    let ring = |front: bool| {
        format!(
            r#"<g transform="rotate(-22 12 12)"><ellipse cx="12" cy="12" rx="10.8" ry="3.1" fill="none" stroke="{}" stroke-opacity="{}" stroke-width="1.2"{}/></g>"#,
            if front { c(0.74, 0.12) } else { c(0.7, 0.1) },
            if front { 1. } else { 0.6 },
            if front {
                r#" clip-path="url(#front)""#
            } else {
                ""
            },
        )
    };
    let extra = match kind {
        "bands" => format!(
            r#"<g clip-path="url(#c)" stroke="{}" stroke-opacity=".55" stroke-width="1.3" fill="none"><path d="M4 10.2c3 1 13 1 16 0M4 13.6c3 1 13 1 16 0"/></g>"#,
            c(0.42, 0.1)
        ),
        "craters" => format!(
            r#"<g fill="{}" fill-opacity=".45"><circle cx="10" cy="10.2" r="1.4"/><circle cx="14.4" cy="13.4" r="1"/><circle cx="10.8" cy="15" r=".8"/></g>"#,
            c(0.42, 0.1)
        ),
        "crescent" => format!(
            r#"<circle cx="15.2" cy="9.6" r="5.6" fill="{}" fill-opacity=".75" clip-path="url(#c)"/>"#,
            hex(oklch(0.2, 0.03, hue, 1.))
        ),
        "moon" => format!(
            r#"<circle cx="19" cy="5.4" r="2" fill="{}"/>"#,
            c(0.86, 0.04)
        ),
        _ => String::new(),
    };
    let ringed = kind == "ring";
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96" viewBox="0 0 24 24">{}{sphere}{extra}{}</svg>"#,
        if ringed { ring(false) } else { String::new() },
        if ringed { ring(true) } else { String::new() },
    )
}

thread_local! {
    /// Each colored drawing made once: GPUI keeps the drawn image by its
    /// bytes, so the same SVG must come back as the same image.
    static DRAWN: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
}

/// A colored SVG as an image GPUI can draw. Line icons are masks GPUI tints
/// with one color; planets and folders have several.
pub fn colored_svg(svg: String) -> Arc<Image> {
    DRAWN.with(|drawn| {
        drawn
            .borrow_mut()
            .entry(svg)
            .or_insert_with_key(|svg| {
                Arc::new(Image::from_bytes(
                    ImageFormat::Svg,
                    svg.clone().into_bytes(),
                ))
            })
            .clone()
    })
}

fn planet_image(kind: &str, hue: f32) -> Arc<Image> {
    colored_svg(planet_svg(kind, hue.round()))
}

/// A folder in its color, the design's drawing: a solid folder with a
/// lighter front, or an open one.
pub fn folder_svg(color: Rgba, open: bool) -> String {
    let fill = hex(color);
    let body = if open {
        format!(
            r##"<path d="M1.5 4c0-.9.7-1.5 1.5-1.5h3.1c.4 0 .8.2 1.1.5l.9 1h4.9c.8 0 1.5.7 1.5 1.5V7H1.5z" fill="{fill}" fill-opacity=".75"/><path d="M1.5 4v8.1c0 .8.7 1.5 1.5 1.5h9.8c.7 0 1.2-.4 1.4-1l1.4-4.3c.2-.6-.3-1.3-1-1.3H4.4c-.6 0-1.2.4-1.4 1L1.5 12" fill="{fill}"/><path d="M3 13.6h9.8c.7 0 1.2-.4 1.4-1l1.4-4.3c.2-.6-.3-1.3-1-1.3H4.4c-.6 0-1.2.4-1.4 1z" fill="#fff" fill-opacity=".26"/>"##
        )
    } else {
        format!(
            r##"<path d="M1.5 4c0-.9.7-1.5 1.5-1.5h3.1c.4 0 .8.2 1.1.5l.9 1h4.9c.8 0 1.5.7 1.5 1.5v6.6c0 .8-.7 1.5-1.5 1.5H3c-.8 0-1.5-.7-1.5-1.5z" fill="{fill}"/><path d="M1.5 6.4c0-.5.4-.9.9-.9h11.2c.5 0 .9.4.9.9v5.7c0 .8-.7 1.5-1.5 1.5H3c-.8 0-1.5-.7-1.5-1.5z" fill="#fff" fill-opacity=".26"/>"##
        )
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 16 16">{body}</svg>"#
    )
}

/// A folder icon at `size` DIPs.
pub fn folder(color: Rgba, open: bool, size: f32) -> AnyElement {
    img(colored_svg(folder_svg(color, open)))
        .size(px(size))
        .flex_none()
        .into_any_element()
}

/// The line icon a menu shows for a space: its own, or the spaces icon for
/// a planet or an emoji, which menus can't draw.
pub fn menu_icon(icon: &str) -> &'static str {
    match parse(icon) {
        Kind::Glyph(name) => icons::space_icon(name),
        _ => icons::SPACES,
    }
}

/// The icon at `size` DIPs. A planet takes `hue`; a line icon `ink`.
pub fn render(icon: &str, hue: f32, size: f32, ink: Rgba) -> AnyElement {
    match parse(icon) {
        Kind::Planet(kind) => img(planet_image(kind, hue))
            .size(px(size))
            .flex_none()
            .into_any_element(),
        Kind::Emoji(emoji) => div()
            .size(px(size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            // Emoji fill more of their box than line icons do.
            .text_size(px(size * 0.85))
            .line_height(px(size))
            .child(emoji.to_string())
            .into_any_element(),
        Kind::Glyph(name) => svg()
            .path(icons::space_icon(name))
            .size(px(size * 0.8))
            .flex_none()
            .text_color(ink)
            .into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_draw_in_their_color_open_or_closed() {
        let blue = oklch(0.64, 0.14, 250., 1.);
        let closed = folder_svg(blue, false);
        let open = folder_svg(blue, true);
        assert!(closed.contains(&hex(blue)) && open.contains(&hex(blue)));
        assert_ne!(closed, open);
        // The same drawing is the same image.
        assert!(Arc::ptr_eq(
            &colored_svg(closed.clone()),
            &colored_svg(closed)
        ));
    }

    #[test]
    fn icons_read_back_as_what_they_are() {
        assert_eq!(parse("planet:ring"), Kind::Planet("ring"));
        assert_eq!(parse("emoji:🚀"), Kind::Emoji("🚀"));
        // Spaces from before planets hold a line icon's name.
        assert_eq!(parse("code"), Kind::Glyph("code"));
    }

    #[test]
    fn every_planet_is_a_whole_svg_in_the_spaces_hue() {
        for kind in PLANETS {
            let svg = planet_svg(kind, 252.);
            assert!(
                svg.starts_with("<svg ") && svg.ends_with("</svg>"),
                "{kind}"
            );
            assert!(svg.contains(&hex(oklch(0.68, 0.14, 252., 1.))), "{kind}");
        }
        assert!(planet_svg("ring", 252.).contains("ellipse"));
        assert!(!planet_svg("plain", 252.).contains("ellipse"));
    }
}
