//! Week: one lane a day on the same hours, oldest at the top, with a card
//! naming the stretch under the pointer.

use std::time::Duration;

use gpui::{AnimationExt, AnyElement, Context, IntoElement, deferred, div, prelude::*, px};

use super::model::{self, day_of};
use super::{Lane, now_ms, pointer};
use crate::icons;
use crate::library_view::LibraryView;
use crate::motion;
use crate::theme::{TypeScale, radius, space};
use crate::ui;

const LABEL: f32 = 104.;
const LANE_MAX: f32 = 104.;
const TRACK_MAX: f32 = 72.;
/// A card waits this long before showing, unless one already shows.
const HOVER_DELAY: Duration = Duration::from_millis(300);
const CARD: f32 = 288.;

#[derive(Clone, Copy)]
struct Geometry {
    range: (i64, i64),
    track_width: f32,
    track_height: f32,
    lane_height: f32,
}

impl LibraryView {
    /// The week, `width` wide inside the Library's edges, in `height`.
    pub(super) fn rewind_week(&self, width: f32, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.rewind;
        let theme = &self.data.theme;
        let lanes = page.lanes.clone();
        // What is left under the date row and over the hours, shared by
        // seven lanes eight apart.
        let lane_height = ((height - 24. - 32. - 16. - 24. - 6. * 8.) / 7.).floor().clamp(40., LANE_MAX);
        let track_height = (lane_height - 16.).min(TRACK_MAX);
        let track_width = width - 2. * space::S2 - LABEL - space::S4;
        let days: Vec<&model::Day> = lanes.iter().map(|lane| lane.data.as_ref()).collect();
        let range = super::timeline::lane_range(&days);
        let geometry = Geometry {
            range,
            track_width,
            track_height,
            lane_height,
        };
        let card = page.hover.filter(|(.., shown)| *shown).and_then(|(lane, stretch, _)| {
            let top = space::S2 + 32. + space::S4 + lane as f32 * (lane_height + space::S2)
                + (lane_height + track_height) / 2. + space::S2;
            let block = lanes.get(lane)?.stretches.get(stretch)?;
            let left = space::S4 + space::S2 + LABEL + space::S4
                + model::x_of(block.start, lanes[lane].data.start, range, track_width);
            Some(self.rewind_card_for(&lanes[lane], stretch, top, left.min(width - CARD)))
        });
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .px(px(space::S4))
            .pt(px(space::S2))
            .pb(px(space::S4))
            .child(self.rewind_date_row(cx))
            .child(
                div()
                    .mt(px(space::S4))
                    .flex()
                    .flex_col()
                    .gap(px(space::S2))
                    .children(lanes.iter().enumerate().map(|(index, lane)| {
                        self.rewind_lane(index, lane, geometry, cx)
                    })),
            )
            .child(
                div()
                    .relative()
                    .h(px(16.))
                    .mt(px(space::S2))
                    .ml(px(space::S2 + LABEL + space::S4))
                    .mr(px(space::S2))
                    .caption()
                    .text_color(theme.ink_3)
                    .children(model::hour_labels(range, track_width).into_iter().map(|(x, label)| {
                        div()
                            .absolute()
                            .left(px(x - 40.))
                            .w(px(80.))
                            .flex()
                            .justify_center()
                            .child(label)
                    })),
            )
            .children(card)
            .into_any_element()
    }


