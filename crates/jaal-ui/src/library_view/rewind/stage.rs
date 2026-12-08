//! The stage above the timeline: the capture card, and beside it the
//! moment panel or, while searching, the results.

use std::ops::Range;

use gpui::{
    AnyElement, BoxShadow, Context, HighlightStyle, Hsla, IntoElement, ObjectFit, SharedString,
    StyledImage, StyledText, Window, deferred, div, img, linear_color_stop, linear_gradient, point,
    prelude::*, px,
};

use super::model::{self, Hit, day_of};
use super::{Popover, timeline};
use crate::icons;
use crate::library_view::LibraryView;
use crate::theme::{Theme, TypeScale, radius, size, space};
use crate::ui::{self, Button, EmptyState, IconButton, ListRow};

/// The panel's width: 360 in a window under 1600 wide, 400 from there.
const PANEL: f32 = 360.;
const PANEL_WIDE: f32 = 400.;
/// The sidebar and the page's frame beside the Library.
const BESIDE: f32 = 236. + 8.;
/// Below this Library width the capture card gives way to the panel.
const CARD_FROM: f32 = 820.;
/// Until a capture decodes, the card keeps a 1366 window's page shape.
const DEFAULT_ASPECT: f32 = 752. / 1122.;
/// The list's bottom edge fades over this much.
const FADE: f32 = 24.;

impl LibraryView {
    /// The stage, `width` wide and at most `height` tall.
    pub(super) fn rewind_stage(
        &mut self,
        width: f32,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let panel = if width + BESIDE < 1600. { PANEL } else { PANEL_WIDE };
        let card = (width >= CARD_FROM).then_some(width - 2. * space::S4 - space::S8 - panel);
        let page = &self.rewind;
        let side = if page.searching() {
            self.rewind_results(cx)
        } else if page.moment().front.is_some() {
            self.rewind_moment(window, cx)
        } else {
            return self.rewind_nothing_here();
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .gap(px(space::S8))
            .px(px(space::S4))
            .pt(px(space::S2))
            .children(card.map(|card| self.rewind_card(card, height)))
            .child(
                div()
                    .when(card.is_some(), |side| side.w(px(panel)).flex_none())
                    .when(card.is_none(), |side| side.flex_1())
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(side),
            )
            .into_any_element()
    }

    /// The page as it looked, `width` wide; `surface_2` until it decodes.
    fn rewind_card(&self, width: f32, height: f32) -> AnyElement {
        let page = &self.rewind;
        let theme = &self.data.theme;
        let visit = page.shown_visit();
        let image = visit
            .as_ref()
            .and_then(|visit| page.capture(visit.id))
            .flatten();
        let aspect = image.as_ref().map_or(DEFAULT_ASPECT, |image| {
            let size = image.size(0);
            size.height.0 as f32 / size.width.0.max(1) as f32
        });
        let found = page
            .searching()
            .then(|| page.hits.get(page.hit))
            .flatten()
            .map(|hit| found_strip(hit, theme));
        div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px((width * aspect).min(height.max(0.))))
            .rounded(px(radius::LARGE))
            .overflow_hidden()
            .bg(theme.surface_2)
            .shadow(card_shadow(theme))
            .children(image.map(|image| {
                img(image)
                    .size_full()
                    .object_fit(ObjectFit::Cover)
            }))
            .children(found)
            .into_any_element()
    }

