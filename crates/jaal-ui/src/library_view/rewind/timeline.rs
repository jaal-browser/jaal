//! The day's track under the stage: stretches tinted by space, a tick per
//! visit, the hours, and the playhead. A press or drag on the track moves
//! the playhead there; the wheel steps a visit a notch.

use std::rc::Rc;

use gpui::{
    AnyElement, Context, Corner, DispatchPhase, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, ScrollWheelEvent, Window, anchored, canvas, deferred, div, prelude::*,
    px, relative,
};

use super::super::LibraryView;
use super::super::sections::text_width;
use super::day::{DayModel, HOUR_MS, duration};
use super::{Popover, RewindChange, clock, now};
use crate::icons;
use crate::theme::{TypeScale, radius, size as sizes, space, text};
use crate::ui::{self, Button, IconButton, MenuItem};

const TRACK: f32 = 44.;
const BLOCK_INSET: f32 = 4.;
const LABEL_ROW: f32 = 28.;
const TICK: f32 = 8.;
/// A press snaps to a visit's start this close to it.
const SNAP: f32 = 6.;
/// The wheel's travel for one visit: a notch is three lines.
const NOTCH: f32 = 60.;
/// A block shows its name when this much is left after its icons.
const NAME_FROM: f32 = 88.;

impl LibraryView {
    pub(super) fn render_timeline(
        &self,
        day: &Rc<DayModel>,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let track_width = (width - 2. * space::S4).max(1.);
        let (from, to) = day.hours(now());
        let x = move |at: i64| {
            ((at - from) as f32 / (to - from) as f32 * track_width).clamp(0., track_width)
        };
        let playhead = x(self.rewind.playhead);
        div()
            .id("rewind-timeline")
            .flex_none()
            .pb(px(space::S4))
            .flex()
            .flex_col()
            .on_scroll_wheel(
                cx.listener(move |this, event: &ScrollWheelEvent, window, cx| {
                    this.wheel(event, track_width, window, cx);
                }),
            )
            .child(self.render_date_row(day, cx))
            .child(
                div()
                    .mt(px(space::S2))
                    .relative()
                    .child(self.render_label(day, playhead, track_width, window))
                    .child(self.render_track(day, track_width, &x, cx))
                    .child(self.render_ticks(day, &x))
                    .child(
                        div()
                            .absolute()
                            .top(px(LABEL_ROW - space::S1))
                            .left(px(playhead - 2.))
                            .w(px(4.))
                            .h(px(space::S1 + TRACK + space::S1 + 6. + TICK))
                            .rounded(px(2.))
                            .bg(self.data.theme.surface)
                            .flex()
                            .justify_center()
                            .child(div().w(px(2.)).h_full().bg(self.data.theme.accent)),
                    ),
            )
            .child(self.render_hours(day, track_width, window, &x))
            .into_any_element()
    }

    fn render_date_row(&self, day: &DayModel, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let today = day.start == self.rewind.today();
        let summary = match &self.rewind.searched {
            Some(_) => {
                let matches = self.day_hits(day).count();
                match matches {
                    1 => "1 match on this day".into(),
                    n => format!("{n} matches on this day"),
                }
            }
            None if day.stretches.is_empty() => "Nothing recorded".into(),
            None => format!(
                "{} in {} {}",
                duration(day.total()),
                day.stretches.len(),
                if day.stretches.len() == 1 {
                    "stretch"
                } else {
                    "stretches"
                }
            ),
        };
        let first = self
            .data
            .rewind
            .policy
            .enabled_at
            .is_some_and(|since| since >= day.start);
        let arrow = |id: &'static str, icon, label: &'static str, enabled: bool, step: i64| {
            div().when(!enabled, |arrow| arrow.opacity(0.35)).child(
                IconButton::new(id, icon, label, theme).when(enabled, |button| {
                    button.on_click(cx.listener(move |this, _, _, cx| this.go_to_day(step, cx)))
                }),
            )
        };
        div()
            .mt(px(space::S4))
            .h(px(sizes::CONTROL))
            .flex()
            .items_center()
            .gap(px(space::S1))
            .child(arrow(
                "rewind-day-back",
                icons::BACK,
                "Previous day",
                !first,
                -1,
            ))
            .child(arrow(
                "rewind-day-next",
                icons::FORWARD,
                "Next day",
                !today,
                1,
            ))
            .child(
                div()
                    .ml(px(space::S2))
                    .body()
                    .strong()
                    .child(super::day::date(
                        day.start + HOUR_MS * 12,
                        self.rewind.offset,
                    )),
            )
            .child(
                div()
                    .ml(px(space::S3))
                    .caption()
                    .text_color(theme.ink_3)
                    .truncate()
                    .child(summary),
            )
            .child(div().flex_1())
            .child(self.render_status(cx))
            .child(self.render_more_button(cx))
            .into_any_element()
    }

