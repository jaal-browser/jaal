//! Library › Rewind (docs/ai.md, section 8): a day to scrub, the moment
//! under the playhead, search over what Rewind kept, and Restore. The
//! shell records (shell/rewind_recorder.rs); this page reads the store on
//! the background executor and asks the shell to act.
//!
//! Scrubbing reads only the day already in memory: a drag redraws from it
//! on the next frame and never waits on the disk. A capture that isn't
//! decoded yet leaves the last one on the card until it is.

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, AppContext, Bounds, Context, Entity, FocusHandle, KeyBinding, NoAction, Pixels,
    RenderImage, Subscription, actions,
};

use super::{LibraryView, Section, Snapshot};
use crate::library;
use crate::rewind::{Day, DayVisit, RecordingPolicy, Store};
use crate::sidebar::Id;
use crate::text_input::TextInput;

mod day;
mod panel;
mod restore;
mod stage;
mod timeline;

use day::{DAY_MS, DayModel, midnight};

const CONTEXT: &str = "Rewind";
const RESTORE_CONTEXT: &str = "RewindRestore";
/// Decoded captures kept in memory, about 26 MB at 640 by 430.
const CAPTURES_KEPT: usize = 24;
/// Visits on each side of a resting playhead decoded ahead of a key press.
const AHEAD: usize = 5;
const HITS: u32 = 50;

actions!(
    library_view,
    [
        ShowRewind,
        StepBack,
        StepForward,
        StretchBack,
        StretchForward,
        DayBack,
        DayForward,
        FirstVisit,
        LastVisit,
        RestoreMoment,
        FocusRewindSearch,
        AskRewind
    ]
);

pub(super) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("secondary-shift-h", ShowRewind, None),
        KeyBinding::new("secondary-enter", AskRewind, Some(super::CONTEXT)),
        KeyBinding::new("left", StepBack, Some(CONTEXT)),
        KeyBinding::new("right", StepForward, Some(CONTEXT)),
        KeyBinding::new("shift-left", StretchBack, Some(CONTEXT)),
        KeyBinding::new("shift-right", StretchForward, Some(CONTEXT)),
        KeyBinding::new("pageup", DayBack, Some(CONTEXT)),
        KeyBinding::new("pagedown", DayForward, Some(CONTEXT)),
        KeyBinding::new("home", FirstVisit, Some(CONTEXT)),
        KeyBinding::new("end", LastVisit, Some(CONTEXT)),
        KeyBinding::new("shift-enter", RestoreMoment, Some(CONTEXT)),
        KeyBinding::new("/", FocusRewindSearch, Some(CONTEXT)),
        // The Restore name box sits inside the page's context, and its
        // input binds neither key, so they would reach the page instead
        // of the name.
        KeyBinding::new("/", NoAction, Some(RESTORE_CONTEXT)),
        KeyBinding::new("shift-enter", NoAction, Some(RESTORE_CONTEXT)),
    ]);
}

