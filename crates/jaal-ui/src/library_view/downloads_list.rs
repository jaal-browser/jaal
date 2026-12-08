//! The Library's Downloads: Chrome's recent downloads by day.

use std::collections::HashMap;
use std::f32::consts::TAU;

use gpui::{
    AnyElement, App, ClickEvent, Context, ParentElement, PathBuilder, Styled, Window, canvas, div,
    point, prelude::*, px, relative,
};
use jaal_engine::{Download, DownloadAction, DownloadState};

use super::LibraryView;
use super::row::{self, Row};
use crate::downloads;
use crate::icons;
use crate::library;
use crate::log;
use crate::theme::{Theme, size as sizes, space};
use crate::ui::{self, IconButton};

/// The ring a section's item shows while downloads run: its stroke, and
/// how many straight pieces draw the full circle.
const RING_STROKE: f32 = 1.75;
const RING_PIECES: usize = 32;

type Act = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

impl LibraryView {
    /// The downloads whose name or site matches the search, newest first.
    fn matching_downloads(&self) -> Vec<Download> {
        let query = self.query_text.trim().to_lowercase();
        self.data
            .downloads
            .iter()
            .filter(|download| {
                query.is_empty()
                    || download.name.to_lowercase().contains(&query)
                    || download.host.to_lowercase().contains(&query)
            })
            .cloned()
            .collect()
    }

    /// Downloads by day, newest first. A finished file opens on a click; a
    /// running one shows how far along it is under its row.
    pub(super) fn render_downloads(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.data.theme.clone();
        let downloads = self.matching_downloads();
        if downloads.is_empty() {
            return self.empty_list(self.no_downloads());
        }
        let now = library::now();
        let offset = library::local_offset();
        let mut in_day: HashMap<i64, usize> = HashMap::new();
        for download in &downloads {
            *in_day
                .entry(row::day_of(download.started as i64, offset))
                .or_default() += 1;
        }
        let list = self.list_key();
        let mut children: Vec<AnyElement> = Vec::new();
        let mut last_day = None;
        for download in &downloads {
            let started = download.started as i64;
            let day = row::day_of(started, offset);
            // Engines before Dec 2026 don't say when a download started.
            if download.started > 0. && last_day != Some(day) {
                last_day = Some(day);
                let header = row::day_header(
                    library::day_label(started, now, offset),
                    Some(library::day_date(started, now, offset)),
                    Some(row::counted(
                        in_day.get(&day).copied().unwrap_or(0),
                        "file",
                        "files",
                    )),
                    &theme,
                );
                children.push(row::arriving(
                    header.into_any_element(),
                    list,
                    children.len(),
                ));
            }
            let file = self.download_row(download, offset, cx);
            children.push(row::arriving(file, list, children.len()));
        }
        self.scroll_list(children, None, width)
    }

    fn no_downloads(&self) -> gpui::Div {
        let theme = &self.data.theme;
        if self.searching() {
            row::empty(
                icons::SEARCH,
                "No downloads match",
                format!("No file you downloaded matches “{}”.", self.query_text.trim()),
                None,
                theme,
            )
        } else {
            row::empty(
                icons::DOWNLOAD,
                "No downloads",
                "Files you download show up here, newest first.",
                None,
                theme,
            )
        }
    }

    fn act(id: u32, action: DownloadAction, cx: &mut Context<Self>) -> Act {
        Box::new(cx.listener(move |this: &mut Self, _, _, cx| {
            log(&format!("ui: download {id} {action:?}"));
            if let Err(error) = this.engine.act_on_download(this.engine_window, id, action) {
                log(&format!("ui: could not {action:?} download {id}: {error}"));
            }
            this.call(cx, |shell, cx| shell.refresh_downloads(cx));
        }))
    }

    /// One file: its kind's icon, name, size and site, and when it started.
    /// A finished file has Open and Show in folder; a running one, Cancel.
    fn download_row(&self, download: &Download, offset: i64, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let (id, key) = (download.id, download.id as usize);
        let done = download.state == DownloadState::Complete;
        let row = Row::new(("library-download", key), download.name.clone(), theme)
            .leading(ui::icon(downloads::icon(&download.name), theme.ink_3))
            .matching(&self.query_text)
            .detail(downloads::status(download))
            .gone(done && !download.file_exists)
            .when(download.started > 0., |row| {
                row.meta(library::clock_12(download.started as i64, offset))
            });
        let row = if done && download.file_exists {
            row.action(
                IconButton::new(("library-download-open", key), icons::OPEN, "Open", theme)
                    .on_click(Self::act(id, DownloadAction::Open, cx)),
            )
            .action(
                IconButton::new(
                    ("library-download-folder", key),
                    icons::FOLDER,
                    "Show in folder",
                    theme,
                )
                .on_click(Self::act(id, DownloadAction::ShowInFolder, cx)),
            )
            .on_click(Self::act(id, DownloadAction::Open, cx))
        } else if download.state == DownloadState::InProgress {
            row.action(
                IconButton::new(
                    ("library-download-cancel", key),
                    icons::CLOSE,
                    "Cancel",
                    theme,
                )
                .on_click(Self::act(id, DownloadAction::Cancel, cx)),
            )
        } else {
            row
        };
        // A 2 px bar under the name, from the text's left edge to the
        // row's right padding.
        let bar = downloads::progress(download).map(|done| {
            div()
                .absolute()
                .bottom(px(space::S1))
                .left(px(space::S2 + sizes::ICON + space::S3))
                .right(px(space::S2))
                .h(px(2.))
                .rounded_full()
                .bg(theme.fill)
                .child(
                    div()
                        .h_full()
                        .w(relative(done))
                        .rounded_full()
                        .bg(theme.accent),
                )
        });
        div()
            .relative()
            .flex_none()
            .child(row)
            .children(bar)
            .into_any_element()
    }
}

/// An icon-sized ring, `done` of the way round from the top in the accent.
pub(super) fn progress_ring(done: f32, theme: &Theme) -> impl IntoElement + use<> {
    let (track, lit) = (theme.fill_press, theme.accent);
    let done = done.clamp(0., 1.);
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let center = bounds.center();
            let radius = (f32::from(bounds.size.width) - RING_STROKE) / 2. - 1.;
            let at = |turn: f32| {
                let angle = turn * TAU;
                point(
                    center.x + px(radius * angle.sin()),
                    center.y - px(radius * angle.cos()),
                )
            };
            let arc = |to: f32| {
                let mut builder = PathBuilder::stroke(px(RING_STROKE));
                builder.move_to(at(0.));
                let pieces = (to * RING_PIECES as f32).ceil().max(1.) as usize;
                for piece in 1..=pieces {
                    builder.line_to(at(to * piece as f32 / pieces as f32));
                }
                builder.build().ok()
            };
            if let Some(path) = arc(1.) {
                window.paint_path(path, track);
            }
            if done > 0.
                && let Some(path) = arc(done)
            {
                window.paint_path(path, lit);
            }
        },
    )
    .size(px(sizes::ICON))
    .flex_none()
}
