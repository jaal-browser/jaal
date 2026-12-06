//! The Library's records include the Journal of
//! closed and archived tabs, Later (snoozed tabs) and Saved. Saved as JSON
//! in the profile's folder, next to the sidebar's file.
//!
//! No AI: a closed tab is one task, holding the pages it went through. A
//! task is named after the search that started it, or the page that was in
//! front longest, until the user renames it. Where the user stopped is the
//! last page the tab showed.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::sidebar::Id;

const VERSION: u32 = 1;
const FILE: &str = "jaal-library.json";
/// A Today tab no one looked at for this long goes to the Library, as in
/// Arc.
pub const ARCHIVE_AFTER_SECS: i64 = 12 * 60 * 60;
/// After this many snoozes the toast offers to close the tab instead.
pub const SNOOZES_BEFORE_CLOSE: u32 = 3;
/// The Journal forgets tasks older than this.
const KEEP_SECS: i64 = 90 * 24 * 60 * 60;

/// A page a tab showed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Page {
    pub url: String,
    pub title: String,
    /// How long it was in front, in seconds.
    #[serde(default)]
    pub front_secs: u64,
}

/// How a task got its name.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Named {
    /// After the search that started it.
    Search,
    /// After the page that was in front longest.
    Longest,
    /// The user renamed it.
    You,
}

/// Why a task left the sidebar.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum How {
    Closed,
    /// No one looked at it for ARCHIVE_AFTER_SECS.
    Archived,
    Snoozed,
}

/// When a snoozed task comes back.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Later {
    /// Unix seconds.
    pub wake: i64,
    /// What the menu called it, such as "Tomorrow 9:00".
    pub label: String,
    /// How many times this page has been snoozed.
    pub count: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Task {
    pub id: Id,
    pub title: String,
    pub named: Named,
    /// The space the tab was in.
    pub space: Id,
    /// Its pages in the order the tab showed them; the last is where the
    /// user stopped.
    pub pages: Vec<Page>,
    /// Unix seconds: when the tab opened and when it left.
    pub opened: i64,
    pub closed: i64,
    pub how: How,
    #[serde(default)]
    pub later: Option<Later>,
    #[serde(default)]
    snooze_count: u32,
    #[serde(default)]
    pub saved: bool,
}

impl Task {
    /// The page to open again: the last one the tab showed.
    pub fn last_page(&self) -> Option<&Page> {
        self.pages.last()
    }

    fn snooze_count(&self) -> u32 {
        // Earlier files kept the count only on the pending wake.
        self.snooze_count
            .max(self.later.as_ref().map_or(0, |later| later.count))
    }

    pub fn clear_later(&mut self) {
        self.snooze_count = self.snooze_count();
        self.later = None;
    }

    /// Minutes between opening and closing, for "40 min".
    pub fn minutes(&self) -> i64 {
        ((self.closed - self.opened) / 60).max(0)
    }
}

/// The search terms in a search results page's URL, for the engines people
/// use most.
pub fn search_query(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let (host, path_and_query) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.trim_start_matches("www.");
    let key = match host {
        h if h.starts_with("google.") && path_and_query.starts_with("search") => "q",
        "bing.com" if path_and_query.starts_with("search") => "q",
        "duckduckgo.com" => "q",
        "search.brave.com" if path_and_query.starts_with("search") => "q",
        "kagi.com" if path_and_query.starts_with("search") => "q",
        "search.yahoo.com" => "p",
        _ => return None,
    };
    let (_, query) = path_and_query.split_once('?')?;
    let value = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, _)| *name == key)?
        .1;
    let text = percent_decode(&value.replace('+', " "));
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(&text[index + 1..index + 3], 16)
        {
            out.push(byte);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A task's name by the rules: the first search in it, or else the page
/// that was in front longest (the first of equals), or else its last page.
pub fn name_for(pages: &[Page]) -> (String, Named) {
    if let Some(query) = pages.iter().find_map(|page| search_query(&page.url)) {
        return (query, Named::Search);
    }
    let longest = pages
        .iter()
        .filter(|page| search_query(&page.url).is_none())
        .fold(None::<&Page>, |best, page| match best {
            Some(best) if best.front_secs >= page.front_secs => Some(best),
            _ => Some(page),
        });
    let title = longest
        .map(|page| {
            if page.title.trim().is_empty() {
                page.url.clone()
            } else {
                page.title.clone()
            }
        })
        .unwrap_or_default();
    (title, Named::Longest)
}

/// The Library's file.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Library {
    pub version: u32,
    pub next_id: Id,
    /// Newest last.
    pub tasks: Vec<Task>,
}

