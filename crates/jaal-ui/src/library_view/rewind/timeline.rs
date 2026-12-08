//! The timeline under the stage: the date row with its status line, and
//! the day's track with its stretches, ticks, hours and playhead.

use gpui::{AnyElement, Context, IntoElement, Rgba, Window, div, prelude::*, px};

use super::model::{self, Day, Stretch};
use super::{Popover, now_ms, pointer};
use crate::icons;
use crate::library_view::LibraryView;
use crate::theme::{Theme, TypeScale, radius, space};
use crate::ui::{self, Button, IconButton};

/// The timeline's height: 16 above, the 32 date row, 8, the 108 area and
/// 16 below.
pub(super) const HEIGHT: f32 = 16. + 32. + 8. + AREA + 16.;
const AREA: f32 = 108.;
/// Where things sit in the area, from its top.
const TRACK_TOP: f32 = 28.;
const TRACK: f32 = 44.;
const TICKS_TOP: f32 = 78.;
const HOURS_TOP: f32 = 92.;
const HEAD_TOP: f32 = 24.;
const HEAD: f32 = 66.;
const TIP: f32 = 24.;

impl LibraryView {
    /// The day's timeline, `width` wide inside the Library's edges.
    pub(super) fn rewind_timeline(
        &self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex_none()
            .px(px(space::S4))
            .pt(px(space::S4))
            .pb(px(space::S4))
            .child(self.rewind_date_row(cx))
            .child(self.rewind_day_area(width, window, cx))
            .into_any_element()
    }

