//! The panel beside the capture: the moment under the playhead, with its
//! tabs and Restore, or the search's hits while the search has words.

use std::ops::Range;

use gpui::{
    AnyElement, Context, Corner, HighlightStyle, Rgba, StyledText, anchored, deferred, div,
    prelude::*, px, relative,
};

use super::super::LibraryView;
use super::day::{DayModel, duration};
use super::{Hit, Popover, RESTORE_CONTEXT, clock, now};
use crate::icons;
use crate::library;
use crate::theme::{TypeScale, radius, size as sizes, space};
use crate::ui::{self, Button, EmptyState, IconButton, ListRow};

const RESTORE_WIDTH: f32 = 336.;

/// `text` with `marks` on the accent's fill.
pub(super) fn marked_text(text: &str, marks: &[Range<usize>], fill: Rgba) -> StyledText {
    StyledText::new(text.to_string()).with_highlights(marks.iter().map(|mark| {
        (
            mark.clone(),
            HighlightStyle {
                background_color: Some(fill.into()),
                ..Default::default()
            },
        )
    }))
}

impl LibraryView {
    pub(super) fn render_moment(&self, day: &DayModel, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let at = self.rewind.playhead;
        let Some(front) = day.front(at).filter(|_| !day.paused_at(at, now())) else {
            let (title, body) = if day.paused_at(at, now()) {
                (
                    "Rewind was paused",
                    "Nothing was recorded while it was paused.",
                )
            } else {
                ("Nothing yet", "Nothing was recorded before this time.")
            };
            return div()
                .pt(px(space::S8))
                .child(EmptyState::new(icons::REWIND, title, body, theme))
                .into_any_element();
        };
        let rows = self.moment_rows(cx);
        let count = rows.len();
        div()
            .debug_selector(|| "rewind-moment".into())
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_moment_head(day, front, count, cx))
            .child(div().flex_none().child(ui::section_header(
                format!(
                    "{count} {} open at {}",
                    if count == 1 { "tab" } else { "tabs" },
                    clock(at, self.rewind.offset)
                ),
                theme,
            )))
            .child(self.fading_list("rewind-tabs", rows))
            .into_any_element()
    }

    /// Where and when, the stretch's name and span, and Restore.
    fn render_moment_head(
        &self,
        day: &DayModel,
        front_index: usize,
        count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.data.theme;
        let offset = self.rewind.offset;
        let at = self.rewind.playhead;
        let front = &day.visits[front_index];
        let stretch = day.stretch_of(front_index);
        let space = front
            .space
            .and_then(|id| self.data.spaces.iter().find(|(space, _)| *space == id))
            .map(|(_, name)| name.clone());
        let when = if day.start == self.rewind.today() {
            "Today".to_string()
        } else {
            super::day::date(at, offset)
        };
        let place = space.map_or(when.clone(), |space| format!("{space} \u{b7} {when}"));
        let (name, recap) = stretch.map_or_else(
            || (front.title.clone(), None),
            |stretch| self.stretch_name(stretch),
        );
        let searched = stretch.is_some_and(|stretch| stretch.searched) && recap.is_none();
        let span = stretch.map(|stretch| {
            let pages = stretch.visits.len();
            format!(
                "{} \u{b7} {} \u{b7} {pages} {}",
                super::super::tasks::time_range(stretch.start / 1_000, stretch.end / 1_000, offset),
                duration(stretch.end - stretch.start),
                if pages == 1 { "page" } else { "pages" }
            )
        });
        let front_url = front.url.clone();
        let quiet = |text: String, color: Rgba| {
            div()
                .mt(px(2.))
                .caption()
                .text_color(color)
                .truncate()
                .child(text)
        };
        div()
            .flex_none()
            .px(px(space::S2))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .caption()
                    .text_color(theme.ink_3)
                    .child(
                        div()
                            .size(px(8.))
                            .rounded(px(4.))
                            .bg(theme.stretch_edge(self.hue(front.space))),
                    )
                    .child(place),
            )
            .child(div().mt(px(space::S1)).display().child(clock(at, offset)))
            .child(
                div()
                    .mt(px(space::S3))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .when(searched, |line| {
                        line.child(ui::icon(icons::SEARCH, theme.ink_3))
                    })
                    .child(div().min_w_0().title().truncate().child(name)),
            )
            .children(recap.map(|recap| quiet(recap, theme.ink_2)))
            .children(span.map(|span| quiet(span, theme.ink_3)))
            .child(
                div()
                    .mt(px(space::S3))
                    .flex()
                    .gap(px(space::S2))
                    .child(self.render_restore_button(count, cx))
                    .child(
                        Button::secondary("rewind-open-page", "Open page", theme).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let url = front_url.clone();
                                this.call(cx, move |shell, cx| shell.open_history_page(&url, cx));
                            }),
                        ),
                    ),
            )
            .into_any_element()
    }

    /// The moment's tabs, the page in front selected unless a row was
    /// picked with Up or Down.
    fn moment_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.data.theme;
        let picked = self.rewind.picked;
        let front_row = self.front_row();
        let mut rows = Vec::new();
        for (index, tab) in self.moment_tabs().into_iter().enumerate() {
            let is_front = Some(index) == front_row;
            let title = match tab.title.trim() {
                "" => super::day::host(&tab.url).to_string(),
                title => title.to_string(),
            };
            let (button_url, row_url) = (tab.url.clone(), tab.url.clone());
            rows.push(
                ListRow::new(("rewind-tab", index), title, theme)
                    .leading(self.page_favicon(&tab.url))
                    .detail(super::day::host(&tab.url).to_string())
                    .when(is_front, |row| row.meta(duration(tab.active_ms)))
                    .selected(picked.map_or(is_front, |picked| picked == index))
                    .action(
                        IconButton::new(
                            ("rewind-tab-open", index),
                            icons::OPEN,
                            "Open in new tab",
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let url = button_url.clone();
                            this.call(cx, move |shell, cx| shell.open_history_page(&url, cx));
                        })),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let url = row_url.clone();
                        this.call(cx, move |shell, cx| shell.open_history_page(&url, cx));
                    }))
                    .into_any_element(),
            );
        }
        rows
    }

    /// Rows that scroll inside the panel, their foot fading into the
    /// surface when more is below.
    fn fading_list(&self, id: &'static str, rows: Vec<AnyElement>) -> AnyElement {
        let surface = self.data.theme.surface;
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(
                div()
                    .id(id)
                    .size_full()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .pb(px(space::S4))
                    .children(rows),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(space::S6))
                    .bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(Rgba { a: 0., ..surface }, 0.),
                        gpui::linear_color_stop(surface, 1.),
                    )),
            )
            .into_any_element()
    }

    fn render_restore_button(&self, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let label = match count {
            1 => "Restore 1 tab".to_string(),
            n => format!("Restore {n} tabs"),
        };
        div()
            .relative()
            .child(
                Button::primary("rewind-restore", label, theme)
                    .disabled(count == 0)
                    .on_click(cx.listener(|this, _, _, cx| this.open_restore(cx))),
            )
            .when(
                matches!(self.rewind.popover, Some(Popover::Restore { .. })),
                |button| button.child(self.render_restore(count, cx)),
            )
            .into_any_element()
    }

    /// Restore's confirmation, under its button: where the tabs go, the
    /// folder's name, and what loads now.
    fn render_restore(&self, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let Some(Popover::Restore { input, .. }) = &self.rewind.popover else {
            return div().into_any_element();
        };
        let front = self.front_visit();
        let space = front
            .and_then(|front| front.space)
            .and_then(|id| self.data.spaces.iter().find(|(space, _)| *space == id));
        let body = match space {
            Some((_, name)) => format!(
                "They open in a new folder in {name}. The tabs in your Today stay as they are."
            ),
            None => "That space is gone, so they open in a new folder in this one. \
                     The tabs in your Today stay as they are."
                .to_string(),
        };
        let front_site = front.map_or("first", |front| super::day::host(&front.url));
        let footer = if count > 1 {
            format!("Only the {front_site} tab loads now. The rest load when you open them.")
        } else {
            format!("The {front_site} tab loads now.")
        };
        let title = match count {
            1 => "Restore 1 tab".to_string(),
            n => format!("Restore {n} tabs"),
        };
        div()
            .absolute()
            .top(relative(1.))
            .left_0()
            .child(deferred(
                anchored()
                    .anchor(Corner::TopLeft)
                    .snap_to_window_with_margin(px(space::S2))
                    .child(
                        ui::menu(theme)
                            .id("rewind-restore-confirm")
                            .key_context(RESTORE_CONTEXT)
                            .mt(px(space::S2))
                            .w(px(RESTORE_WIDTH))
                            .p(px(space::S4))
                            .occlude()
                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                if matches!(this.rewind.popover, Some(Popover::Restore { .. })) {
                                    this.rewind.popover = None;
                                    this.rewind.refocus = Some(super::Refocus::Page);
                                    cx.notify();
                                }
                            }))
                            .child(div().title().child(title))
                            .child(div().mt(px(space::S1)).text_color(theme.ink_2).child(body))
                            .child(
                                div()
                                    .mt(px(space::S3))
                                    .h(px(sizes::CONTROL))
                                    .px(px(space::S3 - 1.))
                                    .flex()
                                    .items_center()
                                    .gap(px(space::S2))
                                    .rounded(px(radius::MEDIUM))
                                    .bg(theme.fill)
                                    .border_1()
                                    .border_color(theme.accent)
                                    .child(ui::icon(icons::FOLDER, theme.ink_3))
                                    .child(div().flex_1().min_w_0().child(input.clone())),
                            )
                            .child(
                                div()
                                    .mt(px(space::S3))
                                    .flex()
                                    .gap(px(space::S2))
                                    .child(
                                        Button::primary("rewind-restore-go", "Restore", theme)
                                            .on_click(
                                                cx.listener(|this, _, _, cx| this.restore(cx)),
                                            ),
                                    )
                                    .child(
                                        Button::ghost("rewind-restore-cancel", "Cancel", theme)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.rewind.popover = None;
                                                this.rewind.refocus = Some(super::Refocus::Page);
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .mt(px(space::S3))
                                    .pt(px(space::S3))
                                    .border_t_1()
                                    .border_color(theme.line)
                                    .caption()
                                    .text_color(theme.ink_3)
                                    .child(footer),
                            ),
                    ),
            ))
            .into_any_element()
    }

    /// The search's hits, newest first, by day.
    pub(super) fn render_hits(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let Some(query) = self.rewind.searched.clone() else {
            return div().into_any_element();
        };
        let hits = &self.rewind.hits;
        if hits.is_empty() {
            return div()
                .pt(px(space::S8))
                .child(EmptyState::new(
                    icons::SEARCH,
                    format!("Nothing for \u{201c}{query}\u{201d}"),
                    "Rewind searches the words on pages you visited while it was on.",
                    theme,
                ))
                .into_any_element();
        }
        let offset = self.rewind.offset;
        let mut days: Vec<i64> = hits
            .iter()
            .map(|hit| super::day::midnight(hit.time, offset))
            .collect();
        days.dedup();
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut last_day = None;
        for (index, hit) in hits.iter().enumerate() {
            let start = super::day::midnight(hit.time, offset);
            if last_day != Some(start) {
                last_day = Some(start);
                let label = library::day_label(hit.time / 1_000, library::now(), offset);
                rows.push(ui::section_header(label, theme).into_any_element());
            }
            rows.push(self.render_hit(index, hit, cx));
        }
        let (moments, on) = (hits.len(), days.len());
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px(px(space::S2))
                    .flex()
                    .justify_between()
                    .caption()
                    .text_color(theme.ink_3)
                    .child(format!(
                        "{moments} {} on {on} {}",
                        if moments == 1 { "moment" } else { "moments" },
                        if on == 1 { "day" } else { "days" }
                    ))
                    .child("Newest first"),
            )
            .child(self.fading_list("rewind-hits", rows))
            .into_any_element()
    }

    fn render_hit(&self, index: usize, hit: &Hit, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let title = match hit.title.trim() {
            "" => super::day::host(&hit.url).to_string(),
            title => title.to_string(),
        };
        let selected = index == self.rewind.hit;
        let hover = theme.fill_hover;
        div()
            .id(("rewind-hit", index))
            .debug_selector(|| format!("rewind-hit-{index}"))
            .flex_none()
            .px(px(space::S2))
            .py(px(space::S2))
            .flex()
            .gap(px(space::S3))
            .rounded(px(radius::MEDIUM))
            .cursor_pointer()
            .when(selected, |row| row.bg(theme.selected))
            .when(!selected, |row| row.hover(move |style| style.bg(hover)))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if event.click_count() > 1 {
                    this.rewind_open(cx);
                } else {
                    this.select_hit(index, cx);
                }
            }))
            .child(div().mt(px(2.)).child(self.page_favicon(&hit.url)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .gap(px(space::S2))
                            .child(div().flex_1().min_w_0().body().truncate().child(title))
                            .child(
                                div()
                                    .flex_none()
                                    .caption()
                                    .text_color(theme.ink_3)
                                    .child(clock(hit.time, self.rewind.offset)),
                            ),
                    )
                    .child(
                        div()
                            .mt(px(2.))
                            .caption()
                            .text_color(theme.ink_2)
                            .line_clamp(2)
                            .child(marked_text(&hit.excerpt, &hit.marks, theme.accent_fill)),
                    ),
            )
            .into_any_element()
    }
}
