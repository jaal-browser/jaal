//! The setup window's colors: the design's `.tk` tokens
//! (2026-12-04-onboarding-a.html), named as lokha.html names them and
//! colored from the app icon. Light is the Clay icon (paper, clay, ink),
//! dark the Ink icon (warm near-black, paper line, ember). `h` tints the
//! greys and the window's paper, `ha` is the accent.

use gpui::Rgba;

use crate::theme::oklch;

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub h: f32,
    pub ha: f32,
    pub paint_top: Rgba,
    pub paint_bottom: Rgba,
    pub ink: Rgba,
    pub ink_2: Rgba,
    pub ink_3: Rgba,
    pub ink_4: Rgba,
    pub fill: Rgba,
    pub fill_hover: Rgba,
    pub line: Rgba,
    pub line_strong: Rgba,
    pub tile: Rgba,
    pub tile_hover: Rgba,
    pub tile_edge: Rgba,
    pub raised: Rgba,
    pub raised_edge: Rgba,
    pub ring_bg: Rgba,
    pub accent: Rgba,
    pub accent_ink: Rgba,
    pub accent_fill: Rgba,
    pub on_accent: Rgba,
    /// The primary button: ink on light, paper on dark.
    pub pri: Rgba,
    pub on_pri: Rgba,
    pub ok: Rgba,
    pub ok_fill: Rgba,
    pub warn_ink: Rgba,
    pub warn_fill: Rgba,
    pub shadow: Rgba,
    /// The window close button's hover, Windows' own red.
    pub close_hover: Rgba,
}

fn hex(value: u32) -> Rgba {
    gpui::rgb(value)
}

impl Palette {
    /// `tint` is how strongly the paper takes the hue (the design's
    /// `--tint`, 0.55 for Clay).
    pub fn new(dark: bool, h: f32, ha: f32, tint: f32) -> Self {
        let tinted = |l: f32, c: f32, a: f32| oklch(l, c, h, a);
        let white = |a: f32| oklch(1., 0., 0., a);
        if dark {
            Palette {
                dark,
                h,
                ha,
                paint_top: tinted(0.255, 0.03 * tint, 1.),
                paint_bottom: tinted(0.205, 0.03 * tint, 1.),
                ink: tinted(0.95, 0.01, 1.),
                ink_2: tinted(0.8, 0.014, 1.),
                ink_3: tinted(0.66, 0.016, 1.),
                ink_4: tinted(0.48, 0.016, 1.),
                fill: white(0.075),
                fill_hover: white(0.05),
                line: white(0.085),
                line_strong: white(0.22),
                tile: white(0.06),
                tile_hover: white(0.1),
                tile_edge: white(0.09),
                raised: white(0.12),
                raised_edge: white(0.14),
                ring_bg: tinted(0.27, 0.014, 1.),
                accent: oklch(0.75, 0.14, ha, 1.),
                accent_ink: oklch(0.8, 0.12, ha, 1.),
                accent_fill: oklch(0.75, 0.14, ha, 0.16),
                on_accent: oklch(0.22, 0.03, ha, 1.),
                pri: oklch(0.94, 0.014, 75., 1.),
                on_pri: tinted(0.21, 0.015, 1.),
                ok: oklch(0.74, 0.09, 140., 1.),
                ok_fill: oklch(0.74, 0.09, 140., 0.16),
                warn_ink: oklch(0.82, 0.11, 75., 1.),
                warn_fill: oklch(0.8, 0.12, 75., 0.14),
                shadow: oklch(0., 0., 0., 0.35),
                close_hover: hex(0xc42b1c),
            }
        } else {
            Palette {
                dark,
                h,
                ha,
                paint_top: tinted(0.972, 0.022 * tint, 1.),
                paint_bottom: tinted(0.942, 0.04 * tint, 1.),
                ink: tinted(0.24, 0.022, 1.),
                ink_2: tinted(0.4, 0.02, 1.),
                ink_3: tinted(0.52, 0.02, 1.),
                ink_4: tinted(0.7, 0.018, 1.),
                fill: tinted(0.3, 0.03, 0.075),
                fill_hover: tinted(0.3, 0.03, 0.05),
                line: tinted(0.3, 0.03, 0.1),
                line_strong: tinted(0.3, 0.03, 0.26),
                tile: oklch(0.995, 0.004, 80., 0.6),
                tile_hover: oklch(0.995, 0.004, 80., 0.85),
                tile_edge: tinted(0.3, 0.03, 0.12),
                raised: hex(0xfffcf7),
                raised_edge: tinted(0.3, 0.03, 0.08),
                ring_bg: hex(0xfbf7f1),
                accent: oklch(0.57, 0.15, ha, 1.),
                accent_ink: oklch(0.47, 0.14, ha, 1.),
                accent_fill: oklch(0.57, 0.15, ha, 0.11),
                on_accent: hex(0xffffff),
                pri: tinted(0.25, 0.022, 1.),
                on_pri: hex(0xf6eee3),
                ok: oklch(0.56, 0.09, 140., 1.),
                ok_fill: oklch(0.6, 0.09, 140., 0.16),
                warn_ink: oklch(0.48, 0.11, 65., 1.),
                warn_fill: oklch(0.8, 0.12, 75., 0.22),
                shadow: tinted(0.3, 0.03, 0.12),
                close_hover: hex(0xc42b1c),
            }
        }
    }