    pub(super) fn rewind_date_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.rewind;
        let theme = &self.data.theme;
        let today = page.today();
        let (title, prev_off, next_off) = if page.week {
            (
                model::week_title(page.shown - 6, page.shown),
                !page.has_before(page.shown - 6),
                page.shown >= today,
            )
        } else {
            (
                model::day_title(page.shown, today),
                !page.has_before(page.shown),
                page.shown >= today,
            )
        };
        div()
            .h(px(32.))
            .flex()
            .items_center()
            .gap(px(space::S1))
            .child(step_button(
                ("rewind-prev", icons::BACK, "Previous day"),
                prev_off,
                theme,
                cx.listener(|this, _, _, cx| this.rewind_page_day(-1, cx)),
            ))
            .child(step_button(
                ("rewind-next", icons::FORWARD, "Next day"),
                next_off,
                theme,
                cx.listener(|this, _, _, cx| this.rewind_page_day(1, cx)),
            ))
            .child(div().ml(px(space::S1)).strong().whitespace_nowrap().child(title))
            .child(
                div()
                    .ml(px(space::S2))
                    .caption()
                    .text_color(theme.ink_3)
                    .whitespace_nowrap()
                    .child(self.rewind_summary()),
            )
            .child(self.rewind_segments(cx))
            .child(div().flex_1())
            .child(self.rewind_status(cx))
            .child(
                IconButton::new("rewind-more", icons::MORE, "More", theme).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.rewind.popover = match this.rewind.popover {
                            Some(Popover::More) => None,
                            _ => Some(Popover::More),
                        };
                        cx.notify();
                    },
                )),
            )
            .into_any_element()
    }

    /// "9 h 50 min in 9 stretches", "3 matches on this day", and the like.
    pub(super) fn rewind_summary(&self) -> String {
        let page = &self.rewind;
        if page.searching() {
            let on_day = page
                .hits
                .iter()
                .filter(|hit| (page.day.start..page.day.end).contains(&hit.visit.started))
                .count();
            return format!("{} on this day", model::count(on_day, "match", "matches"));
        }
        let (time, count) = if page.week {
            page.lanes.iter().fold((0, 0), |(time, count), lane| {
                (time + model::total(&lane.stretches), count + lane.stretches.len())
            })
        } else {
            (model::total(&page.stretches), page.stretches.len())
        };
        if count == 0 {
            return "Nothing recorded yet".into();
        }
        if !page.week && page.shown == page.today() {
            return format!("{} so far", model::duration(time));
        }
        format!(
            "{} in {}",
            model::duration(time),
            model::count(count, "stretch", "stretches")
        )
    }

    fn rewind_segments(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.data.theme;
        let week = self.rewind.week;
        let item = |id: &'static str, label: &'static str, on: bool| {
            div()
                .id(id)
                .relative()
                .h(px(28.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(radius::SMALL))
                .text_color(if on { theme.ink } else { theme.ink_2 })
                .when(on, |item| {
                    item.bg(theme.raised).shadow(theme.raised_shadow.clone())
                })
                .when(!on, |item| item.hover(|style| style.bg(theme.fill_hover)))
                .child(label)
        };
        div()
            .ml(px(space::S2))
            .p(px(2.))
            .flex()
            .gap(px(2.))
            .rounded(px(radius::MEDIUM))
            .bg(theme.fill)
            .child(
                item("rewind-day", "Day", !week)
                    .child(pointer::anchor("day", self.rewind.anchors.clone()))
                    .on_click(cx.listener(|this, _, _, cx| this.rewind_set_week(false, cx))),
            )
            .child(
                item("rewind-week", "Week", week)
                    .child(pointer::anchor("week", self.rewind.anchors.clone()))
                    .on_click(cx.listener(|this, _, _, cx| this.rewind_set_week(true, cx))),
            )
    }

    /// "Recording on this device · 412 MB" and Pause, or "Paused since
    /// 2:10 PM" and Resume.
    fn rewind_status(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let page = &self.rewind;
        let theme = &self.data.theme;
        let line = div()
            .mr(px(space::S1))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .caption()
            .text_color(theme.ink_3)
            .whitespace_nowrap();
        let (line, button) = if page.info.paused {
            let since = page
                .recording
                .paused_since
                .map_or_else(|| "Paused".to_string(), |at| {
                    format!("Paused since {}", model::clock(at, page.offset))
                });
            (
                line.child(svg_icon(icons::PAUSE, theme.ink_3, 14.))
                    .child(div().text_color(theme.ink_2).child(since)),
                Button::secondary("rewind-resume", "Resume", theme).icon(icons::PLAY),
            )
        } else {
            let words = match (page.first_visit, page.recording.since, page.recording.bytes) {
                (None, Some(since), _) => format!("Recording since {}", model::clock(since, page.offset)),
                (_, _, Some(bytes)) => format!("Recording on this device · {}", megabytes(bytes)),
                _ => "Recording on this device".into(),
            };
            (
                line.child(div().size(px(6.)).rounded_full().bg(theme.ink_3))
                    .child(words),
                Button::ghost("rewind-pause", "Pause", theme).icon(icons::PAUSE),
            )
        };
        let paused = page.info.paused;
        div().flex().items_center().child(line).child(button.on_click(cx.listener(
            move |this, _, _, cx| {
                this.call(cx, move |shell, cx| shell.set_rewind_paused(!paused, cx));
            },
        )))
    }

    fn rewind_day_area(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.rewind;
        let theme = &self.data.theme;
        let now = now_ms();
        let day = &page.day;
        let range = model::hour_range(&[day], now);
        let x = |at: i64| model::x_of(at, day.start, range, width);
        let is_today = (day.start..day.end).contains(&now);
        let current = page.current_stretch().map(|stretch| stretch.start);
        let mut track = div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(TRACK_TOP))
            .h(px(TRACK))
            .rounded(px(radius::LARGE))
            .bg(theme.fill_hover)
            .child(pointer::measure(page.track.clone()))
            .children(page.stretches.iter().map(|stretch| {
                let on = Some(stretch.start) == current;
                let (left, right) = (x(stretch.start), x(stretch.end));
                self.rewind_block(stretch, left, right - left, on, "day")
            }))
            .children(day.pauses.iter().map(|(start, end)| {
                let (left, right) = (x(*start), x((*end).min(now)));
                pause_band(left, right - left, theme)
            }));
        if is_today {
            track = track.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .left(px(x(now)))
                    .child(pointer::future(theme.line_strong, theme.surface, radius::LARGE)),
            );
        }
        let area = div()
            .id("rewind-area")
            .relative()
            .mt(px(space::S2))
            .h(px(AREA))
            .child(track)
            .children(day.visits.iter().map(|visit| {
                div()
                    .absolute()
                    .top(px(TICKS_TOP))
                    .left(px(x(visit.started) - 0.75))
                    .w(px(1.5))
                    .h(px(8.))
                    .rounded(px(1.))
                    .bg(theme.visit_tick(page.hue(visit.space.as_deref())))
            }))
            .children(self.rewind_diamonds(&x))
            .children(hour_row(range, width, theme))
            .when(is_today, |area| area.child(now_marker(x(now), theme)))
            .children(self.rewind_playhead(width, &x, window));
        self.rewind_pointer(area, cx).into_any_element()
    }

    fn rewind_diamonds(&self, x: &dyn Fn(i64) -> f32) -> Vec<AnyElement> {
        let page = &self.rewind;
        let theme = &self.data.theme;
        if !page.searching() {
            return Vec::new();
        }
        page.hits
            .iter()
            .filter(|hit| (page.day.start..page.day.end).contains(&hit.visit.started))
            .map(|hit| {
                div()
                    .absolute()
                    .top(px(TICKS_TOP - 2.5))
                    .left(px(x(hit.visit.started) - 6.5))
                    .child(pointer::diamond(theme.ink, theme.surface))
                    .into_any_element()
            })
            .collect()
    }

    /// The playhead's line and its label, kept inside the track's ends.
    fn rewind_playhead(
        &self,
        width: f32,
        x: &dyn Fn(i64) -> f32,
        window: &mut Window,
    ) -> Option<AnyElement> {
        let page = &self.rewind;
        let theme = &self.data.theme;
        page.moment().front?;
        if page.gliding() {
            window.request_animation_frame();
        }
        let at = x(page.drawn_playhead());
        let label = if page.searching() {
            page.hits.get(page.hit).map(|hit| hit.visit.label())
        } else {
            page.current_stretch()
                .map(|stretch| stretch.name(page.info.ai_on).to_string())
        }
        .unwrap_or_default();
        let time = model::clock(page.playhead, page.offset);
        let tip_width = 16. + 52. + if label.is_empty() { 0. } else { 8. + label.chars().count() as f32 * 6.4 };
        let left = (at - tip_width / 2.).clamp(0., (width - tip_width).max(0.));
        Some(
            div()
                .absolute()
                .size_full()
                .child(
                    div()
                        .absolute()
                        .top(px(HEAD_TOP))
                        .left(px(at - 2.))
                        .w(px(4.))
                        .h(px(HEAD))
                        .rounded(px(2.))
                        .bg(theme.surface)
                        .flex()
                        .justify_center()
                        .child(div().w(px(2.)).h_full().rounded(px(1.)).bg(theme.accent)),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left(px(left))
                        .h(px(TIP))
                        .px(px(space::S2))
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .rounded(px(radius::SMALL))
                        .bg(theme.menu)
                        .shadow(theme.pop_shadow.clone())
                        .caption()
                        .whitespace_nowrap()
                        .text_color(theme.ink_2)
                        .child(div().strong().text_color(theme.ink).child(time))
                        .when(!label.is_empty(), |tip| tip.child(label)),
                )
                .into_any_element(),
        )
    }

    /// A stretch on a track: its tint, up to three favicons, and its name
    /// when there is room.
    pub(super) fn rewind_block(
        &self,
        stretch: &Stretch,
        left: f32,
        width: f32,
        on: bool,
        key: &'static str,
    ) -> gpui::Stateful<gpui::Div> {
        let page = &self.rewind;
        let theme = &self.data.theme;
        let hue = page.hue(stretch.space.as_deref());
        let name = stretch.name(page.info.ai_on).to_string();
        let (icons_shown, named) = model::block_contents(width, stretch.sites.len(), !name.is_empty());
        div()
            .id((key, stretch.start as u64))
            .absolute()
            .top(px(4.))
            .bottom(px(4.))
            .left(px(left))
            .w(px(width.max(4.)))
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(6.))
            .overflow_hidden()
            .rounded(px(radius::MEDIUM))
            .bg(if on { theme.stretch_tint_on(hue) } else { theme.stretch_tint(hue) })
            .when(on, |block| block.border_1().border_color(theme.stretch_edge(hue)).px(px(space::S2 - 1.)))
            .children(
                stretch.sites.iter().take(icons_shown).map(|url| {
                    div().flex_none().child(self.page_favicon(url))
                }),
            )
            .when(named, |block| {
                block.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .caption()
                        .text_color(theme.ink_2)
                        .child(name),
                )
            })
    }
}

