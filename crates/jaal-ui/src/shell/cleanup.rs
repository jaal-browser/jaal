use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::{AnyElement, AppContext, Context, Entity, Focusable, Stateful, div, prelude::*, px};
use jaal_engine::{BrowserLease, Tab};
use serde::Deserialize;
use serde_json::json;

use super::{
    Shell,
    cleanup_rules::{self, Preferences, Rule, Schedule},
};
use crate::{
    log,
    sidebar::{FolderColor, Id, Layout, Node, Place, Spot},
    text_input::TextInput,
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
}

#[derive(Clone, Deserialize)]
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

enum Panel {
    Menu,
    Schedule,
    Rules,
    Edit(Entity<TextInput>, Option<(Id, Option<Id>)>),
    Confirm(Rule),
    Loading,
    Details,
    Preview { source: Id, moves: Vec<Move> },
}

pub(super) struct Cleanup {
    prefs: Preferences,
    path: Option<PathBuf>,
    panel: Option<Panel>,
    undo: Option<Undo>,
    hint: bool,
    recent: Vec<ManualMove>,
    learned: Option<(Rule, Vec<String>)>,
    digests: std::collections::HashMap<String, String>,
    digest_lease: Option<BrowserLease>,
    status: Option<String>,
    above_threshold: std::collections::HashSet<Id>,
    clock: bool,
}

impl Cleanup {
    pub(super) fn new(profile: Option<&Path>) -> Self {
        let (prefs, path) = cleanup_rules::load(profile);
        Self {
            prefs,
            path,
            panel: None,
            undo: None,
            hint: false,
            recent: Vec::new(),
            learned: None,
            digests: std::collections::HashMap::new(),
            digest_lease: None,
            status: None,
            above_threshold: std::collections::HashSet::new(),
            clock: false,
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
}

fn cleanup_space(layout: &Layout, id: Id) -> bool {
    layout
        .space(id)
        .is_some_and(|space| !space.name.trim().eq_ignore_ascii_case("Agents"))
}

fn related_to_thread(thread: &str, title: &str, host: &str) -> bool {
    fn terms(text: &str) -> std::collections::HashSet<String> {
        text.split(|ch: char| !ch.is_alphanumeric())
            .map(str::to_lowercase)
            .filter(|term| {
                term.len() >= 3
                    && !matches!(
                        term.as_str(),
                        "the"
                            | "and"
                            | "for"
                            | "this"
                            | "that"
                            | "with"
                            | "how"
                            | "what"
                            | "about"
                            | "help"
                            | "please"
                            | "www"
                            | "com"
                    )
            })
            .collect()
    }
    let thread = terms(thread);
    let page = terms(&format!("{title} {host}"));
    let mut shared = thread.intersection(&page);
    shared
        .next()
        .is_some_and(|word| (thread.len() == 1 && word.len() >= 5) || shared.next().is_some())
}

fn valid_folder(layout: &Layout, space: Id, folder: Id) -> bool {
    layout.space(space).is_some_and(|space| {
        crate::sidebar::folders(&space.pinned)
            .iter()
            .any(|(_, id, _)| *id == folder)
    })
}

fn match_rule<'a>(
    candidate: &Candidate,
    layout: &Layout,
    rules: &'a [Rule],
    domains_only: bool,
) -> Option<&'a Rule> {
    rules.iter().find(|rule| {
        cleanup_space(layout, rule.space)
            && rule
                .folder
                .is_none_or(|id| valid_folder(layout, rule.space, id))
            && if domains_only {
                rule.matches_domain(&candidate.host)
            } else {
                rule.matches(&candidate.title, &candidate.host)
            }
    })
}

fn rule_move(candidate: &Candidate, source: Id, rule: &Rule) -> Option<Move> {
    (rule.space != source || rule.folder.is_some()).then(|| Move {
        candidate: candidate.clone(),
        destination: rule.space,
        reason: rule.words.clone(),
        ask_first: rule.ask_first,
        folder: rule.folder.map(Folder::Existing),
    })
}