    fn rewind_lane(&self, index: usize, lane: &Lane, geometry: Geometry, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.rewind;
        let theme = &self.data.theme;
        let Geometry {
            range,
            track_width,
            track_height,
            lane_height,
        } = geometry;
        let today = page.today();
        let on = lane.day == day_of(page.playhead, page.offset);
                let x = |at: i64| model::x_of(at, lane.data.start, range, track_width);
        let mut track = div()
            .relative()
            .flex_1()
            .h(px(track_height))
            .rounded(px(radius::LARGE))
            .bg(if on { theme.surface } else { theme.fill_hover })
            .children(lane.stretches.iter().enumerate().map(|(at, stretch)| {
                let (left, right) = (x(stretch.start), x(stretch.end));
                let current = on && stretch.contains(page.playhead);
                self.rewind_lane_block(index, at, lane, left, right - left, current, cx)
            }));
        if lane.day == today {
            track = track.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .left(px(x(now_ms())))
                    .child(pointer::future(theme.line_strong, theme.surface, radius::LARGE)),
            );
        }
        if on {
            track = track.child(
                div()
                    .absolute()
                    .top(px(-4.))
                    .bottom(px(-4.))
                    .left(px(x(page.playhead) - 1.))
                    .w(px(2.))
                    .rounded(px(1.))
                    .bg(theme.accent),
            );
        }
        div()
            .h(px(lane_height))
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S4))
            .rounded(px(radius::LARGE))
            .when(on, |lane| lane.bg(theme.selected))
            .child(
                div()
                    .w(px(LABEL))
                    .flex_none()
                    .child(
                        div()
                            .when(on, |label| label.strong())
                            .child(model::lane_title(lane.day, today)),
                    )
                    .child(
                        div()
                            .caption()
                            .text_color(theme.ink_3)
                            .child(model::duration(model::total(&lane.stretches))),
                    ),
            )
            .child(track)
            .into_any_element()
    }

    #[expect(clippy::too_many_arguments, reason = "a block needs its lane, place and state")]
    fn rewind_lane_block(
        &self,
        lane: usize,
        index: usize,
        data: &Lane,
        left: f32,
        width: f32,
        on: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let stretch = &data.stretches[index];
        let (day, start) = (data.day, stretch.start);
        self.rewind_block(stretch, left, width, on, "lane")
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                this.rewind_hover(lane, index, *hovered, cx);
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.rewind_show_day(day, start, cx)))
            .into_any_element()
    }

    /// Shows a block's card after a pause, or at once when moving from a
    /// card that already shows.
    fn rewind_hover(&mut self, lane: usize, index: usize, hovered: bool, cx: &mut Context<Self>) {
        let page = &mut self.rewind;
        if !hovered {
            if page.hover.is_some_and(|(l, i, _)| (l, i) == (lane, index)) {
                page.hover = None;
                cx.notify();
            }
            return;
        }
        let showing = page.hover.is_some_and(|(.., shown)| shown);
        page.hover = Some((lane, index, showing));
        cx.notify();
        if showing {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOVER_DELAY).await;
            let _ = this.update(cx, |view, cx| {
                if let Some((l, i, shown)) = &mut view.rewind.hover
                    && (*l, *i) == (lane, index)
                {
                    *shown = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn rewind_card_for(&self, lane: &Lane, index: usize, top: f32, left: f32) -> AnyElement {
        let page = &self.rewind;
        let theme = &self.data.theme;
        let stretch = &lane.stretches[index];
        let shown = stretch.sites.len().min(4);
        let more = stretch.pages().saturating_sub(shown);
        let meta = format!(
            "{} · {}{}",
            model::lane_title(lane.day, -1),
            model::time_range(stretch.start, stretch.end, page.offset),
            stretch.space.as_ref().map(|space| format!(" · {space}")).unwrap_or_default()
        );
        let card = ui::menu(theme)
            .w(px(CARD))
            .p(px(space::S3))
            .child(div().strong().child(stretch.name(page.info.ai_on).to_string()))
            .child(div().mt(px(2.)).caption().text_color(theme.ink_3).child(meta))
            .child(
                div()
                    .mt(px(space::S3))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .children(stretch.sites.iter().take(shown).map(|url| self.page_favicon(url)))
                    .when(more > 0, |row| {
                        row.child(
                            div()
                                .caption()
                                .text_color(theme.ink_3)
                                .child(format!("and {more} more {}", if more == 1 { "page" } else { "pages" })),
                        )
                    }),
            )
            .child(
                div()
                    .mt(px(space::S3))
                    .mx(px(-space::S3))
                    .mb(px(-space::S3))
                    .px(px(space::S3))
                    .py(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .border_t_1()
                    .border_color(theme.line)
                    .caption()
                    .text_color(theme.ink_3)
                    .child(ui::icon(icons::REWIND, theme.ink_3))
                    .child("Click to open this moment"),
            );
        deferred(
            div()
                .absolute()
                .top(px(top))
                .left(px(left))
                .child(card)
                .with_animation(("rewind-card", lane.day as u64 * 64 + index as u64), motion::OPEN.animation(), |card, t| {
                    card.opacity(motion::ease_out(t)).mt(px(motion::mix(-space::S1, 0., motion::OPEN.ease(t))))
                }),
        )
        .with_priority(1)
        .into_any_element()
    }
}
