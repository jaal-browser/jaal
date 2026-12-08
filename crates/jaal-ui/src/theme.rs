//! jaal's design tokens: colors, type, spacing, radii, sizes and elevation.
//! Motion lives in motion.rs. The rules for using them are in
//! .agents/skills/jaal-design/SKILL.md, and `tests/design_tokens.rs` fails
//! on a raw color, font size or font weight anywhere else.
//!
//! A space's look (look.rs) sets a hue for the chrome and one for the
//! accent, and whether the chrome is light or dark. Every other color is
//! computed from them in OKLCH.

use gpui::{BoxShadow, FontWeight, Hsla, Rgba, Styled, point, px};
use jaal_engine::WindowPaint;

use crate::look::Look;

/// The sidebar's width and the frame of chrome around the page, in DIPs.
pub const SIDEBAR_WIDTH: i32 = 236;
/// How wide the user may drag the sidebar. The narrowest is the design's
/// width, which the sidebar's menus and boxes are drawn for.
pub const SIDEBAR_MIN_WIDTH: i32 = SIDEBAR_WIDTH;
pub const SIDEBAR_MAX_WIDTH: i32 = 480;
pub const PAGE_FRAME: i32 = 8;
pub const PAGE_RADIUS: f32 = 10.;

/// Compact controls and section headings in sidebar panels.
pub mod sidebar_panel {
    pub const CAPTION: f32 = 12.;
    pub const COMPACT_CAPTION: f32 = 11.;
    pub const BODY: f32 = 13.5;
    pub const TITLE: f32 = 16.;
    pub const GAP: f32 = 4.;
    pub const PADDING: f32 = 12.;
    pub const BUTTON_RADIUS: f32 = 7.;
    pub const BUTTON_HEIGHT: f32 = 28.;
    pub const ROW_HEIGHT: f32 = 36.;
    pub const PREVIEW_HEIGHT: f32 = 224.;
    pub const LIST_FADE_HEIGHT: f32 = 16.;
}

/// The A4c live view: the agent bar's buttons, the approval card's
/// question and rows, and the small pills. Their own sizes, from the spec.
pub mod live {
    /// The bar's strip above the page: 8 of frame, the 32 tall bar.
    pub const BAR_STRIP: i32 = 40;
    pub const BAR_HEIGHT: f32 = 32.;
    pub const BUTTON: f32 = 13.;
    pub const QUESTION: f32 = 15.;
    pub const ROW: f32 = 12.5;
    pub const PILL: f32 = 11.5;
    pub const MONO: &str = "Cascadia Mono";
}

/// Type styles for the live view, as `TypeScale` does for the rest.
pub trait LiveType: Styled + Sized {
    /// The bar's buttons: 13 semibold.
    fn button_text(self) -> Self {
        self.text_size(px(live::BUTTON))
            .line_height(px(16.))
            .font_weight(text::STRONG)
    }
    /// Ghost and danger buttons, and the change chip's quieter weight.
    fn medium(self) -> Self {
        self.font_weight(FontWeight::MEDIUM)
    }
    /// The approval card's question: 15 semibold.
    fn question(self) -> Self {
        self.text_size(px(live::QUESTION))
            .line_height(px(20.))
            .font_weight(text::STRONG)
    }
    /// The card's fact rows and the change list: 12.5 on 18.
    fn fact(self) -> Self {
        self.text_size(px(live::ROW)).line_height(px(18.))
    }
    /// "Needs you" pills: 11.5 semibold.
    fn pill(self) -> Self {
        self.text_size(px(live::PILL))
            .line_height(px(16.))
            .font_weight(text::STRONG)
    }
    /// The held request line, in mono.
    fn request_line(self) -> Self {
        self.text_size(px(live::PILL))
            .line_height(px(16.))
            .font_family(live::MONO)
    }
}

impl<T: Styled> LiveType for T {}

/// What the design's `system-ui` resolves to on Windows 11.
#[cfg(not(target_os = "macos"))]
pub const FONT: &str = "Segoe UI Variable Text";
#[cfg(target_os = "macos")]
pub const FONT: &str = ".AppleSystemUIFont";

/// Four sizes and two weights. Each size has one job.
pub mod text {
    use gpui::FontWeight;

    /// Meta under or beside a title, section headers, counts, shortcuts.
    pub const CAPTION: f32 = 12.;
    /// Rows, buttons, fields and menus: the sidebar's row size.
    pub const BODY: f32 = 13.5;
    /// The title of a panel, a dialog or an empty state.
    pub const TITLE: f32 = 16.;
    /// A page's one heading, such as "Library".
    pub const DISPLAY: f32 = 22.;

    /// Headings, the selected tab, a primary button. Never body text.
    pub const STRONG: FontWeight = FontWeight::SEMIBOLD;
}

