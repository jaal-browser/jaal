//! A space's look has up to three colors, a light, dark or auto appearance,
//! a color or galaxy paint, a setting for how opaque
//! the chrome is over the blurred desktop, and film grain. Every color the
//! UI uses is computed from it (theme.rs).
//!
//! A color is a point on the space editor's pad: left to right is the hue,
//! top to bottom how strong it is, top the strongest.

use gpui::Rgba;
use jaal_engine::{PaintLayer, WindowPaint};
use serde::{Deserialize, Serialize};

use crate::theme::{argb, oklch};

/// A color on the pad: `x` the hue (0 to 1 around the wheel), `y` how
/// strong (0 is the strongest, 1 no color). Saved as `[x, y]`. The pad's
/// bottom also leans to the mode's extreme: black in dark, white in light.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Dot(pub f32, pub f32);

impl Dot {
    pub fn hue(self) -> f32 {
        self.0 * 360.
    }

    /// OKLCH chroma: 0.17 at the pad's top, none at its bottom.
    pub fn chroma(self) -> f32 {
        0.17 * (1. - self.1.clamp(0., 1.))
    }

    pub fn swatch(self) -> Rgba {
        oklch(0.72, self.chroma(), self.hue(), 1.)
    }

    /// How far toward black (dark) or white (light) the chrome goes, 0 to
    /// 1. Squared so the pad's upper half keeps the shades spaces had.
    fn depth(self) -> f32 {
        self.1.clamp(0., 1.).powi(2)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Auto,
    Light,
    Dark,
}

pub const MAX_COLORS: usize = 3;
/// At the bottom of the dial only the blurred desktop and the veil the
/// engine lays over it are left.
pub const MIN_OPACITY: f32 = 0.0;
pub const DEFAULT_OPACITY: f32 = 0.5;
pub const DEFAULT_GRAIN: f32 = 0.3;
/// Stars in the galaxy, per 520 by 700 DIPs.
const GALAXY_STARS: u32 = 80;
/// The accent of a grey space: Lokha's blue.
const GREY_ACCENT_HUE: f32 = 252.;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Look {
    /// One to three; the first sets the accent.
    pub colors: Vec<Dot>,
    #[serde(default)]
    pub mode: Mode,
    /// A night sky instead of plain color: always dark.
    #[serde(default)]
    pub galaxy: bool,
    /// How much of the paint covers the blurred desktop, MIN_OPACITY to 1.
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    /// Film grain, 0 to 1.
    #[serde(default = "default_grain")]
    pub grain: f32,
}

pub fn percent(share: f32) -> String {
    format!("{}%", (share * 100.).round())
}

/// The opacity dial's value, its ends named for what the window becomes.
pub fn opacity_label(opacity: f32) -> String {
    match percent(opacity).as_str() {
        "0%" => "Glass".into(),
        "100%" => "Solid".into(),
        other => other.into(),
    }
}

fn default_opacity() -> f32 {
    DEFAULT_OPACITY
}

fn default_grain() -> f32 {
    DEFAULT_GRAIN
}

/// The editor's presets: the galaxy first, then single colors and pairs, as
/// the design has them.
pub const PRESETS: [(bool, &[Dot]); 15] = [
    (true, &[Dot(0.8, 0.15), Dot(0.58, 0.3)]),
    (false, &[Dot(0.7, 0.55)]),
    (false, &[Dot(0.09, 0.3), Dot(0.9, 0.42)]),
    (false, &[Dot(0.42, 0.4)]),
    (false, &[Dot(0.2, 0.25)]),
    (false, &[Dot(0.55, 0.3), Dot(0.75, 0.45)]),
    (false, &[Dot(0.95, 0.35)]),
    (false, &[Dot(0.5, 0.98)]),
    (false, &[Dot(0.12, 0.5), Dot(0.18, 0.2)]),
    (false, &[Dot(0.32, 0.3), Dot(0.5, 0.5)]),
    (false, &[Dot(0.85, 0.2)]),
    (false, &[Dot(0.62, 0.25), Dot(0.02, 0.4), Dot(0.3, 0.5)]),
    (false, &[Dot(0.04, 0.2)]),
    (false, &[Dot(0.66, 0.7)]),
    (false, &[Dot(0.27, 0.45)]),
];

/// The colors new spaces take, in turn: the design's Work, Personal and
/// School, then the presets' single colors.
pub const NEW_SPACE_COLORS: [Dot; 8] = [
    Dot(0.7, 0.55),
    Dot(0.09, 0.45),
    Dot(0.42, 0.4),
    Dot(0.2, 0.3),
    Dot(0.95, 0.35),
    Dot(0.85, 0.3),
    Dot(0.55, 0.4),
    Dot(0.04, 0.3),
];

impl Default for Look {
    fn default() -> Self {
        Look::new(NEW_SPACE_COLORS[0])
    }
}

impl Look {
    /// One color, the design's opacity and grain.
    pub fn new(color: Dot) -> Self {
        Look {
            colors: vec![color],
            mode: Mode::Auto,
            galaxy: false,
            opacity: DEFAULT_OPACITY,
            grain: DEFAULT_GRAIN,
        }
    }

