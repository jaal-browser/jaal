//! The peek's panes: Recent's sections, one part of the Library as a list,
//! and a search across all of it.

use super::model::{self, Group, Item, Pane};
use super::{LibraryPeek, PeekAction};
use crate::downloads;
use crate::favicons::Ground;
use crate::file_drag;
use crate::icons;
use crate::library::{self, Task};
use crate::theme::{Theme, TypeScale, radius, size, space};
use crate::ui;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, MouseButton, SharedString, Window, div, img,
    prelude::*, px,
};
use jaal_engine::{Download, DownloadAction, DownloadState};

/// A file tile on Recent.
const TILE_HEIGHT: f32 = 76.;
const NEW_DOT: f32 = 6.;
const BAR: f32 = 2.;

/// The last second of today, local.
pub fn end_of_today() -> i64 {
    let offset = library::local_offset();
    let day = 24 * 60 * 60;
    (library::now() + offset).div_euclid(day) * day + day - offset - 1
}

/// "12 min", "3 h", then the day: how long ago a tab left.
fn ago(when: i64, now: i64) -> String {
    let minutes = (now - when).max(0) / 60;
    match minutes {
        0 => "Now".into(),
        1..60 => format!("{minutes} min"),
        60..720 => format!("{} h", minutes / 60),
        _ => library::day_label(when, now, library::local_offset()),
    }
}

/// When a tab in Later comes back: "4:00 PM" today, else its day.
fn wakes(task: &Task, now: i64) -> String {
    let offset = library::local_offset();
    match &task.later {
        Some(later) if later.wake == library::NEVER => "Someday".into(),
        Some(later) if library::day_label(later.wake, now, offset) == "Today" => {
            library::clock_12(later.wake, offset)
        }
        Some(later) => library::day_label(later.wake, now, offset),
        None => String::new(),
    }
}

/// A running download's progress on the rail, in the accent.
pub fn downloads_badge(list: &[Download], theme: &Theme) -> Option<Div> {
    let (received, total) = list
        .iter()
        .filter(|download| download.state == DownloadState::InProgress && download.total > 0.)
        .fold((0., 0.), |(received, total), download| {
            (received + download.received, total + download.total)
        });
    (total > 0.).then(|| {
        let percent = (received / total * 100.).floor() as u32;
        rail_badge(format!("{percent}%"), theme.accent_ink)
    })
}

/// A rail item's badge, at the item's right end. It grows into the free
/// space rather than taking an auto margin: Taffy 0.9 drops a row's gaps
/// when any child has one, which pulls the label onto its icon.
pub(super) fn rail_badge(text: String, color: impl Into<gpui::Hsla>) -> Div {
    div()
        .flex_1()
        .flex()
        .justify_end()
        .caption()
        .text_color(color)
        .child(text)
}

/// A small text button at a row's end, such as "Wake now". It acts alone:
/// the row under it gets neither the click nor the press, which would arm a
/// file's drag and take the keyboard from the search field.
fn pill(
    id: (&'static str, usize),
    label: &'static str,
    strong: bool,
    theme: &Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || format!("{}-{}", id.0, id.1))
        .h(px(size::CHIP + 4.))
        .px(px(space::S2))
        .flex()
        .items_center()
        .rounded(px(radius::SMALL))
        .caption()
        .when(strong, |pill| {
            pill.bg(theme.raised)
                .border_1()
                .border_color(theme.line_strong)
                .text_color(theme.ink)
        })
        .when(!strong, |pill| {
            pill.text_color(theme.ink_2)
                .hover(|style| style.bg(theme.fill_hover))
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            on_click(event, window, cx);
        })
        .child(label)
}

/// What a pane draws in its scrolling column.
pub(super) struct Body {
    pub blocks: Vec<AnyElement>,
    /// The space between blocks.
    pub gap: f32,
    /// The block that holds the selected row.
    pub selected: Option<usize>,
}