impl Default for Library {
    fn default() -> Self {
        Library {
            version: VERSION,
            next_id: 1,
            tasks: Vec::new(),
        }
    }
}

impl Library {
    pub fn path(profile_dir: &Path) -> PathBuf {
        profile_dir.join(FILE)
    }

    /// The saved Library, or an empty one when there is none or it can't be
    /// read.
    pub fn load(path: &Path) -> Library {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Library>(&text).ok())
            .filter(|library| library.version == VERSION)
            .unwrap_or_default()
    }

    /// Writes the file whole, through a temporary name.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, text)?;
        std::fs::rename(&temporary, path)
    }

    /// Records a tab that left the sidebar, with the pages it showed, and
    /// returns its task's ID. Nothing is recorded for a tab that never
    /// showed a page.
    pub fn record(
        &mut self,
        space: Id,
        pages: Vec<Page>,
        opened: i64,
        closed: i64,
        how: How,
    ) -> Option<Id> {
        let pages: Vec<Page> = pages
            .into_iter()
            .filter(|page| is_journal_url(&page.url))
            .collect();
        if pages.is_empty() {
            return None;
        }
        let snooze_count = if how == How::Snoozed {
            pages.last().map_or(0, |page| self.snoozes_of(&page.url))
        } else {
            0
        };
        let (title, named) = name_for(&pages);
        let id = self.next_id;
        self.next_id += 1;
        self.tasks.push(Task {
            id,
            title,
            named,
            space,
            pages,
            opened,
            closed,
            how,
            later: None,
            snooze_count,
            saved: false,
        });
        // Old tasks go, unless the user saved them or they are waiting.
        self.tasks
            .retain(|task| task.saved || task.later.is_some() || closed - task.closed < KEEP_SECS);
        Some(id)
    }

    pub fn task(&self, id: Id) -> Option<&Task> {
        self.tasks.iter().find(|task| task.id == id)
    }

    pub fn task_mut(&mut self, id: Id) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|task| task.id == id)
    }

    pub fn snooze(&mut self, id: Id, wake: i64, label: &str) -> Option<u32> {
        let page = self.task(id)?.last_page()?;
        let count = self.snoozes_of(&page.url).saturating_add(1);
        let task = self.task_mut(id)?;
        task.snooze_count = count;
        task.later = Some(Later {
            wake,
            label: label.to_string(),
            count,
        });
        Some(count)
    }

    pub fn rename(&mut self, id: Id, title: &str) {
        let title = title.trim();
        if let Some(task) = self.task_mut(id)
            && !title.is_empty()
        {
            task.title = title.to_string();
            task.named = Named::You;
        }
    }

    pub fn forget(&mut self, id: Id) -> Option<Task> {
        let index = self.tasks.iter().position(|task| task.id == id)?;
        Some(self.tasks.remove(index))
    }

    /// Snoozed tasks whose time has come, taken out of Later. They stay in
    /// the Journal.
    pub fn wake_due(&mut self, now: i64) -> Vec<Task> {
        let mut due = Vec::new();
        for task in &mut self.tasks {
            if task.later.as_ref().is_some_and(|later| later.wake <= now) {
                let woken = task.clone();
                task.clear_later();
                due.push(woken);
            }
        }
        due
    }

    /// The tasks in Later, the soonest first.
    pub fn waiting(&self) -> Vec<&Task> {
        let mut waiting: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|task| task.later.is_some())
            .collect();
        waiting.sort_by_key(|task| task.later.as_ref().map(|later| later.wake));
        waiting
    }

    /// The highest snooze count among tasks for the same URL.
    pub fn snoozes_of(&self, url: &str) -> u32 {
        self.tasks
            .iter()
            .filter(|task| task.last_page().is_some_and(|page| page.url == url))
            .map(Task::snooze_count)
            .max()
            .unwrap_or(0)
    }

    /// Tasks whose words match every word of `query`, newest first.
    pub fn search(&self, query: &str) -> Vec<&Task> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        self.tasks
            .iter()
            .rev()
            .filter(|task| {
                let text = std::iter::once(task.title.as_str())
                    .chain(
                        task.pages
                            .iter()
                            .flat_map(|page| [page.title.as_str(), page.url.as_str()]),
                    )
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase();
                words.iter().all(|word| text.contains(word.as_str()))
            })
            .collect()
    }
}