/// Every gap, padding and margin, in DIPs: a 4 px grid.
pub mod space {
    pub const S1: f32 = 4.;
    pub const S2: f32 = 8.;
    pub const S3: f32 = 12.;
    pub const S4: f32 = 16.;
    pub const S5: f32 = 20.;
    pub const S6: f32 = 24.;
    pub const S8: f32 = 32.;
    pub const S12: f32 = 48.;
}

/// Corner radii. A box inside another takes the outer radius minus the
/// padding between them: a menu (LARGE, 4 px padding) holds MEDIUM items.
pub mod radius {
    /// Chips, keycaps, favicons' backing.
    pub const SMALL: f32 = 6.;
    /// Rows, buttons, fields, menu items.
    pub const MEDIUM: f32 = 8.;
    /// Menus, popovers, panels.
    pub const LARGE: f32 = 12.;
}

/// Heights and icon sizes shared by the components in ui.rs.
pub mod size {
    /// A list row, as in the Library: one line, a 16 px icon.
    pub const ROW: f32 = 36.;
    /// Buttons, search fields, tabs and menu items.
    pub const CONTROL: f32 = 32.;
    /// Chips: small labels such as "4 pages" or "Soon".
    pub const CHIP: f32 = 20.;
    /// Icons and favicons in rows, buttons and menus.
    pub const ICON: f32 = 16.;
    /// The icon above an empty state's title.
    pub const ICON_LARGE: f32 = 24.;
}

/// Type styles as methods, so a size always comes with its line height:
/// `div().body()`, `div().caption().strong()`.
pub trait TypeScale: Styled + Sized {
    fn caption(self) -> Self {
        self.text_size(px(text::CAPTION)).line_height(px(16.))
    }
    fn body(self) -> Self {
        self.text_size(px(text::BODY)).line_height(px(20.))
    }
    fn title(self) -> Self {
        self.text_size(px(text::TITLE))
            .line_height(px(22.))
            .font_weight(text::STRONG)
    }
    fn display(self) -> Self {
        self.text_size(px(text::DISPLAY))
            .line_height(px(28.))
            .font_weight(text::STRONG)
    }
    fn strong(self) -> Self {
        self.font_weight(text::STRONG)
    }
    fn regular(self) -> Self {
        self.font_weight(FontWeight::NORMAL)
    }
}

impl<T: Styled> TypeScale for T {}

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

