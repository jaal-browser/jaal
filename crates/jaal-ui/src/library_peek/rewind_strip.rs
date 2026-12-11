//! Today in Rewind: a strip of the day's stretches of work with a line at
//! now, on Recent and atop the Rewind pane, and what Rewind is when it is
//! off.

use super::model::{self, Item, Pane, Stretch};
use super::panes::Body;
use super::{LibraryPeek, PeekAction, RewindToday};
use crate::icons;
use crate::library::{self, clock_12};
use crate::library_view::Section;
use crate::theme::{Theme, TypeScale, radius, size, space};
use crate::ui;
use gpui::{AnyElement, Context, Div, div, prelude::*, px, relative};

const STRIP_HEIGHT: f32 = 40.;
const LABEL_EVERY_HOURS: i64 = 2;
const HOUR_MS: i64 = 60 * 60 * 1_000;
const NOW_LINE: f32 = 2.;
/// Favicons a stretch shows when it is wide enough for them.
const ICON_ROOM: f32 = 22.;

/// Where `at` falls on a strip from `from` to `to`, from 0 to 1.
fn fraction(at: i64, (from, to): (i64, i64)) -> f32 {
    ((at - from) as f32 / (to - from).max(1) as f32).clamp(0., 1.)
}

fn now_ms() -> i64 {
    library::now() * 1_000
}