/// Pages worth keeping: not a new tab or a browser page.
fn is_journal_url(url: &str) -> bool {
    !(url.is_empty()
        || url == "about:blank"
        || url.starts_with("chrome://")
        || url.starts_with("chrome-extension://")
        || url.starts_with("devtools://"))
}

// Times ---------------------------------------------------------------------

/// Now, in Unix seconds.
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

/// How far local time is ahead of UTC, in seconds, now.
pub fn local_offset() -> i64 {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
        // GetTimeZoneInformation's answer while daylight saving time is on.
        const TIME_ZONE_ID_DAYLIGHT: u32 = 2;
        // SAFETY: the struct is plain data the call fills in.
        let mut zone: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
        let which = unsafe { GetTimeZoneInformation(&mut zone) };
        let mut bias = zone.Bias;
        if which == TIME_ZONE_ID_DAYLIGHT {
            bias += zone.DaylightBias;
        } else {
            bias += zone.StandardBias;
        }
        -(bias as i64) * 60
    }
    #[cfg(target_os = "macos")]
    {
        objc2_foundation::NSTimeZone::localTimeZone().secondsFromGMT() as i64
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        0
    }
}

/// A snooze the tab menu offers: its label, when it wakes, and that time
/// as the menu shows it at the right ("6:00 PM", "Mon 9:00 AM").
#[derive(Debug, Clone, PartialEq)]
pub struct SnoozeChoice {
    pub label: String,
    pub wake: i64,
    pub when: String,
}

const DAY: i64 = 24 * 60 * 60;
const HOUR: i64 = 60 * 60;
/// "Indefinitely": the task waits in Later until it is opened.
pub const NEVER: i64 = i64::MAX;

/// What a waiting task's line says.
pub fn comes_back(later: &Later) -> String {
    if later.wake == NEVER {
        "Waits in Later until you open it".into()
    } else {
        format!("Comes back {}", later.label.to_lowercase())
    }
}

/// The tab menu's snoozes at `now` (Unix seconds) with local time `offset`
/// seconds ahead of UTC: in an hour, in 3 hours, this evening (until
/// 17:00), tomorrow at 9, this weekend (Saturday at 9, before the weekend),
/// next week (Monday at 9) and indefinitely.
pub fn snooze_choices(now: i64, offset: i64) -> Vec<SnoozeChoice> {
    let local = now + offset;
    let midnight = local.div_euclid(DAY) * DAY;
    let hour = (local - midnight) / HOUR;
    // 1970-01-01 was a Thursday; 0 is Sunday.
    let weekday = (local.div_euclid(DAY) + 4).rem_euclid(7);
    let at = |days: i64, hour: i64| midnight + days * DAY + hour * HOUR - offset;
    let choice = |label: &str, wake: i64, with_day: bool| SnoozeChoice {
        label: label.into(),
        wake,
        when: if with_day {
            format!("{} {}", weekday_short(wake, offset), clock_12(wake, offset))
        } else {
            clock_12(wake, offset)
        },
    };
    let mut choices = vec![
        choice("In 1 hour", now + HOUR, false),
        choice("In 3 hours", now + 3 * HOUR, false),
    ];
    if hour < 17 {
        choices.push(choice("This evening", at(0, 18), false));
    }
    choices.push(choice("Tomorrow", at(1, 9), false));
    // Monday to Thursday: the weekend is a day or more away.
    if (1..=4).contains(&weekday) {
        choices.push(choice("This weekend", at(6 - weekday, 9), true));
    }
    let to_monday = (8 - weekday) % 7;
    choices.push(choice(
        "Next week",
        at(if to_monday == 0 { 7 } else { to_monday }, 9),
        true,
    ));
    choices.push(SnoozeChoice {
        label: "Indefinitely".into(),
        wake: NEVER,
        when: String::new(),
    });
    choices
}

