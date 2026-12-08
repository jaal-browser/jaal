//! The shell's side of Library › Rewind: what the page needs to know,
//! Restore into a new folder and its Undo, pausing and deleting.

use std::time::{Duration, Instant};

use gpui::{Context, Rgba};

use super::ToastAction;
use crate::library_view::rewind::{Info, Restore, SpaceInfo};
use crate::log;
use crate::shell::Shell;
use crate::sidebar::{Id, Node, Place, Saved, Spot};
use crate::theme::Theme;

/// A restored folder shows `accent_fill` this long, then fades over
/// FLASH_FADE.
const FLASH_HOLD: Duration = Duration::from_millis(600);
const FLASH_FADE: Duration = Duration::from_millis(1000);

impl Shell {
    pub(in crate::shell) fn rewind_info(&self) -> Info {
        let spaces = self
            .layout
            .spaces
            .iter()
            .map(|space| SpaceInfo {
                id: space.id,
                name: space.name.clone(),
                hue: space.look.accent_hue(),
                folders: space
                    .pinned
                    .iter()
                    .filter_map(|node| match node {
                        Node::Folder { title, .. } => Some(title.clone()),
                        Node::Item(_) => None,
                    })
                    .collect(),
            })
            .collect();
        Info {
            profile: self.settings_path.as_deref().and_then(std::path::Path::parent).map(Into::into),
            mock: self.engine.is_mock(),
            enabled: self.settings.rewind.enabled,
            paused: self.settings.rewind.paused,
            ai_on: self.settings.ai.enabled,
            spaces,
            active_space: self.layout.active_space,
        }
    }

    /// Puts the moment's tabs in a new folder at the top of its space's
    /// folders and opens only the one that was in front. Today is never
    /// touched.
    pub(crate) fn restore_rewind(&mut self, restore: Restore, cx: &mut Context<Self>) {
        let space = restore
            .space
            .filter(|id| self.layout.space(*id).is_some())
            .unwrap_or(self.layout.active_space);
        let (folder_id, _) = self.new_folder();
        let items: Vec<Saved> = restore
            .tabs
            .iter()
            .map(|(url, title)| Saved {
                id: self.layout.new_id(),
                url: url.clone(),
                title: title.clone(),
            })
            .collect();
        let front = items.get(restore.front).or(items.first()).cloned();
        let color = crate::library_view::rewind::nearest_folder(
            self.layout.space(space).map_or(250., |space| space.look.accent_hue()),
        );
        let first_folder = self.layout.space(space).and_then(|space| {
            let pinned = &space.pinned;
            pinned
                .iter()
                .find(|node| matches!(node, Node::Folder { .. }))
                .or(pinned.first())
                .map(Node::id)
        });
        let folder = Node::Folder {
            id: folder_id,
            title: restore.folder.clone(),
            open: true,
            children: items.into_iter().map(Node::Item).collect(),
            color,
        };
        let spot = first_folder.map_or(Spot::End, Spot::Before);
        self.layout.put_node(space, folder, spot);
        self.save_layout();
        self.close_library(false, cx);
        self.set_active_space(space, false, cx);
        if let Some(front) = front {
            self.open_place(Place::Pinned(front.id), &front.url, cx);
        }
        self.rewind.restored = Some((folder_id, Instant::now()));
        self.animate_rewind_flash(cx);
        log(&format!("ui: rewind restored {} tabs", restore.tabs.len()));
        self.show_toast(restore.toast, Some(("Undo", ToastAction::UndoRestore(folder_id))), cx);
    }

