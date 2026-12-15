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
/// The widest the sidebar gets in any window, as Zen stops its sidebar at
/// a fixed width (`zen.view.sidebar-expanded.max-width`, 500 px).
pub const SIDEBAR_MAX_WIDTH: i32 = 480;
/// The narrowest the page gets beside a wide sidebar: a phone's width, which
/// every responsive site has a layout for.
pub const PAGE_MIN_WIDTH: i32 = 400;
pub const PAGE_FRAME: i32 = 8;
pub const PAGE_RADIUS: f32 = 10.;

/// The widest the sidebar may be in a window whose client area is
/// `client_width` DIPs wide: `SIDEBAR_MAX_WIDTH`, or less in a narrow window
/// so the page keeps `PAGE_MIN_WIDTH`, but never under the design's width.
pub fn sidebar_max_width(client_width: i32) -> i32 {
    (client_width - PAGE_MIN_WIDTH - PAGE_FRAME).clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH)
}

/// Compact controls in sidebar panels; their type is the TypeScale's.
pub mod sidebar_panel {
    pub const GAP: f32 = 4.;
    pub const PADDING: f32 = 12.;
    pub const BUTTON_RADIUS: f32 = 7.;
    pub const BUTTON_HEIGHT: f32 = 28.;
    pub const ROW_HEIGHT: f32 = 36.;
    pub const PREVIEW_HEIGHT: f32 = 224.;
}

/// What the design's `system-ui` resolves to on Windows 11.
#[cfg(not(target_os = "macos"))]
pub const FONT: &str = "Segoe UI Variable Text";
#[cfg(target_os = "macos")]
pub const FONT: &str = ".AppleSystemUIFont";

/// Code in a reply. Cascadia ships with Windows 11; Menlo with macOS.
#[cfg(not(target_os = "macos"))]
pub const MONO: &str = "Cascadia Mono";
#[cfg(target_os = "macos")]
pub const MONO: &str = "Menlo";

/// Type sizes, each named for its job. A view that needs another size adds
/// one here with its first use.
pub mod text {
    use gpui::FontWeight;

    /// A tag beside a name, such as "Built in" or "github.com".
    pub const TAG: f32 = 11.;
    /// Code set in a caption line, such as a server's address.
    pub const CODE: f32 = 11.5;
    /// Meta under or beside a title, section headers, counts, shortcuts.
    pub const CAPTION: f32 = 12.;
    /// The line about a page under its title, an open row's facts and the
    /// small buttons on a row.
    pub const NOTE: f32 = 12.5;
    /// Code that names a row or fills a field: a skill's `/name`, a header.
    pub const CODE_NAME: f32 = 13.;
    /// A count pill or a model's short name at a sidebar row's end.
    pub const BADGE: f32 = 11.;
    /// Rows, buttons, fields and menus: the sidebar's row size.
    pub const BODY: f32 = 13.5;
    /// The title of a panel, a dialog or an empty state.
    pub const TITLE: f32 = 16.;
    /// A page's one heading, such as "Library".
    pub const DISPLAY: f32 = 22.;
    /// A thread's title, and the question over a new thread's box.
    pub const HEADING: f32 = 30.;

    /// Headings, the selected tab and a primary button.
    pub const STRONG: FontWeight = FontWeight::SEMIBOLD;
    /// One emphasized word in a line: a row's name, a raised button.
    pub const MEDIUM: FontWeight = FontWeight::MEDIUM;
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
    /// Icons beside caption text, such as Today's Clean up and Clear.
    pub const ICON_SMALL: f32 = 12.;
    /// The icon above an empty state's title.
    pub const ICON_LARGE: f32 = 24.;
    /// A favorite's tile, a step taller than a row so a site reads at a
    /// glance.
    pub const FAVORITE: f32 = 52.;
    /// A favorite's icon, larger than a row's so the tile doesn't look empty.
    pub const FAVORITE_ICON: f32 = 20.;
}

