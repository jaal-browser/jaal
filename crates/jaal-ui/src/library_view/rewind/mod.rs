//! Library › Rewind, as docs/design/2026-12-08/a7b-rewind.md draws it: a
//! day to scrub, the moment under the playhead, a week of lanes, search
//! through the Library's own field, and Restore into a new folder.
//!
//! The page's state lives in the Library's view. actions.rs searches,
//! restores and deletes; stage.rs, timeline.rs, week.rs and overlays.rs
//! draw it. Records come from a [`Source`] on a background thread, a day
//! at a time, so scrubbing reads only what is already in memory.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::{App, Bounds, Context, Entity, FocusHandle, KeyBinding, Pixels, RenderImage, actions};

use super::{LibraryView, Section};
use crate::library;
use crate::sidebar::Id;
use crate::text_input::TextInput;

pub mod fixture;
pub mod model;
mod actions;
mod overlays;
mod pointer;
pub mod source;
mod stage;
mod timeline;
mod week;

pub(crate) use overlays::nearest_folder;

use model::{DAY, Day, Hit, Stretch, Visit, day_of, day_start};
use source::{Recording, Source};

actions!(
    rewind,
    [
        StepBack,
        StepForward,
        StretchBack,
        StretchForward,
        PreviousDay,
        NextDay,
        FirstVisit,
        LastVisit,
        AskRestore,
        FocusSearch
    ]
);

const CONTEXT: &str = "Rewind";
/// Captures kept decoded: about 26 MB at 640 × 430.
const CAPTURES_KEPT: usize = 24;
/// Visits decoded ahead on each side once the playhead stops.
const DECODE_AHEAD: usize = 5;

/// Bound after the Library's keys, so these win inside the timeline.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("left", StepBack, Some(CONTEXT)),
        KeyBinding::new("right", StepForward, Some(CONTEXT)),
        KeyBinding::new("shift-left", StretchBack, Some(CONTEXT)),
        KeyBinding::new("shift-right", StretchForward, Some(CONTEXT)),
        KeyBinding::new("pageup", PreviousDay, Some(CONTEXT)),
        KeyBinding::new("pagedown", NextDay, Some(CONTEXT)),
        KeyBinding::new("home", FirstVisit, Some(CONTEXT)),
        KeyBinding::new("end", LastVisit, Some(CONTEXT)),
        KeyBinding::new("shift-enter", AskRestore, Some(CONTEXT)),
        KeyBinding::new("/", FocusSearch, Some(CONTEXT)),
    ]);
}

/// The search field's prompt in a section.
pub(super) fn placeholder(section: Section, ai_on: bool) -> &'static str {
    match section {
        Section::Rewind if ai_on => "Ask about anything you saw",
        Section::Rewind => "Search anything you saw",
        _ => "Search the Library",
    }
}

/// A space as Rewind shows it: its accent hue tints its stretches, and its
/// folders' names keep a restored folder's name unique.
#[derive(Clone, Debug, PartialEq)]
pub struct SpaceInfo {
    pub id: Id,
    pub name: String,
    pub hue: f32,
    pub folders: Vec<String>,
}

/// What the shell tells Rewind besides the records.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    /// The profile whose store Rewind reads.
    pub profile: Option<PathBuf>,
    /// The mock shows the scripted week instead of a store.
    pub mock: bool,
    pub enabled: bool,
    pub paused: bool,
    pub ai_on: bool,
    pub spaces: Vec<SpaceInfo>,
    pub active_space: Id,
}

/// What Restore asks the shell to do.
#[derive(Clone, Debug, PartialEq)]
pub struct Restore {
    /// The moment's space, if it still exists.
    pub space: Option<Id>,
    pub folder: String,
    /// URL and title, in sidebar order.
    pub tabs: Vec<(String, String)>,
    /// The tab that was in front, which alone loads.
    pub front: usize,
    pub toast: String,
}

pub(super) enum Popover {
    /// The confirmation, with the folder's name and what it says.
    Restore {
        input: Entity<TextInput>,
        _answers: gpui::Subscription,
    },
    More,
}

/// One day of the week view.
pub(super) struct Lane {
    pub day: i64,
    pub data: Rc<Day>,
    pub stretches: Rc<Vec<Stretch>>,
}