    /// The look of a space saved before looks: its chrome hue and how strong
    /// it was (0, 1, 2.5 or 4.5), and the hue its chrome faded to.
    pub fn from_hues(hue: f32, strength: f32, gradient_hue: Option<f32>) -> Self {
        let y = if strength <= 0. {
            1.
        } else {
            (0.62 - 0.08 * strength).clamp(0.2, 0.6)
        };
        let mut look = Look::new(Dot(hue.rem_euclid(360.) / 360., y));
        if let Some(gradient_hue) = gradient_hue {
            look.colors
                .push(Dot(gradient_hue.rem_euclid(360.) / 360., y));
        }
        look
    }

    fn first(&self) -> Dot {
        self.colors.first().copied().unwrap_or(NEW_SPACE_COLORS[0])
    }

    /// The hue every grey and ink in the chrome leans toward.
    pub fn hue(&self) -> f32 {
        self.first().hue()
    }

    pub fn chroma(&self) -> f32 {
        self.first().chroma()
    }

    pub fn accent_hue(&self) -> f32 {
        if self.chroma() < 0.03 {
            GREY_ACCENT_HUE
        } else {
            self.hue()
        }
    }

    pub fn is_dark(&self, system_dark: bool) -> bool {
        self.galaxy
            || match self.mode {
                Mode::Auto => system_dark,
                Mode::Light => false,
                Mode::Dark => true,
            }
    }

    /// The chrome's color under one dot, before opacity.
    fn chrome_color(dot: Dot, dark: bool) -> Rgba {
        if dark {
            oklch(0.27 - 0.17 * dot.depth(), dot.chroma() * 0.6, dot.hue(), 1.)
        } else {
            oklch(
                0.93 + 0.06 * dot.depth(),
                dot.chroma() * 0.55,
                dot.hue(),
                1.,
            )
        }
    }

    /// The chrome as one solid color at the top and bottom, for what is
    /// drawn over the page rather than over the desktop.
    pub fn solid(&self, system_dark: bool) -> (Rgba, Rgba) {
        if self.galaxy {
            let base = oklch(0.13, 0.03, self.hue(), 1.);
            let low = oklch(
                0.2,
                0.06,
                self.colors.get(1).map_or(self.hue(), |dot| dot.hue()),
                1.,
            );
            return (base, low);
        }
        let dark = self.is_dark(system_dark);
        // The design's `--chrome-solid`: quieter than the paint, which the
        // blurred desktop under it tones down. Its tint is 1 at the
        // strength new spaces start with.
        let solid = |dot: Dot| {
            let tint = dot.chroma() / Dot(0., 0.55).chroma();
            if dark {
                oklch(0.205 - 0.105 * dot.depth(), 0.02 * tint, dot.hue(), 1.)
            } else {
                oklch(0.945 + 0.045 * dot.depth(), 0.022 * tint, dot.hue(), 1.)
            }
        };
        let top = solid(self.first());
        let bottom = self.colors.get(1).map_or(top, |dot| solid(*dot));
        (top, bottom)
    }

