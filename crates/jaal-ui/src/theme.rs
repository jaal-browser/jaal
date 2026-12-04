//! jaal's colors and sizes, from docs/design/jaal.html.
//!
//! A space sets two hues: one tints the chrome, one colors the accent. Every
//! other color is computed from them in OKLCH, once for light and once for
//! dark, so a new space is two numbers.

use gpui::{BoxShadow, Hsla, Rgba, point, px};

/// The sidebar's width and the frame of chrome around the page, in DIPs.
pub const SIDEBAR_WIDTH: i32 = 236;
/// How wide the user may drag the sidebar. The narrowest is the design's
/// width, which the sidebar's menus and boxes are drawn for.
pub const SIDEBAR_MIN_WIDTH: i32 = SIDEBAR_WIDTH;
pub const SIDEBAR_MAX_WIDTH: i32 = 480;
pub const PAGE_FRAME: i32 = 8;
pub const PAGE_RADIUS: f32 = 10.;

/// What the design's `system-ui` resolves to on Windows 11.
pub const FONT: &str = "Segoe UI Variable Text";

/// An OKLCH color as sRGB. Channels outside sRGB are clipped.
pub fn oklch(lightness: f32, chroma: f32, hue_degrees: f32, alpha: f32) -> Rgba {
    let hue = hue_degrees.to_radians();
    let (a, b) = (chroma * hue.cos(), chroma * hue.sin());
    // OKLab to linear sRGB, Björn Ottosson's matrices.
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let gamma = |x: f32| {
        let x = x.clamp(0., 1.);
        if x <= 0.003_130_8 {
            12.92 * x
        } else {
            1.055 * x.powf(1. / 2.4) - 0.055
        }
    };
    Rgba {
        r: gamma(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s),
        g: gamma(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s),
        b: gamma(-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s),
        a: alpha,
    }
}

/// `0xAARRGGBB`, the form the engine takes colors in.
pub fn argb(color: Rgba) -> u32 {
    let byte = |x: f32| (x.clamp(0., 1.) * 255.).round() as u32;
    byte(color.a) << 24 | byte(color.r) << 16 | byte(color.g) << 8 | byte(color.b)
}

/// Every color the UI uses, named for its job.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub dark: bool,
    /// The chrome is a top-to-bottom gradient between these two.
    pub chrome_top: Rgba,
    pub chrome_bottom: Rgba,
    /// Text: primary, secondary, and hints or icons at rest.
    pub ink: Rgba,
    pub ink_2: Rgba,
    pub ink_3: Rgba,
    /// A resting fill (the address field), a hover fill, a hairline.
    pub fill: Rgba,
    pub fill_hover: Rgba,
    pub line: Rgba,
    pub accent: Rgba,
    pub accent_ink: Rgba,
    pub accent_fill: Rgba,
    /// Text on an accent background, as on a primary button.
    pub on_accent: Rgba,
    /// Words for a destructive action, such as "Delete space".
    pub danger: Rgba,
    /// The one raised thing in the sidebar: the active tab.
    pub raised: Rgba,
    pub raised_shadow: Vec<BoxShadow>,
    /// The command bar's glass, its hairline edge and the shadow under it.
    ///
    /// The glass: 74% in light, as the design has it, and 76% in dark, a
    /// little more than the design's 72%. Over a page of the opposite tone
    /// (a dark bar on a white page) the design's value turns the glass
    /// mid-grey and its secondary text hard to read. It was 82% and 86%
    /// until the user asked for clearer glass on 2026-12-02.
    pub glass: Rgba,
    pub glass_edge: Rgba,
    /// Menus and boxes drawn inside the sidebar: the glass's color, nearly
    /// opaque, since nothing blurs what is under them.
    pub menu: Rgba,
    pub glass_shadow: Vec<BoxShadow>,
    /// Smaller boxes over the page, such as the find bar. Tighter than the
    /// design's `--pop-shadow` (14 px down, 34 px blur): a box over the
    /// page is its own window, and that shadow would reach past the room
    /// the window can spare around it, where it ends in a hard edge.
    pub pop_shadow: Vec<BoxShadow>,
    /// The page card's shadow and hairline, drawn by the engine.
    pub card_shadow: Rgba,
    pub card_outline: Rgba,
}

