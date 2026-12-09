//! The list's height while typing. Each key can resize the bar twice, once
//! for jaal's own rows and again when Chrome answers, so the height holds
//! within a word and only grows, easing up instead of jumping. It may shrink
//! when a word ends or the field empties.

use std::time::{Duration, Instant};

use gpui::Context;

use super::{CommandBar, view_options};
use crate::motion;

/// About how long it takes to read a row and reach for Enter.
const TOP_SETTLE: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Height {
    /// The least height until the word being typed ends.
    floor: i32,
    typing: bool,
    from: i32,
    to: i32,
    /// When the list started growing from `from` to `to`.
    started: Option<Instant>,
}

impl Height {
    /// Takes `height` at once, as the bar opens.
    pub(super) fn settle(&mut self, height: i32) {
        *self = Self {
            from: height,
            to: height,
            ..Self::default()
        };
    }

    /// The field changed. A space or an empty field ends the word, so the
    /// list may shrink to its rows again.
    pub(super) fn typed(&mut self, text: &str) {
        self.typing = !text.trim().is_empty();
        if !self.typing || text.ends_with(char::is_whitespace) {
            self.floor = 0;
        }
    }

    /// The rows now need `natural`. True while the list is still growing.
    pub(super) fn set(&mut self, natural: i32, now: Instant) -> bool {
        let target = natural.max(self.floor);
        if self.typing {
            self.floor = target;
        }
        let shown = self.at(now);
        if target > shown {
            self.from = shown;
            self.started = Some(now);
        } else if target != self.to {
            self.from = target;
            self.started = None;
        }
        self.to = target;
        self.moving(now)
    }

    pub(super) fn shown(&self) -> i32 {
        self.at(Instant::now())
    }

    pub(super) fn moving(&self, now: Instant) -> bool {
        self.at(now) != self.to
    }

    fn at(&self, now: Instant) -> i32 {
        let Some(started) = self.started else {
            return self.to;
        };
        let length = motion::duration(GROW);
        if length.is_zero() {
            return self.to;
        }
        let t =
            (now.saturating_duration_since(started).as_secs_f32() / length.as_secs_f32()).min(1.);
        motion::mix(self.from as f32, self.to as f32, motion::ease_out(t)).round() as i32
    }
}

/// How long the list takes to grow to its new rows.
const GROW: Duration = motion::FAST;

impl CommandBar {
    /// The rows changed: size the list for them, easing taller.
    pub(super) fn resize(&mut self, cx: &mut Context<Self>) {
        let growing = self.height.set(self.results.height(), Instant::now());
        self.apply_height(cx);
        if growing && self.height_task.is_none() {
            self.height_task = Some(cx.spawn(async move |bar, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(8))
                        .await;
                    let moving = bar.update(cx, |bar, cx| {
                        bar.apply_height(cx);
                        bar.height.moving(Instant::now())
                    });
                    if !matches!(moving, Ok(true)) {
                        break;
                    }
                }
                let _ = bar.update(cx, |bar, _| bar.height_task = None);
            }));
        }
    }

    pub(super) fn apply_height(&mut self, cx: &mut Context<Self>) {
        let height = self.list_height();
        if height != self.applied_height
            && !self.engine.is_mock()
            && let Some(view) = self.view
        {
            let _ =
                self.engine
                    .update_view(self.engine_window, view, view_options(height, self.fit));
        }
        self.applied_height = height;
        cx.notify();
    }

    /// Chrome may still replace the first row: it has not been on screen
    /// long enough to be read and picked.
    pub(super) fn top_is_fresh(&self) -> bool {
        self.top_since.elapsed() < TOP_SETTLE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(height: &mut Height, text: &str, natural: i32, now: Instant) {
        height.typed(text);
        height.set(natural, now);
    }

    #[test]
    fn the_list_never_shrinks_inside_a_word_and_shrinks_after_a_space() {
        let now = Instant::now();
        let mut height = Height::default();
        height.settle(300);
        typed(&mut height, "g", 200, now);
        assert_eq!(height.at(now), 200, "the first key leaves the empty list");
        typed(&mut height, "gi", 160, now);
        typed(&mut height, "git", 120, now);
        assert_eq!(height.at(now), 200);
        typed(&mut height, "git ", 120, now);
        assert_eq!(height.at(now), 120);
        typed(&mut height, "", 300, now);
        typed(&mut height, "", 300, now + GROW * 2);
        typed(&mut height, "a", 80, now + GROW * 2);
        assert_eq!(height.at(now + GROW * 2), 80);
    }

    #[test]
    fn the_list_grows_smoothly_to_its_new_height() {
        let now = Instant::now();
        let mut height = Height::default();
        height.settle(100);
        height.typed("g");
        assert!(height.set(200, now) || motion::duration(GROW).is_zero());
        let midway = height.at(now + GROW / 2);
        if !motion::duration(GROW).is_zero() {
            assert!(100 < midway && midway < 200, "{midway}");
        }
        assert_eq!(height.at(now + GROW), 200);
        assert!(!height.moving(now + GROW));
    }
}
