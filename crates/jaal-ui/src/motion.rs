//! Motion tokens. Things that arrive overshoot a little and settle; things
//! that leave speed up and go, faster than they came. Every duration is 150
//! to 250 ms. When the system reduces motion, animations jump to the end.
//!
//! Use a [`Preset`] by what is happening, not by how it should look:
//! OPEN for something appearing, CLOSE for it leaving, SWITCH for content
//! replacing content (a section change), REORDER for a row moving to a new
//! place, TOGGLE for a control changing value, HOVER for anything that
//! follows the pointer and isn't a plain color change (those are instant).

use gpui::Animation;
use std::time::Duration;

pub fn spring(t: f32) -> f32 {
    cubic_bezier(0.34, 1.36, 0.5, 1.0, t)
}

pub fn pop(t: f32) -> f32 {
    cubic_bezier(0.34, 1.5, 0.5, 1.0, t)
}

pub fn leave(t: f32) -> f32 {
    cubic_bezier(0.5, 0.0, 0.75, 0.0, t)
}

/// For colors, which mustn't overshoot: an ease-out.
pub fn ease_out(t: f32) -> f32 {
    cubic_bezier(0.2, 0.0, 0.0, 1.0, t)
}

pub const FAST: Duration = Duration::from_millis(150);
pub const BASE: Duration = Duration::from_millis(200);
pub const SLOW: Duration = Duration::from_millis(250);

/// A duration and the curve to play it on.
#[derive(Clone, Copy)]
pub struct Preset {
    pub duration: Duration,
    pub curve: fn(f32) -> f32,
}

impl Preset {
    /// A GPUI animation of this length, linear: apply [`Preset::ease`] in
    /// the animator, since GPUI requires its easing to stay in 0..=1 and a
    /// spring passes 1.
    pub fn animation(self) -> Animation {
        Animation::new(duration(self.duration))
    }

    pub fn ease(self, t: f32) -> f32 {
        (self.curve)(t)
    }
}

/// A panel, a page such as the Library, or a menu appearing.
pub const OPEN: Preset = Preset {
    duration: SLOW,
    curve: spring,
};
/// It leaving. Exits are quicker than entrances and never overshoot.
pub const CLOSE: Preset = Preset {
    duration: FAST,
    curve: leave,
};
/// New content replacing old in the same place, such as a section change.
pub const SWITCH: Preset = Preset {
    duration: BASE,
    curve: ease_out,
};
/// A row sliding to its new place in a list.
pub const REORDER: Preset = Preset {
    duration: SLOW,
    curve: spring,
};
/// A switch's knob, a checkbox's mark.
pub const TOGGLE: Preset = Preset {
    duration: BASE,
    curve: spring,
};
/// Something that follows the pointer beyond a color, such as a row's
/// buttons fading in. Hover colors themselves change at once.
pub const HOVER: Preset = Preset {
    duration: FAST,
    curve: ease_out,
};

/// Older names, kept for the sidebar's motion.
pub const ARRIVE: Duration = SLOW;
pub const POP: Duration = SLOW;
pub const GO: Duration = BASE;

/// `duration`, or next to nothing when the user turned animations off.
pub fn duration(duration: Duration) -> Duration {
    if reduced() {
        // GPUI divides by the duration.
        Duration::from_millis(1)
    } else {
        duration
    }
}

pub fn pop_in() -> Animation {
    // GPUI requires easing values in 0..=1. Apply pop in the animator.
    Animation::new(duration(POP))
}

/// A row arriving `index` places down a list: each starts a moment after
/// the one above, so a list sweeps in rather than blinking in.
pub fn arrive_row(index: usize) -> Animation {
    let delay = row_delay(index);
    let length = ARRIVE.as_secs_f32();
    Animation::new(duration(Duration::from_secs_f32(length + delay)))
}

pub fn row_progress(index: usize, t: f32) -> f32 {
    let delay = row_delay(index);
    let length = ARRIVE.as_secs_f32();
    spring(((t * (length + delay) - delay) / length).clamp(0., 1.))
}

fn row_delay(index: usize) -> f32 {
    index.min(8) as f32 * 0.022
}