impl LibraryPeek {
    fn strip(
        &self,
        day_start: i64,
        stretches: &[Stretch],
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let theme = self.data.snapshot.theme.clone();
        let now = now_ms();
        let hours = model::strip_hours(day_start, stretches, now);
        let width = super::WIDTH as f32 - super::RAIL - 2. * space::S3;
        let boxes: Vec<AnyElement> = stretches
            .iter()
            .map(|stretch| {
                let left = fraction(stretch.start, hours);
                let span = (fraction(stretch.end, hours) - left).max(0.01);
                let room = ((span * width - space::S2) / ICON_ROOM).floor().max(0.) as usize;
                let selected = self.is_selected(&Item::Stretch(stretch.key));
                div()
                    .absolute()
                    .top(px(space::S1))
                    .bottom(px(space::S1))
                    .left(relative(left))
                    .w(relative(span))
                    .px(px(space::S1))
                    .flex()
                    .items_center()
                    .gap(px(space::S1))
                    .overflow_hidden()
                    .rounded(px(radius::SMALL))
                    .bg(if selected { theme.selected } else { theme.tile })
                    .border_1()
                    .border_color(theme.tile_edge)
                    .children(
                        stretch
                            .urls
                            .iter()
                            .take(room)
                            .map(|url| self.stretch_icon(url)),
                    )
                    .into_any_element()
            })
            .collect();
        let labels = (hours.0..hours.1)
            .step_by((LABEL_EVERY_HOURS * HOUR_MS) as usize)
            .map(|at| {
                div()
                    .absolute()
                    .left(relative(fraction(at, hours)))
                    .caption()
                    .text_color(theme.ink_3)
                    .child(clock_12(at / 1_000, library::local_offset()).replace(":00", ""))
            });
        div()
            .id("peek-rewind-strip")
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .on_click(cx.listener(|this, _, _, cx| {
                this.ask(PeekAction::Expand(Section::Rewind, String::new()), cx)
            }))
            .child(
                div()
                    .relative()
                    .h(px(STRIP_HEIGHT))
                    .rounded(px(radius::MEDIUM))
                    .bg(theme.fill)
                    .children(boxes)
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(relative(fraction(now, hours)))
                            .w(px(NOW_LINE))
                            .bg(theme.accent),
                    ),
            )
            .child(div().relative().h(px(size::CHIP)).children(labels))
    }

    fn stretch_icon(&self, url: &str) -> AnyElement {
        let favicons = &self.data.snapshot.favicons;
        let image = favicons.image(url);
        favicons.render_page(
            "peek",
            url,
            image.as_ref(),
            crate::favicons::Ground::of(&self.data.snapshot.theme),
            size::ICON,
        )
    }

    /// Rewind's part of Recent: today's strip, or a line that says what
    /// Rewind would do.
    pub(super) fn render_rewind_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let off = matches!(self.data.rewind, RewindToday::Off);
        let (label, more) = if off {
            ("Rewind", "What it keeps")
        } else {
            ("Rewind · today", "Go back")
        };
        let head = self.section_head(icons::REWIND, label, Some((more.into(), Pane::Rewind)), cx);
        let body = match &self.data.rewind {
            RewindToday::On {
                day_start,
                stretches,
                ..
            } if !stretches.is_empty() => self.strip(*day_start, stretches, cx).into_any_element(),
            RewindToday::On { .. } => quiet_line(
                "Nothing yet today. Rewind keeps what you read from here on.",
                &self.data.snapshot.theme,
            ),
            RewindToday::Off => self.off_card(cx),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .child(head)
            .child(body)
            .into_any_element()
    }

    pub(super) fn stretch_row(&self, key: i64, cx: &mut Context<Self>) -> Option<AnyElement> {
        let stretch = self
            .data
            .stretches()
            .iter()
            .find(|stretch| stretch.key == key)?;
        let offset = library::local_offset();
        let meta = format!(
            "{} – {}",
            clock_12(stretch.start / 1_000, offset),
            clock_12(stretch.end / 1_000, offset)
        );
        let item = Item::Stretch(key);
        let url = stretch.url.clone();
        Some(
            ui::ListRow::new(
                ("peek-stretch", key as usize),
                stretch.title.clone(),
                &self.data.snapshot.theme,
            )
            .leading(self.stretch_icon(&stretch.url))
            .meta(meta)
            .selected(self.is_selected(&item))
            .on_click(
                cx.listener(move |this, _, _, cx| this.ask(PeekAction::OpenPage(url.clone()), cx)),
            )
            .into_any_element(),
        )
    }

    /// The Rewind pane: today's strip and stretches, or how to turn it on.
    pub(super) fn render_rewind(&mut self, cx: &mut Context<Self>) -> Body {
        let theme = self.data.snapshot.theme.clone();
        let RewindToday::On {
            day_start,
            stretches,
            paused,
            ..
        } = self.data.rewind.clone()
        else {
            let off = ui::EmptyState::new(
                icons::REWIND,
                "Rewind is off",
                "Turn it on and jaal keeps a timeline of what you read, only on this computer, so you can go back to any moment of your day.",
                &theme,
            )
            .action(
                ui::Button::primary("peek-rewind-on", "Turn on", &theme)
                    .on_click(cx.listener(|this, _, _, cx| this.ask(PeekAction::TurnOnRewind, cx))),
            );
            return Body::message(off);
        };
        let active: i64 = stretches.iter().map(|stretch| stretch.active_ms).sum();
        let rows: Vec<AnyElement> = stretches
            .iter()
            .rev()
            .filter_map(|stretch| self.stretch_row(stretch.key, cx))
            .collect();
        let mut blocks = vec![
            div()
                .flex()
                .px(px(space::S1))
                .caption()
                .child(
                    div()
                        .flex_1()
                        .strong()
                        .text_color(theme.ink_2)
                        .child(format!("Today · {}", model::duration(active))),
                )
                .child(
                    div()
                        .text_color(if paused {
                            theme.ink_3
                        } else {
                            theme.accent_ink
                        })
                        .child(if paused { "Paused" } else { "Recording" }),
                )
                .into_any_element(),
            self.strip(day_start, &stretches, cx).into_any_element(),
        ];
        if rows.is_empty() {
            blocks.push(quiet_line(
                "Nothing yet today. What you read from here on shows up here.",
                &theme,
            ));
        }
        let selected = (!rows.is_empty()).then(|| blocks.len() + self.selected);
        blocks.extend(rows);
        Body {
            blocks,
            gap: space::S2,
            selected,
        }
    }
}

impl LibraryPeek {
    /// What Rewind would keep, and the one click that turns it on.
    fn off_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.snapshot.theme;
        let turn_on = div()
            .id("peek-recent-rewind-on")
            .text_color(theme.accent_ink)
            .strong()
            .cursor_pointer()
            .child("Turn on")
            .on_click(cx.listener(|this, _, _, cx| this.ask(PeekAction::TurnOnRewind, cx)));
        div()
            .w_full()
            .flex()
            .gap(px(space::S2))
            .p(px(space::S3))
            .rounded(px(radius::MEDIUM))
            .bg(theme.fill)
            .caption()
            .text_color(theme.ink_2)
            .child(ui::icon(icons::REWIND, theme.ink_3))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(space::S1))
                    .child(
                        div()
                            .text_color(theme.ink)
                            .strong()
                            .child("Rewind is off."),
                    )
                    .child(
                        "Turn it on and jaal keeps a timeline of your day on this device,                          so you can find anything you saw and bring it back.",
                    )
                    .child(turn_on),
            )
            .into_any_element()
    }
}

fn quiet_line(text: &'static str, theme: &Theme) -> AnyElement {
    div()
        .px(px(space::S1))
        .caption()
        .text_color(theme.ink_3)
        .child(text)
        .into_any_element()
}
