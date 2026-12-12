//! The shell's side of Rewind's page and its Settings section: turning
//! recording on, off and paused, Restore, asking about what it recorded,
//! the small model's names for stretches, and deleting with Undo.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use gpui::{AppContext, Context};
use serde_json::{Value, json};

use super::super::{Shell, TabClose};
use super::ToastAction;
use super::toast::TOAST_FOR;
use crate::library_view::{Restore, RewindChange, RewindData, megabytes};
use crate::log;
use crate::rewind::{Delete, RecordingPolicy, Store};
use crate::settings::{Control, Setting, Settings};
use crate::sidebar::{Id, Node, Place, Saved, Spot};

/// What the Library's Rewind page keeps in the shell, so it outlives the
/// Library's window.
#[derive(Default)]
pub(in crate::shell) struct RewindPage {
    /// The small model's name and recap line for a stretch, by its first
    /// visit.
    names: Rc<HashMap<i64, (String, String)>>,
    asked: HashSet<i64>,
    /// Deletes waiting out their toasts. Undo keeps the latest.
    deleting: Vec<(i64, i64, Instant)>,
}

/// Stretches named per request: their names and lines fit the sidecar's
/// 1,200-byte reply.
const NAMED_AT_ONCE: usize = 6;

/// Deletes not yet run, saved so a quit before the toast goes still runs
/// them on the next start.
fn pending_file(profile: &Path) -> PathBuf {
    profile.join("jaal-rewind").join("pending-deletes.json")
}

fn run_delete(profile: &Path, start: i64, end: i64) -> Result<usize, String> {
    if !profile.join("jaal-rewind").join("rewind.sqlite").is_file() {
        return Ok(0);
    }
    Store::open(profile)
        .and_then(|store| Ok(store.delete(Delete::TimeRange { start, end })?))
        .map_err(|error| error.to_string())
}

fn now_ms() -> i64 {
    crate::library::now() * 1_000
}

fn apply(policy: &mut RecordingPolicy, change: RewindChange) {
    match change {
        RewindChange::On => {
            if !policy.enabled {
                policy.enabled_at = Some(now_ms());
            }
            policy.enabled = true;
            policy.paused = false;
            policy.paused_since = None;
        }
        RewindChange::Off => {
            policy.enabled = false;
            policy.paused = false;
            policy.paused_since = None;
        }
        RewindChange::Resume => {
            policy.paused = false;
            policy.paused_since = None;
        }
        RewindChange::Pause => {
            policy.paused = true;
            policy.paused_since = Some(now_ms());
        }
    }
}

/// The store's files on disk, in bytes.
fn store_size(profile: &Path) -> Option<u64> {
    let folder = profile.join("jaal-rewind");
    let size = ["rewind.sqlite", "rewind.sqlite-wal"]
        .iter()
        .filter_map(|name| std::fs::metadata(folder.join(name)).ok())
        .map(|file| file.len())
        .sum::<u64>();
    (size > 0).then_some(size)
}

/// Sites typed as a list: hosts, with any address around them dropped.
fn sites(text: &str) -> HashSet<String> {
    text.split([',', ' ', '\n'])
        .filter_map(|word| {
            let word = word.trim().to_ascii_lowercase();
            let host = word
                .split_once("://")
                .map_or(word.as_str(), |(_, rest)| rest);
            let host = host.split(['/', '?', '#']).next().unwrap_or(host);
            let host = host
                .strip_prefix("www.")
                .unwrap_or(host)
                .trim_end_matches('.');
            (host.contains('.') || host == "localhost").then(|| host.to_string())
        })
        .collect()
}

impl Shell {
    fn rewind_profile(&self) -> Option<PathBuf> {
        self.settings_path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    }

    pub(in crate::shell) fn rewind_data(&self) -> RewindData {
        let ai = &self.settings.ai;
        RewindData {
            policy: self.settings.rewind.clone(),
            profile: self.rewind_profile(),
            names: self.rewind.page.names.clone(),
            ai: ai.enabled && ai.rewind_ask,
            ask: ai.threads_on() && ai.rewind_ask && self.settings.rewind.index_text,
            hues: self
                .layout
                .spaces
                .iter()
                .map(|space| (space.id, space.look.accent_hue()))
                .collect(),
            deleting: self
                .rewind
                .page
                .deleting
                .iter()
                .map(|(start, end, _)| (*start, *end))
                .collect(),
        }
    }