/// What the shell tells the page about Rewind.
#[derive(Clone, Default)]
pub struct RewindData {
    pub policy: RecordingPolicy,
    /// The profile folder whose store the page reads.
    pub profile: Option<PathBuf>,
    /// The small model's name and line for a stretch, by its first visit.
    pub names: Rc<HashMap<i64, (String, String)>>,
    /// AI names stretches.
    pub ai: bool,
    /// Ctrl+Enter in the search starts a thread.
    pub ask: bool,
    /// Each space's accent hue, which tints its stretches.
    pub hues: Vec<(Id, f32)>,
    /// A delete waiting out its Undo: hidden already.
    pub deleting: Vec<(i64, i64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RewindChange {
    On,
    Off,
    Pause,
    Resume,
}

/// A moment's tabs going back into a new folder.
pub struct Restore {
    pub space: Option<Id>,
    pub name: String,
    /// Address and title of each tab, in sidebar order.
    pub tabs: Vec<(String, String)>,
    /// The tab that was in front, which opens now.
    pub front: usize,
    /// "Tuesday, 3:40 PM".
    pub from: String,
}

pub(super) struct Hit {
    pub visit: i64,
    pub time: i64,
    pub title: String,
    pub url: String,
    pub excerpt: String,
    pub marks: Vec<Range<usize>>,
}

pub(super) enum Popover {
    More,
    Restore {
        input: Entity<TextInput>,
        _subscription: Subscription,
    },
}

pub(super) struct Rewind {
    pub focus: FocusHandle,
    /// Local time's offset from UTC, in seconds.
    pub offset: i64,
    pub day: Option<Rc<DayModel>>,
    reading: u64,
    pub playhead: i64,
    /// The playhead sits at now, as Rewind opens on today.
    pub at_now: bool,
    /// A row of the moment's tabs moved to with Up and Down.
    pub picked: Option<usize>,
    captures: HashMap<i64, Option<Arc<RenderImage>>>,
    kept: VecDeque<i64>,
    pending: HashSet<i64>,
    /// The last capture drawn, kept on the card while the next decodes.
    pub shown: Option<Arc<RenderImage>>,
    pub hits: Vec<Hit>,
    pub hit: usize,
    /// The words the hits are for.
    pub searched: Option<String>,
    search: u64,
    pub popover: Option<Popover>,
    /// The track's bounds as last drawn, for the pointer.
    pub track: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The stage's size as last laid out, for the capture card.
    pub stage: Rc<Cell<(f32, f32)>>,
    pub dragging: bool,
    pub wheel: f32,
    pub size: Option<u64>,
    /// Focus to move on the next draw, where a window is at hand.
    pub refocus: Option<Refocus>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Refocus {
    Page,
    Restore,
}

impl Rewind {
    pub fn new(cx: &mut Context<LibraryView>) -> Self {
        let offset = library::local_offset();
        Self {
            focus: cx.focus_handle(),
            offset,
            day: None,
            reading: 0,
            playhead: library::now() * 1_000,
            at_now: true,
            picked: None,
            captures: HashMap::new(),
            kept: VecDeque::new(),
            pending: HashSet::new(),
            shown: None,
            hits: Vec::new(),
            hit: 0,
            searched: None,
            search: 0,
            popover: None,
            track: Rc::default(),
            stage: Rc::default(),
            dragging: false,
            wheel: 0.,
            size: None,
            refocus: None,
        }
    }

    pub fn capture(&self, visit: i64) -> Option<&Option<Arc<RenderImage>>> {
        self.captures.get(&visit)
    }

    pub fn today(&self) -> i64 {
        midnight(now(), self.offset)
    }
}

fn now() -> i64 {
    library::now() * 1_000
}

/// "3:40 PM" for a time in Unix milliseconds.
fn clock(at: i64, offset: i64) -> String {
    library::clock_12(at.div_euclid(1_000), offset)
}

/// "412 MB": what Rewind keeps on disk.
pub fn megabytes(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => "under 1 MB".into(),
        1_000_000..1_000_000_000 => format!("{} MB", bytes / 1_000_000),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

fn read_day(
    profile: &Path,
    start: i64,
    hide: &[(i64, i64)],
) -> rusqlite::Result<(DayModel, Option<u64>)> {
    let size = ["rewind.sqlite", "rewind.sqlite-wal"]
        .iter()
        .filter_map(|name| std::fs::metadata(profile.join("jaal-rewind").join(name)).ok())
        .map(|file| file.len())
        .sum::<u64>();
    let hidden = |visit: &DayVisit| hidden(hide, visit.start);
    let Some(store) = Store::open_read(profile)? else {
        let empty = Day {
            visits: Vec::new(),
            checkpoints: Vec::new(),
            pauses: Vec::new(),
        };
        return Ok((DayModel::new(start, empty, Vec::new()), None));
    };
    let mut day = store.day(start, start + DAY_MS)?;
    day.visits.retain(|visit| !hidden(visit));
    let have: HashSet<i64> = day.visits.iter().map(|visit| visit.id).collect();
    let missing: Vec<i64> = day
        .checkpoints
        .iter()
        .flat_map(|(_, _, ids)| ids.iter().copied())
        .filter(|id| !have.contains(id))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let mut earlier = store.visits(&missing)?;
    earlier.retain(|visit| !hidden(visit));
    let mut model = DayModel::new(start, day, earlier);
    model.first = store.first_visit()?;
    Ok((model, (size > 0).then_some(size)))
}

/// Whether a time falls in a delete still waiting out its Undo.
fn hidden(deleting: &[(i64, i64)], at: i64) -> bool {
    deleting.iter().any(|(from, to)| (*from..*to).contains(&at))
}

fn read_capture(profile: &Path, visit: i64) -> Option<Arc<RenderImage>> {
    let bytes = Store::open_read(profile).ok()??.capture(visit).ok()??;
    let pixels = image::load_from_memory_with_format(&bytes, image::ImageFormat::WebP)
        .ok()?
        .into_rgba8();
    Some(crate::favicons::render_image(pixels))
}

/// The search snippet's marks (private-use characters from the store) as
/// ranges of the text without them.
fn marked(text: &str) -> (String, Vec<Range<usize>>) {
    let mut out = String::with_capacity(text.len());
    let mut marks = Vec::new();
    let mut open = None;
    for ch in text.chars() {
        match ch {
            '\u{e000}' => open = Some(out.len()),
            '\u{e001}' => {
                if let Some(start) = open.take() {
                    marks.push(start..out.len());
                }
            }
            _ => out.push(ch),
        }
    }
    (out, marks)
}

impl LibraryView {
    pub(super) fn rewind_on(&self) -> bool {
        self.data.rewind.policy.enabled
    }

    pub(super) fn in_rewind(&self) -> bool {
        self.section == Section::Rewind && self.rewind_on()
    }

    /// The section changed or the Library opened: Rewind reads today when
    /// it shows, and the search says what it searches.
    pub(super) fn enter_rewind(&mut self, cx: &mut Context<Self>) {
        let placeholder = match (self.in_rewind(), self.data.rewind.ask) {
            (true, true) => "Ask about anything you saw",
            (true, false) => "Search anything you saw",
            (false, _) => "Search the Library",
        };
        self.query
            .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        if self.in_rewind() && self.rewind.day.is_none() {
            self.load_day(self.rewind.today(), None, cx);
        }
    }

    pub(super) fn rewind_changed(&mut self, old: &Snapshot, cx: &mut Context<Self>) {
        let (old, new) = (&old.rewind, &self.data.rewind);
        let reread = old.policy.enabled != new.policy.enabled
            || old.deleting != new.deleting
            || old.profile != new.profile;
        let asks = old.ask != new.ask;
        let renamed = !Rc::ptr_eq(&old.names, &new.names);
        if reread {
            self.rewind.day = None;
            self.rewind.hits.clear();
            self.rewind.searched = None;
            self.rewind.popover = None;
            self.rewind.at_now = true;
            self.enter_rewind(cx);
            if self.in_rewind() && self.searching() {
                self.rewind_query_changed(cx);
            }
        } else if asks {
            self.enter_rewind(cx);
        }
        if renamed {
            // A failed request leaves its stretches unnamed and asks the
            // shell to take them again.
            self.request_names(cx);
            cx.notify();
        }
    }

    /// Reads the day starting at `start`, then puts the playhead at `at`,
    /// or at now on today and the last visit on another day.
    fn load_day(&mut self, start: i64, at: Option<i64>, cx: &mut Context<Self>) {
        self.rewind.reading += 1;
        let reading = self.rewind.reading;
        let Some(profile) = self.data.rewind.profile.clone() else {
            let empty = Day {
                visits: Vec::new(),
                checkpoints: Vec::new(),
                pauses: Vec::new(),
            };
            self.day_read(start, at, DayModel::new(start, empty, Vec::new()), None, cx);
            return;
        };
        let hide = self.data.rewind.deleting.clone();
        let read = cx.background_spawn(async move { read_day(&profile, start, &hide) });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |view, cx| {
                if view.rewind.reading != reading {
                    return;
                }
                match read {
                    Ok((day, size)) => view.day_read(start, at, day, size, cx),
                    Err(error) => crate::log(&format!("ui: could not read Rewind: {error}")),
                }
            });
        })
        .detach();
    }

    fn day_read(
        &mut self,
        start: i64,
        at: Option<i64>,
        day: DayModel,
        size: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        let today = start == self.rewind.today();
        let at = at.unwrap_or_else(|| {
            if today {
                now()
            } else {
                day.visits
                    .last()
                    .map_or(start + DAY_MS / 2, |visit| visit.start)
            }
        });
        crate::log(&format!(
            "ui: rewind day read, {} visits, {} stretches",
            day.visits.len(),
            day.stretches.len()
        ));
        self.rewind.day = Some(Rc::new(day));
        self.rewind.size = size;
        self.rewind.at_now = today && at >= now() - 1_000;
        self.set_playhead(at, true, cx);
        self.rewind.at_now = today && at >= now() - 1_000;
        self.request_names(cx);
    }

    /// Moves the playhead. `settle` decodes the captures around it, as the
    /// next key press likely goes there.
    pub(super) fn set_playhead(&mut self, at: i64, settle: bool, cx: &mut Context<Self>) {
        let Some(day) = self.rewind.day.clone() else {
            return;
        };
        self.rewind.playhead = at.clamp(day.start, day.start + DAY_MS - 1);
        self.rewind.at_now = false;
        self.rewind.picked = None;
        if let Some(front) = day.front(self.rewind.playhead) {
            self.want_capture(day.visits[front].id, cx);
            if let Some(Some(image)) = self.rewind.captures.get(&day.visits[front].id) {
                self.rewind.shown = Some(image.clone());
            }
            if settle {
                let around = front.saturating_sub(AHEAD)..(front + AHEAD + 1).min(day.visits.len());
                for index in around {
                    self.want_capture(day.visits[index].id, cx);
                }
            }
        }
        cx.notify();
    }

    fn want_capture(&mut self, visit: i64, cx: &mut Context<Self>) {
        if self.rewind.captures.contains_key(&visit) || !self.rewind.pending.insert(visit) {
            return;
        }
        let Some(profile) = self.data.rewind.profile.clone() else {
            return;
        };
        let read = cx.background_spawn(async move { read_capture(&profile, visit) });
        cx.spawn(async move |this, cx| {
            let image = read.await;
            let _ = this.update(cx, |view, cx| view.capture_read(visit, image, cx));
        })
        .detach();
    }

    fn capture_read(
        &mut self,
        visit: i64,
        image: Option<Arc<RenderImage>>,
        cx: &mut Context<Self>,
    ) {
        let rewind = &mut self.rewind;
        rewind.pending.remove(&visit);
        if image.is_some() && self.shows_visit(visit) {
            self.rewind.shown = image.clone();
        }
        let rewind = &mut self.rewind;
        rewind.captures.insert(visit, image);
        rewind.kept.push_back(visit);
        while rewind.kept.len() > CAPTURES_KEPT {
            let Some(old) = rewind.kept.pop_front() else {
                break;
            };
            if let Some(Some(image)) = rewind.captures.remove(&old)
                && !rewind
                    .shown
                    .as_ref()
                    .is_some_and(|shown| Arc::ptr_eq(shown, &image))
            {
                cx.drop_image(image, None);
            }
        }
        cx.notify();
    }

    /// The visit whose capture the card shows: the selected hit's while
    /// searching, else the page in front.
    fn shows_visit(&self, visit: i64) -> bool {
        if self.rewind.searched.is_some() {
            self.rewind
                .hits
                .get(self.rewind.hit)
                .is_some_and(|hit| hit.visit == visit)
        } else {
            self.front_visit().is_some_and(|front| front.id == visit)
        }
    }

    pub(super) fn step(&mut self, forward: bool, by_stretch: bool, cx: &mut Context<Self>) {
        let Some(day) = self.rewind.day.clone() else {
            return;
        };
        if let Some(at) = day.step(self.rewind.playhead, forward, by_stretch) {
            self.set_playhead(at, true, cx);
        }
    }

    pub(super) fn go_to_day(&mut self, step: i64, cx: &mut Context<Self>) {
        let Some(day) = &self.rewind.day else {
            return;
        };
        let start = midnight(day.start + step * DAY_MS + DAY_MS / 2, self.rewind.offset);
        let before_first = day.first.is_none_or(|first| start + DAY_MS <= first);
        if start <= self.rewind.today() && !(step < 0 && before_first) {
            self.load_day(start, None, cx);
        }
    }

    pub(super) fn go_to_end(&mut self, last: bool, cx: &mut Context<Self>) {
        let Some(day) = self.rewind.day.clone() else {
            return;
        };
        let at = if last && day.start == self.rewind.today() {
            Some(now())
        } else if last {
            day.visits.last().map(|visit| visit.start)
        } else {
            day.visits.first().map(|visit| visit.start)
        };
        if let Some(at) = at {
            self.set_playhead(at, true, cx);
            self.rewind.at_now = last && day.start == self.rewind.today();
        }
    }

    pub(super) fn rewind_query_changed(&mut self, cx: &mut Context<Self>) {
        if !self.in_rewind() {
            return;
        }
        self.rewind.search += 1;
        self.rewind.popover = None;
        let query = self.query_text.trim().to_string();
        let Some(profile) = self
            .data
            .rewind
            .profile
            .clone()
            .filter(|_| !query.is_empty())
        else {
            self.rewind.hits.clear();
            self.rewind.searched = None;
            cx.notify();
            return;
        };
        let search = self.rewind.search;
        let policy = self.data.rewind.policy.clone();
        let hide = self.data.rewind.deleting.clone();
        let words = query.clone();
        let read = cx.background_spawn(async move {
            Store::open_read(&profile)
                .ok()
                .flatten()
                .and_then(|store| {
                    store
                        .ranked(Some(&words), (0, i64::MAX), None, HITS, 0, &policy)
                        .ok()
                })
                .unwrap_or_default()
                .into_iter()
                .filter(|hit| !hidden(&hide, hit.time))
                .map(|hit| {
                    let (excerpt, marks) = marked(&hit.excerpt);
                    Hit {
                        visit: hit.visit,
                        time: hit.time,
                        title: hit.title,
                        url: hit.url,
                        excerpt,
                        marks,
                    }
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let mut hits = read.await;
            hits.sort_by_key(|hit| -hit.time);
            let _ = this.update(cx, |view, cx| {
                if view.rewind.search == search {
                    crate::log(&format!(
                        "ui: rewind search found {}, first {}",
                        hits.len(),
                        hits.first().map_or("none", |hit| hit.url.as_str())
                    ));
                    view.rewind.hits = hits;
                    view.rewind.searched = Some(query);
                    view.select_hit(0, cx);
                }
            });
        })
        .detach();
    }

    /// Shows a hit: its capture, and the playhead on it, reading its day
    /// when it is another.
    pub(super) fn select_hit(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(hit) = self.rewind.hits.get(index) else {
            cx.notify();
            return;
        };
        self.rewind.hit = index;
        let (time, visit) = (hit.time, hit.visit);
        self.want_capture(visit, cx);
        let start = midnight(time, self.rewind.offset);
        if self
            .rewind
            .day
            .as_ref()
            .is_some_and(|day| day.start == start)
        {
            self.set_playhead(time, false, cx);
        } else {
            self.load_day(start, Some(time), cx);
        }
        cx.notify();
    }

    pub(super) fn rewind_move(&mut self, step: isize, cx: &mut Context<Self>) {
        if self.searching() {
            if !self.rewind.hits.is_empty() {
                let next =
                    (self.rewind.hit as isize + step).clamp(0, self.rewind.hits.len() as isize - 1);
                self.select_hit(next as usize, cx);
            }
            return;
        }
        let tabs = self.moment_tabs().len();
        if tabs == 0 {
            return;
        }
        let at = self
            .rewind
            .picked
            .or_else(|| self.front_row())
            .map_or(-1, |at| at as isize);
        self.rewind.picked = Some((at + step).clamp(0, tabs as isize - 1) as usize);
        cx.notify();
    }

    /// Enter: in the search, puts the playhead on the hit and clears the
    /// search; otherwise opens the row, or the page you were on.
    pub(super) fn rewind_open(&mut self, cx: &mut Context<Self>) {
        if self.searching() {
            if let Some(hit) = self.rewind.hits.get(self.rewind.hit) {
                let time = hit.time;
                self.clear_rewind_search(cx);
                self.set_playhead(time, true, cx);
            }
            return;
        }
        let tabs = self.moment_tabs();
        let row = self.rewind.picked.or_else(|| self.front_row());
        if let Some(url) = row.and_then(|row| tabs.get(row)).map(|tab| tab.url.clone()) {
            self.call(cx, move |shell, cx| shell.open_history_page(&url, cx));
        }
    }

    fn clear_rewind_search(&mut self, cx: &mut Context<Self>) {
        self.query.update(cx, |input, cx| input.set_text("", cx));
        self.query_text.clear();
        self.rewind.hits.clear();
        self.rewind.searched = None;
        self.rewind.refocus = Some(Refocus::Page);
        cx.notify();
    }

    /// Esc on Rewind, in order: a popover closes, the search clears, the
    /// playhead goes back to now. False when the Library should close.
    pub(super) fn rewind_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.in_rewind() {
            return false;
        }
        if self.rewind.popover.take().is_some() {
            self.rewind.refocus = Some(Refocus::Page);
            cx.notify();
            return true;
        }
        if self.searching() {
            self.clear_rewind_search(cx);
            return true;
        }
        let today = self.rewind.today();
        if self.rewind.at_now {
            return false;
        }
        if self
            .rewind
            .day
            .as_ref()
            .is_some_and(|day| day.start == today)
        {
            self.set_playhead(now(), true, cx);
            self.rewind.at_now = true;
        } else {
            self.load_day(today, None, cx);
        }
        true
    }

    pub(super) fn ask_rewind(&mut self, cx: &mut Context<Self>) {
        let question = self.query_text.trim().to_string();
        if !self.in_rewind() || !self.data.rewind.ask || question.is_empty() {
            self.open_selected(cx);
            return;
        }
        self.call(cx, move |shell, cx| shell.ask_rewind(question, cx));
    }

    pub(super) fn turn_rewind(&mut self, change: RewindChange, cx: &mut Context<Self>) {
        self.rewind.popover = None;
        self.call(cx, move |shell, cx| shell.set_rewind(change, cx));
    }

    /// The front page's row among the moment's tabs.
    pub(super) fn front_row(&self) -> Option<usize> {
        let front = self.front_visit()?;
        self.moment_tabs().iter().position(|tab| tab.id == front.id)
    }

    pub(super) fn front_visit(&self) -> Option<&DayVisit> {
        let day = self.rewind.day.as_ref()?;
        day.front(self.rewind.playhead)
            .map(|index| &day.visits[index])
    }

    pub(super) fn moment_tabs(&self) -> Vec<&DayVisit> {
        self.rewind
            .day
            .as_ref()
            .map_or_else(Vec::new, |day| day.tabs_at(self.rewind.playhead))
    }

    pub(super) fn hue(&self, space: Option<u64>) -> f32 {
        let hues = &self.data.rewind.hues;
        space
            .and_then(|space| hues.iter().find(|(id, _)| *id == space))
            .or(hues.first())
            .map_or(42., |(_, hue)| *hue)
    }

    /// A stretch's name: the small model's when AI named it, or the rule's.
    pub(super) fn stretch_name(&self, stretch: &day::Stretch) -> (String, Option<String>) {
        match self.data.rewind.names.get(&stretch.key) {
            Some((name, line)) if self.data.rewind.ai => (name.clone(), Some(line.clone())),
            _ => (stretch.name.clone(), None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::marked;

    #[test]
    fn marks_become_ranges_of_the_plain_text() {
        let (text, marks) = marked("a \u{e000}TLB miss\u{e001} sends the \u{e000}TLB");
        assert_eq!(text, "a TLB miss sends the TLB");
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0], 2..10);
        assert_eq!(&text[marks[0].clone()], "TLB miss");
    }
}