fn space_name_move(
    candidate: &Candidate,
    source: Id,
    layout: &Layout,
    rules: &[Rule],
) -> Option<Move> {
    fn words(text: &str) -> String {
        text.to_lowercase()
            .split(|ch: char| !ch.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }
    let text = format!(" {} {} ", words(&candidate.title), words(&candidate.host));
    let mut spaces = layout.spaces.iter().filter(|space| {
        let name = words(&space.name);
        cleanup_space(layout, space.id)
            && !name.is_empty()
            && text.contains(&format!(" {name} "))
            && !rules
                .iter()
                .any(|rule| rule.space == space.id && rule.instruction && rule.folder.is_none())
    });
    let space = spaces.next()?;
    if space.id == source || spaces.next().is_some() {
        return None;
    }
    Some(Move {
        candidate: candidate.clone(),
        destination: space.id,
        folder: None,
        ask_first: false,
        reason: "Matches the space name".to_owned(),
    })
}

fn undo_moves(
    layout: &mut Layout,
    places: &mut std::collections::HashMap<Tab, Place>,
    undo: &Undo,
) {
    for (tab, applied) in &undo.applied {
        let destination = match applied {
            Place::Today(space) => Some(*space),
            Place::Pinned(id) => layout.space_of_node(*id),
            _ => None,
        };
        if destination.is_some_and(|space| cleanup_space(layout, space))
            && let Some(place) = places.get_mut(tab)
            && place == applied
        {
            *place = Place::Today(undo.source);
            if let Place::Pinned(id) = applied {
                layout.take_node(*id);
            }
        }
    }
    for &id in &undo.folders {
        if matches!(layout.node_mut(id), Some(Node::Folder { children, .. }) if children.is_empty())
        {
            layout.take_node(id);
        }
    }
    if layout.next_id == undo.next_id.end
        && undo
            .next_id
            .clone()
            .all(|id| layout.space_of_node(id).is_none() && layout.saved(id).is_none())
    {
        layout.next_id = undo.next_id.start;
    }
}

fn evening_date() -> Option<(i16, i8, i8)> {
    let local = jiff::Zoned::now();
    (local.hour() >= 18).then_some((local.year(), local.month(), local.day()))
}

impl Shell {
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
            self.preview_cleanup(cx);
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
                    "instructions": self.cleanup.prefs.rules.iter()
                        .filter(|rule| rule.space == space.id && rule.folder.is_none() && rule.instruction)
                        .map(|rule| &rule.words).collect::<Vec<_>>(),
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

    fn preview_cleanup(&mut self, cx: &mut Context<Self>) {
        let source = self.layout.active_space;
        if !cleanup_space(&self.layout, source) {
            self.cleanup.panel = None;
            self.cleanup.status = Some("Clean up keeps Agents tabs in their space.".into());
            cx.notify();
            return;
        }
        self.trace_cleanup_order("before", source);
        let tabs: Vec<_> = self
            .today_tabs(source)
            .into_iter()
            .filter_map(|tab| self.cleanup_candidate(tab))
            .collect();
        let mut moves = Vec::new();
        let mut unmatched = Vec::new();
        for candidate in tabs {
            if let Some(rule) = match_rule(
                &candidate,
                &self.layout,
                &self.cleanup.prefs.rules,
                !self.settings.ai_enabled,
            ) {
                moves.extend(rule_move(&candidate, source, rule));
            } else if let Some(item) =
                space_name_move(&candidate, source, &self.layout, &self.cleanup.prefs.rules)
            {
                moves.push(item);
            } else {
                unmatched.push(candidate);
            }
        }
        self.cleanup.status = None;
        if unmatched.is_empty()
            || !self.settings.ai_enabled
            || !self.ai.available()
            || self.cleanup.path.is_none()
        {
            self.show_cleanup_preview(source, moves, cx);
            return;
        }
        let engine = self.engine;
        self.cleanup.panel = Some(Panel::Loading);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut tabs = Vec::with_capacity(unmatched.len());
            for (id, candidate) in unmatched.iter().enumerate() {
                let state = this.update(cx, |shell, _| {
                    if !shell.settings.ai_enabled || !matches!(shell.cleanup.panel, Some(Panel::Loading)) {
                        return None;
                    }
                    let row = shell.row_for(candidate.tab)?;
                    let can_read = shell.active != Some(candidate.tab)
                        && !row.loading
                        && shell.cleanup_candidate(candidate.tab).is_some_and(|current| current.url == candidate.url);
                    let cache = can_read.then(|| shell.cleanup.digests.get(&row.url).cloned()).flatten();
                    Some((can_read, cache, row.url.clone()))
                }).ok().flatten();
                let mut text = None;
                if let Some((true, cached, url)) = state {
                    text = cached;
                    if text.is_none() {
                        // The engine declines leases on unloaded or already leased tabs.
                        // Only a background tab can enter this path.
                        let lease = this.update(cx, |shell, _| {
                            if shell.active == Some(candidate.tab) || !shell.settings.ai_enabled {
                                return None;
                            }
                            let lease = engine.browser_lease_start(candidate.tab).ok()?;
                            shell.cleanup.digest_lease = Some(lease);
                            Some(lease)
                        }).ok().flatten();
                        if let Some(lease) = lease {
                            text = super::cleanup_digest::read(engine, lease, cx.background_executor()).await;
                        }
                        let current = this.update(cx, |shell, _| {
                            if shell.cleanup.digest_lease == lease {
                                shell.cleanup.digest_lease = None;
                            }
                            if !shell.settings.ai_enabled || shell.active == Some(candidate.tab)
                                || !shell.row_for(candidate.tab).is_some_and(|row| row.url == url && !row.loading)
                            {
                                return false;
                            }
                            if let Some(text) = &text {
                                if shell.cleanup.digests.len() >= 128 {
                                    shell.cleanup.digests.clear();
                                }
                                shell.cleanup.digests.insert(url, text.clone());
                            }
                            true
                        }).unwrap_or(false);
                        if !current {
                            text = None;
                        }
                    }
                }
                tabs.push(json!({"id": id, "title": candidate.title, "origin": candidate.origin,
                    "url": candidate.url, "text": text}));
            }
            let reply = this.update(cx, |shell, _| {
                if !shell.settings.ai_enabled || !matches!(shell.cleanup.panel, Some(Panel::Loading)) {
                    return None;
                }
                let recent: Vec<_> = shell.cleanup.recent.iter().map(|item| json!({
                    "host": item.host, "space": item.space, "folder": item.folder, "title": item.title,
                })).collect();
                Some(shell.ai.send(json!({
                    "method": "cleanup", "task": "moves",
                    "input": {"tabs": tabs, "spaces": shell.cleanup_spaces(),
                        "rules": shell.cleanup.prefs.rules, "recentMoves": recent},
                })))
            }).ok().flatten();
            let response = if let Some(reply) = reply { reply.await.ok().and_then(Result::ok) } else { None };
            let _ = this.update(cx, |shell, cx| {
                if !matches!(shell.cleanup.panel, Some(Panel::Loading)) {
                    return;
                }
                if let Some(suggestions) =
                    response.filter(|_| shell.settings.ai_enabled).and_then(|value| serde_json::from_value::<Vec<Suggestion>>(value).ok())
                {
                    let mut seen = std::collections::HashSet::new();
                    for item in suggestions {
                        let reason = item.reason.split_whitespace().collect::<Vec<_>>().join(" ");
                        if let Some(candidate) = unmatched.get(item.tab)
                            && cleanup_space(&shell.layout, item.space)
                            && !reason.is_empty()
                            && seen.insert(item.tab)
                        {
                            let folder = match item.folder {
                                Some(Folder::Existing(id))
                                    if valid_folder(&shell.layout, item.space, id) =>
                                {
                                    Some(Folder::Existing(id))
                                }
                                Some(Folder::New(name)) if !name.trim().is_empty() => {
                                    let name: String = name
                                        .split_whitespace()
                                        .collect::<Vec<_>>()
                                        .join(" ")
                                        .chars()
                                        .take(60)
                                        .collect();
                                    let existing =
                                        shell.layout.space(item.space).and_then(|space| {
                                            crate::sidebar::folders(&space.pinned).into_iter().find(
                                                |(_, _, title)| title.eq_ignore_ascii_case(&name),
                                            )
                                        });
                                    Some(existing.map_or(Folder::New(name), |(_, id, _)| {
                                        Folder::Existing(id)
                                    }))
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
                            });
                        }
                    }
                } else if shell.settings.ai_enabled {
                    shell.cleanup.status = Some("AI unavailable. Showing rule matches.".into());
                }
                shell.show_cleanup_preview(source, moves, cx);
            });
        })
        .detach();
    }

    fn cleanup_move_is_current(&self, source: Id, item: &Move) -> bool {
        cleanup_space(&self.layout, source)
            && self.places.get(&item.candidate.tab) == Some(&Place::Today(source))
            && cleanup_space(&self.layout, item.destination)
            && match item.folder {
                Some(Folder::Existing(id)) => valid_folder(&self.layout, item.destination, id),
                _ => true,
            }
            && self
                .cleanup_candidate(item.candidate.tab)
                .is_some_and(|current| {
                    current.origin == item.candidate.origin && current.title == item.candidate.title
                })
    }

    fn show_cleanup_preview(&mut self, source: Id, mut moves: Vec<Move>, cx: &mut Context<Self>) {
        moves.retain(|item| self.cleanup_move_is_current(source, item));
        if !self.cleanup.prefs.explained {
            self.cleanup.hint = true;
            self.cleanup.prefs.explained = true;
            self.cleanup.save();
        }
        if moves.is_empty() {
            self.cleanup.panel = None;
            if self.cleanup.status.is_none() {
                self.cleanup.status = Some("No tabs to move.".into());
            }
        } else if self.cleanup.prefs.show_first || moves.iter().any(|item| item.ask_first) {
            log(&format!(
                "ui: cleanup preview {} moves with reasons",
                moves.len()
            ));
            self.cleanup.panel = Some(Panel::Preview { source, moves });
        } else {
            self.apply_cleanup_moves(source, moves);
        }
        cx.notify();
    }

    fn apply_cleanup(&mut self, cx: &mut Context<Self>) {
        if let Some(Panel::Preview { source, moves }) = self.cleanup.panel.take() {
            self.apply_cleanup_moves(source, moves);
        }
        cx.notify();
    }

    fn place_cleanup_tab(&mut self, item: &Move, folder: Option<Id>) -> Place {
        let tab = item.candidate.tab;
        let place = if let Some(folder) = folder {
            let saved = self.saved_from_tab(tab);
            let id = saved.id;
            let was_open = matches!(
                self.layout.node_mut(folder),
                Some(Node::Folder { open: true, .. })
            );
            self.layout
                .put_node(item.destination, Node::Item(saved), Spot::Into(folder));
            if let Some(Node::Folder { open, .. }) = self.layout.node_mut(folder) {
                *open = was_open;
            }
            Place::Pinned(id)
        } else {
            Place::Today(item.destination)
        };
        self.places.insert(tab, place);
        place
    }

    fn apply_cleanup_moves(&mut self, source: Id, moves: Vec<Move>) {
        self.cleanup.panel = None;
        if !moves
            .iter()
            .all(|item| self.cleanup_move_is_current(source, item))
        {
            self.cleanup.status = Some("Today changed. Run Clean up again.".into());
            return;
        }
        let mut undo = Undo {
            source,
            moves,
            applied: Vec::new(),
            folders: Vec::new(),
            next_id: self.layout.next_id..self.layout.next_id,
        };
        let mut folders = std::collections::HashMap::new();
        for item in &undo.moves {
            let folder = match &item.folder {
                Some(Folder::Existing(id)) => Some(*id),
                Some(Folder::New(name)) => {
                    Some(*folders.entry((item.destination, name)).or_insert_with(|| {
                        let id = self.layout.new_id();
                        self.layout.put_node(
                            item.destination,
                            Node::Folder {
                                id,
                                title: name.clone(),
                                open: true,
                                children: Vec::new(),
                                color: FolderColor::default(),
                            },
                            Spot::End,
                        );
                        undo.folders.push(id);
                        id
                    }))
                }
                None => None,
            };
            let place = self.place_cleanup_tab(item, folder);
            undo.applied.push((item.candidate.tab, place));
        }
        self.cleanup.status = Some(format!("Moved {} tabs", undo.moves.len()));
        log(&format!("ui: cleanup applied {} moves", undo.moves.len()));
        undo.next_id.end = self.layout.next_id;
        self.cleanup.undo = Some(undo);
        self.save_layout();
    }

    fn undo_cleanup(&mut self, cx: &mut Context<Self>) {
        if let Some(undo) = self.cleanup.undo.take()
            && cleanup_space(&self.layout, undo.source)
        {
            undo_moves(&mut self.layout, &mut self.places, &undo);
            self.save_layout();
            self.cleanup.panel = None;
            self.cleanup.hint = false;
            self.cleanup.status = Some("Cleanup undone".into());
            self.trace_cleanup_order("after undo", undo.source);
            log("ui: cleanup undone");
        }
        cx.notify();
    }

    pub(super) fn end_cleanup_digest_on_activation(&mut self, tab: Tab) {
        if self
            .cleanup
            .digest_lease
            .is_some_and(|lease| lease.tab == tab)
            && let Some(lease) = self.cleanup.digest_lease.take()
        {
            let _ = self.engine.browser_lease_end(lease);
        }
    }

    pub(super) fn route_cleanup_tab(&mut self, tab: Tab) {
        if self.restoring.is_some() {
            return;
        }
        let Some(Place::Today(source)) =
            self.places.get(&tab).copied().filter(
                |place| matches!(place, Place::Today(id) if cleanup_space(&self.layout, *id)),
            )
        else {
            return;
        };
        let Some(candidate) = self.cleanup_candidate(tab) else {
            return;
        };
        let Some(rule) = match_rule(&candidate, &self.layout, &self.cleanup.prefs.rules, true)
        else {
            return;
        };
        if rule.domain.is_some()
            && !rule.ask_first
            && let Some(item) = rule_move(&candidate, source, rule)
        {
            let folder = rule.folder;
            self.place_cleanup_tab(&item, folder);
            self.save_layout();
        }
    }

    pub(super) fn related_tabs_to_thread(&self, thread: &crate::ai::Thread) -> Vec<Tab> {
        if thread.closed || !cleanup_space(&self.layout, thread.space) {
            return Vec::new();
        }
        self.today_tabs(thread.space)
            .into_iter()
            .filter(|tab| {
                self.cleanup_candidate(*tab)
                    .is_some_and(|page| related_to_thread(&thread.title, &page.title, &page.host))
            })
            .collect()
    }

    pub(super) fn record_cleanup_move(&mut self, tab: Tab, space: Id, folder: Option<Id>) {
        let Some(candidate) = self.cleanup_candidate(tab) else {
            return;
        };
        self.cleanup.recent.retain(|item| item.tab != tab);
        self.cleanup.recent.push(ManualMove {
            tab,
            host: candidate.host.clone(),
            space,
            folder,
            title: candidate.title,
        });
        if self.cleanup.recent.len() > 30 {
            self.cleanup.recent.remove(0);
        }
        let examples: Vec<_> = self
            .cleanup
            .recent
            .iter()
            .rev()
            .filter(|item| {
                item.host == candidate.host && item.space == space && item.folder == folder
            })
            .take(4)
            .map(|item| item.title.clone())
            .collect();
        if examples.len() == 3
            && !self.cleanup.prefs.rules.iter().any(|rule| {
                rule.space == space
                    && rule.folder == folder
                    && rule.domain.as_deref() == Some(&candidate.host)
            })
        {
            self.cleanup.learned = Some((
                Rule {
                    words: format!("Keep {} here", candidate.host),
                    space,
                    folder,
                    ask_first: false,
                    instruction: false,
                    domain: Some(candidate.host),
                    keyword: None,
                },
                examples,
            ));
        }
    }

    pub(crate) fn open_cleanup_rule(
        &mut self,
        target: Option<(Id, Option<Id>)>,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            TextInput::new(
                if target.is_some() {
                    "What goes here?"
                } else {
                    "Keep GitHub in Dev"
                },
                self.theme.ink.into(),
                self.theme.ink_3.into(),
                self.theme.accent.into(),
                cx,
            )
        });
        window.focus(&input.focus_handle(cx));
        self.cleanup.panel = Some(Panel::Edit(input, target));
        self.cleanup.status = None;
        cx.notify();
    }

    pub(crate) fn review_cleanup_rule(
        &mut self,
        words: &str,
        target: Option<(Id, Option<Id>)>,
        cx: &mut Context<Self>,
    ) {
        let words = words.trim();
        if words.is_empty() {
            return;
        }
        self.cleanup.status = None;
        let parsed = if target.is_none() {
            Rule::parse(words, &self.layout)
        } else {
            Rule::parse_for(words, &self.layout, target)
        };
        let use_model =
            self.settings.ai_enabled && self.ai.available() && self.cleanup.path.is_some();
        let needs_model = parsed.as_ref().is_none_or(|rule| {
            rule.domain.is_none()
                && (rule.words.split_whitespace().count() > 5 || rule.words.contains(','))
        });
        if !use_model || !needs_model {
            if let Some(rule) = parsed {
                self.cleanup.panel = Some(Panel::Confirm(rule));
            } else {
                self.cleanup.status =
                    Some("Try 'Keep GitHub in Dev' with an existing space.".into());
            }
        } else {
            let words = words.to_owned();
            let reply = self.ai.send(json!({
                "method": "cleanup", "task": "rule",
                "input": {"words": words, "spaces": self.cleanup_spaces(), "target": target},
            }));
            self.cleanup.panel = Some(Panel::Loading);
            cx.spawn(async move |this, cx| {
                let response = reply.await.ok().and_then(Result::ok);
                let _ = this.update(cx, |shell, cx| {
                    let interpreted =
                        response
                            .filter(|_| shell.settings.ai_enabled)
                            .and_then(|value| {
                                let (space, folder) = target.or_else(|| {
                                    value["space"].as_u64().map(|space| (space, None))
                                })?;
                                if !cleanup_space(&shell.layout, space) {
                                    return None;
                                }
                                let matcher = |name: &str| {
                                    value[name]
                                        .as_str()
                                        .map(str::trim)
                                        .filter(|text| !text.is_empty() && text.len() <= 160)
                                        .map(str::to_lowercase)
                                };
                                let domain = matcher("domain").filter(|host| {
                                    url::Host::parse(host).is_ok()
                                        && !host.contains(['/', ':', '@', ' '])
                                });
                                let keyword = matcher("keyword");
                                Some(Rule {
                                    words,
                                    space,
                                    folder,
                                    ask_first: false,
                                    instruction: target.is_some(),
                                    domain,
                                    keyword,
                                })
                            });
                    if !matches!(shell.cleanup.panel, Some(Panel::Loading)) {
                        return;
                    }
                    if let Some(rule) = interpreted.or(parsed) {
                        shell.cleanup.panel = Some(Panel::Confirm(rule));
                    } else {
                        shell.cleanup.panel = None;
                        shell.cleanup.status =
                            Some("Try 'Keep GitHub in Dev' with an existing space.".into());
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn cleanup_button(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Shell, &mut gpui::Window, &mut Context<Shell>) + 'static,
    ) -> Stateful<gpui::Div> {
        let hover = self.theme.fill_hover;
        let label = label.into();
        let test_label = label.clone();
        div()
            .id(id)
            .relative()
            .when(
                std::env::var_os("JAAL_UI_CHECK_CLEANUP").is_some(),
                |button| {
                    button.child(
                        gpui::canvas(
                            move |bounds, _, _| {
                                let x = f32::from(bounds.origin.x + bounds.size.width * 0.5);
                                let y = f32::from(bounds.origin.y + bounds.size.height * 0.5);
                                log(&format!("ui: cleanup control [{test_label}] {x} {y}"));
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                },
            )
            .px(px(5.))
            .py(px(3.))
            .rounded(px(4.))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(move |shell, _, window, cx| action(shell, window, cx)))
            .child(label)
    }

    pub(super) fn render_cleanup_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        self.cleanup_button("cleanup", "Clean up", cx, |shell, _, cx| {
            if matches!(shell.cleanup.panel, Some(Panel::Loading)) {
                return;
            }
            shell.cleanup.panel = if shell.cleanup.panel.is_some() {
                None
            } else {
                Some(Panel::Menu)
            };
            shell.cleanup.status = shell
                .cleanup
                .undo
                .as_ref()
                .map(|undo| format!("Moved {} tabs", undo.moves.len()));
            log("ui: cleanup menu toggled");
            cx.notify();
        })
    }

    pub(super) fn render_cleanup_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut body = div().flex().flex_col().gap(px(3.)).text_size(px(12.));
        if !matches!(self.cleanup.panel, Some(Panel::Menu | Panel::Schedule))
            && let Some(status) = &self.cleanup.status
        {
            body = body.child(status.clone());
        }
        if let Some(panel) = &self.cleanup.panel {
            body = match panel {
                Panel::Menu => body
                    .child(self.cleanup_button(
                        "cleanup-now",
                        "Clean up now",
                        cx,
                        |shell, _, cx| shell.preview_cleanup(cx),
                    ))
                    .child(self.cleanup_button(
                        "cleanup-add",
                        "Add a rule",
                        cx,
                        |shell, window, cx| {
                            shell.open_cleanup_rule(None, window, cx);
                        },
                    ))
                    .child(
                        self.cleanup_button("cleanup-rules", "Rules", cx, |shell, _, cx| {
                            shell.cleanup.panel = Some(Panel::Rules);
                            cx.notify();
                        }),
                    )
                    .child(
                        self.cleanup_button("cleanup-auto", "Auto clean", cx, |shell, _, cx| {
                            shell.cleanup.panel = Some(Panel::Schedule);
                            cx.notify();
                        }),
                    )
                    .child(self.cleanup_button(
                        "cleanup-show-first",
                        if self.cleanup.prefs.show_first {
                            "Show me first: On"
                        } else {
                            "Show me first: Off"
                        },
                        cx,
                        |shell, _, cx| {
                            shell.cleanup.prefs.show_first = !shell.cleanup.prefs.show_first;
                            shell.cleanup.save();
                            shell.cleanup.panel = None;
                            log("ui: cleanup preview setting changed");
                            cx.notify();
                        },
                    )),
                Panel::Schedule => {
                    for (schedule, label) in Schedule::OPTIONS {
                        let label = if schedule == self.cleanup.prefs.schedule {
                            format!("ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã¢â‚¬Â ÃƒÂ¢Ã¢â€šÂ¬Ã¢â€žÂ¢ÃƒÆ’Ã†â€™ÃƒÂ¢Ã¢â€šÂ¬Ã‚Â ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬ÃƒÂ¢Ã¢â‚¬Å¾Ã‚Â¢ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬Ãƒâ€¦Ã‚Â¡ÃƒÆ’Ã†â€™ÃƒÂ¢Ã¢â€šÂ¬Ã…Â¡ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã¢â‚¬Â ÃƒÂ¢Ã¢â€šÂ¬Ã¢â€žÂ¢ÃƒÆ’Ã†â€™Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â€šÂ¬Ã…Â¡Ãƒâ€šÃ‚Â¬ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¦ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã†â€™Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬Ãƒâ€¦Ã‚Â¡ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¬ÃƒÆ’Ã†â€™ÃƒÂ¢Ã¢â€šÂ¬Ã‚Â¦ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬Ãƒâ€¦Ã¢â‚¬Å“ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã¢â‚¬Â ÃƒÂ¢Ã¢â€šÂ¬Ã¢â€žÂ¢ÃƒÆ’Ã†â€™ÃƒÂ¢Ã¢â€šÂ¬Ã…Â¡ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã†â€™Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â€šÂ¬Ã…Â¡Ãƒâ€šÃ‚Â¬ÃƒÆ’Ã¢â‚¬Â¦Ãƒâ€šÃ‚Â¡ÃƒÆ’Ã†â€™ÃƒÂ¢Ã¢â€šÂ¬Ã…Â¡ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¬ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬Ãƒâ€šÃ‚Â¦ÃƒÆ’Ã†â€™Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â€šÂ¬Ã…Â¡Ãƒâ€šÃ‚Â¬ÃƒÆ’Ã¢â‚¬Â¦ÃƒÂ¢Ã¢â€šÂ¬Ã…â€œ {label}")
                        } else {
                            label.to_owned()
                        };
                        body = body.child(self.cleanup_button(
                            ("cleanup-schedule", schedule as usize),
                            label,
                            cx,
                            move |shell, _, cx| {
                                shell.cleanup.prefs.schedule = schedule;
                                shell.cleanup.above_threshold.clear();
                                shell.cleanup.save();
                                shell.cleanup.panel = None;
                                shell.start_cleanup_clock(cx);
                                cx.notify();
                            },
                        ));
                    }
                    body
                }
                Panel::Rules => {
                    if self.cleanup.prefs.rules.is_empty() {
                        body = body.child("No cleanup rules yet.");
                    }
                    for (index, rule) in self.cleanup.prefs.rules.iter().enumerate() {
                        body = body.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().flex_1().min_w_0().child(rule.words.clone()))
                                .child(self.cleanup_button(
                                    ("cleanup-rule-ask-first", index),
                                    if rule.ask_first {
                                        "Ask first"
                                    } else {
                                        "Move it"
                                    },
                                    cx,
                                    move |shell, _, cx| {
                                        if let Some(rule) = shell.cleanup.prefs.rules.get_mut(index)
                                        {
                                            rule.ask_first = !rule.ask_first;
                                            shell.cleanup.save();
                                            cx.notify();
                                        }
                                    },
                                ))
                                .child(self.cleanup_button(
                                    ("cleanup-delete", index),
                                    "Remove",
                                    cx,
                                    move |shell, _, cx| {
                                        if index < shell.cleanup.prefs.rules.len() {
                                            shell.cleanup.prefs.rules.remove(index);
                                            shell.cleanup.save();
                                            cx.notify();
                                        }
                                    },
                                )),
                        );
                    }
                    body
                }
                Panel::Edit(input, target) => {
                    if target.is_none() && self.settings.ai_enabled && self.ai.available() {
                        body = body.child("Ask in words");
                    }
                    let target = *target;
                    let input = input.clone();
                    body.child(
                        div()
                            .bg(self.theme.fill_hover)
                            .rounded(px(4.))
                            .p(px(5.))
                            .child(input.clone()),
                    )
                    .child(self.cleanup_button(
                        "cleanup-review-rule",
                        "Review rule",
                        cx,
                        move |shell, _, cx| {
                            let words = input.read(cx).text().to_owned();
                            shell.review_cleanup_rule(&words, target, cx);
                        },
                    ))
                }
                Panel::Confirm(rule) => {
                    body = body.child(rule.words.clone());
                    let mut found = false;
                    for row in self.tabs() {
                        if matches!(self.places.get(&row.tab), Some(Place::Today(_)))
                            && let Some(tab) = self.cleanup_candidate(row.tab)
                            && rule.matches(&tab.title, &tab.host)
                        {
                            found = true;
                            body = body.child(tab.title);
                        }
                    }
                    if !found {
                        body = body.child("No open tabs match this rule.");
                    }
                    body = body.child(self.cleanup_button(
                        "cleanup-ask-first",
                        if rule.ask_first {
                            "Ask first: On"
                        } else {
                            "Ask first: Off"
                        },
                        cx,
                        |shell, _, cx| {
                            if let Some(Panel::Confirm(rule)) = &mut shell.cleanup.panel {
                                rule.ask_first = !rule.ask_first;
                            }
                            cx.notify();
                        },
                    ));
                    let rule = rule.clone();
                    body.child(self.cleanup_button(
                        "cleanup-save-rule",
                        "Save rule",
                        cx,
                        move |shell, _, cx| {
                            if cleanup_space(&shell.layout, rule.space)
                                && rule
                                    .folder
                                    .is_none_or(|id| valid_folder(&shell.layout, rule.space, id))
                            {
                                shell.cleanup.prefs.rules.push(rule.clone());
                                shell.cleanup.save();
                            }
                            shell.cleanup.panel = Some(Panel::Rules);
                            cx.notify();
                        },
                    ))
                }
                Panel::Loading => {
                    body.child("Finding tabs to moveÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã¢â‚¬Â ÃƒÂ¢Ã¢â€šÂ¬Ã¢â€žÂ¢ÃƒÆ’Ã†â€™ÃƒÂ¢Ã¢â€šÂ¬Ã‚Â ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬ÃƒÂ¢Ã¢â‚¬Å¾Ã‚Â¢ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬Ãƒâ€¦Ã‚Â¡ÃƒÆ’Ã†â€™ÃƒÂ¢Ã¢â€šÂ¬Ã…Â¡ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã¢â‚¬Â ÃƒÂ¢Ã¢â€šÂ¬Ã¢â€žÂ¢ÃƒÆ’Ã†â€™ÃƒÂ¢Ã¢â€šÂ¬Ã…Â¡ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã†â€™Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬Ãƒâ€¦Ã‚Â¡ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¬ÃƒÆ’Ã†â€™ÃƒÂ¢Ã¢â€šÂ¬Ã‚Â¦ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¡ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬Ãƒâ€¦Ã‚Â¡ÃƒÆ’Ã†â€™ÃƒÂ¢Ã¢â€šÂ¬Ã…Â¡ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¬ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã¢â‚¬Â ÃƒÂ¢Ã¢â€šÂ¬Ã¢â€žÂ¢ÃƒÆ’Ã†â€™Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â€šÂ¬Ã…Â¡Ãƒâ€šÃ‚Â¬ÃƒÆ’Ã¢â‚¬Â¦Ãƒâ€šÃ‚Â¡ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬Ãƒâ€¦Ã‚Â¡ÃƒÆ’Ã†â€™ÃƒÂ¢Ã¢â€šÂ¬Ã…Â¡ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¦")
                }
                Panel::Preview { moves, .. } => {
                    body = if moves.is_empty() {
                        body.child("No tabs to move.")
                    } else {
                        body.child(self.render_cleanup_moves(moves))
                            .child(self.cleanup_button(
                                "cleanup-apply",
                                "Apply moves",
                                cx,
                                |shell, _, cx| shell.apply_cleanup(cx),
                            ))
                    };
                    body.child(self.cleanup_button(
                        "cleanup-cancel",
                        "Close",
                        cx,
                        |shell, _, cx| {
                            shell.cleanup.panel = None;
                            shell.cleanup.hint = false;
                            cx.notify();
                        },
                    ))
                }
                Panel::Details => {
                    if let Some(undo) = &self.cleanup.undo {
                        body = body.child(self.render_cleanup_moves(&undo.moves));
                    }
                    body
                }
            };
        }
        if self.cleanup.undo.is_some() && matches!(self.cleanup.panel, None | Some(Panel::Details))
        {
            body = body.child(
                div()
                    .flex()
                    .gap(px(4.))
                    .child(
                        self.cleanup_button("cleanup-undo", "Undo", cx, |shell, _, cx| {
                            shell.undo_cleanup(cx)
                        }),
                    )
                    .child(self.cleanup_button(
                        "cleanup-details",
                        if matches!(self.cleanup.panel, Some(Panel::Details)) {
                            "Hide moves"
                        } else {
                            "See what moved"
                        },
                        cx,
                        |shell, _, cx| {
                            shell.cleanup.panel =
                                if matches!(shell.cleanup.panel, Some(Panel::Details)) {
                                    None
                                } else {
                                    if let Some(undo) = &shell.cleanup.undo {
                                        log(&format!(
                                            "ui: cleanup details {} moves with reasons",
                                            undo.moves.len()
                                        ));
                                    }
                                    Some(Panel::Details)
                                };
                            cx.notify();
                        },
                    )),
            );
        }
        if self.cleanup.hint {
            body = body.child(div().text_color(self.theme.ink_2)
                .child("Review the moves or use Undo to put tabs back. Add a rule to tell jaal what goes where."))
                .child(self.cleanup_button("cleanup-hint-dismiss", "Got it", cx, |shell, _, cx| {
                    shell.cleanup.hint = false;
                    cx.notify();
                }));
        }
        if let Some((_, examples)) = &self.cleanup.learned {
            body = body
                .child("Remember this?")
                .children(examples.iter().cloned())
                .child(
                    self.cleanup_button("cleanup-learn", "Review rule", cx, |shell, _, cx| {
                        if let Some((rule, _)) = shell.cleanup.learned.take() {
                            shell.cleanup.panel = Some(Panel::Confirm(rule));
                            cx.notify();
                        }
                    }),
                )
                .child(self.cleanup_button(
                    "cleanup-learn-dismiss",
                    "Not now",
                    cx,
                    |shell, _, cx| {
                        shell.cleanup.learned = None;
                        cx.notify();
                    },
                ));
        }
        (self.cleanup.panel.is_some()
            || self.cleanup.status.is_some()
            || self.cleanup.undo.is_some()
            || self.cleanup.learned.is_some())
        .then(|| {
            body.flex_none()
                .mx(px(8.))
                .mb(px(4.))
                .p(px(7.))
                .rounded(px(8.))
                .bg(self.theme.menu)
                .border_1()
                .border_color(self.theme.glass_edge)
                .text_color(self.theme.ink)
                .into_any_element()
        })
    }
    fn render_cleanup_moves(&self, moves: &[Move]) -> impl IntoElement {
        let mut rows = div()
            .id("cleanup-moves")
            .max_h(px(216.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(6.));
        for item in moves {
            if let Some(space) = self.layout.space(item.destination) {
                let folder = match &item.folder {
                    Some(Folder::New(name)) => Some(name.clone()),
                    Some(Folder::Existing(id)) => crate::sidebar::folders(&space.pinned)
                        .into_iter()
                        .find(|(_, folder, _)| folder == id)
                        .map(|(_, _, name)| name),
                    None => None,
                };
                let target = folder.map_or_else(
                    || space.name.clone(),
                    |folder| format!("{} / {folder}", space.name),
                );
                rows = rows.child(
                    div()
                        .child(format!("{} \u{2192} {target}", item.candidate.title))
                        .child(
                            div()
                                .text_color(self.theme.ink_2)
                                .child(item.reason.clone()),
                        ),
                );
            }
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jaal_engine::sys::jaal_handle;

    fn tab(slot: u32) -> Tab {
        Tab::from_raw(jaal_handle {
            slot,
            generation: 1,
        })
    }

    #[test]
    fn thread_suggestions_require_shared_subject_words() {
        assert!(related_to_thread(
            "Chromium Windows overlays",
            "Windows overlays in Chromium",
            "example.org"
        ));
        assert!(related_to_thread(
            "Chromium",
            "Chromium API documentation",
            "example.org"
        ));
        assert!(!related_to_thread(
            "How Chromium overlays work",
            "How cooking works",
            "example.org"
        ));
        assert!(!related_to_thread(
            "Chromium Windows overlays",
            "Windows passwords",
            "example.org"
        ));
    }

    #[test]
    fn offline_matching_uses_domains_and_unambiguous_space_names() {
        let mut layout = Layout::default();
        let school = layout.add_space();
        layout.space_mut(school).unwrap().name = "School".into();
        let agents = layout.add_space();
        layout.space_mut(agents).unwrap().name = "Agents".into();
        let candidate = Candidate {
            tab: tab(1),
            title: "School assignments".into(),
            host: "example.org".into(),
            origin: "https://example.org".into(),
            url: "https://example.org/assignments".into(),
        };
        let rules = [
            Rule::parse("Keep assignments in School", &layout).unwrap(),
            Rule::parse("Keep example.org in Agents", &layout).unwrap(),
        ];
        assert!(match_rule(&candidate, &layout, &rules, true).is_none());
        assert_eq!(
            space_name_move(&candidate, layout.active_space, &layout, &rules)
                .unwrap()
                .destination,
            school
        );
        assert!(!cleanup_space(&layout, agents));
    }

    #[test]
    fn first_valid_rule_wins_and_same_space_stays() {
        let mut layout = Layout::default();
        let dev = layout.add_space();
        layout.space_mut(dev).unwrap().name = "Dev".into();
        let candidate = Candidate {
            tab: tab(1),
            title: "Issue".into(),
            origin: "https://github.com".into(),
            host: "github.com".into(),
            url: "https://github.com/example".into(),
        };
        let rules = [
            Rule::parse("Keep GitHub in Personal", &layout).unwrap(),
            Rule::parse("Keep GitHub in Dev", &layout).unwrap(),
        ];
        let source = layout.active_space;
        let rule = match_rule(&candidate, &layout, &rules, false).unwrap();
        assert!(rule_move(&candidate, source, rule).is_none());
        let rule = match_rule(&candidate, &layout, &rules[1..], false).unwrap();
        assert_eq!(
            rule_move(&candidate, source, rule).unwrap().destination,
            dev
        );
    }

    #[test]
    fn one_undo_restores_places_and_folders_without_touching_other_tabs() {
        let mut layout = Layout::default();
        let source = layout.active_space;
        let dev = layout.add_space();
        let before = layout.clone();
        let folder = layout.new_id();
        let item = layout.new_id();
        layout.put_node(
            dev,
            Node::Folder {
                id: folder,
                title: "Work".into(),
                open: true,
                color: FolderColor::default(),
                children: vec![Node::Item(crate::sidebar::Saved {
                    id: item,
                    title: "Notes".into(),
                    url: "https://example.org".into(),
                })],
            },
            Spot::End,
        );
        let mut places = std::collections::HashMap::from([
            (tab(1), Place::Today(dev)),
            (tab(2), Place::Pinned(item)),
            (tab(3), Place::Favorite(77)),
            (tab(4), Place::Pinned(78)),
        ]);
        let undo = Undo {
            source,
            moves: Vec::new(),
            applied: vec![(tab(1), Place::Today(dev)), (tab(2), Place::Pinned(item))],
            folders: vec![folder],
            next_id: before.next_id..layout.next_id,
        };
        undo_moves(&mut layout, &mut places, &undo);
        assert_eq!(layout, before);
        assert_eq!(
            places,
            std::collections::HashMap::from([
                (tab(1), Place::Today(source)),
                (tab(2), Place::Today(source)),
                (tab(3), Place::Favorite(77)),
                (tab(4), Place::Pinned(78)),
            ])
        );
    }
}