/// "1:05 AM", local.
pub fn clock_12(when: i64, offset: i64) -> String {
    let local = (when + offset).rem_euclid(DAY);
    let (hour, minute) = (local / HOUR, (local % HOUR) / 60);
    let shown = match hour % 12 {
        0 => 12,
        other => other,
    };
    format!(
        "{shown}:{minute:02} {}",
        if hour < 12 { "AM" } else { "PM" }
    )
}

fn weekday_short(when: i64, offset: i64) -> &'static str {
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
        [((when + offset).div_euclid(DAY) + 4).rem_euclid(7) as usize]
}

/// "today", "yesterday", or the weekday or date, for the Journal's days.
pub fn day_label(when: i64, now: i64, offset: i64) -> String {
    let day = (when + offset).div_euclid(DAY);
    let today = (now + offset).div_euclid(DAY);
    match today - day {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ][(day + 4).rem_euclid(7) as usize]
            .into(),
        _ => {
            let (year, month, date) = civil_from_days(day);
            let months = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            let this_year = civil_from_days(today).0;
            if year == this_year {
                format!("{} {date}", months[month as usize - 1])
            } else {
                format!("{} {date}, {year}", months[month as usize - 1])
            }
        }
    }
}

/// "14:10", local.
pub fn clock(when: i64, offset: i64) -> String {
    let local = (when + offset).rem_euclid(DAY);
    format!("{}:{:02}", local / HOUR, (local % HOUR) / 60)
}