    fn render_status(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let policy = &self.data.rewind.policy;
        let offset = self.rewind.offset;
        if policy.paused {
            let since = policy
                .paused_since
                .map(|at| format!("Paused since {}", clock(at, offset)))
                .unwrap_or_else(|| "Paused".into());
            return div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(ui::icon(icons::PAUSE, theme.ink_2))
                .child(div().caption().text_color(theme.ink_2).child(since))
                .child(
                    Button::secondary("rewind-resume", "Resume", theme).on_click(
                        cx.listener(|this, _, _, cx| this.turn_rewind(RewindChange::Resume, cx)),
                    ),
                )
                .into_any_element();
        }
        let line = match (self.rewind.day.as_ref(), self.rewind.size) {
            (Some(day), _) if day.visits.is_empty() && day.start == self.rewind.today() => policy
                .enabled_at
                .filter(|at| *at >= day.start)
                .map(|at| format!("Recording since {}", clock(at, offset)))
                .unwrap_or_else(|| "Recording on this device".into()),
            (_, Some(size)) => {
                format!("Recording on this device \u{b7} {}", super::megabytes(size))
            }
            _ => "Recording on this device".into(),
        };
        div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(div().size(px(6.)).rounded(px(3.)).bg(theme.ink_3))
            .child(div().caption().text_color(theme.ink_3).child(line))
            .child(
                Button::ghost("rewind-pause", "Pause", theme)
                    .icon(icons::PAUSE)
                    .on_click(
                        cx.listener(|this, _, _, cx| this.turn_rewind(RewindChange::Pause, cx)),
                    ),
            )
            .into_any_element()
    }

