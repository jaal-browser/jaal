//! Telling a sideways swipe over the sidebar (two fingers on a touchpad, a
//! tilted mouse wheel) from a scroll of its lists, and when it moves one
//! space.
//!
//! A touchpad sends a stream of small wheel steps. Its first steps decide
//! which way the gesture goes, and it keeps that way until the fingers
//! stop: a swipe with a little vertical wobble stays a swipe, and a scroll
//! with a little sideways drift stays a scroll. One gesture moves one space,
//! however far it goes, as asked on 2026-12-03: after the fingers lift,
//! Windows keeps sending ever smaller steps (inertia), and they belong to the
//! same gesture until they stop.

use std::time::{Duration, Instant};

/// A gap this long ends a gesture.
const PAUSE: Duration = Duration::from_millis(150);
/// How far the fingers move before the gesture's way is decided.
const DECIDE_AFTER: f32 = 6.;
/// How far sideways a swipe goes before the space changes.
pub const DISTANCE: f32 = 30.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Sideways,
    UpDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Not a swipe: the lists scroll.
    Pass,
    /// Part of a swipe: the lists don't scroll.
    Swallow,
    /// A swipe went far enough: one space this way (1 is the next, to the
    /// right; -1 the one before).
    Step(isize),
}

#[derive(Debug, Default)]
pub struct Swipe {
    last: Option<Instant>,
    way: Option<Way>,
    /// How far the fingers have gone, before the way is decided.
    travel: (f32, f32),
    /// How far sideways since the swipe started or last changed space.
    distance: f32,
    changed: bool,
}

impl Swipe {
    /// One wheel step of `dx`, `dy` pixels at `now`.
    pub fn feed(&mut self, dx: f32, dy: f32, now: Instant) -> Verdict {
        let fresh = self
            .last
            .is_none_or(|last| now.duration_since(last) >= PAUSE);
        self.last = Some(now);
        if fresh {
            *self = Swipe {
                last: Some(now),
                ..Swipe::default()
            };
        }
        if self.way.is_none() {
            // Windows can send either axis of a diagonal step first. Wait
            // for more movement before locking, except for a full wheel tilt.
            let first_axis =
                self.travel == (0., 0.) && (dx == 0. || dy == 0.) && dx.abs() < DISTANCE;
            self.travel.0 += dx.abs();
            self.travel.1 += dy.abs();
            if !first_axis && self.travel.0.max(self.travel.1) >= DECIDE_AFTER {
                self.way = Some(if self.travel.0 > self.travel.1 * 1.2 {
                    Way::Sideways
                } else {
                    Way::UpDown
                });
            } else {
                // Undecided: a mostly sideways step doesn't scroll the lists.
                self.distance += dx;
                return if dx.abs() > dy.abs() {
                    Verdict::Swallow
                } else {
                    Verdict::Pass
                };
            }
        }
        if self.way == Some(Way::UpDown) {
            // GPUI can otherwise turn a horizontal-only delta into a
            // vertical scroll when the list has no horizontal scrollbar.
            return if dx != 0. && dy == 0. {
                Verdict::Swallow
            } else {
                Verdict::Pass
            };
        }
        self.distance += dx;
        if !self.changed && self.distance.abs() >= DISTANCE {
            self.changed = true;
            // A negative delta is the content moving left: the next space,
            // to the right, comes in.
            return Verdict::Step(if self.distance < 0. { 1 } else { -1 });
        }
        Verdict::Swallow
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(steps: &[(f32, f32, u64)]) -> Vec<Verdict> {
        let start = Instant::now();
        let mut swipe = Swipe::default();
        steps
            .iter()
            .map(|&(dx, dy, ms)| swipe.feed(dx, dy, start + Duration::from_millis(ms)))
            .collect()
    }

    fn steps(verdicts: &[Verdict]) -> Vec<isize> {
        verdicts
            .iter()
            .filter_map(|verdict| match verdict {
                Verdict::Step(step) => Some(*step),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_swipe_with_a_vertical_wobble_still_changes_space_once() {
        // Fingers moving left: negative dx, with a little up and down.
        let verdicts = run(&[
            (-2., 3., 0),
            (-6., 1., 8),
            (-8., -2., 16),
            (-10., 1., 24),
            (-9., 3., 32),
            (-12., 0., 40),
            (-6., 0., 48),
        ]);
        assert_eq!(steps(&verdicts), vec![1]);
        // Once it is a swipe, the vertical wobble never scrolls the lists.
        assert!(!verdicts[1..].contains(&Verdict::Pass));
    }

    #[test]
    fn a_scroll_with_a_sideways_drift_stays_a_scroll() {
        let verdicts = run(&[
            (1., 6., 0),
            (3., 12., 8),
            (4., 14., 16),
            (5., 12., 24),
            (6., 10., 32),
        ]);
        assert!(steps(&verdicts).is_empty());
        assert!(verdicts.iter().all(|verdict| *verdict == Verdict::Pass));
    }

    #[test]
    fn one_gesture_moves_one_space_however_far_or_fast_it_goes() {
        let verdicts = run(&[
            (14., 0., 0),
            (20., 0., 8),
            (8., 0., 16),
            (4., 0., 24),
            (2., 0., 32),
            // The fingers speed up again without lifting: still one space.
            (12., 0., 40),
            (40., 0., 48),
            (60., 0., 56),
            (80., 0., 64),
        ]);
        assert_eq!(steps(&verdicts), vec![-1]);
    }

    #[test]
    fn inertia_alone_never_changes_space_twice() {
        let mut steps_in = vec![(-20., 0., 0), (-20., 0., 8)];
        let mut size = 18.;
        for ms in (16..400).step_by(8) {
            steps_in.push((-size, 0., ms));
            size *= 0.9;
        }
        assert_eq!(steps(&run(&steps_in)), vec![1]);
    }

    #[test]
    fn a_diagonal_scroll_with_the_horizontal_message_first_stays_vertical() {
        let verdicts = run(&[
            (9., 0., 0),
            (0., 15., 1),
            (12., 0., 8),
            (0., 17., 9),
            (14., 0., 16),
        ]);
        assert_eq!(verdicts[1], Verdict::Pass);
        assert_eq!(verdicts[2], Verdict::Swallow);
        assert!(steps(&verdicts).is_empty());
    }

    #[test]
    fn a_diagonal_swipe_can_start_with_its_vertical_message() {
        let verdicts = run(&[(0., 7., 0), (25., 0., 1), (0., 3., 8), (20., 0., 9)]);
        assert_eq!(
            verdicts,
            vec![
                Verdict::Pass,
                Verdict::Swallow,
                Verdict::Swallow,
                Verdict::Step(-1)
            ]
        );
    }

    #[test]
    fn vertical_only_messages_do_not_rearm_a_decelerating_swipe() {
        let verdicts = run(&[
            (20., 0., 0),
            (20., 0., 8),
            (0., 1., 16),
            (18., 0., 24),
            (0., 1., 32),
            (16., 0., 40),
        ]);
        assert_eq!(steps(&verdicts), vec![-1]);
        assert!(
            verdicts[2..]
                .iter()
                .all(|verdict| *verdict == Verdict::Swallow)
        );
    }

    #[test]
    fn a_pause_starts_a_new_gesture() {
        let verdicts = run(&[(-40., 0., 0), (-40., 0., 300)]);
        assert_eq!(steps(&verdicts), vec![1, 1]);
    }

    #[test]
    fn a_tilted_mouse_wheel_step_changes_space_at_once() {
        assert_eq!(run(&[(120., 0., 0)]), vec![Verdict::Step(-1)]);
    }
}