/// Year, month and day of a day count since 1970-01-01 (Howard Hinnant's
/// algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(url: &str, title: &str, front_secs: u64) -> Page {
        Page {
            url: url.into(),
            title: title.into(),
            front_secs,
        }
    }

    #[test]
    fn a_task_is_named_after_the_search_that_started_it() {
        let pages = vec![
            page(
                "https://www.google.com/search?q=ds-160+photo%20requirements&hl=en",
                "ds-160 - Google Search",
                20,
            ),
            page("https://travel.state.gov/photos", "Photo requirements", 600),
        ];
        assert_eq!(
            name_for(&pages),
            ("ds-160 photo requirements".to_string(), Named::Search)
        );
    }

    #[test]
    fn without_a_search_a_task_is_named_after_its_longest_page() {
        let pages = vec![
            page("https://rtings.com/a", "The best 4k monitors", 120),
            page("https://rtings.com/b", "Dell U2724D review", 900),
            page("https://reddit.com/c", "Is the coating grainy?", 300),
        ];
        assert_eq!(
            name_for(&pages),
            ("Dell U2724D review".to_string(), Named::Longest)
        );
    }

    #[test]
    fn searches_are_read_from_the_engines_people_use() {
        assert_eq!(
            search_query("https://duckduckgo.com/?q=lisbon+3+days"),
            Some("lisbon 3 days".into())
        );
        assert_eq!(
            search_query("https://www.bing.com/search?form=x&q=rust%20pin"),
            Some("rust pin".into())
        );
        assert_eq!(search_query("https://www.google.com/maps?q=lisbon"), None);
        assert_eq!(search_query("https://example.com/?q=nope"), None);
    }

    #[test]
    fn a_tab_with_only_new_tab_pages_leaves_nothing() {
        let mut library = Library::default();
        let nothing = library.record(
            1,
            vec![
                page("about:blank", "", 5),
                page("chrome://newtab/", "New Tab", 3),
            ],
            0,
            60,
            How::Closed,
        );
        assert_eq!(nothing, None);
        assert!(library.tasks.is_empty());
        let id = library
            .record(
                1,
                vec![
                    page("about:blank", "", 5),
                    page("https://example.com/", "Example", 3),
                ],
                0,
                60,
                How::Closed,
            )
            .unwrap();
        assert_eq!(library.task(id).unwrap().pages.len(), 1);
    }

    #[test]
    fn a_renamed_task_says_so() {
        let mut library = Library::default();
        let id = library
            .record(
                1,
                vec![page("https://a.example/", "A", 1)],
                0,
                1,
                How::Closed,
            )
            .unwrap();
        library.rename(id, "  Visa  ");
        let task = library.task(id).unwrap();
        assert_eq!((task.title.as_str(), task.named), ("Visa", Named::You));
        library.rename(id, "   ");
        assert_eq!(library.task(id).unwrap().title, "Visa");
    }

    #[test]
    fn snoozed_tasks_wake_once_and_leave_later() {
        let mut library = Library::default();
        let id = library
            .record(
                1,
                vec![page("https://a.example/", "A", 1)],
                0,
                10,
                How::Snoozed,
            )
            .unwrap();
        library.task_mut(id).unwrap().later = Some(Later {
            wake: 100,
            label: "In 3 hours".into(),
            count: 1,
        });
        assert!(library.wake_due(99).is_empty());
        assert_eq!(library.waiting().len(), 1);
        let woken = library.wake_due(100);
        assert_eq!(woken.len(), 1);
        assert!(library.waiting().is_empty());
        assert!(library.wake_due(200).is_empty());
        // Still in the Journal.
        assert!(library.task(id).is_some());
    }

    #[test]
    fn snooze_count_survives_wake_undo_and_a_reload() {
        const URL: &str = "https://a.example/";
        let mut library = Library::default();
        let record = |library: &mut Library, now| {
            library
                .record(1, vec![page(URL, "A", 1)], now, now, How::Snoozed)
                .unwrap()
        };
        // A pending snooze written by an older version has only Later.count.
        let first = record(&mut library, 10);
        library.task_mut(first).unwrap().later = Some(Later {
            wake: 100,
            label: "Later".into(),
            count: 1,
        });
        let mut legacy = serde_json::to_value(&library).unwrap();
        legacy["tasks"][0]
            .as_object_mut()
            .unwrap()
            .remove("snooze_count");
        let mut library: Library = serde_json::from_value(legacy).unwrap();
        assert_eq!(library.wake_due(100)[0].id, first);
        assert_eq!(library.snoozes_of(URL), 1);

        let second = record(&mut library, 110);
        assert_eq!(library.snooze(second, 200, "Later"), Some(2));
        library.task_mut(second).unwrap().clear_later();
        assert!(library.waiting().is_empty());
        let mut library: Library =
            serde_json::from_str(&serde_json::to_string(&library).unwrap()).unwrap();

        // Recording a new snooze can prune both older journal entries.
        let third = record(&mut library, 200 + KEEP_SECS);
        assert!(library.task(second).is_none());
        assert_eq!(
            library.snooze(third, 300 + KEEP_SECS, "Later"),
            Some(SNOOZES_BEFORE_CLOSE)
        );
    }

    #[test]
    fn old_tasks_go_unless_saved_or_waiting() {
        let mut library = Library::default();
        let old = library
            .record(
                1,
                vec![page("https://old.example/", "Old", 1)],
                0,
                0,
                How::Closed,
            )
            .unwrap();
        let kept = library
            .record(
                1,
                vec![page("https://kept.example/", "Kept", 1)],
                0,
                0,
                How::Closed,
            )
            .unwrap();
        library.task_mut(kept).unwrap().saved = true;
        library.record(
            1,
            vec![page("https://new.example/", "New", 1)],
            0,
            KEEP_SECS + 1,
            How::Closed,
        );
        assert!(library.task(old).is_none());
        assert!(library.task(kept).is_some());
    }

    #[test]
    fn search_matches_every_word_in_titles_and_urls() {
        let mut library = Library::default();
        library.record(
            1,
            vec![page("https://linear.app/pricing", "Linear · Pricing", 1)],
            0,
            1,
            How::Closed,
        );
        library.record(
            1,
            vec![page("https://vercel.com/pricing", "Vercel", 1)],
            0,
            2,
            How::Closed,
        );
        let found = library.search("pricing linear");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Linear · Pricing");
        assert_eq!(library.search("pricing").len(), 2);
    }

    // 2026-12-02 (a Wednesday) at 14:10 UTC, in a zone two hours ahead.
    const WEDNESDAY: i64 = 1_796_220_600;

    #[test]
    fn the_snooze_menu_follows_the_clock_and_the_week() {
        let offset = 2 * HOUR;
        let choices = snooze_choices(WEDNESDAY, offset);
        let shown: Vec<(&str, &str)> = choices
            .iter()
            .map(|choice| (choice.label.as_str(), choice.when.as_str()))
            .collect();
        // 16:10 local on a Wednesday.
        assert_eq!(
            shown,
            [
                ("In 1 hour", "5:10 PM"),
                ("In 3 hours", "7:10 PM"),
                ("This evening", "6:00 PM"),
                ("Tomorrow", "9:00 AM"),
                ("This weekend", "Sat 9:00 AM"),
                ("Next week", "Mon 9:00 AM"),
                ("Indefinitely", ""),
            ]
        );
        let days =
            |wake: i64| (wake + offset).div_euclid(DAY) - (WEDNESDAY + offset).div_euclid(DAY);
        assert_eq!(days(choices[3].wake), 1);
        assert_eq!(days(choices[4].wake), 3);
        assert_eq!(days(choices[5].wake), 5);
        assert_eq!(choices[6].wake, NEVER);
        // After 17:00 the evening is gone; on a Saturday, so is the weekend.
        let evening = WEDNESDAY + 3 * HOUR;
        assert!(
            !snooze_choices(evening, offset)
                .iter()
                .any(|choice| choice.label == "This evening")
        );
        let saturday = WEDNESDAY + 3 * DAY;
        assert!(
            !snooze_choices(saturday, offset)
                .iter()
                .any(|choice| choice.label == "This weekend")
        );
        // From a Monday, next week is a week on.
        let monday = WEDNESDAY + 5 * DAY;
        let next = snooze_choices(monday, offset)
            .into_iter()
            .find(|choice| choice.label == "Next week")
            .unwrap();
        assert_eq!(
            (next.wake + offset).div_euclid(DAY) - (monday + offset).div_euclid(DAY),
            7
        );
        // Midnight and noon read as people say them.
        assert_eq!(clock_12(WEDNESDAY - 14 * HOUR - 10 * 60, 0), "12:00 AM");
        assert_eq!(clock_12(WEDNESDAY - 2 * HOUR - 10 * 60, 0), "12:00 PM");
    }

    #[test]
    fn an_indefinite_snooze_never_wakes() {
        let mut library = Library::default();
        let id = library
            .record(
                1,
                vec![page("https://a.example/", "A", 1)],
                0,
                10,
                How::Snoozed,
            )
            .unwrap();
        let later = Later {
            wake: NEVER,
            label: "Indefinitely".into(),
            count: 1,
        };
        assert_eq!(comes_back(&later), "Waits in Later until you open it");
        library.task_mut(id).unwrap().later = Some(later);
        assert!(library.wake_due(i64::MAX - 1).is_empty());
        assert_eq!(library.waiting().len(), 1);
    }

    #[test]
    fn days_read_as_people_say_them() {
        assert_eq!(day_label(WEDNESDAY, WEDNESDAY, 0), "Today");
        assert_eq!(day_label(WEDNESDAY - DAY, WEDNESDAY, 0), "Yesterday");
        assert_eq!(day_label(WEDNESDAY - 2 * DAY, WEDNESDAY, 0), "Monday");
        assert_eq!(day_label(WEDNESDAY - 20 * DAY, WEDNESDAY, 0), "Nov 12");
        assert_eq!(clock(WEDNESDAY, 2 * HOUR), "16:10");
    }

    #[test]
    fn a_library_survives_saving_and_a_bad_file_is_empty() {
        let dir = std::env::temp_dir().join(format!("jaal-library-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = Library::path(&dir);
        let mut library = Library::default();
        library.record(
            1,
            vec![page("https://a.example/", "A", 1)],
            0,
            1,
            How::Archived,
        );
        library.save(&path).unwrap();
        assert_eq!(Library::load(&path), library);
        std::fs::write(&path, "{ nope").unwrap();
        assert_eq!(Library::load(&path), Library::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