impl Body {
    /// A pane that is one message.
    pub(super) fn message(empty: ui::EmptyState) -> Self {
        Self {
            blocks: vec![empty.into_any_element()],
            gap: 0.,
            selected: None,
        }
    }
}

impl LibraryPeek {
    /// The pane beside the rail, in a scrolling column. After a keyboard
    /// move, the selected row scrolls into view.
    pub(super) fn render_body(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let searching = !self.query.trim().is_empty();
        let body = match self.pane {
            Pane::Recent if searching => self.render_search(cx),
            Pane::Recent => self.render_recent(cx),
            Pane::Rewind if !searching => self.render_rewind(cx),
            pane => self.render_list(pane, cx),
        };
        if std::mem::take(&mut self.reveal_selected)
            && let Some(block) = body.selected
        {
            // The first row brings the text above it back too.
            self.scroll
                .scroll_to_item(if self.selected == 0 { 0 } else { block });
        }
        div()
            .id("library-peek-pane")
            .debug_selector(|| "library-peek-pane".into())
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(body.gap))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(space::S3))
            .pb(px(space::S3))
            .children(body.blocks)
    }

    fn theme(&self) -> &Theme {
        &self.data.snapshot.theme
    }

    fn favicon(&self, url: &str) -> AnyElement {
        let favicons = &self.data.snapshot.favicons;
        let image = favicons.image(url);
        favicons.render_page(
            "peek",
            url,
            image.as_ref(),
            Ground::of(self.theme()),
            size::ICON,
        )
    }

    /// A section's title on Recent, with its way into the full list.
    pub(super) fn section_head(
        &self,
        icon: &'static str,
        label: &'static str,
        more: Option<(String, Pane)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = self.theme();
        div()
            .h(px(size::CONTROL - 4.))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S1))
            .caption()
            .strong()
            .text_color(theme.ink_2)
            .child(ui::icon(icon, theme.ink_3))
            .child(div().flex_1().child(label))
            .when_some(more, |head, (label, pane)| {
                head.child(
                    div()
                        .id(("peek-more", pane as usize))
                        .px(px(space::S1))
                        .rounded(px(radius::SMALL))
                        .text_color(theme.ink_3)
                        .hover(|style| style.text_color(theme.ink))
                        .on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.show(pane, true, window, cx)
                            }),
                        )
                        .child(format!("{label} ›")),
                )
            })
    }

    fn task_row(&self, task: &Task, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme();
        let id = task.id;
        let item = Item::Task(id);
        let waiting = task.later.is_some();
        let url = task
            .last_page()
            .map(|page| page.url.clone())
            .unwrap_or_default();
        let meta = if waiting {
            wakes(task, library::now())
        } else {
            ago(task.closed, library::now())
        };
        let label = if waiting { "Wake now" } else { "Restore" };
        ui::ListRow::new(("peek-task", id as usize), task.title.clone(), theme)
            .leading(self.favicon(&url))
            .meta(meta)
            .selected(self.is_selected(&item))
            .action(pill(
                ("peek-task-open", id as usize),
                label,
                true,
                theme,
                cx.listener(move |this, _, _, cx| this.ask(PeekAction::OpenTask(id), cx)),
            ))
            .on_click(cx.listener(move |this, _, _, cx| this.activate(&item, cx)))
            .into_any_element()
    }

    fn page_row(&self, url: &str, title: &str, meta: String, cx: &mut Context<Self>) -> AnyElement {
        let item = Item::Page(url.to_string());
        let title = if title.is_empty() { url } else { title };
        let key = SharedString::from(format!("peek-page-{url}"));
        ui::ListRow::new(key, title.to_string(), self.theme())
            .leading(self.favicon(url))
            .meta(meta)
            .selected(self.is_selected(&item))
            .on_click(cx.listener(move |this, _, _, cx| this.activate(&item, cx)))
            .into_any_element()
    }

    fn history_row(&self, url: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let visit = self
            .data
            .snapshot
            .history
            .iter()
            .find(|visit| visit.url == url)?;
        let meta = ago(visit.at, library::now());
        Some(self.page_row(&visit.url, &visit.title, meta, cx))
    }

    fn download(&self, id: u32) -> Option<&Download> {
        self.data
            .snapshot
            .downloads
            .iter()
            .find(|download| download.id == id)
    }

    /// The file on disk, for a preview and for dragging.
    fn file(&self, download: &Download) -> Option<std::path::PathBuf> {
        file_drag::file_path(download, self.data.downloads_dir.as_deref())
    }

    /// Download actions at a row's end, by its state.
    fn download_actions(&self, download: &Download, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme();
        let id = download.id;
        let act = |name: &'static str,
                   label: &'static str,
                   strong: bool,
                   action: PeekAction,
                   cx: &mut Context<Self>| {
            pill(
                (name, id as usize),
                label,
                strong,
                theme,
                cx.listener(move |this, _, _, cx| this.ask(action.clone(), cx)),
            )
            .into_any_element()
        };
        match download.state {
            _ if download.dangerous => vec![
                act(
                    "peek-discard",
                    "Delete",
                    false,
                    PeekAction::Download(id, DownloadAction::Discard),
                    cx,
                ),
                act(
                    "peek-keep",
                    "Keep",
                    true,
                    PeekAction::Download(id, DownloadAction::Keep),
                    cx,
                ),
            ],
            DownloadState::InProgress => vec![act(
                "peek-cancel",
                "Cancel",
                false,
                PeekAction::Download(id, DownloadAction::Cancel),
                cx,
            )],
            DownloadState::Interrupted if download.can_resume => vec![act(
                "peek-resume",
                "Resume",
                true,
                PeekAction::Download(id, DownloadAction::Resume),
                cx,
            )],
            DownloadState::Complete if download.file_exists => vec![
                act(
                    "peek-folder",
                    "Show in folder",
                    false,
                    PeekAction::Download(id, DownloadAction::ShowInFolder),
                    cx,
                ),
                act("peek-copy", "Copy", true, PeekAction::CopyFile(id), cx),
            ],
            _ => Vec::new(),
        }
    }

    fn download_row(&self, download: &Download, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme();
        let id = download.id;
        let item = Item::Download(id);
        let draggable = self.file(download).is_some();
        let mut row =
            ui::ListRow::new(("peek-download", id as usize), download.name.clone(), theme)
                .leading(ui::icon(downloads::icon(&download.name), theme.ink_2))
                .meta(downloads::status(download))
                .selected(self.is_selected(&item))
                .on_click(cx.listener(move |this, _, _, cx| this.activate(&item, cx)));
        for action in self.download_actions(download, cx) {
            row = row.action(action);
        }
        div()
            .relative()
            .child(row)
            .when_some(downloads::progress(download), |row, done| {
                row.child(
                    progress_bar(done, theme)
                        .absolute()
                        .bottom(px(BAR))
                        .left(px(space::S2 + size::ICON + space::S3))
                        .right(px(space::S2)),
                )
            })
            .when(draggable, |row| {
                row.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, _, _| {
                        this.press_file(id, event.position)
                    }),
                )
            })
            .into_any_element()
    }

    fn download_tile(&self, download: &Download, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme();
        let id = download.id;
        let item = Item::Download(id);
        let file = self.file(download);
        let picture = file
            .clone()
            .filter(|_| downloads::icon(&download.name) == icons::IMAGE);
        let preview = div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(px(radius::SMALL))
            .bg(theme.surface_2)
            .child(match picture {
                Some(path) => img(path)
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover)
                    .into_any_element(),
                None => ui::icon(downloads::icon(&download.name), theme.ink_2)
                    .size(px(size::ICON_LARGE))
                    .into_any_element(),
            });
        div()
            .id(("peek-tile", id as usize))
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(TILE_HEIGHT))
            .p(px(space::S1))
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .rounded(px(radius::MEDIUM))
            .border_1()
            .border_color(if self.is_selected(&item) {
                theme.accent
            } else {
                theme.tile_edge
            })
            .bg(theme.tile)
            .hover(|style| style.bg(theme.tile_hover))
            .child(preview)
            .child(div().caption().truncate().child(download.name.clone()))
            .when_some(downloads::progress(download), |tile, done| {
                tile.child(progress_bar(done, theme))
            })
            .when(model::is_new(download, library::now()), |tile| {
                tile.child(
                    div()
                        .absolute()
                        .top(px(space::S1 + 2.))
                        .right(px(space::S1 + 2.))
                        .size(px(NEW_DOT))
                        .rounded_full()
                        .bg(theme.accent),
                )
            })
            .when(file.is_some(), |tile| {
                tile.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, _, _| {
                        this.press_file(id, event.position)
                    }),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| this.activate(&item, cx)))
            .into_any_element()
    }

    pub(super) fn render_recent(&mut self, cx: &mut Context<Self>) -> Body {
        let snapshot = self.data.snapshot.clone();
        let files: Vec<AnyElement> = model::downloads_by_age(&snapshot.downloads)
            .into_iter()
            .take(model::RECENT_DOWNLOADS)
            .map(|download| self.download_tile(download, cx))
            .collect();
        let later: Vec<AnyElement> = snapshot
            .library
            .waiting()
            .into_iter()
            .take(model::RECENT_LATER)
            .map(|task| self.task_row(task, cx))
            .collect();
        let closed: Vec<AnyElement> = model::archive(&snapshot.library)
            .into_iter()
            .take(model::RECENT_CLOSED)
            .map(|task| self.task_row(task, cx))
            .collect();
        let section =
            |head: Div, rows: Vec<AnyElement>| div().flex().flex_col().child(head).children(rows);
        let mut blocks: Vec<AnyElement> = Vec::new();
        let mut counts = Vec::new();
        if !files.is_empty() {
            counts.push(files.len());
            blocks.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S1))
                    .child(self.section_head(
                        icons::DOWNLOAD,
                        "Downloads",
                        Some(("All".into(), Pane::Downloads)),
                        cx,
                    ))
                    .child(div().flex().gap(px(space::S2)).children(files))
                    .into_any_element(),
            );
        }
        if !later.is_empty() {
            let count = snapshot.library.waiting().len().to_string();
            let head =
                self.section_head(Group::Later.icon(), "Later", Some((count, Pane::Later)), cx);
            counts.push(later.len());
            blocks.push(section(head, later).into_any_element());
        }
        if !closed.is_empty() {
            let head = self.section_head(
                icons::ARCHIVE,
                "Just closed",
                Some(("Archive".into(), Pane::Archive)),
                cx,
            );
            counts.push(closed.len());
            blocks.push(section(head, closed).into_any_element());
        }
        counts.push(1);
        blocks.push(self.render_rewind_section(cx));
        Body {
            blocks,
            gap: space::S2,
            selected: model::block_of(self.selected, counts),
        }
    }

    pub(super) fn render_list(&mut self, pane: Pane, cx: &mut Context<Self>) -> Body {
        let snapshot = self.data.snapshot.clone();
        let items = self.items();
        let today_start = end_of_today() + 1 - 24 * 60 * 60;
        let earlier = (pane == Pane::Downloads && self.query.trim().is_empty())
            .then(|| model::earlier_from(&items, &snapshot.downloads, today_start))
            .flatten();
        let header =
            |label: &'static str| ui::section_header(label, &snapshot.theme).into_any_element();
        let explainer = match pane {
            Pane::Archive => {
                "Tabs you close, and the ones jaal tidies away, wait here for 90 days."
            }
            Pane::Later => {
                "A tab you send to Later leaves the sidebar and comes back at the time you picked."
            }
            Pane::History => "Every page you opened, newest first.",
            _ => "",
        };
        if items.is_empty() {
            let (title, body) = match pane {
                _ if !self.query.trim().is_empty() => (
                    "Nothing matches",
                    "Try other words, or Ctrl+Enter to search the whole Library.",
                ),
                Pane::Downloads => (
                    "No downloads yet",
                    "Files you download show here, ready to drag into a page.",
                ),
                Pane::Later => ("Nothing in Later", explainer),
                Pane::Archive => ("The archive is empty", explainer),
                _ => ("Nothing here yet", explainer),
            };
            return Body::message(ui::EmptyState::new(
                pane.icon(),
                title,
                body,
                &snapshot.theme,
            ));
        }
        let mut blocks: Vec<AnyElement> = Vec::new();
        if !explainer.is_empty() && self.query.trim().is_empty() {
            blocks.push(
                div()
                    .px(px(space::S1))
                    .pb(px(space::S2))
                    .caption()
                    .text_color(snapshot.theme.ink_3)
                    .child(explainer)
                    .into_any_element(),
            );
        }
        let mut selected = None;
        for (index, item) in items.iter().enumerate() {
            if earlier.is_some() && index == 0 {
                blocks.push(header("Today"));
            }
            if earlier == Some(index) {
                blocks.push(header("Earlier"));
            }
            if index == self.selected {
                selected = Some(blocks.len());
            }
            blocks.extend(self.row(item, cx));
        }
        Body {
            blocks,
            gap: 0.,
            selected,
        }
    }

    /// One row of a list or of search results.
    fn row(&self, item: &Item, cx: &mut Context<Self>) -> Option<AnyElement> {
        match item {
            Item::Download(id) => {
                let download = self.download(*id)?.clone();
                Some(self.download_row(&download, cx))
            }
            Item::Task(id) => {
                let task = self.data.snapshot.library.task(*id)?.clone();
                Some(self.task_row(&task, cx))
            }
            Item::Page(url) => self.history_row(url, cx).or_else(|| {
                let (url, title) = self
                    .rewind_matches
                    .iter()
                    .find(|(found, _)| found == url)?
                    .clone();
                Some(self.page_row(&url, &title, "Rewind".into(), cx))
            }),
            Item::Stretch(key) => self.stretch_row(*key, cx),
        }
    }

    pub(super) fn render_search(&mut self, cx: &mut Context<Self>) -> Body {
        let snapshot = self.data.snapshot.clone();
        let urls: Vec<String> = self
            .rewind_matches
            .iter()
            .map(|(url, _)| url.clone())
            .collect();
        let groups = model::search(
            &snapshot.library,
            &snapshot.downloads,
            &snapshot.history,
            &urls,
            &self.query,
        );
        if groups.is_empty() {
            return Body::message(ui::EmptyState::new(
                icons::SEARCH,
                "Nothing matches",
                "Ctrl+Enter searches every page in the Library's History.",
                &snapshot.theme,
            ));
        }
        let selected = model::block_of(self.selected, groups.iter().map(|(_, items)| items.len()));
        let blocks = groups
            .into_iter()
            .map(|(group, items)| {
                let rows: Vec<AnyElement> =
                    items.iter().filter_map(|item| self.row(item, cx)).collect();
                div()
                    .flex()
                    .flex_col()
                    .child(self.section_head(group.icon(), group.label(), None, cx))
                    .children(rows)
                    .into_any_element()
            })
            .collect();
        Body {
            blocks,
            gap: space::S2,
            selected,
        }
    }
}

fn progress_bar(done: f32, theme: &Theme) -> Div {
    div()
        .h(px(BAR))
        .flex_none()
        .rounded(px(BAR / 2.))
        .bg(theme.fill)
        .child(
            div()
                .h_full()
                .w(gpui::relative(done))
                .rounded(px(BAR / 2.))
                .bg(theme.accent),
        )
}