    /// What the engine paints behind the page and the sidebar: the design's
    /// `--paint` at the look's opacity over the blurred desktop, and its
    /// grain.
    pub fn paint(&self, system_dark: bool) -> WindowPaint {
        let dark = self.is_dark(system_dark);
        let clear = |color: Rgba| argb(Rgba { a: 0., ..color });
        let mut layers = Vec::new();
        let base;
        if self.galaxy {
            let h0 = self.hue();
            let h1 = self.colors.get(1).map_or(h0 + 60., |dot| dot.hue());
            let h2 = self.colors.get(2).map_or(h0, |dot| dot.hue());
            base = oklch(0.13, 0.03, h0, 1.);
            // CSS lists the top layer first; these go bottom up.
            let glows = [
                ((0.6, 0.5), (0.7, 0.6), oklch(0.24, 0.08, h2, 1.), 0.8),
                ((0.15, 0.95), (0.6, 0.5), oklch(0.38, 0.12, h1, 0.7), 0.7),
                ((0., 0.1), (0.55, 0.45), oklch(0.42, 0.14, h0, 0.85), 0.7),
            ];
            for (center, radius, color, to_at) in glows {
                layers.push(PaintLayer::Radial {
                    center,
                    radius,
                    from: argb(color),
                    to: clear(color),
                    to_at,
                });
            }
        } else {
            let colors: Vec<Rgba> = self
                .colors
                .iter()
                .map(|dot| Self::chrome_color(*dot, dark))
                .collect();
            base = colors
                .first()
                .copied()
                .unwrap_or(Self::chrome_color(self.first(), dark));
            if colors.len() >= 2 {
                layers.push(PaintLayer::Linear {
                    angle: 165.,
                    from: argb(colors[0]),
                    to: argb(colors[1]),
                });
            }
            if let Some(&glow) = colors.get(2) {
                layers.push(PaintLayer::Radial {
                    center: (0., 1.),
                    radius: (0.9, 0.55),
                    from: argb(glow),
                    to: clear(glow),
                    to_at: 0.75,
                });
            }
        }
        let opacity = self.opacity.clamp(MIN_OPACITY, 1.);
        WindowPaint {
            base: argb(base),
            layers,
            opacity,
            blur_behind: opacity < 1.,
            dark,
            stars: if self.galaxy { GALAXY_STARS } else { 0 },
            grain: self.grain.clamp(0., 1.),
        }
    }

    /// Part way from `self` to `to`, for the change between spaces. Hues go
    /// the short way round. Looks of different shapes (more colors, or one
    /// a galaxy) can't be mixed, so `to` applies at once.
    pub fn between(&self, to: &Look, t: f32) -> Look {
        if self.colors.len() != to.colors.len() || self.galaxy != to.galaxy || self.mode != to.mode
        {
            return to.clone();
        }
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let hue = |a: f32, b: f32| {
            let mut delta = b - a;
            if delta > 0.5 {
                delta -= 1.;
            } else if delta < -0.5 {
                delta += 1.;
            }
            (a + delta * t).rem_euclid(1.)
        };
        Look {
            colors: self
                .colors
                .iter()
                .zip(&to.colors)
                .map(|(a, b)| Dot(hue(a.0, b.0), mix(a.1, b.1)))
                .collect(),
            mode: to.mode,
            galaxy: to.galaxy,
            opacity: mix(self.opacity, to.opacity),
            grain: mix(self.grain, to.grain),
        }
    }

    /// Colors that sit well with the first one, for the pad's harmony
    /// button: the first, then the colors a third of the wheel either side,
    /// as strong as it is.
    pub fn harmony(&self) -> Vec<Dot> {
        let first = self.first();
        let count = self.colors.len().clamp(2, MAX_COLORS);
        (0..count)
            .map(|index| Dot((first.0 + index as f32 / 3.).rem_euclid(1.), first.1))
            .collect()
    }

    /// Adds a color a little round the wheel from the last one. False when
    /// the look has all it may hold.
    pub fn add_color(&mut self) -> bool {
        if self.colors.len() >= MAX_COLORS {
            return false;
        }
        let last = self.colors.last().copied().unwrap_or(self.first());
        self.colors
            .push(Dot((last.0 + 0.15).rem_euclid(1.), (last.1 + 0.1).min(0.9)));
        true
    }