    /// Undo: closes the folder's open tabs and removes it.
    pub(in crate::shell) fn undo_rewind_restore(&mut self, folder: Id, cx: &mut Context<Self>) {
        let items = self.layout.descendants(folder);
        let closing: Vec<_> = items
            .iter()
            .filter_map(|id| self.tab_for(Place::Pinned(*id)))
            .collect();
        if !closing.is_empty() && closing.len() == self.strip.len() {
            let _ = self.engine.open_tab(self.engine_window, "about:blank", true);
        }
        for tab in closing {
            self.places.remove(&tab);
            let _ = self.engine.close_tab_without_history(tab);
        }
        self.layout.take_node(folder);
        self.rewind.restored = None;
        self.save_layout();
        self.schedule_tab_strip_sync(cx);
        cx.notify();
    }

    /// A folder's fill: `accent_fill` while rows are held over it, and
    /// while it is fresh from Restore, fading.
    pub(in crate::shell) fn folder_fill(&self, folder: Id, into: bool, theme: &Theme) -> Option<Rgba> {
        let fill = theme.accent_fill;
        if into {
            return Some(fill);
        }
        let (id, at) = self.rewind.restored?;
        let elapsed = at.elapsed();
        if id != folder || elapsed >= FLASH_HOLD + FLASH_FADE {
            return None;
        }
        let fade = elapsed.saturating_sub(FLASH_HOLD).as_secs_f32() / FLASH_FADE.as_secs_f32();
        Some(Rgba {
            a: fill.a * (1. - crate::motion::ease_out(fade.min(1.))),
            ..fill
        })
    }

    fn animate_rewind_flash(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let started = Instant::now();
            while started.elapsed() < FLASH_HOLD + FLASH_FADE {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    pub(crate) fn set_rewind_paused(&mut self, paused: bool, cx: &mut Context<Self>) {
        self.change_rewind(|policy| policy.paused = paused, cx);
    }

    pub(crate) fn set_rewind_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.change_rewind(
            |policy| {
                policy.enabled = enabled;
                policy.paused = false;
            },
            cx,
        );
    }

    fn change_rewind(
        &mut self,
        change: impl FnOnce(&mut crate::rewind::RecordingPolicy),
        cx: &mut Context<Self>,
    ) {
        let mut settings = self.settings.clone();
        change(&mut settings.rewind);
        if let Err(error) = self.save_settings(settings) {
            log(&format!("ui: could not save Rewind's setting: {error}"));
        }
        self.push_library(cx);
        cx.notify();
    }

    /// Rewind's settings: what it records, the sites it skips.
    pub(crate) fn open_rewind_settings(&mut self, cx: &mut Context<Self>) {
        self.open_settings(crate::settings::Section::Ai, "Rewind".into(), cx);
    }

    /// The page hid the span; the store deletes it when the toast goes,
    /// unless Undo brings it back.
    pub(crate) fn delete_rewind_span(
        &mut self,
        start: i64,
        end: i64,
        what: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.show_toast(
            format!("Deleted this {what} from Rewind"),
            Some(("Undo", ToastAction::UndoRewindDelete(start, end))),
            cx,
        );
    }

    pub(in crate::shell) fn undo_rewind_delete(&mut self, start: i64, end: i64, cx: &mut Context<Self>) {
        let Some(library) = &self.library_view else {
            return;
        };
        let library = library.entity.clone();
        cx.defer(move |cx| {
            library.update(cx, |view, cx| view.rewind_undelete(start, end, cx));
        });
    }

    /// The toast for a delete went without Undo: delete it from the store.
    pub(in crate::shell) fn commit_rewind_delete(&self, start: i64, end: i64, cx: &mut Context<Self>) {
        let Some(profile) = self.rewind_info().profile.filter(|_| !self.engine.is_mock()) else {
            return;
        };
        cx.background_executor()
            .spawn(async move {
                let deleted = crate::rewind::Store::open(&profile).and_then(|store| {
                    Ok(store.delete(crate::rewind::Delete::TimeRange { start, end })?)
                });
                match deleted {
                    Ok(count) => log(&format!("ui: rewind deleted {count} visits")),
                    Err(error) => log(&format!("ui: rewind could not delete: {error}")),
                }
            })
            .detach();
    }
}