    fn rewind_moment(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.rewind;
        let theme = &self.data.theme;
        let ai_on = page.info.ai_on;
        let moment = page.moment();
        let Some(front) = moment.front.map(|front| &page.day.visits[front]) else {
            return div().into_any_element();
        };
        let stretch = page.current_stretch();
        let hue = page.hue(front.space.as_deref());
        let space_name = front.space.clone().unwrap_or_else(|| "No space".into());
        let day = model::moment_day(day_of(page.playhead, page.offset), page.today());
        let time = model::clock(page.playhead, page.offset);
        let tabs = moment.tabs.len();
        let name = stretch.map(|stretch| {
            let searched = !ai_on && stretch.from_search;
            div()
                .mt(px(space::S3))
                .flex()
                .items_center()
                .gap(px(space::S2))
                .title()
                .when(searched, |name| {
                    name.child(ui::icon(icons::SEARCH, theme.ink_3))
                })
                .child(div().min_w_0().truncate().child(stretch.name(ai_on).to_string()))
        });
        let recap = stretch.and_then(|stretch| stretch.recap(ai_on)).map(|recap| {
            div()
                .mt(px(2.))
                .caption()
                .text_color(theme.ink_2)
                .truncate()
                .child(recap.to_string())
        });
        let span = stretch.map(|stretch| {
            div()
                .mt(px(2.))
                .caption()
                .text_color(theme.ink_3)
                .child(model::span_line(stretch, page.offset))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .caption()
                    .text_color(theme.ink_3)
                    .child(div().size(px(8.)).rounded_full().bg(theme.space_dot(hue)))
                    .child(format!("{space_name} · {day}")),
            )
            .child(div().mt(px(space::S1)).display().child(time.clone()))
            .children(name)
            .children(recap)
            .children(span)
            .child(self.rewind_actions(tabs, window, cx))
            .child(self.rewind_rows(&moment, &time, cx))
            .into_any_element()
    }

    /// Restore and Open page, with Restore's confirmation under it.
    fn rewind_actions(&self, tabs: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let confirm = match &self.rewind.popover {
            Some(Popover::Restore { input, .. }) => Some(self.rewind_confirm(input, window, cx)),
            _ => None,
        };
        div()
            .relative()
            .mt(px(space::S3))
            .flex()
            .gap(px(space::S2))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .w(px(64.))
                    .h(px(size::CONTROL))
                    .child(super::pointer::anchor("restore", self.rewind.anchors.clone())),
            )
            .child(
                Button::primary(
                    "rewind-restore",
                    format!("Restore {}", model::count(tabs, "tab", "tabs")),
                    theme,
                )
                .on_click(cx.listener(|this, _, window, cx| this.rewind_ask_restore(window, cx))),
            )
            .child(
                Button::secondary("rewind-open-page", "Open page", theme).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.rewind.row = None;
                        this.rewind_enter(cx);
                    },
                )),
            )
            .children(confirm.map(|confirm| {
                deferred(
                    div()
                        .absolute()
                        .top(px(size::CONTROL + space::S2))
                        .left_0()
                        .child(confirm),
                )
                .with_priority(1)
            }))
            .into_any_element()
    }

    /// The tabs open at the moment, then the threads beside them.
    fn rewind_rows(&self, moment: &model::Moment, time: &str, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.rewind;
        let theme = &self.data.theme;
        let selected = page.row.or(moment.front_row(&page.day));
        let front_id = moment.front.map(|front| page.day.visits[front].id);
        let threads = page.threads_shown(moment);
        let tabs = moment.tabs.len();
        let mut rows: Vec<AnyElement> = vec![
            ui::section_header(format!("{} open at {time}", model::count(tabs, "tab", "tabs")), theme)
                .into_any_element(),
        ];
        rows.extend(moment.tabs.iter().enumerate().map(|(index, tab)| {
            let url = tab.url.clone();
            let open = url.clone();
            ListRow::new(("rewind-tab", index), tab.label(), theme)
                .leading(self.page_favicon(&tab.url))
                .detail(tab.host())
                .when(Some(tab.id) == front_id, |row| row.meta(model::duration(tab.active_ms)))
                .selected(selected == Some(index))
                .action(
                    IconButton::new(("rewind-tab-open", index), icons::OPEN, "Open in new tab", theme)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let url = open.clone();
                            this.call(cx, move |shell, cx| shell.open_history_page(&url, cx));
                        })),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let url = url.clone();
                    this.call(cx, move |shell, cx| shell.open_history_page(&url, cx));
                }))
                .into_any_element()
        }));
        if !threads.is_empty() {
            let header = if threads.len() == 1 { "Thread" } else { "Threads" };
            rows.push(ui::section_header(header, theme).pt(px(space::S1)).into_any_element());
        }
        rows.extend(threads.into_iter().enumerate().map(|(index, title)| {
            let open = title.clone();
            ListRow::new(("rewind-thread", index), title, theme)
                .leading(thread_tile(theme))
                .meta("Not restored")
                .selected(selected == Some(tabs + index))
                .on_click(cx.listener(move |this, _, _, cx| this.rewind_open_thread(&open, cx)))
                .into_any_element()
        }));
        fading_list("rewind-rows", rows, theme)
    }

    /// Search results: hits by day, newest first.
    fn rewind_results(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.rewind;
        let theme = &self.data.theme;
        if page.hits.is_empty() {
            return EmptyState::new(
                icons::SEARCH,
                format!("Nothing you saw matches “{}”", page.query.trim()),
                "Rewind searches the text of the pages it kept. Try other words, or fewer.",
                theme,
            )
            .into_any_element();
        }
        let today = page.today();
        let days: Vec<i64> = page.hits.iter().map(|hit| day_of(hit.visit.started, page.offset)).collect();
        let mut distinct = days.clone();
        distinct.dedup();
        let mut rows: Vec<AnyElement> = Vec::new();
        for (index, hit) in page.hits.iter().enumerate() {
            if index == 0 || days[index] != days[index - 1] {
                rows.push(
                    ui::section_header(model::moment_day(days[index], today), theme)
                        .when(index == 0, |header| header.pt(px(space::S2)))
                        .into_any_element(),
                );
            }
            rows.push(self.rewind_hit_row(index, hit, cx));
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .caption()
                    .text_color(theme.ink_3)
                    .child(format!(
                        "{} on {}",
                        model::count(page.hits.len(), "moment", "moments"),
                        model::count(distinct.len(), "day", "days")
                    ))
                    .child("Newest first"),
            )
            .child(fading_list("rewind-hits", rows, theme))
            .into_any_element()
    }

    fn rewind_hit_row(&self, index: usize, hit: &Hit, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.rewind;
        let theme = &self.data.theme;
        let selected = index == page.hit;
        let hover = theme.fill_hover;
        div()
            .id(("rewind-hit", index))
            .flex_none()
            .px(px(space::S2))
            .py(px(space::S2))
            .rounded(px(radius::MEDIUM))
            .when(selected, |row| row.bg(theme.selected))
            .when(!selected, |row| row.hover(move |style| style.bg(hover)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S3))
                    .child(div().size(px(size::ICON)).flex_none().child(self.page_favicon(&hit.visit.url)))
                    .child(div().flex_1().min_w_0().truncate().child(hit.visit.label()))
                    .child(
                        div()
                            .flex_none()
                            .caption()
                            .text_color(theme.ink_3)
                            .child(model::clock(hit.visit.started, page.offset)),
                    ),
            )
            .child(
                div()
                    .mt(px(2.))
                    .ml(px(size::ICON + space::S3))
                    .caption()
                    .text_color(theme.ink_2)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(excerpt(&hit.excerpt, theme)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.rewind.hit = index;
                this.rewind_show_hit(cx);
            }))
            .into_any_element()
    }

    /// A day with nothing at the playhead.
    fn rewind_nothing_here(&self) -> AnyElement {
        let page = &self.rewind;
        let theme = &self.data.theme;
        let time = model::clock(page.playhead, page.offset);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .child(EmptyState::new(
                icons::REWIND,
                format!("Nothing open at {time}"),
                "Move the playhead onto a stretch, or pick another day.",
                theme,
            ))
            .into_any_element()
    }
}