    fn render_more_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let open = matches!(self.rewind.popover, Some(Popover::More));
        div()
            .relative()
            .child(
                IconButton::new("rewind-more", icons::MORE, "More", theme).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.rewind.popover = (!open).then_some(Popover::More);
                        cx.notify();
                    },
                )),
            )
            .when(open, |more| more.child(self.render_more_menu(cx)))
            .into_any_element()
    }

    fn render_more_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let has_stretch = self.front_visit().is_some();
        let settings = |query: &'static str| {
            cx.listener(
                move |this: &mut Self,
                      _: &gpui::ClickEvent,
                      _: &mut Window,
                      cx: &mut Context<Self>| {
                    this.rewind.popover = None;
                    let query = query.to_string();
                    this.call(cx, move |shell, cx| {
                        shell.open_settings(crate::settings::Section::Rewind, query, cx);
                    });
                },
            )
        };
        let items = [
            MenuItem::new("rewind-what", "Choose what to record\u{2026}", theme)
                .on_click(settings(""))
                .into_any_element(),
            MenuItem::new("rewind-skip", "Skip a site\u{2026}", theme)
                .on_click(settings("skips"))
                .into_any_element(),
            div()
                .my(px(space::S1))
                .h(px(1.))
                .bg(theme.line)
                .into_any_element(),
        ]
        .into_iter()
        .chain(has_stretch.then(|| {
            MenuItem::new("rewind-delete-stretch", "Delete this stretch", theme)
                .danger()
                .on_click(cx.listener(|this, _, _, cx| this.delete_rewind(true, cx)))
                .into_any_element()
        }))
        .chain([
            MenuItem::new("rewind-delete-day", "Delete this day", theme)
                .danger()
                .on_click(cx.listener(|this, _, _, cx| this.delete_rewind(false, cx)))
                .into_any_element(),
            div()
                .my(px(space::S1))
                .h(px(1.))
                .bg(theme.line)
                .into_any_element(),
            MenuItem::new("rewind-off", "Turn off Rewind", theme)
                .on_click(cx.listener(|this, _, _, cx| this.turn_rewind(RewindChange::Off, cx)))
                .into_any_element(),
        ]);
        div()
            .absolute()
            .top(relative(1.))
            .right_0()
            .child(deferred(
                anchored()
                    .anchor(Corner::BottomRight)
                    .snap_to_window_with_margin(px(space::S2))
                    .child(
                        ui::menu(theme)
                            .id("rewind-more-menu")
                            .mb(px(sizes::CONTROL + space::S1))
                            .w(px(crate::menu::WIDTH))
                            .occlude()
                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                if matches!(this.rewind.popover, Some(Popover::More)) {
                                    this.rewind.popover = None;
                                    cx.notify();
                                }
                            }))
                            .children(items),
                    ),
            ))
            .into_any_element()
    }

    /// The time and stretch over the playhead, kept inside the track.
    fn render_label(&self, day: &DayModel, x: f32, track: f32, window: &Window) -> AnyElement {
        let theme = &self.data.theme;
        let time = clock(self.rewind.playhead, self.rewind.offset);
        let name = day
            .front(self.rewind.playhead)
            .and_then(|front| day.stretch_of(front))
            .filter(|stretch| self.rewind.playhead <= stretch.end)
            .map(|stretch| self.stretch_name(stretch).0)
            .unwrap_or_default();
        let name: String = if name.chars().count() > 40 {
            name.chars().take(39).chain(['\u{2026}']).collect()
        } else {
            name
        };
        let gap = if name.is_empty() { 0. } else { space::S2 };
        let label = 2. * space::S2
            + text_width(window, &time, text::CAPTION)
            + gap
            + text_width(window, &name, text::CAPTION)
            + 2.;
        let left = (x - label / 2.).clamp(0., (track - label).max(0.));
        div()
            .h(px(LABEL_ROW))
            .relative()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(left))
                    .h(px(24.))
                    .px(px(space::S2))
                    .flex()
                    .items_center()
                    .gap(px(gap))
                    .whitespace_nowrap()
                    .rounded(px(radius::SMALL))
                    .bg(theme.menu)
                    .border_1()
                    .border_color(theme.glass_edge)
                    .shadow(theme.pop_shadow.clone())
                    .caption()
                    .child(div().strong().text_color(theme.ink).child(time))
                    .when(!name.is_empty(), |label| {
                        label.child(div().text_color(theme.ink_2).child(name))
                    }),
            )
            .into_any_element()
    }

    fn render_track(
        &self,
        day: &DayModel,
        width: f32,
        x: &dyn Fn(i64) -> f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.data.theme;
        let blocks = self.render_blocks(day, x);
        let today = day.start == self.rewind.today();
        let now_x = x(now());
        let future = today.then(|| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(now_x))
                .right_0()
                .rounded_r(px(radius::LARGE))
                .bg(theme.surface)
                .border_1()
                .border_dashed()
                .border_color(theme.line_strong)
        });
        let pauses = day.pauses.iter().map(|(start, end)| {
            let left = x(*start);
            let right = x(end.unwrap_or_else(now));
            div()
                .absolute()
                .top(px(BLOCK_INSET))
                .left(px(left))
                .w(px((right - left).max(2.)))
                .h(px(TRACK - 2. * BLOCK_INSET))
                .rounded(px(radius::MEDIUM))
                .border_1()
                .border_dashed()
                .border_color(theme.line_strong)
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .when(right - left > 64., |band| {
                    band.child(
                        div()
                            .px(px(space::S2))
                            .rounded(px(radius::SMALL))
                            .bg(theme.surface)
                            .caption()
                            .text_color(theme.ink_3)
                            .child("Paused"),
                    )
                })
        });
        let track = self.rewind.track.clone();
        div()
            .id("rewind-track")
            .debug_selector(|| "rewind-track".into())
            .relative()
            .w(px(width))
            .h(px(TRACK))
            .rounded(px(radius::LARGE))
            .bg(theme.fill_hover)
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.press_track(event.position.x, window, cx);
                }),
            )
            .children(future)
            .children(pauses)
            .children(blocks)
            .when(today, |track| {
                track.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(now_x - 0.75))
                        .w(px(1.5))
                        .bg(theme.ink_3),
                )
            })
            .child(self.track_canvas(track, cx))
            .into_any_element()
    }

    /// A block per stretch, tinted by its space, with its sites' icons and
    /// its name where there is room.
    fn render_blocks(&self, day: &DayModel, x: &dyn Fn(i64) -> f32) -> Vec<AnyElement> {
        let theme = &self.data.theme;
        let on = day.front(self.rewind.playhead).and_then(|front| {
            day.stretches
                .iter()
                .position(|stretch| stretch.visits.contains(&front))
                .filter(|at| self.rewind.playhead <= day.stretches[*at].end)
        });
        day.stretches
            .iter()
            .enumerate()
            .map(|(index, stretch)| {
                let hue = self.hue(stretch.space);
                let left = x(stretch.start);
                let block = (x(stretch.end) - left).max(6.);
                let icons = (((block - 2. * space::S2 + 6.) / (sizes::ICON + 6.))
                    .floor()
                    .max(0.) as usize)
                    .min(3)
                    .min(stretch.sites.len());
                let room = block - 2. * space::S2 - icons as f32 * (sizes::ICON + 6.);
                let lit = on == Some(index);
                div()
                    .absolute()
                    .top(px(BLOCK_INSET))
                    .left(px(left))
                    .w(px(block))
                    .h(px(TRACK - 2. * BLOCK_INSET))
                    .px(px(if icons > 0 { space::S2 } else { 0. }))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .overflow_hidden()
                    .rounded(px(radius::MEDIUM))
                    .bg(if lit {
                        theme.stretch_tint_on(hue)
                    } else {
                        theme.stretch_tint(hue)
                    })
                    .when(lit, |block| {
                        block.border_1().border_color(theme.stretch_edge(hue))
                    })
                    .children(
                        stretch
                            .sites
                            .iter()
                            .take(icons)
                            .map(|url| self.page_favicon(url)),
                    )
                    .when(room >= NAME_FROM, |block| {
                        block.child(
                            div()
                                .min_w_0()
                                .caption()
                                .text_color(theme.ink_2)
                                .truncate()
                                .child(self.stretch_name(stretch).0),
                        )
                    })
            })
            .map(IntoElement::into_any_element)
            .collect()
    }

    /// Measures the track for the pointer, and while a drag is on follows
    /// the pointer anywhere in the window until the button comes up.
    fn track_canvas(
        &self,
        track: Rc<std::cell::Cell<Option<gpui::Bounds<Pixels>>>>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let dragging = self.rewind.dragging;
        canvas(
            move |bounds, _, _| track.set(Some(bounds)),
            move |_, _, window, _| {
                if !dragging {
                    return;
                }
                let moved = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        let _ = moved.update(cx, |this, cx| this.drag_track(event.position.x, cx));
                    }
                });
                let released = view.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        let _ = released.update(cx, |this, cx| this.release_track(cx));
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    fn render_ticks(&self, day: &DayModel, x: &dyn Fn(i64) -> f32) -> AnyElement {
        let theme = &self.data.theme;
        let ticks = day.visits.iter().map(|visit| {
            div()
                .absolute()
                .top_0()
                .left(px(x(visit.start) - 0.75))
                .w(px(1.5))
                .h(px(TICK))
                .rounded(px(0.75))
                .bg(theme.visit_tick(self.hue(visit.space)))
        });
        let hits = self.day_hits(day).map(|hit| {
            div()
                .absolute()
                .top(px(TICK / 2. - 5.5))
                .left(px(x(hit.time) - 5.5))
                .size(px(11.))
                .rounded(px(5.5))
                .border_1()
                .border_color(theme.surface)
                .bg(theme.ink)
        });
        div()
            .mt(px(6.))
            .h(px(TICK))
            .relative()
            .children(ticks)
            .children(hits)
            .into_any_element()
    }

    fn render_hours(
        &self,
        day: &DayModel,
        width: f32,
        window: &Window,
        x: &dyn Fn(i64) -> f32,
    ) -> AnyElement {
        let theme = &self.data.theme;
        let (from, to) = day.hours(now());
        let hour = width / ((to - from) / HOUR_MS).max(1) as f32;
        let every = if hour < 90. { 2 } else { 1 };
        let labels = (from..=to)
            .step_by(HOUR_MS as usize)
            .filter(|at| ((at - day.start) / HOUR_MS) % every == 0)
            .filter_map(|at| {
                let label = clock(at, self.rewind.offset).replace(":00", "");
                let half = text_width(window, &label, text::CAPTION) / 2.;
                let center = x(at);
                (center - half >= space::S4 && center + half <= width - space::S4).then(|| {
                    div()
                        .absolute()
                        .top_0()
                        .left(px(center - half))
                        .whitespace_nowrap()
                        .child(label)
                })
            });
        div()
            .mt(px(6.))
            .h(px(16.))
            .relative()
            .caption()
            .text_color(theme.ink_3)
            .children(labels)
            .into_any_element()
    }

    fn day_hits<'a>(&'a self, day: &'a DayModel) -> impl Iterator<Item = &'a super::Hit> {
        let end = day.start + super::day::DAY_MS;
        self.rewind
            .hits
            .iter()
            .filter(move |hit| (day.start..end).contains(&hit.time))
    }

    /// The time under `x`, snapped to a visit's start nearby, and never
    /// past now.
    fn time_at(&self, x: Pixels, snap: bool) -> Option<i64> {
        let day = self.rewind.day.as_ref()?;
        let bounds = self.rewind.track.get()?;
        let (from, to) = day.hours(now());
        let width = f32::from(bounds.size.width).max(1.);
        let fraction = (f32::from(x - bounds.left()) / width).clamp(0., 1.);
        let at = from + ((to - from) as f64 * f64::from(fraction)) as i64;
        let reach = ((to - from) as f64 * f64::from(SNAP / width)) as i64;
        let at = if snap { day.snap(at, reach) } else { at };
        Some(at.min(now()))
    }

    fn press_track(&mut self, x: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.rewind.focus);
        self.rewind.popover = None;
        if let Some(at) = self.time_at(x, true) {
            self.rewind.dragging = true;
            self.set_playhead(at, false, cx);
        }
    }

    fn drag_track(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if let Some(at) = self.time_at(x, true).filter(|_| self.rewind.dragging) {
            self.set_playhead(at, false, cx);
        }
    }

    fn release_track(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.rewind.dragging) {
            self.set_playhead(self.rewind.playhead, true, cx);
        }
    }

    fn wheel(
        &mut self,
        event: &ScrollWheelEvent,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let delta = event.delta.pixel_delta(window.line_height());
        let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
        let Some(day) = self.rewind.day.clone() else {
            return;
        };
        if dx.abs() > dy.abs() {
            let (from, to) = day.hours(now());
            let per_pixel = (to - from) as f32 / width;
            let at = (self.rewind.playhead - (dx * per_pixel) as i64).min(now());
            self.set_playhead(at, false, cx);
            return;
        }
        self.rewind.wheel += dy;
        while self.rewind.wheel.abs() >= NOTCH {
            let forward = self.rewind.wheel < 0.;
            self.rewind.wheel -= NOTCH.copysign(self.rewind.wheel);
            self.step(forward, false, cx);
        }
    }
}