/// A value part of the way from `from` to `to`; `t` may pass 1 with a spring.
pub fn mix(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// Windows' "Animation effects" setting (Accessibility › Visual effects).
#[cfg(target_os = "windows")]
pub fn reduced() -> bool {
    use std::sync::OnceLock;
    static REDUCED: OnceLock<bool> = OnceLock::new();
    *REDUCED.get_or_init(|| {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        let mut on: i32 = 1;
        // SAFETY: `on` is a BOOL the call writes.
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut on as *mut i32).cast(),
                0,
            )
        };
        ok != 0 && on == 0
    })
}

#[cfg(target_os = "macos")]
pub fn reduced() -> bool {
    use objc2::msg_send;
    use objc2_app_kit::NSWorkspace;
    let workspace = NSWorkspace::sharedWorkspace();
    // SAFETY: AppKit exposes this BOOL property on NSWorkspace since macOS 10.12.
    unsafe { msg_send![&*workspace, accessibilityDisplayShouldReduceMotion] }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn reduced() -> bool {
    false
}

/// CSS's cubic-bezier timing function: the curve through (0,0), (x1,y1),
/// (x2,y2), (1,1), read as y at x = `t`.
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    if t <= 0. {
        return 0.;
    }
    if t >= 1. {
        return 1.;
    }
    let curve = |a: f32, b: f32, s: f32| {
        let u = 1. - s;
        3. * u * u * s * a + 3. * u * s * s * b + s * s * s
    };
    let slope = |a: f32, b: f32, s: f32| {
        let u = 1. - s;
        3. * u * u * a + 6. * u * s * (b - a) + 3. * s * s * (1. - b)
    };
    // Newton's method for the s where x(s) = t, then bisection if it stalls.
    let mut s = t;
    for _ in 0..8 {
        let x = curve(x1, x2, s) - t;
        if x.abs() < 1e-5 {
            return curve(y1, y2, s);
        }
        let d = slope(x1, x2, s);
        if d.abs() < 1e-6 {
            break;
        }
        s = (s - x / d).clamp(0., 1.);
    }
    let (mut low, mut high) = (0f32, 1f32);
    for _ in 0..30 {
        s = (low + high) / 2.;
        if curve(x1, x2, s) < t {
            low = s;
        } else {
            high = s;
        }
    }
    curve(y1, y2, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpui_easing_stays_in_range_for_overshooting_animations() {
        for animation in [pop_in(), arrive_row(0), arrive_row(8)] {
            for i in 0..=100 {
                let progress = (animation.easing)(i as f32 / 100.);
                assert!((0.0..=1.0).contains(&progress), "progress {progress}");
            }
        }
    }

    #[test]
    fn a_staggered_row_waits_then_overshoots_and_settles() {
        assert_eq!(row_progress(8, 0.3), 0.);
        assert!(row_progress(8, 0.8) > 1.);
        assert_eq!(row_progress(8, 1.), 1.);
        assert!(pop(0.6) > 1.);
    }

    #[test]
    fn every_curve_starts_at_0_and_ends_at_1() {
        for curve in [spring, pop, leave, ease_out] {
            assert_eq!(curve(0.), 0.);
            assert_eq!(curve(1.), 1.);
        }
    }

    #[test]
    fn the_spring_overshoots_a_little_and_settles() {
        let peak = (1..100)
            .map(|i| spring(i as f32 / 100.))
            .fold(0f32, f32::max);
        assert!(peak > 1.03 && peak < 1.12, "peak {peak}");
        assert!((spring(0.98) - 1.).abs() < 0.01);
    }

    #[test]
    fn leaving_starts_slow_and_colors_never_overshoot() {
        assert!(leave(0.25) < 0.1);
        assert!((1..100).all(|i| ease_out(i as f32 / 100.) <= 1.));
    }

    #[test]
    fn every_preset_takes_150_to_250_ms_and_exits_are_quickest() {
        for preset in [OPEN, CLOSE, SWITCH, REORDER, TOGGLE, HOVER] {
            let ms = preset.duration.as_millis();
            assert!((150..=250).contains(&ms), "{ms} ms");
            assert_eq!(preset.ease(1.), 1.);
        }
        assert!(CLOSE.duration < OPEN.duration);
        assert!((1..100).all(|i| CLOSE.ease(i as f32 / 100.) <= 1.));
    }

    #[test]
    fn the_curve_matches_css_at_its_middle() {
        // CSS ease (.25,.1,.25,1) is about 0.8024 at x = 0.5.
        assert!((cubic_bezier(0.25, 0.1, 0.25, 1.0, 0.5) - 0.8024).abs() < 0.002);
    }
}