    /// Takes the last color off. False when only one is left.
    pub fn remove_color(&mut self) -> bool {
        if self.colors.len() <= 1 {
            return false;
        }
        self.colors.pop();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grey_space_borrows_the_blue_accent() {
        let grey = Look::new(Dot(0.1, 1.));
        assert_eq!(grey.accent_hue(), 252.);
        let colored = Look::new(Dot(0.1, 0.3));
        assert_eq!(colored.accent_hue(), colored.hue());
    }

    #[test]
    fn a_galaxy_is_always_dark_and_has_stars() {
        let mut look = Look::new(Dot(0.8, 0.15));
        look.mode = Mode::Light;
        look.galaxy = true;
        assert!(look.is_dark(false));
        let paint = look.paint(false);
        assert!(paint.dark);
        assert_eq!(paint.stars, 80);
        assert_eq!(paint.layers.len(), 3);
    }

    #[test]
    fn colors_paint_as_the_design_layers_them() {
        let mut look = Look::new(Dot(0.7, 0.55));
        assert!(look.paint(false).layers.is_empty());
        assert!(look.add_color());
        assert!(matches!(
            look.paint(false).layers[..],
            [PaintLayer::Linear { angle: 165., .. }]
        ));
        assert!(look.add_color());
        assert!(!look.add_color());
        assert!(matches!(
            look.paint(false).layers[..],
            [PaintLayer::Linear { .. }, PaintLayer::Radial { .. }]
        ));
        assert!(look.remove_color() && look.remove_color());
        assert!(!look.remove_color());
    }

    #[test]
    fn the_desktop_shows_through_until_the_dial_is_full() {
        let mut look = Look::default();
        assert!(look.paint(false).blur_behind);
        assert_eq!(look.paint(false).opacity, 0.5);
        look.opacity = 1.;
        assert!(!look.paint(false).blur_behind);
        look.opacity = 0.;
        assert_eq!(look.paint(false).opacity, 0.);
        assert!(look.paint(false).blur_behind);
    }

    #[test]
    fn the_pads_bottom_paints_black_in_dark_and_white_in_light() {
        let lightness = |color: Rgba| (color.r + color.g + color.b) / 3.;
        let mut look = Look::new(Dot(0.3, 1.));
        look.mode = Mode::Dark;
        let base = |look: &Look| {
            let argb = look.paint(false).base;
            let channel = |shift: u32| ((argb >> shift) & 0xff) as f32 / 255.;
            Rgba {
                r: channel(16),
                g: channel(8),
                b: channel(0),
                a: 1.,
            }
        };
        assert!(lightness(base(&look)) < 0.03, "{:?}", base(&look));
        assert!(lightness(look.solid(false).0) < 0.03);
        look.mode = Mode::Light;
        assert!(lightness(base(&look)) > 0.97);
        // Up the pad a space keeps the shade it had before the pad's bottom
        // went to black: lightness 0.27 at the same color.
        let strong = Dot(0.3, 0.3);
        look.colors[0] = strong;
        look.mode = Mode::Dark;
        let before = oklch(0.27, strong.chroma() * 0.6, strong.hue(), 1.);
        let now = base(&look);
        assert!(
            (lightness(now) - lightness(before)).abs() < 0.02,
            "{now:?} against {before:?}"
        );
    }

    #[test]
    fn the_dial_names_its_ends() {
        assert_eq!(opacity_label(0.), "Glass");
        assert_eq!(opacity_label(0.004), "Glass");
        assert_eq!(opacity_label(0.5), "50%");
        assert_eq!(opacity_label(1.), "Solid");
    }

    #[test]
    fn an_old_space_keeps_its_hue() {
        let look = Look::from_hues(255., 1., Some(300.));
        assert!((look.hue() - 255.).abs() < 0.01);
        assert_eq!(look.colors.len(), 2);
        assert!((look.colors[1].hue() - 300.).abs() < 0.01);
        assert_eq!(Look::from_hues(255., 0., None).colors[0].chroma(), 0.);
    }

    #[test]
    fn the_change_between_spaces_takes_the_short_way_round() {
        let a = Look::new(Dot(0.95, 0.3));
        let b = Look::new(Dot(0.05, 0.5));
        let half = a.between(&b, 0.5);
        assert!(half.colors[0].0 < 0.01 || half.colors[0].0 > 0.99);
        assert!((half.colors[0].1 - 0.4).abs() < 0.001);
        let galaxy = Look {
            galaxy: true,
            ..b.clone()
        };
        assert_eq!(a.between(&galaxy, 0.1), galaxy);
    }

    #[test]
    fn a_saved_look_reads_back() {
        let text = r#"{"colors":[[0.7,0.55]],"mode":"dark"}"#;
        let look: Look = serde_json::from_str(text).unwrap();
        assert_eq!(look.mode, Mode::Dark);
        assert_eq!(look.opacity, DEFAULT_OPACITY);
        assert_eq!(look.grain, DEFAULT_GRAIN);
        let again: Look = serde_json::from_str(&serde_json::to_string(&look).unwrap()).unwrap();
        assert_eq!(again, look);
    }
}
