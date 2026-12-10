//! The shell's side of the Library peek: the list of downloads it shows,
//! opening and closing it from the Library button, Ctrl+Shift+L and new
//! downloads, and what its rows ask for.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{AppContext, Context, Window};
use jaal_engine::{Download, DownloadAction};

use super::Shell;
use super::window_layout::SidebarReveal;
use crate::file_drag;
use crate::library;
use crate::library_peek::{self, LibraryPeek, Pane, PeekAction, PeekData, RewindToday};
use crate::log;
use crate::overlay::Hosted;
use crate::rewind::Store;

/// A click on the Library button that also took focus from the peek
/// closes it first; within this long, the click doesn't open it again.
const REOPEN_AFTER: Duration = Duration::from_millis(300);
const DAY_SECS: i64 = 24 * 60 * 60;

#[derive(Default)]
pub(super) struct PeekHost {
    pub view: Option<Hosted<LibraryPeek>>,
    closed_at: Option<Instant>,
}

impl Shell {
    /// Reads the list again from the engine.
    pub(crate) fn refresh_downloads(&mut self, cx: &mut Context<Self>) {
        match self.engine.downloads(self.engine_window) {
            Ok(list) => {
                // The log says when a download's state changes, not each
                // step of its progress.
                let states = |list: &[Download]| {
                    list.iter()
                        .map(|download| format!("{} {:?}", download.name, download.state))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                if states(&list) != states(&self.downloads) {
                    log(&format!("ui: downloads: {}", states(&list)));
                }
                self.downloads = list;
                self.push_library(cx);
                cx.notify();
            }
            Err(error) => log(&format!("ui: could not list downloads: {error}")),
        }
    }

    /// A download started in this window: show it in the peek, as Chrome
    /// opens its bubble, bringing a hidden sidebar out under it. The
    /// keyboard stays in the page, where the user may be typing.
    pub(super) fn on_download_started(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_downloads(cx);
        log("ui: download started");
        self.open_peek(Pane::Downloads, false, window, cx);
        self.slide_sidebar_out(SidebarReveal::Downloads, cx);
    }

    pub(super) fn act_on_download(
        &mut self,
        id: u32,
        action: DownloadAction,
        cx: &mut Context<Self>,
    ) {
        log(&format!("ui: download {id} {action:?}"));
        if let Err(error) = self.engine.act_on_download(self.engine_window, id, action) {
            log(&format!("ui: could not {action:?} download {id}: {error}"));
        }
        // The engine's change event brings the new state; this is sooner.
        self.refresh_downloads(cx);
    }

    pub(super) fn peek_open(&self) -> bool {
        self.peek.view.is_some()
    }

    /// The inline peek and its height, for the shared overlay and the mock.
    pub(super) fn inline_peek(&self, cx: &gpui::App) -> Option<(gpui::Entity<LibraryPeek>, i32)> {
        let view = self
            .peek
            .view
            .as_ref()
            .filter(|view| view.child.is_none())?;
        Some((view.entity.clone(), view.entity.read(cx).height()))
    }

    /// The command bar's Downloads command.
    pub(super) fn show_downloads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_peek(Pane::Downloads, true, window, cx);
    }

    /// The sidebar's window lost the keyboard. A peek in its own window
    /// closes when that window does, which the sidebar's loses as the peek
    /// takes it; one drawn in the sidebar's window closes here.
    pub(super) fn close_inline_peek(&mut self, cx: &mut Context<Self>) {
        if self.inline_peek(cx).is_some() {
            self.close_peek(false, cx);
        }
    }