    /// The Library's switch, Pause and Resume.
    pub fn set_rewind(&mut self, change: RewindChange, cx: &mut Context<Self>) {
        let mut settings = self.settings.clone();
        apply(&mut settings.rewind, change);
        match self.save_settings(settings) {
            Ok(()) => log(&format!("ui: rewind {change:?}")),
            Err(error) => log(&format!("ui: could not change Rewind: {error}")),
        }
        self.push_library(cx);
        self.refresh_settings(cx);
        cx.notify();
    }

    /// Settings › Rewind's rows.
    pub(in crate::shell) fn rewind_control(&self, id: Setting) -> Control {
        let policy = &self.settings.rewind;
        let on = |on| Control::Switch { on, editable: true };
        match id {
            Setting::RewindRecord => on(policy.enabled),
            Setting::RewindText => on(policy.index_text),
            Setting::RewindCaptures => on(policy.save_capture),
            Setting::Rewind => on(self.settings.ai.rewind_ask),
            Setting::RewindSkipped => {
                let mut sites: Vec<&str> =
                    policy.skipped_sites.iter().map(String::as_str).collect();
                sites.sort_unstable();
                Control::Text {
                    value: sites.join(", "),
                    placeholder: "No sites are skipped",
                    editable: true,
                }
            }
            Setting::RewindStorage => {
                let size = self
                    .rewind_profile()
                    .filter(|_| self.rewind.page.deleting.is_empty())
                    .and_then(|profile| store_size(&profile));
                Control::Button {
                    label: "Delete everything",
                    value: size.map_or_else(
                        || "Nothing recorded".into(),
                        |size| format!("{} on this computer", megabytes(size)),
                    ),
                    enabled: size.is_some(),
                }
            }
            _ => Control::Status(String::new()),
        }
    }

    /// A Settings › Rewind row changed.
    pub(in crate::shell) fn change_rewind_setting(
        &mut self,
        id: Setting,
        value: &str,
        mut settings: Settings,
    ) -> Result<(), String> {
        let on = value == "true";
        match id {
            Setting::RewindRecord => apply(
                &mut settings.rewind,
                if on {
                    RewindChange::On
                } else {
                    RewindChange::Off
                },
            ),
            Setting::RewindText => settings.rewind.index_text = on,
            Setting::RewindCaptures => settings.rewind.save_capture = on,
            _ => settings.rewind.skipped_sites = sites(value),
        }
        self.save_settings(settings)
    }