    /// Part of the way to `to`, for a look change that fades instead of
    /// jumping (the design's 0.5 s ease-out on its hues). Colors never
    /// overshoot, so `t` is clamped.
    pub fn mix(&self, to: &Palette, t: f32) -> Palette {
        let t = t.clamp(0., 1.);
        // The end is the palette itself, not one off by rounding.
        if t >= 1. {
            return to.clone();
        }
        Palette {
            dark: if t < 0.5 { self.dark } else { to.dark },
            h: to.h,
            ha: to.ha,
            paint_top: mix_color(self.paint_top, to.paint_top, t),
            paint_bottom: mix_color(self.paint_bottom, to.paint_bottom, t),
            ink: mix_color(self.ink, to.ink, t),
            ink_2: mix_color(self.ink_2, to.ink_2, t),
            ink_3: mix_color(self.ink_3, to.ink_3, t),
            ink_4: mix_color(self.ink_4, to.ink_4, t),
            fill: mix_color(self.fill, to.fill, t),
            fill_hover: mix_color(self.fill_hover, to.fill_hover, t),
            line: mix_color(self.line, to.line, t),
            line_strong: mix_color(self.line_strong, to.line_strong, t),
            tile: mix_color(self.tile, to.tile, t),
            tile_hover: mix_color(self.tile_hover, to.tile_hover, t),
            tile_edge: mix_color(self.tile_edge, to.tile_edge, t),
            raised: mix_color(self.raised, to.raised, t),
            raised_edge: mix_color(self.raised_edge, to.raised_edge, t),
            ring_bg: mix_color(self.ring_bg, to.ring_bg, t),
            accent: mix_color(self.accent, to.accent, t),
            accent_ink: mix_color(self.accent_ink, to.accent_ink, t),
            accent_fill: mix_color(self.accent_fill, to.accent_fill, t),
            on_accent: mix_color(self.on_accent, to.on_accent, t),
            pri: mix_color(self.pri, to.pri, t),
            on_pri: mix_color(self.on_pri, to.on_pri, t),
            ok: mix_color(self.ok, to.ok, t),
            ok_fill: mix_color(self.ok_fill, to.ok_fill, t),
            warn_ink: mix_color(self.warn_ink, to.warn_ink, t),
            warn_fill: mix_color(self.warn_fill, to.warn_fill, t),
            shadow: mix_color(self.shadow, to.shadow, t),
            close_hover: mix_color(self.close_hover, to.close_hover, t),
        }
    }

    /// The kolam's line and dots: the Clay icon on light, the Ink icon on
    /// dark.
    pub fn kolam(&self) -> (Rgba, Rgba) {
        if self.dark {
            (hex(0xf2ece4), hex(0xff8a5c))
        } else {
            (hex(0xc4502a), hex(0x2a1d16))
        }
    }
}

fn mix_color(from: Rgba, to: Rgba, t: f32) -> Rgba {
    Rgba {
        r: from.r + (to.r - from.r) * t,
        g: from.g + (to.g - from.g) * t,
        b: from.b + (to.b - from.b) * t,
        a: from.a + (to.a - from.a) * t,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_change_fades_from_one_palette_to_the_other() {
        let light = Palette::new(false, 62., 38., 0.55);
        let dark = Palette::new(true, 62., 38., 0.55);
        assert_eq!(
            light.mix(&dark, 0.),
            Palette {
                h: dark.h,
                ha: dark.ha,
                ..light.clone()
            }
        );
        assert_eq!(light.mix(&dark, 1.), dark);
        let half = light.mix(&dark, 0.5);
        assert!(half.paint_top.r < light.paint_top.r && half.paint_top.r > dark.paint_top.r);
    }

    #[test]
    fn clay_is_the_icons_clay() {
        let palette = Palette::new(false, 62., 38., 0.55);
        let accent = palette.accent;
        // #c4502a, to within what oklch(0.57 0.15 38) rounds to (#be502d).
        assert!((accent.r - 0xc4 as f32 / 255.).abs() < 0.03, "{accent:?}");
        assert!((accent.g - 0x50 as f32 / 255.).abs() < 0.02, "{accent:?}");
        assert!((accent.b - 0x2a as f32 / 255.).abs() < 0.03, "{accent:?}");
    }

    #[test]
    fn dark_and_light_text_read_on_their_paper() {
        for dark in [false, true] {
            let palette = Palette::new(dark, 62., 38., 0.55);
            let luma = |c: Rgba| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
            assert!((luma(palette.ink) - luma(palette.paint_top)).abs() > 0.6);
        }
    }
}