/// A shadow with the design's CSS numbers.
fn shadow(color: Rgba, y: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow {
        color: Hsla::from(color),
        offset: point(px(0.), px(y)),
        // CSS blurs a shadow with a Gaussian whose standard deviation is half
        // the blur value. GPUI uses its blur radius as the deviation itself,
        // so the same number gives a shadow twice as wide and half as dark.
        blur_radius: px(blur / 2.),
        spread_radius: px(spread),
    }
}

impl Theme {
    /// `hue` tints the chrome and `accent_hue` colors the accent, both in
    /// OKLCH degrees.
    pub fn new(hue: f32, accent_hue: f32, dark: bool) -> Self {
        Self::for_space(hue, accent_hue, None, 1., dark)
    }

    /// A space's theme: `gradient_hue` is the hue the chrome fades to at its
    /// bottom, and `strength` scales how much color the chrome takes, from 0
    /// (grey) up; 1 is the design's soft tint.
    pub fn for_space(
        hue: f32,
        accent_hue: f32,
        gradient_hue: Option<f32>,
        strength: f32,
        dark: bool,
    ) -> Self {
        let h = hue;
        let ha = accent_hue;
        let hb = gradient_hue.unwrap_or(hue);
        let s = strength.max(0.);
        let white = |alpha: f32| oklch(1., 0., 0., alpha);
        let black = |alpha: f32| oklch(0., 0., 0., alpha);
        if dark {
            Self {
                dark,
                chrome_top: oklch(0.255, 0.016 * s, h, 1.),
                chrome_bottom: oklch(0.215, 0.018 * s, hb, 1.),
                ink: oklch(0.94, 0.006, h, 1.),
                ink_2: oklch(0.74, 0.012, h, 1.),
                ink_3: oklch(0.55, 0.014, h, 1.),
                fill: white(0.075),
                fill_hover: white(0.045),
                line: white(0.1),
                accent: oklch(0.76, 0.13, ha, 1.),
                accent_ink: oklch(0.83, 0.11, ha, 1.),
                accent_fill: oklch(0.76, 0.13, ha, 0.2),
                on_accent: oklch(0.2, 0.04, ha, 1.),
                danger: oklch(0.74, 0.15, 27., 1.),
                raised: white(0.15),
                raised_shadow: vec![
                    shadow(white(0.07), 0., 0., 0.5),
                    shadow(black(0.3), 1., 2., 0.),
                ],
                glass: oklch(0.27, 0.014, h, 0.76),
                menu: oklch(0.29, 0.014, h, 0.98),
                glass_edge: white(0.14),
                glass_shadow: vec![shadow(black(0.55), 28., 64., 0.)],
                pop_shadow: vec![shadow(black(0.45), 4., 12., 0.)],
                card_shadow: black(0.35),
                card_outline: white(0.1),
            }
        } else {
            Self {
                dark,
                chrome_top: oklch(0.932, 0.014 * s, h, 1.),
                chrome_bottom: oklch(0.9, 0.02 * s, hb, 1.),
                ink: oklch(0.27, 0.012, h, 1.),
                ink_2: oklch(0.52, 0.018, h, 1.),
                ink_3: oklch(0.69, 0.022, h, 1.),
                fill: oklch(0.35, 0.04, h, 0.085),
                fill_hover: oklch(0.35, 0.04, h, 0.05),
                line: oklch(0.35, 0.04, h, 0.14),
                accent: oklch(0.58, 0.15, ha, 1.),
                accent_ink: oklch(0.47, 0.14, ha, 1.),
                accent_fill: oklch(0.58, 0.15, ha, 0.14),
                on_accent: white(1.),
                danger: oklch(0.55, 0.19, 27., 1.),
                raised: white(1.),
                raised_shadow: vec![
                    shadow(oklch(0.3, 0.04, h, 0.12), 0., 0., 0.5),
                    shadow(oklch(0.3, 0.04, h, 0.16), 1., 2.5, 0.),
                ],
                glass: oklch(0.975, 0.006, h, 0.74),
                menu: oklch(0.975, 0.006, h, 0.98),
                glass_edge: oklch(0.25, 0.03, h, 0.16),
                glass_shadow: vec![
                    shadow(oklch(0.25, 0.03, h, 0.08), 2., 6., 0.),
                    shadow(oklch(0.25, 0.03, h, 0.32), 28., 64., 0.),
                ],
                pop_shadow: vec![
                    shadow(oklch(0.25, 0.03, h, 0.08), 2., 6., 0.),
                    shadow(oklch(0.25, 0.03, h, 0.2), 4., 12., 0.),
                ],
                card_shadow: oklch(0.3, 0.04, h, 0.12),
                card_outline: oklch(0.3, 0.04, h, 0.16),
            }
        }
    }

