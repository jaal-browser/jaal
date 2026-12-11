mod apply;
#[path = "menu.rs"]
mod cleanup_menu;
mod digest;
mod line;
mod list;
mod panel;
mod rule_ui;
mod rules;
mod tidy;
mod working;

#[cfg(test)]
mod tests;

use rules::{match_rule, rule_move, space_name_move, valid_folder};
use std::{
    cell::Cell,
    collections::HashSet,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use gpui::{
    AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, ScrollHandle, Stateful, div,
    point, prelude::*, px, svg,
};
use jaal_engine::{BrowserLease, Tab};
use serde::Deserialize;
use serde_json::json;

use super::{
    Shell,
    cleanup_rules::{self, Preferences, Rule, Schedule},
};
use crate::{
    icons, log, menu,
    sidebar::{FolderColor, Id, Layout, Node, Place, Spot},
    text_input::TextInput,
    theme::{TypeScale, sidebar_panel as ui},
};

#[derive(Clone)]
struct Candidate {
    tab: Tab,
    title: String,
    origin: String,
    host: String,
    url: String,
}

#[derive(Clone)]
struct Move {
    candidate: Candidate,
    destination: Id,
    reason: String,
    ask_first: bool,
    folder: Option<Folder>,
    /// Closes the tab into the Library instead of moving it.
    archive: bool,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
enum Folder {
    Existing(Id),
    New(String),
}

#[derive(Deserialize)]
struct Suggestion {
    tab: usize,
    space: Id,
    reason: String,
    folder: Option<Folder>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Suggestions {
    moves: Vec<serde_json::Value>,
    related: Vec<(usize, usize)>,
}

#[derive(Clone, Copy)]
enum Working {
    /// Sorting this space's Today.
    Tabs(Id),
    /// The model reading a rule's words.
    Rule,
}

enum Panel {
    Menu,
    Schedule,
    Rules,
    /// The rule's words, what it is for (a space or folder's "What goes
    /// here") and the space picked for it.
    Edit(Entity<TextInput>, Option<(Id, Option<Id>)>, Option<Id>),
    /// A rule to save, and the index of the rule it replaces.
    Confirm(Rule, Option<usize>),
    Loading(Working),
    /// What the last run moved, open under Today's line.
    Details,
    /// Moves waiting for the user's go, and the tabs they unticked.
    Preview {
        source: Id,
        moves: Vec<Move>,
        skip: HashSet<Tab>,
    },
}

pub(super) struct Cleanup {
    prefs: Preferences,
    path: Option<PathBuf>,
    panel: Option<Panel>,
    undo: Option<Undo>,
    /// The user started this run, rather than the schedule.
    manual: bool,
    /// Today's line shows what the last run did.
    receipt: bool,
    /// Counts what the line shows, so a timer for older news does nothing.
    receipt_run: u64,
    /// Counts what the model was asked, so a late answer to an older
    /// question does nothing.
    run: u64,
    /// The broom keeps sweeping a moment after a quick run, in this space.
    sweeping: Option<Id>,
    /// Tabs on their way out of Today.
    flight: Vec<working::Glider>,
    /// The list is opening, and the sidebar scrolls to show it.
    reveal: Rc<Cell<bool>>,
    recent: Vec<ManualMove>,
    learned: Option<(Rule, Vec<String>)>,
    digests: std::collections::HashMap<String, String>,
    digest_lease: Option<BrowserLease>,
    internal_leases: std::collections::VecDeque<BrowserLease>,
    related: std::collections::HashMap<String, Vec<Candidate>>,
    /// Why a run or a rule stopped.
    status: Option<String>,
    /// The model didn't answer this run, so the moves came from rules and
    /// the default cleanup.
    ai_failed: bool,
    above_threshold: std::collections::HashSet<Id>,
    clock: bool,
    menu_focus: FocusHandle,
    list_scroll: ScrollHandle,
}

impl Cleanup {
    pub(super) fn new(profile: Option<&Path>, private: bool, cx: &mut Context<Shell>) -> Self {
        let (prefs, path) = cleanup_rules::load(profile);
        Self {
            prefs,
            path: if private { None } else { path },
            panel: None,
            undo: None,
            manual: false,
            receipt: false,
            receipt_run: 0,
            run: 0,
            sweeping: None,
            flight: Vec::new(),
            reveal: Rc::default(),
            recent: Vec::new(),
            learned: None,
            digests: std::collections::HashMap::new(),
            digest_lease: None,
            internal_leases: std::collections::VecDeque::new(),
            related: std::collections::HashMap::new(),
            status: None,
            ai_failed: false,
            above_threshold: std::collections::HashSet::new(),
            clock: false,
            menu_focus: cx.focus_handle().tab_stop(true),
            list_scroll: ScrollHandle::new(),
        }
    }

    fn save(&self) {
        if let Some(path) = &self.path
            && let Err(error) =
                std::fs::write(path, serde_json::to_vec(&self.prefs).unwrap_or_default())
        {
            log(&format!("ui: could not save cleanup rules: {error}"));
        }
    }
}

struct ManualMove {
    tab: Tab,
    host: String,
    space: Id,
    folder: Option<Id>,
    title: String,
}

struct Undo {
    source: Id,
    moves: Vec<Move>,
    applied: Vec<(Tab, Place)>,
    folders: Vec<Id>,
    next_id: std::ops::Range<Id>,
    archived: Vec<Archived>,
}

/// An archived page to open again, with its Library entry.
struct Archived {
    tab: Tab,
    url: String,
    task: Option<Id>,
}

fn cleanup_space(layout: &Layout, id: Id) -> bool {
    layout.space(id).is_some() && layout.agent_space != Some(id)
}

fn domain_only(host: &str, private: bool, skip_sites: &[&str]) -> bool {
    private
        || skip_sites.iter().any(|site| {
            host == *site
                || host
                    .strip_suffix(*site)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        })
}

/// A folder by name in `space`: the one there already, ignoring case, or a
/// new one with the name tidied.
fn folder_named(layout: &Layout, space: Id, name: &str) -> Folder {
    let name: String = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(60)
        .collect();
    layout
        .space(space)
        .and_then(|space| {
            crate::sidebar::folders(&space.pinned)
                .into_iter()
                .find(|(_, _, title)| title.eq_ignore_ascii_case(&name))
        })
        .map_or(Folder::New(name), |(_, id, _)| Folder::Existing(id))
}

// The Rewind recorder supplies this list when it lands.
const REWIND_SKIP_SITES: &[&str] = &[];

#[derive(Clone, Copy)]
enum CleanupButtonStyle {
    Quiet,
    Secondary,
    Primary,
}

enum MenuAccessory {
    None,
    /// Opens a submenu; the choice it holds now.
    Submenu(Option<&'static str>),
    Count(usize),
    Switch(bool),
}

fn evening_date() -> Option<(i16, i8, i8)> {
    let local = jiff::Zoned::now();
    (local.hour() >= 18).then_some((local.year(), local.month(), local.day()))
}

impl Shell {
    pub(crate) fn dismiss_cleanup_panel(&mut self) {
        self.cleanup.panel = None;
    }

    /// Shows that the model is at work, and the number its answer must match.
    fn start_cleanup_work(&mut self, working: Working) -> u64 {
        self.cleanup.run += 1;
        self.cleanup.panel = Some(Panel::Loading(working));
        self.cleanup.run
    }

    fn cleanup_works_on(&self, run: u64) -> bool {
        self.cleanup.run == run && matches!(self.cleanup.panel, Some(Panel::Loading(_)))
    }

    fn cleanup_candidate(&self, tab: Tab) -> Option<Candidate> {
        let row = self.row_for(tab)?;
        let mut url = url::Url::parse(&row.url).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        let _ = url.set_username("");
        let _ = url.set_password(None);
        url.set_query(None);
        url.set_fragment(None);
        Some(Candidate {
            tab,
            title: if row.title.as_ref() == crate::shell::tab_label("", &row.url) {
                url.host_str()?.to_owned()
            } else {
                row.title.chars().take(160).collect()
            },
            origin: url.origin().ascii_serialization(),
            host: url.host_str()?.to_owned(),
            url: url.into(),
        })
    }

    pub(super) fn start_cleanup_clock(&mut self, cx: &mut Context<Self>) {
        if self.cleanup.clock || self.cleanup.prefs.schedule == Schedule::Off {
            return;
        }
        self.cleanup.clock = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                if !this
                    .update(cx, |shell, cx| shell.cleanup_tick(cx))
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn cleanup_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let space = self.layout.active_space;
        if !cleanup_space(&self.layout, space) && self.cleanup.prefs.schedule != Schedule::Off {
            return true;
        }
        let due = match self.cleanup.prefs.schedule {
            Schedule::Off => {
                self.cleanup.clock = false;
                return false;
            }
            Schedule::Threshold if self.today_tabs(space).len() <= 15 => {
                self.cleanup.above_threshold.remove(&space);
                false
            }
            Schedule::Threshold => !self.cleanup.above_threshold.contains(&space),
            Schedule::Evening => {
                evening_date().is_some_and(|date| self.cleanup.prefs.last_evening != Some(date))
            }
        };
        if due && self.cleanup.panel.is_none() && self.restoring.is_none() {
            self.cleanup.above_threshold.insert(space);
            if self.cleanup.prefs.schedule == Schedule::Evening {
                self.cleanup.prefs.last_evening = evening_date();
                self.cleanup.save();
            }
            self.preview_cleanup(false, cx);
        }
        true
    }

    fn cleanup_spaces(&self) -> Vec<serde_json::Value> {
        self.layout
            .spaces
            .iter()
            .filter(|space| cleanup_space(&self.layout, space.id))
            .map(|space| {
                json!({
                    "id": space.id, "name": space.name,
                    "instruction": self.cleanup.prefs.instructions.get(&space.id).map_or(space.name.as_str(), String::as_str),
                    "folders": crate::sidebar::folders(&space.pinned).into_iter()
                        .map(|(_, id, name)| json!({"id": id, "name": name})).collect::<Vec<_>>(),
                })
            })
            .collect()
    }

    fn trace_cleanup_order(&self, event: &str, source: Id) {
        if std::env::var_os("JAAL_UI_CHECK_CLEANUP").is_some() {
            let tabs: Vec<_> = self
                .today_tabs(source)
                .into_iter()
                .filter_map(|tab| self.row_for(tab).map(|row| row.title.to_string()))
                .collect();
            log(&format!("ui: cleanup Today {event} {}", json!(tabs)));
        }
    }

    fn validate_cleanup_batch(
        &mut self,
        source: Id,
        unmatched: &[Candidate],
        threads: &[(String, String)],
        result: Suggestions,
        valid_id: impl Fn(usize) -> bool,
    ) -> Vec<Move> {
        let mut moves = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (tab, thread) in result.related {
            if let (Some(candidate), Some((id, _))) = (unmatched.get(tab), threads.get(thread))
                && valid_id(tab)
                && self.places.get(&candidate.tab) == Some(&Place::Today(source))
                && seen.insert(tab)
            {
                self.cleanup
                    .related
                    .entry(id.clone())
                    .or_default()
                    .push(candidate.clone());
            }
        }
        for item in result
            .moves
            .into_iter()
            .filter_map(|value| serde_json::from_value::<Suggestion>(value).ok())
        {
            let reason = item.reason.split_whitespace().collect::<Vec<_>>().join(" ");
            if let Some(candidate) = unmatched.get(item.tab)
                && valid_id(item.tab)
                && cleanup_space(&self.layout, item.space)
                && !reason.is_empty()
                && seen.insert(item.tab)
            {
                let folder = match item.folder {
                    Some(Folder::Existing(id)) if valid_folder(&self.layout, item.space, id) => {
                        Some(Folder::Existing(id))
                    }
                    Some(Folder::New(name)) if !name.trim().is_empty() => {
                        Some(folder_named(&self.layout, item.space, &name))
                    }
                    Some(_) => continue,
                    None if item.space == source => continue,
                    None => None,
                };
                moves.push(Move {
                    candidate: candidate.clone(),
                    destination: item.space,
                    ask_first: false,
                    folder,
                    reason: reason.chars().take(160).collect(),
                    archive: false,
                });
            }
        }
        moves
    }

    fn plan_rule_moves(&mut self, source: Id) -> (Vec<Move>, Vec<Candidate>) {
        if self.cleanup.path.is_some() && !self.cleanup.prefs.explained {
            for space in &self.layout.spaces {
                if cleanup_space(&self.layout, space.id) {
                    self.cleanup
                        .prefs
                        .instructions
                        .entry(space.id)
                        .or_insert_with(|| {
                            format!("Tabs about {}.", space.name)
                                .chars()
                                .take(500)
                                .collect()
                        });
                }
            }
            self.cleanup.save();
        }
        self.cleanup.related.clear();
        self.trace_cleanup_order("before", source);
        let tabs: Vec<_> = self
            .today_tabs(source)
            .into_iter()
            .filter_map(|tab| self.cleanup_candidate(tab))
            .collect();
        let mut moves = Vec::new();
        let mut unmatched = Vec::new();
        for candidate in tabs {
            let private_site = domain_only(
                &candidate.host,
                self.cleanup.path.is_none(),
                REWIND_SKIP_SITES,
            );
            if let Some(rule) = match_rule(
                &candidate,
                &self.layout,
                &self.cleanup.prefs.rules,
                private_site,
            ) {
                moves.extend(rule_move(&candidate, source, rule));
            } else if private_site {
                continue;
            } else if let Some(item) =
                space_name_move(&candidate, source, &self.layout, &self.cleanup.prefs.rules)
            {
                moves.push(item);
            } else {
                unmatched.push(candidate);
            }
        }
        (moves, unmatched)
    }

    /// Runs a cleanup of the active space's Today. `manual` when the user
    /// clicked: then it always changes a Today of two or more pages.
    fn preview_cleanup(&mut self, manual: bool, cx: &mut Context<Self>) {
        let source = self.layout.active_space;
        if !cleanup_space(&self.layout, source) {
            self.cleanup.panel = None;
            self.note_cleanup("Agents' tabs stay in their space", cx);
            return;
        }
        let (mut moves, unmatched) = self.plan_rule_moves(source);
        self.clear_receipt();
        self.cleanup.manual = manual;
        self.cleanup.status = None;
        self.cleanup.ai_failed = false;
        if unmatched.is_empty()
            || !self.settings.ai.cleanup_on()
            || !self.ai.available()
            || self.cleanup.path.is_none()
        {
            self.show_cleanup_preview(source, moves, false, cx);
            return;
        }
        let apply_as_available =
            !self.cleanup.prefs.show_first && !moves.iter().any(|item| item.ask_first);
        let staged_domain_moves = apply_as_available && !moves.is_empty();
        if staged_domain_moves {
            self.apply_cleanup_moves(source, std::mem::take(&mut moves), false, cx);
        }
        let threads: Vec<_> = self
            .ai
            .threads
            .iter()
            .filter(|thread| !thread.closed && thread.space == source)
            .map(|thread| (thread.id.clone(), thread.title.clone()))
            .collect();
        let tabs: Vec<_> = unmatched.iter().enumerate().map(|(id, candidate)| {
            let text = self.row_for(candidate.tab).and_then(|row| self.cleanup.digests.get(&row.url));
            json!({"id": id, "title": candidate.title, "origin": candidate.origin, "url": candidate.url, "text": text})
        }).collect();
        let run = self.start_cleanup_work(Working::Tabs(source));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut staged = staged_domain_moves;
            let mut provider_failed = false;
            for batch in tabs.chunks(40) {
                let reply = this.update(cx, |shell, _| {
                    if !shell.settings.ai.cleanup_on() || !shell.cleanup_works_on(run) {
                        return None;
                    }
                    let recent: Vec<_> = shell.cleanup.recent.iter().map(|item| json!({
                        "host": item.host, "space": item.space, "folder": item.folder, "title": item.title,
                    })).collect();
                    let thread_titles: Vec<_> = threads.iter().enumerate().map(|(id, (_, title))| json!({"id": id, "title": title})).collect();
                    Some(shell.ai.send(shell.cleanup_request("moves", json!({
                        "tabs": batch, "spaces": shell.cleanup_spaces(), "threads": thread_titles,
                        "rules": shell.cleanup.prefs.rules, "recentMoves": recent,
                    }))))
                }).ok().flatten();
                let Some(reply) = reply else { break };
                let Some(result) = reply.await.ok().and_then(Result::ok)
                    .and_then(|value| serde_json::from_value::<Suggestions>(value).ok()) else {
                    provider_failed = true;
                    break;
                };
                let valid_id = |id| batch.iter().any(|tab| tab["id"].as_u64() == Some(id as u64));
                let should_continue = this.update(cx, |shell, cx| {
                    if !shell.settings.ai.cleanup_on() || !shell.cleanup_works_on(run) {
                        return false;
                    }
                    moves.extend(shell.validate_cleanup_batch(source, &unmatched, &threads, result, valid_id));
                    if apply_as_available && !moves.is_empty() {
                        moves.retain(|item| shell.cleanup_move_is_current(source, item));
                        if !moves.is_empty() {
                            shell.apply_cleanup_moves(source, std::mem::take(&mut moves), staged, cx);
                            staged = true;
                        }
                        shell.cleanup.panel = Some(Panel::Loading(Working::Tabs(source)));
                    }
                    cx.notify();
                    true
                }).unwrap_or(false);
                if !should_continue {
                    break;
                }
            }
            let _ = this.update(cx, |shell, cx| {
                if !shell.cleanup_works_on(run) {
                    return;
                }
                shell.cleanup.ai_failed = provider_failed && shell.settings.ai.cleanup_on();
                shell.show_cleanup_preview(source, moves, staged, cx);
            });
        })
        .detach();
    }

    pub(super) fn related_tabs_to_thread(&self, thread: &crate::ai::Thread) -> Vec<Tab> {
        if !self.settings.ai.cleanup_on()
            || thread.closed
            || !cleanup_space(&self.layout, thread.space)
        {
            return Vec::new();
        }
        self.cleanup
            .related
            .get(&thread.id)
            .into_iter()
            .flatten()
            .filter(|suggestion| {
                self.places.get(&suggestion.tab) == Some(&Place::Today(thread.space))
                    && self
                        .cleanup_candidate(suggestion.tab)
                        .is_some_and(|current| current.url == suggestion.url)
            })
            .map(|candidate| candidate.tab)
            .collect()
    }
}