/// Type styles as methods, so a size always comes with its line height:
/// `div().body()`, `div().caption().strong()`.
pub trait TypeScale: Styled + Sized {
    fn caption(self) -> Self {
        self.text_size(px(text::CAPTION)).line_height(px(16.))
    }
    fn badge_text(self) -> Self {
        self.text_size(px(text::BADGE))
            .line_height(px(14.))
            .font_weight(text::STRONG)
    }
    fn body(self) -> Self {
        self.text_size(px(text::BODY)).line_height(px(20.))
    }
    fn tag(self) -> Self {
        self.text_size(px(text::TAG))
            .line_height(px(16.))
            .font_weight(text::MEDIUM)
    }
    fn note(self) -> Self {
        self.text_size(px(text::NOTE)).line_height(px(18.))
    }
    fn code(self) -> Self {
        self.font_family(MONO)
            .text_size(px(text::CODE))
            .line_height(px(16.))
    }
    fn code_name(self) -> Self {
        self.font_family(MONO)
            .text_size(px(text::CODE_NAME))
            .line_height(px(18.))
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
    fn heading(self) -> Self {
        self.text_size(px(text::HEADING))
            .line_height(px(38.))
            .font_weight(text::STRONG)
    }
    fn strong(self) -> Self {
        self.font_weight(text::STRONG)
    }
    fn medium(self) -> Self {
        self.font_weight(text::MEDIUM)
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
    /// Cap the strength of the space color on surfaces that carry text.
    tint: f32,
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
    /// The selected row or tab, in a list: a neutral fill.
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
    /// Something that is done or ready: a server's Ready dot.
    pub ok: Rgba,
    /// Elevation, lowest first. Level 1: the one raised thing in the
    /// sidebar, the active tab.
    pub raised: Rgba,
    pub raised_shadow: Vec<BoxShadow>,
    /// A row carried in a drag: raised, but solid, so the rows it passes
    /// over don't show through it.
    pub lifted: Rgba,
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
}

/// The ink that reads on a color content brings with it, such as a site's
/// own button: near black on a light one, else white.
pub fn ink_on(ground: Rgba) -> Rgba {
    let (lightness, _, _) = to_oklch(ground.r, ground.g, ground.b);
    if lightness > 0.72 {
        oklch(0.2, 0., 0., 1.)
    } else {
        oklch(1., 0., 0., 1.)
    }
}

/// The white edge that keeps the agent's pointer visible on any page.
pub fn pointer_edge() -> Rgba {
    oklch(1., 0., 0., 1.)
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

    /// A Rewind stretch's ground on the timeline, in its space's accent
    /// hue, so a block reads as its space in any window.
    pub fn stretch_tint(&self, hue: f32) -> Rgba {
        self.stretch(hue, if self.dark { 0.17 } else { 0.15 })
    }

    /// The stretch under the playhead.
    pub fn stretch_tint_on(&self, hue: f32) -> Rgba {
        self.stretch(hue, if self.dark { 0.32 } else { 0.28 })
    }

    /// The ring around the stretch under the playhead.
    pub fn stretch_edge(&self, hue: f32) -> Rgba {
        self.stretch(hue, if self.dark { 0.6 } else { 0.55 })
    }

    /// One visit's mark under the timeline.
    pub fn visit_tick(&self, hue: f32) -> Rgba {
        self.stretch(hue, 0.6)
    }

    fn stretch(&self, hue: f32, alpha: f32) -> Rgba {
        if self.dark {
            oklch(0.72, 0.11, hue, alpha)
        } else {
            oklch(0.62, 0.13, hue, alpha)
        }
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
    pub(crate) fn thread_prompt_shadow(&self) -> Vec<BoxShadow> {
        vec![
            shadow(oklch(0., 0., 0., 0.08), 10., 28., 0.),
            shadow(self.accent_fill, -10., 46., -15.),
        ]
    }

    fn light_overlay_shadow(hue: f32, near: f32, far: f32, y: f32, blur: f32) -> Vec<BoxShadow> {
        vec![
            shadow(oklch(0.25, 0.03, hue, near), 2., 6., 0.),
            shadow(oklch(0.25, 0.03, hue, far), y, blur, 0.),
        ]
    }

    /// Resolve the space palette against the current system appearance.
    pub fn from_look(look: &Look, system_dark: bool) -> Self {
        let h = look.hue();
        let tint = look.chroma().min(0.11);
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
                tint,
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
                surface: oklch(0.178, 0.25 * tint, h, 1.),
                surface_2: oklch(0.22, 0.38 * tint, h, 1.),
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
                ok: oklch(0.74, 0.13, 155., 1.),
                raised: white(0.12),
                raised_shadow: vec![
                    shadow(white(0.06), 0., 0., 0.5),
                    shadow(black(0.3), 1., 3., 0.),
                ],
                lifted: oklch(0.32, 0.46 * tint, h, 1.),
                glass: oklch(0.25, 0.5 * tint, h, 0.76),
                menu: oklch(0.27, 0.5 * tint, h, 0.98),
                glass_edge: white(0.14),
                glass_shadow: vec![shadow(black(0.5), 18., 44., 0.)],
                pop_shadow: vec![shadow(black(0.45), 4., 12., 0.)],
                card_shadow: black(0.35),
                card_outline: white(0.09),
            }
        } else {
            Self {
                dark,
                hue: h,
                tint,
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
                surface: oklch(0.985, 0.12 * tint, h, 1.),
                surface_2: oklch(0.955, 0.3 * tint, h, 1.),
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
                ok: oklch(0.55, 0.13, 155., 1.),
                raised: white(1.),
                raised_shadow: vec![
                    shadow(oklch(0.3, 0.03, h, 0.08), 0., 0., 0.5),
                    shadow(oklch(0.3, 0.03, h, 0.12), 1., 3., 0.),
                ],
                lifted: oklch(0.98, 0.2 * tint, h, 1.),
                glass: oklch(0.966, 0.35 * tint, h, 0.74),
                menu: oklch(0.966, 0.35 * tint, h, 0.98),
                glass_edge: oklch(0.25, 0.03, h, 0.2),
                glass_shadow: Self::light_overlay_shadow(h, 0.06, 0.22, 18., 44.),
                pop_shadow: Self::light_overlay_shadow(h, 0.08, 0.2, 4., 12.),
                card_shadow: oklch(0.3, 0.03, h, 0.08),
                card_outline: oklch(0.3, 0.03, h, 0.14),
            }
        }
    }

    /// The theme `space` asks for.
    pub fn of_space(space: &crate::sidebar::Space, system_dark: bool) -> Self {
        Self::from_look(&space.look, system_dark)
    }

    /// The page can be white under dark glass. Start close to black and
    /// lift the secondary text so shortcuts stay legible on that backdrop.
    pub(crate) fn for_composer(mut self) -> Self {
        self.glass_edge = self.line;
        if self.dark {
            self.glass = oklch(0.15, 0.3 * self.tint, self.hue, 0.80);
            self.ink_3 = oklch(0.76, 0.012, self.hue, 1.);
        } else {
            self.glass.a = 0.72;
            self.ink_3 = self.ink_2;
        }
        self.menu = Rgba {
            a: 0.95,
            ..self.glass
        };
        self
    }

    /// A switch's knob, white on either track in both themes.
    pub fn knob(&self) -> Rgba {
        oklch(1., 0., 0., 1.)
    }

    /// What dims the page behind a dialog.
    pub fn scrim(&self) -> Rgba {
        if self.dark {
            oklch(0., 0., 0., 0.35)
        } else {
            oklch(0.3, 0.02, self.hue, 0.18)
        }
    }

    /// The halo around a focused field or a dot that needs you.
    pub fn halo(&self) -> Vec<BoxShadow> {
        vec![shadow(self.accent_fill, 0., 0., 3.)]
    }

    /// Under a small primary button on a row, so it lifts off the surface.
    pub fn accent_shadow(&self) -> Vec<BoxShadow> {
        let color = Rgba {
            a: 0.3,
            ..self.accent_ink
        };
        vec![shadow(color, 1., 2., 0.)]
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
    fn panels_follow_the_space_and_grey_stays_neutral() {
        for dark in [false, true] {
            let colors = |dot| {
                let theme = Theme::from_look(&Look::new(dot), dark);
                [
                    theme.surface,
                    theme.surface_2,
                    theme.lifted,
                    theme.menu,
                    theme.glass,
                    theme.for_composer().glass,
                ]
            };
            for color in colors(Dot(0.7, 1.)) {
                assert!((color.r - color.b).abs() < 0.001);
                assert!((color.r - color.g).abs() < 0.001);
            }
            let blue = colors(Dot(0.7, 0.55));
            let warm = colors(Dot(0.1, 0.55));
            let muted = colors(Dot(0.7, 0.9));
            for ((blue, warm), muted) in blue.into_iter().zip(warm).zip(muted) {
                assert!(blue.b > blue.r && warm.r > warm.b);
                assert!(blue.b - blue.r > muted.b - muted.r);
            }
        }
    }

    #[test]
    fn labels_keep_contrast_on_saturated_spaces() {
        let luminance = |color: Rgba| {
            let linear = |v: f32| {
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
        };
        for dark in [false, true] {
            for step in 0..12 {
                let theme = Theme::from_look(&Look::new(Dot(step as f32 / 12., 0.)), dark);
                for label in [theme.ink, theme.ink_2] {
                    let text = luminance(label);
                    for panel in [theme.surface, theme.surface_2, theme.lifted, theme.menu] {
                        let background = luminance(panel);
                        let ratio = (text.max(background) + 0.05) / (text.min(background) + 0.05);
                        assert!(ratio >= 4.5, "contrast {ratio} on {panel:?}");
                    }
                }
            }
        }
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
    fn the_sidebar_stops_at_480_dips_and_sooner_in_a_narrow_window() {
        assert_eq!(sidebar_max_width(1920), SIDEBAR_MAX_WIDTH);
        assert_eq!(sidebar_max_width(888), SIDEBAR_MAX_WIDTH);
        assert_eq!(sidebar_max_width(764), 356);
        assert_eq!(sidebar_max_width(764) + PAGE_MIN_WIDTH + PAGE_FRAME, 764);
        assert_eq!(sidebar_max_width(600), SIDEBAR_MIN_WIDTH);
        assert_eq!(sidebar_max_width(0), SIDEBAR_MIN_WIDTH);
    }
}