    /// The theme `space` asks for.
    pub fn of_space(space: &crate::sidebar::Space, dark: bool) -> Self {
        Self::for_space(
            space.hue,
            space.accent_hue,
            space.gradient_hue,
            space.strength,
            dark,
        )
    }

    /// The first space in the design: "Jaal".
    pub fn jaal(dark: bool) -> Self {
        Self::new(75., 42., dark)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(color: Rgba) -> String {
        format!("#{:06x}", argb(color) & 0x00ff_ffff)
    }

    // Reference values from the same formulas in JavaScript, which match what
    // a browser paints for these `oklch()` colors in docs/design/jaal.html.
    #[test]
    fn oklch_tokens_convert_to_the_srgb_a_browser_paints() {
        assert_eq!(hex(oklch(1., 0., 0., 1.)), "#ffffff");
        assert_eq!(hex(oklch(0., 0., 0., 1.)), "#000000");
        assert_eq!(hex(oklch(0.932, 0.014, 75., 1.)), "#eee7de");
        assert_eq!(hex(oklch(0.9, 0.02, 75., 1.)), "#e6dcd0");
        assert_eq!(hex(oklch(0.27, 0.012, 75., 1.)), "#2a2620");
        assert_eq!(hex(oklch(0.58, 0.15, 42., 1.)), "#c15627");
        assert_eq!(hex(oklch(0.76, 0.13, 42., 1.)), "#f6946d");
    }

    #[test]
    fn the_jaal_space_has_the_designs_chrome_and_accent() {
        let light = Theme::jaal(false);
        assert_eq!(hex(light.chrome_top), "#eee7de");
        assert_eq!(hex(light.chrome_bottom), "#e6dcd0");
        assert_eq!(hex(light.accent), "#c15627");

        let dark = Theme::jaal(true);
        assert_eq!(hex(dark.chrome_top), "#27221a");
        assert_eq!(hex(dark.chrome_bottom), "#1e1810");
        assert_eq!(hex(dark.accent), "#f6946d");
    }

    #[test]
    fn argb_keeps_alpha_in_the_top_byte() {
        assert_eq!(
            argb(Rgba {
                r: 1.,
                g: 0.,
                b: 0.5,
                a: 0.2
            }),
            0x33ff_0080
        );
    }

    #[test]
    fn a_spaces_strength_and_gradient_change_only_the_chrome() {
        let soft = Theme::for_space(75., 42., None, 1., false);
        assert_eq!(
            hex(soft.chrome_top),
            hex(Theme::new(75., 42., false).chrome_top)
        );
        // None is grey: the same chrome whatever the hue.
        let grey = Theme::for_space(75., 42., None, 0., false);
        let other_grey = Theme::for_space(255., 255., None, 0., false);
        assert_eq!(hex(grey.chrome_top), hex(other_grey.chrome_top));
        assert_eq!(hex(grey.chrome_bottom), hex(other_grey.chrome_bottom));
        // A gradient changes the bottom and leaves the top and the accent.
        let gradient = Theme::for_space(75., 42., Some(255.), 4.5, false);
        let vivid = Theme::for_space(75., 42., None, 4.5, false);
        assert_eq!(hex(gradient.chrome_top), hex(vivid.chrome_top));
        assert_ne!(hex(gradient.chrome_bottom), hex(vivid.chrome_bottom));
        assert_eq!(hex(gradient.accent), hex(soft.accent));
        // Vivid takes more color than soft.
        assert_ne!(hex(vivid.chrome_top), hex(soft.chrome_top));
    }
}