pub(super) struct Page {
    pub focus: FocusHandle,
    source: Source,
    offset: i64,
    week: bool,
    /// The local day shown; in Week, the week's last day.
    shown: i64,
    day: Rc<Day>,
    stretches: Rc<Vec<Stretch>>,
    lanes: Rc<Vec<Lane>>,
    /// What is in memory, and what is being read: (week, shown).
    loaded: Option<(bool, i64)>,
    loading: Option<(bool, i64)>,
    playhead: i64,
    /// The playhead stays on now as time passes, until it is moved.
    follow_now: bool,
    /// An arrow key's glide: where the playhead was drawn, and when.
    glide: Option<(i64, Instant)>,
    /// The moment list's picked row; none means the page in front.
    row: Option<usize>,
    query: String,
    hits: Rc<Vec<Hit>>,
    hit: usize,
    search_round: u64,
    captures: Vec<(i64, Option<Arc<RenderImage>>)>,
    decoding: HashSet<i64>,
    popover: Option<Popover>,
    /// The week block under the pointer: lane, stretch, and whether its
    /// card shows yet.
    hover: Option<(usize, usize, bool)>,
    recording: Recording,
    first_visit: Option<i64>,
    /// The day track's bounds, from its last paint, for the pointer.
    track: Rc<Cell<Bounds<Pixels>>>,
    dragging: bool,
    /// Deleted spans, hidden until the store deletes them.
    hidden: Vec<(i64, i64)>,
    /// Focus the timeline on the next frame.
    pub refocus: bool,
    info: Info,
    /// The last moment written to the log, so each is written once.
    logged: String,
    /// Where the controls a browser check presses were last drawn.
    anchors: pointer::Anchors,
}

pub(super) fn now_ms() -> i64 {
    library::now() * 1000
}

impl Page {
    pub fn new(info: &Info, cx: &mut App) -> Self {
        let offset = library::local_offset();
        let now = now_ms();
        let today = day_of(now, offset);
        Self {
            focus: cx.focus_handle(),
            source: source_for(info, now, offset),
            offset,
            week: false,
            shown: today,
            day: Rc::new(Day {
                start: day_start(today, offset),
                end: day_start(today, offset) + DAY,
                ..Day::default()
            }),
            stretches: Rc::default(),
            lanes: Rc::default(),
            loaded: None,
            loading: None,
            playhead: now,
            follow_now: true,
            glide: None,
            row: None,
            query: String::new(),
            hits: Rc::default(),
            hit: 0,
            search_round: 0,
            captures: Vec::new(),
            decoding: HashSet::new(),
            popover: None,
            hover: None,
            recording: Recording::default(),
            first_visit: None,
            track: Rc::new(Cell::new(Bounds::default())),
            dragging: false,
            hidden: Vec::new(),
            refocus: false,
            info: info.clone(),
            logged: String::new(),
            anchors: pointer::Anchors::default(),
        }
    }

    fn today(&self) -> i64 {
        day_of(now_ms(), self.offset)
    }

    fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    fn hue(&self, space: Option<&str>) -> f32 {
        self.space(space).map_or(250., |space| space.hue)
    }

    fn space(&self, name: Option<&str>) -> Option<&SpaceInfo> {
        let name = name?;
        self.info.spaces.iter().find(|space| space.name == name)
    }

    /// The day under the playhead, in memory.
    fn moment(&self) -> model::Moment {
        model::moment(&self.day, self.playhead)
    }

    /// The stretch the playhead is in, or the one its page in front began.
    fn current_stretch(&self) -> Option<&Stretch> {
        let front = self.moment().front?;
        self.stretches
            .iter()
            .find(|stretch| stretch.visits.contains(&front))
    }

    fn capture(&self, visit: i64) -> Option<Option<Arc<RenderImage>>> {
        self.captures
            .iter()
            .find(|(id, _)| *id == visit)
            .map(|(_, image)| image.clone())
    }

    /// The picture a moment or a hit shows: the selected hit's while
    /// searching, else the page in front.
    fn shown_visit(&self) -> Option<Visit> {
        if self.searching() {
            return self.hits.get(self.hit).map(|hit| hit.visit.clone());
        }
        let front = self.moment().front?;
        self.day.visits.get(front).cloned()
    }