    /// The Library button and Ctrl+Shift+L.
    pub(super) fn toggle_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.peek.view.is_some() {
            self.close_peek(true, cx);
        } else if self
            .peek
            .closed_at
            .is_none_or(|closed| closed.elapsed() > REOPEN_AFTER)
        {
            self.open_peek(Pane::Recent, true, window, cx);
        }
    }

    /// Opens the peek at `pane`, or shows `pane` in the open one.
    /// `take_focus` puts the keyboard in its search field.
    pub(super) fn open_peek(
        &mut self,
        pane: Pane,
        take_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(peek) = &self.peek.view {
            match peek.child {
                Some((handle, _)) => cx.defer(move |cx| {
                    let _ = handle.update(cx, |peek, window, cx| {
                        peek.show(pane, take_focus, window, cx);
                    });
                }),
                None => peek
                    .entity
                    .update(cx, |peek, cx| peek.show(pane, take_focus, window, cx)),
            }
            return;
        }
        if self.native_modal {
            return;
        }
        self.close_command_bar(false, cx);
        self.close_menu(cx);
        self.close_space_editor(cx);
        // History lists Chrome's history from the composer's catalog; read
        // it again so today's visits are there.
        let _ = self.engine.refresh_composer(self.engine_window);
        let height = library_peek::height(f32::from(window.viewport_size().height) as i32);
        let data = self.peek_data();
        let shell = cx.entity().downgrade();
        let opened = if self.shared_overlay || self.engine.is_mock() {
            let peek = cx.new(|cx| LibraryPeek::new(shell, data, pane, true, height, window, cx));
            if take_focus {
                crate::activate(window);
            }
            Some(Hosted::inline(peek))
        } else {
            let options = || library_peek::view_options(self.layout.sidebar_right, height);
            LibraryPeek::open(shell, data, pane, take_focus, options(), cx).and_then(
                |(handle, view)| {
                    self.engine
                        .attach_view(self.engine_window, view, options())
                        .map_err(|error| {
                            log(&format!("ui: could not attach the library peek: {error}"))
                        })
                        .ok()?;
                    Hosted::attached(handle, view, cx)
                },
            )
        };
        match opened {
            Some(peek) => {
                log(&format!("ui: library peek opened ({pane:?})"));
                self.peek.view = Some(peek);
            }
            None => log("ui: could not open the library peek"),
        }
        cx.notify();
    }

    /// Closes the peek. `refocus_page` hands the keyboard back to the page.
    pub(super) fn close_peek(&mut self, refocus_page: bool, cx: &mut Context<Self>) {
        let Some(peek) = self.peek.view.take() else {
            return;
        };
        log("ui: library peek closed");
        self.peek.closed_at = Some(Instant::now());
        peek.close(self.engine, self.engine_window, cx);
        if self.sidebar_out {
            self.hide_sidebar_soon(cx);
        }
        if refocus_page {
            self.refocus_page(cx);
        }
        cx.notify();
    }

    /// Sends the peek the Library and downloads as they are now.
    pub(super) fn push_peek(&mut self, cx: &mut Context<Self>) {
        let Some(peek) = &self.peek.view else {
            return;
        };
        let snapshot = self.snapshot();
        let peek = peek.entity.clone();
        // The peek may be the view asking; update it after.
        cx.defer(move |cx| peek.update(cx, |peek, cx| peek.set_snapshot(snapshot, cx)));
    }

    fn peek_data(&self) -> PeekData {
        PeekData {
            snapshot: self.snapshot(),
            rewind: self.rewind_today(),
            downloads_dir: file_drag::downloads_dir(),
        }
    }

    /// Today's stretches from the Rewind store, when Rewind is on.
    fn rewind_today(&self) -> RewindToday {
        let policy = &self.settings.rewind;
        if !policy.enabled {
            return RewindToday::Off;
        }
        let offset = library::local_offset();
        let midnight = (library::now() + offset).div_euclid(DAY_SECS) * DAY_SECS - offset;
        let day_start = midnight * 1_000;
        let store = self
            .settings_path
            .as_deref()
            .and_then(Path::parent)
            .and_then(|profile| {
                Store::open_read(profile)
                    .map_err(|error| log(&format!("ui: library peek: rewind store: {error}")))
                    .ok()
                    .flatten()
            });
        let stretches = store
            .as_ref()
            .and_then(|store| {
                store
                    .day(day_start, day_start + DAY_SECS * 1_000)
                    .map_err(|error| log(&format!("ui: library peek: rewind day: {error}")))
                    .ok()
            })
            .map(|day| library_peek::stretches(&day.visits))
            .unwrap_or_default();
        RewindToday::On {
            day_start,
            stretches: Rc::new(stretches),
            paused: policy.paused,
            store: store.map(Rc::new),
            policy: Rc::new(policy.clone()),
        }
    }

    /// A finished download's file on disk.
    fn download_file(&self, id: u32) -> Option<(PathBuf, String)> {
        let download = self.downloads.iter().find(|download| download.id == id)?;
        let path = file_drag::file_path(download, file_drag::downloads_dir().as_deref())?;
        Some((path, download.name.clone()))
    }

    /// What a row of the peek asks for.
    pub fn peek_action(&mut self, action: PeekAction, cx: &mut Context<Self>) {
        match action {
            PeekAction::OpenTask(id) => {
                self.close_peek(false, cx);
                self.open_task(id, cx);
            }
            PeekAction::OpenPage(url) => {
                self.close_peek(false, cx);
                self.open_history_page(&url, cx);
            }
            PeekAction::Download(id, action) => {
                if action == DownloadAction::Open {
                    self.close_peek(false, cx);
                }
                self.act_on_download(id, action, cx);
            }
            PeekAction::DragFile(id) => self.drag_file(id, cx),
            PeekAction::CopyFile(id) => self.copy_file(id, cx),
            PeekAction::Expand(section, query) => {
                log(&format!("ui: library peek expanded ({section:?})"));
                self.close_peek(false, cx);
                if query.trim().is_empty() {
                    self.open_library(section, cx);
                } else {
                    self.open_library_query(section, query, cx);
                }
            }
            PeekAction::TurnOnRewind => self.turn_on_rewind(cx),
            PeekAction::Close => self.close_peek(true, cx),
            PeekAction::Dismiss => self.close_peek(false, cx),
        }
    }

    /// Drags a file out as the file itself. The peek closes first, so the
    /// page under it takes the drop, and the drag runs after this update:
    /// Windows runs its own message loop until the drop.
    fn drag_file(&mut self, id: u32, cx: &mut Context<Self>) {
        let Some((path, _)) = self.download_file(id) else {
            log(&format!(
                "ui: library peek: no file to drag for download {id}"
            ));
            return;
        };
        log(&format!("ui: library peek drag {id}"));
        self.close_peek(false, cx);
        cx.spawn(async move |_, _| match file_drag::drag(&path) {
            Ok(dropped) => log(&format!("ui: file drag ended (dropped: {dropped})")),
            Err(error) => log(&format!("ui: file drag: {error}")),
        })
        .detach();
    }

    fn copy_file(&mut self, id: u32, cx: &mut Context<Self>) {
        let Some((path, name)) = self.download_file(id) else {
            return;
        };
        let text = match file_drag::copy(&path) {
            Ok(()) => {
                log(&format!("ui: copied download {id} as a file"));
                format!("Copied {name}. Paste it into a page or a folder.")
            }
            Err(error) => {
                log(&format!("ui: could not copy download {id}: {error}"));
                format!("Couldn't copy {name}.")
            }
        };
        self.show_toast(text, None, cx);
    }

    fn turn_on_rewind(&mut self, cx: &mut Context<Self>) {
        let mut settings = self.settings.clone();
        let policy = &mut settings.rewind;
        if !policy.enabled {
            policy.enabled_at = Some(library::now() * 1_000);
        }
        policy.enabled = true;
        policy.paused = false;
        policy.paused_since = None;
        if let Err(error) = self.save_settings(settings) {
            self.show_toast(error, None, cx);
            return;
        }
        log("ui: rewind turned on from the library peek");
        let rewind = self.rewind_today();
        if let Some(peek) = &self.peek.view {
            let peek = peek.entity.clone();
            cx.defer(move |cx| peek.update(cx, |peek, cx| peek.set_rewind(rewind, cx)));
        }
    }
}