/// The 16 tile a thread row leads with.
pub(super) fn thread_tile(theme: &Theme) -> impl IntoElement {
    div()
        .size(px(size::ICON))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(theme.accent_fill)
        .child(timeline::svg_icon(icons::THREAD, theme.accent_ink, 12.))
}

/// Rows that scroll in the space left, their bottom edge fading.
fn fading_list(id: &'static str, rows: Vec<AnyElement>, theme: &Theme) -> AnyElement {
    let clear: Hsla = gpui::Rgba { a: 0., ..theme.surface }.into();
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .mx(px(-space::S2))
        .child(
            div()
                .id(id)
                .size_full()
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .pb(px(FADE))
                .children(rows),
        )
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .h(px(FADE))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(clear, 0.),
                    linear_color_stop(theme.surface, 1.),
                )),
        )
        .into_any_element()
}

/// An excerpt with its match on `accent_fill`.
fn excerpt(runs: &[(String, bool)], theme: &Theme) -> StyledText {
    let mut text = String::new();
    let mut marks: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for (run, marked) in runs {
        let start = text.len();
        text.push_str(run);
        if *marked {
            marks.push((
                start..text.len(),
                HighlightStyle {
                    background_color: Some(theme.accent_fill.into()),
                    color: Some(theme.ink.into()),
                    ..HighlightStyle::default()
                },
            ));
        }
    }
    StyledText::new(SharedString::from(text)).with_highlights(marks)
}

/// The excerpt over the bottom of the card.
fn found_strip(hit: &Hit, theme: &Theme) -> AnyElement {
    div()
        .absolute()
        .left(px(space::S3))
        .right(px(space::S3))
        .bottom(px(space::S3))
        .px(px(space::S3))
        .py(px(10.))
        .flex()
        .items_start()
        .gap(px(space::S3))
        .rounded(px(radius::MEDIUM))
        .bg(theme.menu)
        .shadow(theme.pop_shadow.clone())
        .caption()
        .text_color(theme.ink_2)
        .child(ui::icon(icons::TEXT, theme.ink_3))
        .child(div().flex_1().min_w_0().child(excerpt(&hit.excerpt, theme)))
        .into_any_element()
}

/// The page card's shadow: a hairline and a soft drop.
fn card_shadow(theme: &Theme) -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: theme.card_outline.into(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(0.5),
        },
        BoxShadow {
            color: theme.card_shadow.into(),
            offset: point(px(0.), px(2.)),
            blur_radius: px(10.),
            spread_radius: px(0.),
        },
    ]
}