    /// Hides `start..end` from Rewind now and deletes it when the toast
    /// that offers Undo goes.
    pub fn delete_rewind(&mut self, start: i64, end: i64, what: String, cx: &mut Context<Self>) {
        let at = Instant::now();
        self.rewind.page.deleting.push((start, end, at));
        self.save_pending_deletes();
        log(&format!("ui: rewind deleting {what}"));
        self.show_toast(
            format!("Deleted {what}"),
            Some(("Undo", ToastAction::KeepRewind)),
            cx,
        );
        self.push_library(cx);
        self.refresh_settings(cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST_FOR).await;
            let _ = this.update(cx, |shell, cx| shell.finish_rewind_delete(at, cx));
        })
        .detach();
    }

    pub(in crate::shell) fn keep_rewind(&mut self, cx: &mut Context<Self>) {
        self.rewind.page.deleting.pop();
        self.save_pending_deletes();
        self.push_library(cx);
        self.refresh_settings(cx);
    }

    fn finish_rewind_delete(&mut self, at: Instant, cx: &mut Context<Self>) {
        let deleting = &mut self.rewind.page.deleting;
        let Some(index) = deleting.iter().position(|(_, _, when)| *when == at) else {
            return;
        };
        let (start, end, _) = deleting.remove(index);
        let Some(profile) = self.rewind_profile() else {
            return;
        };
        let delete = cx.background_spawn(async move { run_delete(&profile, start, end) });
        cx.spawn(async move |this, cx| {
            let deleted = delete.await;
            let _ = this.update(cx, |shell, cx| {
                match deleted {
                    Ok(count) => log(&format!("ui: rewind deleted {count} visits")),
                    Err(error) => log(&format!("ui: could not delete from Rewind: {error}")),
                }
                // The store reuses a deleted visit's ID, and names are kept
                // by their stretch's first visit.
                shell.rewind.page.names = Rc::default();
                shell.rewind.page.asked.clear();
                shell.save_pending_deletes();
                shell.push_library(cx);
                shell.refresh_settings(cx);
            });
        })
        .detach();
    }

    fn save_pending_deletes(&self) {
        let Some(profile) = self.rewind_profile() else {
            return;
        };
        let file = pending_file(&profile);
        let ranges: Vec<(i64, i64)> = self
            .rewind
            .page
            .deleting
            .iter()
            .map(|(start, end, _)| (*start, *end))
            .collect();
        let saved = if ranges.is_empty() {
            std::fs::remove_file(&file).or_else(|error| match error.kind() {
                std::io::ErrorKind::NotFound => Ok(()),
                _ => Err(error),
            })
        } else {
            std::fs::create_dir_all(profile.join("jaal-rewind"))
                .and_then(|()| std::fs::write(&file, json!(ranges).to_string()))
        };
        if let Err(error) = saved {
            log(&format!(
                "ui: could not save Rewind's pending deletes: {error}"
            ));
        }
    }

    /// Runs the deletes a quit left before their toasts went.
    pub(in crate::shell) fn run_leftover_rewind_deletes(&self, cx: &mut Context<Self>) {
        let Some(profile) = self.rewind_profile() else {
            return;
        };
        cx.background_spawn(async move {
            let file = pending_file(&profile);
            let Ok(text) = std::fs::read_to_string(&file) else {
                return;
            };
            let ranges: Vec<(i64, i64)> = serde_json::from_str(&text).unwrap_or_default();
            for (start, end) in ranges {
                if let Err(error) = run_delete(&profile, start, end) {
                    log(&format!("ui: could not delete from Rewind: {error}"));
                    return;
                }
            }
            let _ = std::fs::remove_file(&file);
            log("ui: rewind ran the deletes left from last time");
        })
        .detach();
    }

    /// Settings › Rewind's Delete everything.
    pub(in crate::shell) fn run_rewind_setting(&mut self, cx: &mut Context<Self>) {
        self.delete_rewind(0, i64::MAX, "everything Rewind recorded".into(), cx);
    }

    /// Restore: the moment's tabs in a new folder at the top of the space's
    /// folders. The tab that was in front opens; the rest wait as pinned
    /// pages until opened. Today isn't touched.
    pub fn restore_rewind(&mut self, restore: Restore, cx: &mut Context<Self>) {
        let Some((front_url, _)) = restore.tabs.get(restore.front).cloned() else {
            return;
        };
        let space = restore
            .space
            .filter(|space| self.layout.space(*space).is_some())
            .unwrap_or(self.layout.active_space);
        let (folder, mut node) = self.new_folder();
        let taken: Vec<String> = self.layout.space(space).map_or_else(Vec::new, |space| {
            space
                .pinned
                .iter()
                .filter_map(|node| match node {
                    Node::Folder { title, .. } => Some(title.clone()),
                    Node::Item(_) => None,
                })
                .collect()
        });
        let name = (1..)
            .map(|n| match n {
                1 => restore.name.clone(),
                n => format!("{} {n}", restore.name),
            })
            .find(|name| !taken.contains(name))
            .unwrap_or_default();
        let mut front = None;
        if let Node::Folder {
            title, children, ..
        } = &mut node
        {
            *title = name;
            for (index, (url, page)) in restore.tabs.iter().enumerate() {
                let id = self.layout.new_id();
                if index == restore.front {
                    front = Some(id);
                }
                children.push(Node::Item(Saved {
                    id,
                    url: url.clone(),
                    title: page.clone(),
                }));
            }
        }
        let first_folder = self.layout.space(space).and_then(|space| {
            space
                .pinned
                .iter()
                .find(|node| matches!(node, Node::Folder { .. }))
                .map(Node::id)
        });
        self.layout
            .put_node(space, node, first_folder.map_or(Spot::End, Spot::Before));
        self.save_layout();
        self.close_library(false, cx);
        self.set_active_space(space, false, cx);
        if let Some(front) = front {
            self.open_place(Place::Pinned(front), &front_url, cx);
        }
        let count = restore.tabs.len();
        log(&format!("ui: rewind restored {count} tabs"));
        self.show_toast(
            format!(
                "Restored {count} {} from {}",
                if count == 1 { "tab" } else { "tabs" },
                restore.from
            ),
            Some(("Undo", ToastAction::UndoRestore(folder))),
            cx,
        );
        self.schedule_tab_strip_sync(cx);
        cx.notify();
    }

    /// Undo for Restore: the folder goes, and its open tabs unload.
    pub(in crate::shell) fn undo_rewind_restore(&mut self, folder: Id, cx: &mut Context<Self>) {
        let children = match self.layout.node_mut(folder) {
            Some(Node::Folder { children, .. }) => children.clone(),
            _ => return,
        };
        for child in &children {
            if let Some(tab) = self.tab_for(Place::Pinned(child.id())) {
                self.request_tab_close(tab, TabClose::Unload);
            }
        }
        self.layout.take_node(folder);
        self.save_layout();
        self.schedule_tab_strip_sync(cx);
        cx.notify();
    }

    /// Ctrl+Enter in Rewind's search: a thread that searches Rewind.
    pub fn ask_rewind(&mut self, question: String, cx: &mut Context<Self>) {
        self.close_library(false, cx);
        let context = crate::command_bar::ask::AskContext {
            tabs: Vec::new(),
            pages: Vec::new(),
            pick: None,
        };
        self.ask(question, context, cx);
    }

    /// Asks the small model to name the stretches it hasn't named, each
    /// given as `{id, pages: [{title, site}]}`.
    pub fn name_rewind_stretches(&mut self, stretches: Vec<Value>, cx: &mut Context<Self>) {
        if !(self.settings.ai.enabled && self.settings.ai.rewind_ask) {
            return;
        }
        let stretches: Vec<Value> = stretches
            .into_iter()
            .filter(|stretch| {
                stretch["id"]
                    .as_i64()
                    .is_some_and(|id| self.rewind.page.asked.insert(id))
            })
            .take(NAMED_AT_ONCE)
            .collect();
        if stretches.is_empty() {
            return;
        }
        let sent: Vec<i64> = stretches
            .iter()
            .filter_map(|stretch| stretch["id"].as_i64())
            .collect();
        let reply = self
            .ai
            .send(self.cleanup_request("recap", json!({ "stretches": stretches })));
        cx.spawn(async move |this, cx| {
            let reply = reply.await.ok().and_then(Result::ok);
            let _ = this.update(cx, |shell, cx| {
                let Some(named) = reply.as_ref().and_then(|reply| reply["names"].as_array()) else {
                    // Asked again on the next read: the sidecar may have
                    // been busy with a thread's reply.
                    for id in &sent {
                        shell.rewind.page.asked.remove(id);
                    }
                    log("ui: rewind kept its own stretch names");
                    return;
                };
                let mut names = (*shell.rewind.page.names).clone();
                for item in named {
                    if let (Some(id), Some(name), Some(line)) =
                        (item[0].as_i64(), item[1].as_str(), item[2].as_str())
                    {
                        names.insert(id, (name.trim().into(), line.trim().into()));
                    }
                }
                shell.rewind.page.names = Rc::new(names);
                shell.push_library(cx);
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_rewind_on_stamps_the_time_once_and_pause_clears_on_resume() {
        let mut policy = RecordingPolicy::default();
        apply(&mut policy, RewindChange::On);
        let since = policy.enabled_at;
        assert!(policy.enabled && since.is_some());
        apply(&mut policy, RewindChange::Pause);
        assert!(policy.paused && policy.paused_since.is_some());
        apply(&mut policy, RewindChange::Resume);
        assert!(policy.enabled && !policy.paused && policy.paused_since.is_none());
        apply(&mut policy, RewindChange::On);
        assert_eq!(policy.enabled_at, since);
        apply(&mut policy, RewindChange::Off);
        assert!(!policy.enabled);
    }

    #[test]
    fn skipped_sites_read_as_hosts() {
        let mut expected: Vec<String> = sites("https://www.Chase.com/login, mail.google.com bad")
            .into_iter()
            .collect();
        expected.sort();
        assert_eq!(expected, ["chase.com", "mail.google.com"]);
        assert_eq!(megabytes(412_300_000), "412 MB");
    }
}