/// Previous or next: dimmed and inert when there is nothing that way.
fn step_button(
    (id, icon, label): (&'static str, &'static str, &'static str),
    off: bool,
    theme: &Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let button = IconButton::new(id, icon, label, theme);
    if off {
        div().opacity(0.4).child(button).into_any_element()
    } else {
        button.on_click(on_click).into_any_element()
    }
}

pub(super) fn svg_icon(path: &'static str, color: Rgba, size: f32) -> impl IntoElement {
    ui::icon(path, color).size(px(size))
}

fn megabytes(bytes: u64) -> String {
    let mb = bytes as f64 / (1024. * 1024.);
    if mb >= 1024. {
        format!("{:.1} GB", mb / 1024.)
    } else {
        format!("{} MB", mb.round().max(1.))
    }
}

fn pause_band(left: f32, width: f32, theme: &Theme) -> AnyElement {
    div()
        .absolute()
        .top(px(4.))
        .bottom(px(4.))
        .left(px(left))
        .w(px(width.max(0.)))
        .rounded(px(radius::MEDIUM))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .child(div().absolute().size_full().child(pointer::hatch(theme.line_strong)))
        .child(
            div()
                .relative()
                .px(px(space::S2))
                .rounded(px(radius::SMALL))
                .bg(theme.surface)
                .caption()
                .line_height(px(20.))
                .text_color(theme.ink_3)
                .child("Paused"),
        )
        .into_any_element()
}

fn hour_row(range: (i64, i64), width: f32, theme: &Theme) -> Vec<AnyElement> {
    model::hour_labels(range, width)
        .into_iter()
        .map(|(x, label)| {
            div()
                .absolute()
                .top(px(HOURS_TOP))
                .left(px(x - 40.))
                .w(px(80.))
                .flex()
                .justify_center()
                .caption()
                .text_color(theme.ink_3)
                .child(label)
                .into_any_element()
        })
        .collect()
}

fn now_marker(x: f32, theme: &Theme) -> AnyElement {
    div()
        .absolute()
        .size_full()
        .child(
            div()
                .absolute()
                .top(px(HEAD_TOP))
                .left(px(x - 0.75))
                .w(px(1.5))
                .h(px(HEAD))
                .bg(theme.ink_3),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .left(px(x + 6.))
                .h(px(TIP))
                .flex()
                .items_center()
                .caption()
                .text_color(theme.ink_3)
                .child("Now"),
        )
        .into_any_element()
}

/// Hours of a day as one lane draws them, for the week.
pub(super) fn lane_range(days: &[&Day]) -> (i64, i64) {
    model::hour_range(days, now_ms())
}
