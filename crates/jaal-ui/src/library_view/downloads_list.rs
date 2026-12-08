//! The Library's Downloads: Chrome's recent downloads by day.

use gpui::{AnyElement, Context, ParentElement, Styled, div, prelude::*, px, relative};
use jaal_engine::{DownloadAction, DownloadState};

use super::LibraryView;
use crate::downloads;
use crate::icons;
use crate::library;
use crate::log;
use crate::theme::{size as sizes, space};
use crate::ui::{self, Button, EmptyState, ListRow};

impl LibraryView {
    /// Downloads by day, newest first. A finished file opens on a click; a
    /// running one shows how far along it is under its row.
    pub(super) fn render_downloads(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        if self.data.downloads.is_empty() {
            return EmptyState::new(
                icons::DOWNLOAD,
                "No downloads",
                "Files you download show up here, newest first.",
                theme,
            )
            .into_any_element();
        }
        let now = library::now();
        let offset = library::local_offset();
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut last_header = String::new();
        for download in &self.data.downloads {
            // Engines before Dec 2026 don't say when a download started.
            if download.started > 0. {
                let heading = library::day_label(download.started as i64, now, offset);
                if heading != last_header {
                    rows.push(ui::section_header(heading.clone(), theme).into_any_element());
                    last_header = heading;
                }
            }
            let id = download.id;
            let done = download.state == DownloadState::Complete;
            let act = |action: DownloadAction| {
                cx.listener(move |this: &mut Self, _, _, cx| {
                    log(&format!("ui: download {id} {action:?}"));
                    if let Err(error) = this.engine.act_on_download(this.engine_window, id, action)
                    {
                        log(&format!("ui: could not {action:?} download {id}: {error}"));
                    }
                    this.call(cx, |shell, cx| shell.refresh_downloads(cx));
                })
            };
            let row = ListRow::new(
                ("library-download", id as usize),
                download.name.clone(),
                theme,
            )
            .leading(ui::icon(downloads::icon(&download.name), theme.ink_3))
            .detail(downloads::status(download));
            let row = if done && download.file_exists {
                row.trailing(
                    Button::ghost(
                        ("library-download-folder", id as usize),
                        "Show in folder",
                        theme,
                    )
                    .on_click(act(DownloadAction::ShowInFolder)),
                )
                .on_click(act(DownloadAction::Open))
            } else if download.state == DownloadState::InProgress {
                row.trailing(
                    Button::ghost(("library-download-cancel", id as usize), "Cancel", theme)
                        .on_click(act(DownloadAction::Cancel)),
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
            rows.push(div().relative().child(row).children(bar).into_any_element());
        }
        div()
            .id("library-downloads-list")
            .flex_1()
            .h_full()
            .px(px(space::S2))
            .pb(px(space::S6))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .children(rows)
            .into_any_element()
    }
}