/// sRGB channels (0 to 1) as OKLCH: lightness, chroma and hue in degrees.
/// The inverse of [`oklch`], for colors other browsers give as RGB.
pub fn to_oklch(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let linear = |x: f32| {
        if x <= 0.040_45 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (linear(r), linear(g), linear(b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let lightness = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let bb = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (
        lightness,
        (a * a + bb * bb).sqrt(),
        bb.atan2(a).to_degrees().rem_euclid(360.),
    )
}

/// `0xAARRGGBB`, the form the engine takes colors in.
pub fn argb(color: Rgba) -> u32 {
    let byte = |x: f32| (x.clamp(0., 1.) * 255.).round() as u32;
    byte(color.a) << 24 | byte(color.r) << 16 | byte(color.g) << 8 | byte(color.b)
}

/// Every color the UI uses, named for its job.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    /// Whether the chrome is dark. A space can be dark on a light system.
    pub dark: bool,
    /// The chrome's hue, which greys lean toward.
    pub hue: f32,
    /// What the engine paints behind the page and the sidebar, at the
    /// space's opacity over the blurred desktop.
    pub paint: WindowPaint,
    /// The paint as solid colors, top and bottom, for what is drawn over the
    /// page, where the desktop doesn't show.
    pub chrome_top: Rgba,
    pub chrome_bottom: Rgba,
    /// Text: primary, secondary, hints or icons at rest, and disabled.
    pub ink: Rgba,
    pub ink_2: Rgba,
    pub ink_3: Rgba,
    pub ink_4: Rgba,
    /// A resting fill (the address field), a hover fill, a pressed fill, a
    /// hairline and a stronger one.
    pub fill: Rgba,
    pub fill_hover: Rgba,
    pub fill_press: Rgba,
    pub line: Rgba,
    pub line_strong: Rgba,
    /// A favorite's tile, its hover, and its hairline edge.
    pub tile: Rgba,
    pub tile_hover: Rgba,
    pub tile_edge: Rgba,
    /// Where content is read: the Library, Settings, a thread. Opaque.
    pub surface: Rgba,
    /// A panel inset in the surface, such as the Library's details: one
    /// tone apart, so it groups without a border.
    pub surface_2: Rgba,
    /// The selected row or tab, in a list: neutral, never the accent.
    pub selected: Rgba,
    /// A small tile behind a favicon that would vanish on this theme, such
    /// as GitHub's white mark in light mode (favicons::render decides).
    pub icon_plate: Rgba,
    /// The one color for the next action, focus and the current choice.
    pub accent: Rgba,
    pub accent_ink: Rgba,
    pub accent_fill: Rgba,
    /// Text on an accent background, as on a primary button.
    pub on_accent: Rgba,
    /// Words for a destructive action, such as "Delete space".
    pub danger: Rgba,
    /// Elevation, lowest first. Level 1: the one raised thing in the
    /// sidebar, the active tab.
    pub raised: Rgba,
    pub raised_shadow: Vec<BoxShadow>,
    /// Level 3: the command bar's glass, its hairline edge and the shadow
    /// under it; menus use the same shadow.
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
    /// Level 2: smaller boxes over the page, such as the find bar. Tighter than the
    /// design's `--pop-shadow` (14 px down, 34 px blur): a box over the
    /// page is its own window, and that shadow would reach past the room
    /// the window can spare around it, where it ends in a hard edge.
    pub pop_shadow: Vec<BoxShadow>,
    /// The page card's shadow and hairline, drawn by the engine.
    pub card_shadow: Rgba,
    pub card_outline: Rgba,
    /// "Needs you": a fixed amber, so waiting reads the same in every
    /// space. Its fill, its words, and the icon ink on a `wait` chip.
    pub wait: Rgba,
    pub wait_fill: Rgba,
    pub wait_ink: Rgba,
    pub on_wait: Rgba,
    /// Behind a failed run's alert.
    pub danger_fill: Rgba,
    /// The approval card: `surface`, a step lighter in dark.
    pub popover: Rgba,
}

impl Theme {
    /// A folder's color, the design's `--f-*` tokens.
    pub fn folder(&self, color: crate::sidebar::FolderColor) -> Rgba {
        use crate::sidebar::FolderColor::*;
        let (l, c, h) = match (color, self.dark) {
            (Amber, false) => (0.78, 0.14, 75.),
            (Blue, false) => (0.64, 0.14, 250.),
            (Violet, false) => (0.62, 0.16, 295.),
            (Green, false) => (0.68, 0.13, 155.),
            (Coral, false) => (0.68, 0.15, 30.),
            (Gray, false) => (0.66, 0.01, self.hue),
            (Amber, true) => (0.8, 0.13, 75.),
            (Blue, true) => (0.72, 0.12, 245.),
            (Violet, true) => (0.72, 0.14, 300.),
            (Green, true) => (0.76, 0.12, 160.),
            (Coral, true) => (0.74, 0.13, 30.),
            (Gray, true) => (0.6, 0.01, self.hue),
        };
        oklch(l, c, h, 1.)
    }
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
    /// Resolve the space palette against the current system appearance.
    pub fn from_look(look: &Look, system_dark: bool) -> Self {
        let h = look.hue();
        let ha = look.accent_hue();
        let dark = look.is_dark(system_dark);
        let (chrome_top, chrome_bottom) = look.solid(system_dark);
        let paint = look.paint(system_dark);
        let white = |alpha: f32| oklch(1., 0., 0., alpha);
        let black = |alpha: f32| oklch(0., 0., 0., alpha);
        if dark {
            Self {
                dark,
                hue: h,
                paint,
                chrome_top,
                chrome_bottom,
                ink: oklch(0.95, 0.006, h, 1.),
                ink_2: oklch(0.8, 0.012, h, 1.),
                ink_3: oklch(0.62, 0.016, h, 1.),
                ink_4: oklch(0.48, 0.016, h, 1.),
                fill: white(0.075),
                fill_hover: white(0.05),
                fill_press: white(0.11),
                surface: oklch(0.17, 0.006, h, 1.),
                surface_2: oklch(0.2, 0.008, h, 1.),
                selected: white(0.09),
                icon_plate: oklch(0.9, 0.006, h, 1.),
                line: white(0.085),
                line_strong: white(0.22),
                tile: white(0.06),
                tile_hover: white(0.1),
                tile_edge: white(0.08),
                accent: oklch(0.74, 0.13, ha, 1.),
                accent_ink: oklch(0.82, 0.11, ha, 1.),
                accent_fill: oklch(0.74, 0.13, ha, 0.2),
                on_accent: oklch(0.2, 0.04, ha, 1.),
                danger: oklch(0.72, 0.16, 27., 1.),
                raised: white(0.12),
                raised_shadow: vec![
                    shadow(white(0.06), 0., 0., 0.5),
                    shadow(black(0.3), 1., 3., 0.),
                ],
                glass: oklch(0.25, 0.012, h, 0.76),
                menu: oklch(0.27, 0.012, h, 0.98),
                glass_edge: white(0.14),
                glass_shadow: vec![shadow(black(0.5), 18., 44., 0.)],
                pop_shadow: vec![shadow(black(0.45), 4., 12., 0.)],
                card_shadow: black(0.35),
                card_outline: white(0.09),
                wait: oklch(0.8, 0.13, 78., 1.),
                wait_fill: oklch(0.8, 0.13, 78., 0.2),
                wait_ink: oklch(0.87, 0.11, 82., 1.),
                on_wait: oklch(0.25, 0.05, 70., 1.),
                danger_fill: oklch(0.72, 0.16, 27., 0.18),
                popover: oklch(0.24, 0.01, h, 1.),
            }
        } else {
            Self {
                dark,
                hue: h,
                paint,
                chrome_top,
                chrome_bottom,
                ink: oklch(0.24, 0.012, h, 1.),
                ink_2: oklch(0.38, 0.014, h, 1.),
                ink_3: oklch(0.57, 0.018, h, 1.),
                ink_4: oklch(0.7, 0.016, h, 1.),
                fill: oklch(0.3, 0.03, h, 0.075),
                fill_hover: oklch(0.3, 0.03, h, 0.05),
                fill_press: oklch(0.3, 0.03, h, 0.11),
                surface: white(1.),
                surface_2: oklch(0.975, 0.004, h, 1.),
                selected: oklch(0.3, 0.03, h, 0.085),
                icon_plate: oklch(0.3, 0.012, h, 1.),
                line: oklch(0.3, 0.03, h, 0.1),
                line_strong: oklch(0.3, 0.03, h, 0.26),
                tile: white(0.5),
                tile_hover: white(0.72),
                tile_edge: oklch(0.3, 0.03, h, 0.1),
                accent: oklch(0.57, 0.15, ha, 1.),
                accent_ink: oklch(0.47, 0.14, ha, 1.),
                accent_fill: oklch(0.57, 0.15, ha, 0.14),
                on_accent: white(1.),
                danger: oklch(0.56, 0.19, 27., 1.),
                raised: white(1.),
                raised_shadow: vec![
                    shadow(oklch(0.3, 0.03, h, 0.08), 0., 0., 0.5),
                    shadow(oklch(0.3, 0.03, h, 0.12), 1., 3., 0.),
                ],
                glass: oklch(0.985, 0.006, h, 0.74),
                menu: oklch(0.985, 0.006, h, 0.98),
                glass_edge: oklch(0.25, 0.03, h, 0.2),
                glass_shadow: vec![
                    shadow(oklch(0.25, 0.03, h, 0.06), 2., 6., 0.),
                    shadow(oklch(0.25, 0.03, h, 0.22), 18., 44., 0.),
                ],
                pop_shadow: vec![
                    shadow(oklch(0.25, 0.03, h, 0.08), 2., 6., 0.),
                    shadow(oklch(0.25, 0.03, h, 0.2), 4., 12., 0.),
                ],
                card_shadow: oklch(0.3, 0.03, h, 0.08),
                card_outline: oklch(0.3, 0.03, h, 0.14),
                wait: oklch(0.75, 0.15, 75., 1.),
                wait_fill: oklch(0.75, 0.15, 75., 0.22),
                wait_ink: oklch(0.47, 0.11, 65., 1.),
                on_wait: oklch(0.25, 0.05, 70., 1.),
                danger_fill: oklch(0.56, 0.19, 27., 0.12),
                popover: white(1.),
            }
        }
    }

    /// The theme `space` asks for.
    pub fn of_space(space: &crate::sidebar::Space, system_dark: bool) -> Self {
        Self::from_look(&space.look, system_dark)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{Dot, Mode};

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
    fn a_space_can_be_dark_on_a_light_system() {
        let mut look = Look::new(Dot(0.7, 0.55));
        assert!(!Theme::from_look(&look, false).dark);
        assert!(Theme::from_look(&look, true).dark);
        look.mode = Mode::Dark;
        let dark = Theme::from_look(&look, false);
        assert!(dark.dark);
        assert!(dark.paint.dark);
        look.mode = Mode::Light;
        assert!(!Theme::from_look(&look, true).dark);
    }

    #[test]
    fn the_work_space_has_the_designs_ink_and_accent() {
        // The Work space uses hue 252.
        let light = Theme::from_look(&Look::new(Dot(0.7, 0.55)), false);
        assert_eq!(hex(light.ink), hex(oklch(0.24, 0.012, 252., 1.)));
        assert_eq!(hex(light.accent), hex(oklch(0.57, 0.15, 252., 1.)));
        assert_eq!(light.paint.opacity, 0.5);
        assert!(light.paint.blur_behind);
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
}