    fn hide(&self, mut day: Day) -> Day {
        day.visits.retain(|visit| {
            !self
                .hidden
                .iter()
                .any(|(start, end)| (*start..*end).contains(&visit.started))
        });
        day
    }

    /// The restore the moment asks for, with the folder named `folder`.
    fn restore_for(&self, folder: String) -> Option<Restore> {
        let moment = self.moment();
        let front_row = moment.front_row(&self.day)?;
        let space_name = self.day.visits[moment.front?].space.clone();
        let toast = format!(
            "Restored {} from {}, {}",
            model::count(moment.tabs.len(), "tab", "tabs"),
            restored_day(day_of(self.playhead, self.offset), self.today()),
            model::clock(self.playhead, self.offset)
        );
        Some(Restore {
            space: self.space(space_name.as_deref()).map(|space| space.id),
            folder,
            tabs: moment
                .tabs
                .iter()
                .map(|tab| (tab.url.clone(), tab.title.clone()))
                .collect(),
            front: front_row,
            toast,
        })
    }

    /// The folder's name: the stretch's, with " 2" and on if the space
    /// already has one by that name.
    fn folder_name(&self) -> String {
        let stretch = self.current_stretch();
        let base = stretch
            .map(|stretch| stretch.name(self.info.ai_on).to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Restored tabs".into());
        let space = self
            .space(stretch.and_then(|stretch| stretch.space.as_deref()))
            .or_else(|| {
                self.info
                    .spaces
                    .iter()
                    .find(|space| space.id == self.info.active_space)
            });
        let taken = |name: &str| space.is_some_and(|space| space.folders.iter().any(|f| f == name));
        if !taken(&base) {
            return base;
        }
        (2..)
            .map(|n| format!("{base} {n}"))
            .find(|name| !taken(name))
            .unwrap_or(base)
    }
}

/// "Tuesday", or "today".
fn restored_day(day: i64, today: i64) -> String {
    if day == today {
        return "today".into();
    }
    model::moment_day(day, today)
        .split(',')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn source_for(info: &Info, now: i64, offset: i64) -> Source {
    match (&info.profile, info.mock) {
        (_, true) if std::env::var("JAAL_REWIND_FIXTURE").as_deref() == Ok("empty") => {
            Source::empty_fixture(now, offset)
        }
        (_, true) => Source::fixture(now, offset),
        (Some(profile), false) => Source::store(profile.clone()),
        (None, false) => Source::empty_fixture(now, offset),
    }
}

impl LibraryView {
    pub(super) fn rewind_info_changed(&mut self, cx: &mut Context<Self>) {
        let info = self.data.rewind.clone();
        let page = &mut self.rewind;
        if page.info == info {
            return;
        }
        let reread = page.info.paused != info.paused
            || page.info.enabled != info.enabled
            || page.info.profile != info.profile;
        page.info = info;
        if reread {
            page.loaded = None;
            page.loading = None;
            self.rewind_load(cx);
        }
        cx.notify();
    }

    /// Reads what the page shows if it isn't in memory yet.
    fn rewind_load(&mut self, cx: &mut Context<Self>) {
        let page = &mut self.rewind;
        let want = (page.week, page.shown);
        if page.loaded == Some(want) || page.loading == Some(want) {
            return;
        }
        page.loading = Some(want);
        let (source, offset, paused) = (page.source.clone(), page.offset, page.info.paused);
        let first = if want.0 { want.1 - 6 } else { want.1 };
        let days: Vec<i64> = (first..=want.1).collect();
        let read = cx.background_executor().spawn(async move {
            let read: Vec<(i64, Day)> = days
                .into_iter()
                .map(|day| {
                    let start = day_start(day, offset);
                    (day, source.day(start, start + DAY, paused))
                })
                .collect();
            (read, source.recording(), source.first_visit())
        });
        cx.spawn(async move |this, cx| {
            let (days, recording, first_visit) = read.await;
            let _ = this.update(cx, |view, cx| {
                view.rewind_loaded(want, days, recording, first_visit, cx);
            });
        })
        .detach();
    }

    fn rewind_loaded(
        &mut self,
        want: (bool, i64),
        days: Vec<(i64, Day)>,
        recording: Recording,
        first_visit: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        let page = &mut self.rewind;
        if page.loading != Some(want) {
            return;
        }
        page.loading = None;
        page.loaded = Some(want);
        page.recording = recording;
        page.first_visit = first_visit;
        let days: Vec<(i64, Day)> = days
            .into_iter()
            .map(|(number, day)| (number, page.hide(day)))
            .collect();
        if want.0 {
            page.lanes = Rc::new(
                days.into_iter()
                    .map(|(day, data)| Lane {
                        day,
                        stretches: Rc::new(model::stretches(&data)),
                        data: Rc::new(data),
                    })
                    .collect(),
            );
        } else if let Some((_, day)) = days.into_iter().next() {
            page.stretches = Rc::new(model::stretches(&day));
            page.day = Rc::new(day);
        }
        if page.follow_now {
            page.playhead = now_ms();
        }
        self.rewind_decode_near(cx);
        cx.notify();
    }

    /// Shows `day` in Day with the playhead at `at`.
    fn rewind_show_day(&mut self, day: i64, at: i64, cx: &mut Context<Self>) {
        let page = &mut self.rewind;
        page.week = false;
        page.shown = day.min(page.today());
        page.playhead = at;
        page.follow_now = false;
        page.glide = None;
        page.row = None;
        page.hover = None;
        if page.loaded != Some((false, page.shown)) {
            page.day = Rc::new(Day {
                start: day_start(page.shown, page.offset),
                end: day_start(page.shown, page.offset) + DAY,
                ..Day::default()
            });
            page.stretches = Rc::default();
        }
        self.rewind_load(cx);
        self.rewind_decode_near(cx);
        cx.notify();
    }

    pub(super) fn rewind_set_week(&mut self, week: bool, cx: &mut Context<Self>) {
        let page = &mut self.rewind;
        if page.week == week {
            return;
        }
        page.week = week;
        page.popover = None;
        page.hover = None;
        if week {
            page.shown = day_of(page.playhead, page.offset);
        }
        self.rewind_load(cx);
        cx.notify();
    }

    /// Moves the playhead within the day shown; `glide` eases it there.
    fn rewind_move_to(&mut self, at: i64, glide: bool, cx: &mut Context<Self>) {
        let page = &mut self.rewind;
        let drawn = page.drawn_playhead();
        page.playhead = at.clamp(page.day.start, page.day.end - 1);
        page.follow_now = false;
        page.row = None;
        page.glide = (glide && !crate::motion::reduced()).then(|| (drawn, Instant::now()));
        if !page.dragging {
            self.rewind_decode_near(cx);
        }
        cx.notify();
    }

    fn rewind_step(&mut self, step: i32, stretch: bool, cx: &mut Context<Self>) {
        let page = &self.rewind;
        if page.week {
            return;
        }
        let to = if stretch {
            model::step_stretch(&page.stretches, page.playhead, step)
        } else {
            model::step_visit(&page.day, page.playhead, step)
        };
        if let Some(to) = to {
            self.rewind_move_to(to, true, cx);
        }
    }

    fn rewind_page_day(&mut self, step: i64, cx: &mut Context<Self>) {
        let page = &mut self.rewind;
        let today = page.today();
        if page.week {
            let shown = (page.shown + step * 7).min(today);
            page.shown = shown;
            page.playhead = page.playhead.clamp(
                day_start(shown - 6, page.offset),
                day_start(shown, page.offset) + DAY - 1,
            );
            self.rewind_load(cx);
            cx.notify();
            return;
        }
        let day = page.shown + step;
        if day > today || (step < 0 && !page.has_before(page.shown)) {
            return;
        }
        let time_of_day = page.playhead - day_start(page.shown, page.offset);
        let at = (day_start(day, page.offset) + time_of_day).min(now_ms());
        self.rewind_show_day(day, at, cx);
    }

    fn rewind_end(&mut self, last: bool, cx: &mut Context<Self>) {
        let page = &self.rewind;
        if last && page.shown == page.today() {
            self.rewind_to_now(cx);
            return;
        }
        let visits = &page.day.visits;
        let at = if last { visits.last() } else { visits.first() }.map(|visit| visit.started);
        if let Some(at) = at {
            self.rewind_move_to(at, true, cx);
        }
    }

    fn rewind_to_now(&mut self, cx: &mut Context<Self>) {
        let today = self.rewind.today();
        self.rewind_show_day(today, now_ms(), cx);
        self.rewind.follow_now = true;
    }

    /// Esc: a popover or menu, the search, the playhead back to now, then
    /// the Library. True when it did one of the first three.
    pub(super) fn rewind_escape(&mut self, cx: &mut Context<Self>) -> bool {
        let page = &mut self.rewind;
        if page.popover.take().is_some() {
            page.refocus = true;
            cx.notify();
            return true;
        }
        if page.searching() {
            self.rewind_clear_search(cx);
            return true;
        }
        if !self.rewind.follow_now || self.rewind.week {
            self.rewind.week = false;
            self.rewind_to_now(cx);
            return true;
        }
        false
    }
}

impl Page {
    /// Previous day is off on the first day anything was recorded.
    fn has_before(&self, day: i64) -> bool {
        self.first_visit
            .is_some_and(|first| day_of(first, self.offset) < day)
    }

    /// The threads the moment lists: with AI on only.
    fn threads_shown(&self, moment: &model::Moment) -> Vec<String> {
        if self.info.ai_on {
            moment.threads.clone()
        } else {
            Vec::new()
        }
    }

    /// Where the playhead is drawn: gliding toward it after an arrow key.
    fn drawn_playhead(&self) -> i64 {
        let Some((from, started)) = self.glide else {
            return self.playhead;
        };
        let t = (started.elapsed().as_secs_f32() / 0.12).min(1.);
        let eased = crate::motion::ease_out(t);
        from + ((self.playhead - from) as f32 * eased) as i64
    }

    /// "ui: rewind moment 3:40 PM, 7 tabs, <url>" once the playhead
    /// stops on a page, for the browser check.
    fn log_moment(&mut self) {
        let moment = self.moment();
        let Some(front) = moment.front.map(|front| &self.day.visits[front]) else {
            return;
        };
        let line = format!(
            "ui: rewind moment {}, {} tabs, {}",
            model::clock(self.playhead, self.offset),
            moment.tabs.len(),
            front.url
        );
        if line != self.logged {
            crate::log(&line);
            self.logged = line;
        }
    }

    fn gliding(&self) -> bool {
        self.glide
            .is_some_and(|(_, started)| started.elapsed().as_secs_f32() < 0.12)
    }
}

/// What the page shows, for the browser's own tests.
#[cfg(all(test, feature = "mock-test"))]
#[derive(Debug)]
pub(crate) struct Seen {
    pub date: String,
    pub summary: String,
    pub time: String,
    pub stretch: Option<String>,
    pub tabs: Vec<String>,
    pub threads: Vec<String>,
    pub hits: Vec<String>,
    pub restoring: bool,
    pub at_now: bool,
    pub paused_spans: usize,
    pub first_day: bool,
    pub status: Option<String>,
    pub section: Section,
    pub query: String,
}

#[cfg(all(test, feature = "mock-test"))]
impl LibraryView {
    /// Replaces where Rewind reads from.
    pub(crate) fn set_rewind_source(&mut self, source: Source, cx: &mut Context<Self>) {
        let page = &mut self.rewind;
        page.source = source;
        page.loaded = None;
        page.loading = None;
        page.captures.clear();
        page.decoding.clear();
        self.rewind_load(cx);
    }

    pub(crate) fn rewind_seen(&self) -> Seen {
        let page = &self.rewind;
        let moment = page.moment();
        Seen {
            date: model::day_title(page.shown, page.today()),
            summary: self.rewind_summary(),
            time: model::clock(page.playhead, page.offset),
            stretch: page
                .current_stretch()
                .map(|stretch| stretch.name(page.info.ai_on).to_string()),
            tabs: moment.tabs.iter().map(|tab| tab.url.clone()).collect(),
            threads: page.threads_shown(&moment),
            hits: page.hits.iter().map(|hit| hit.visit.url.clone()).collect(),
            restoring: matches!(page.popover, Some(Popover::Restore { .. })),
            at_now: page.follow_now,
            paused_spans: page.day.pauses.len(),
            first_day: page.first_visit.is_none() && page.loaded.is_some(),
            status: page
                .recording
                .since
                .filter(|_| page.first_visit.is_none())
                .map(|since| format!("Recording since {}", model::clock(since, page.offset))),
            section: self.section,
            query: self.query_text.clone(),
        }
    }
}
