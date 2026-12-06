//! Bringing things over from other browsers, as setup's import screens see
//! it (docs/research/2026-12-04-browser-import.md).
//!
//! The types mirror the engine's import JSON (`import_sources` and
//! `import_status` in jaal_engine.h, ABI 1.12), so the engine's answers
//! deserialize straight into them. [`Importer`] is what the screens drive:
//! [`FakeImporter`] stands in with the design's data until the engine's
//! import lands, [`NoImporter`] is a build that can't import.

use serde::Deserialize;
use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

use jaal_engine::{ArcItem, Engine, Error, ImportExtension, ImportWhat, Window};

use crate::look::{Dot, Look, NEW_SPACE_COLORS};
use crate::sidebar::{Layout, Node, Saved, Space};

/// What `import_sources` answers.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Sources {
    #[serde(default)]
    pub default_browser: Option<String>,
    #[serde(default)]
    pub last_used_browser: Option<String>,
    #[serde(default)]
    pub browsers: Vec<Browser>,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Browser {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub default: bool,
    /// Seconds since 1970.
    #[serde(default)]
    pub last_active: i64,
    /// What `import_start` can bring: "bookmarks", "history",
    /// "search_engine", "sidebar" (Arc's spaces), and in the fake also
    /// "tabs", "extensions" and "passwords".
    #[serde(default)]
    pub items: Vec<String>,
    #[serde(default)]
    pub profiles: Vec<Profile>,
    /// How many spaces its sidebar holds, when known before importing.
    #[serde(default)]
    pub spaces: Option<u32>,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub dir: String,
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub last_used: bool,
    #[serde(default)]
    pub last_active: i64,
    /// -1 when unknown.
    #[serde(default = "unknown")]
    pub bookmarks: i64,
    #[serde(default = "unknown")]
    pub history: i64,
    /// "none", "readable", "locked", "primary_password" or "unknown".
    #[serde(default)]
    pub passwords: String,
    /// Counts the engine doesn't give yet; the fake does.
    #[serde(default)]
    pub tabs: Option<i64>,
    #[serde(default)]
    pub extensions: Option<i64>,
    #[serde(default)]
    pub password_count: Option<i64>,
    #[serde(default)]
    pub app_bound_password_count: Option<i64>,
    #[serde(default)]
    pub has_sidebar: bool,
    #[serde(default)]
    pub spaces: Option<i64>,
    #[serde(default)]
    pub webstore_extensions: Vec<ImportExtension>,
}

fn unknown() -> i64 {
    -1
}

impl Browser {
    pub fn can(&self, item: &str) -> bool {
        self.items.iter().any(|have| have == item)
    }

    /// The profile the user used last, which setup picks first.
    pub fn last_used_profile(&self) -> Option<&Profile> {
        self.profiles
            .iter()
            .find(|profile| profile.last_used)
            .or_else(|| {
                self.profiles
                    .iter()
                    .max_by_key(|profile| profile.last_active)
            })
    }

    /// Whether `profile`'s saved passwords take a CSV the user exports:
    /// it has some, and they can't come straight over (Chrome's app-bound
    /// ones, or Zen's behind a Primary Password).
    pub fn locks_passwords_of(&self, profile: &Profile) -> bool {
        profile.passwords != "none" && !(self.can("passwords") && profile.passwords == "readable")
    }

    /// Whether any profile's saved passwords take a CSV.
    pub fn locks_passwords(&self) -> bool {
        self.profiles
            .iter()
            .any(|profile| self.locks_passwords_of(profile))
    }

    /// Firefox and Zen use Firefox add-ons.
    pub fn is_gecko(&self) -> bool {
        matches!(self.id.as_str(), "firefox" | "zen")
    }
}

/// One import: a browser's profile and what to bring, `import_start`'s
/// request.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Request {
    pub browser: String,
    pub profile: String,
    pub items: Vec<String>,
}

/// What `import_status` answers.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// "idle", "running" or "done".
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub browser: String,
    #[serde(default)]
    pub profile: String,
    #[serde(default)]
    pub items: Vec<ItemStatus>,
    #[serde(default)]
    pub search_engine: Option<String>,
    #[serde(default)]
    pub sidebar: Option<Sidebar>,
    #[serde(default)]
    pub passwords_csv: Option<String>,
    #[serde(default)]
    pub passwords: Option<PasswordResult>,
    #[serde(default)]
    pub error: String,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ItemStatus {
    pub item: String,
    /// "waiting", "running", "done" or "failed".
    pub state: String,
    #[serde(default)]
    pub done: i64,
    #[serde(default)]
    pub skipped: i64,
    /// -1 while unknown.
    #[serde(default = "unknown")]
    pub total: i64,
    #[serde(default)]
    pub error: String,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct PasswordResult {
    #[serde(default)]
    pub added: i64,
    #[serde(default)]
    pub kept: i64,
}

/// Arc's sidebar as the engine reads it from StorableSidebar.json.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Sidebar {
    #[serde(default)]
    pub favorites: Vec<SidebarTab>,
    #[serde(default)]
    pub spaces: Vec<SidebarSpace>,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SidebarTab {
    #[serde(default)]
    pub title: String,
    pub url: String,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SidebarSpace {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub emoji: Option<String>,
    /// `#rrggbb`, the first one primary.
    #[serde(default)]
    pub colors: Vec<String>,
    #[serde(default)]
    pub intensity: Option<f32>,
    #[serde(default)]
    pub noise: Option<f32>,
    #[serde(default)]
    pub items: Vec<SidebarItem>,
    #[serde(default)]
    pub today: Vec<SidebarTab>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SidebarItem {
    Tab {
        #[serde(default)]
        title: String,
        url: String,
    },
    Folder {
        #[serde(default)]
        title: String,
        #[serde(default)]
        items: Vec<SidebarItem>,
    },
}

/// What the setup screens call. Every call is quick; the work runs off the
/// UI thread and [`Importer::status`] is polled.
pub trait Importer {
    /// The browsers found on this PC, or None while still looking.
    fn sources(&mut self) -> Option<Sources>;
    fn start(&mut self, request: &Request) -> Result<(), String>;
    fn passwords_csv(&mut self, path: &Path) -> Result<(), String>;
    fn status(&mut self) -> Status;
}

pub struct EngineImporter {
    engine: Engine,
    window: Option<Window>,
    scanning: bool,
}

impl EngineImporter {
    pub fn new(engine: Engine, window: Option<Window>) -> Self {
        let scanning = engine
            .scan_imports()
            .inspect_err(|error| {
                crate::log(&format!("ui: setup could not scan for browsers: {error}"));
            })
            .is_ok();
        Self {
            engine,
            window,
            scanning,
        }
    }
}

impl Importer for EngineImporter {
    fn sources(&mut self) -> Option<Sources> {
        if !self.scanning {
            return Some(Sources::default());
        }
        let sources = match self.engine.import_sources() {
            Ok(sources) => sources,
            Err(Error::Cancelled) => return None,
            Err(error) => {
                crate::log(&format!(
                    "ui: setup could not read browser sources: {error}"
                ));
                return Some(Sources::default());
            }
        };
        Some(Sources {
            default_browser: (!sources.default_browser.is_empty())
                .then_some(sources.default_browser),
            last_used_browser: (!sources.last_used_browser.is_empty())
                .then_some(sources.last_used_browser),
            browsers: sources
                .browsers
                .into_iter()
                .map(|browser| {
                    let mut items: Vec<_> = browser
                        .items
                        .into_iter()
                        .map(|what| what.as_str().into())
                        .collect();
                    if browser
                        .profiles
                        .iter()
                        .any(|profile| !profile.webstore_extensions.is_empty())
                    {
                        items.push("extensions".into());
                    }
                    Browser {
                        id: browser.id,
                        name: browser.name,
                        default: browser.default,
                        last_active: browser.last_active as i64,
                        items,
                        profiles: browser
                            .profiles
                            .into_iter()
                            .map(|profile| Profile {
                                dir: profile.dir,
                                name: profile.name,
                                email: profile.email,
                                last_used: profile.last_used,
                                last_active: profile.last_active as i64,
                                bookmarks: profile.bookmarks,
                                history: profile.history,
                                passwords: profile.passwords,
                                password_count: profile.password_count,
                                app_bound_password_count: profile.app_bound_password_count,
                                has_sidebar: profile.has_sidebar,
                                spaces: profile.spaces,
                                extensions: Some(profile.webstore_extensions.len() as i64),
                                webstore_extensions: profile.webstore_extensions,
                                tabs: None,
                            })
                            .collect(),
                        spaces: None,
                    }
                })
                .collect(),
        })
    }

    fn start(&mut self, request: &Request) -> Result<(), String> {
        let items = request
            .items
            .iter()
            .map(|what| match what.as_str() {
                "bookmarks" => Ok(ImportWhat::Bookmarks),
                "history" => Ok(ImportWhat::History),
                "search_engine" => Ok(ImportWhat::SearchEngine),
                "sidebar" => Ok(ImportWhat::Sidebar),
                "extensions" => Ok(ImportWhat::Extensions),
                "passwords" => Ok(ImportWhat::Passwords),
                _ => Err(format!("unsupported import item {what}")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.engine
            .start_import(self.window, &request.browser, &request.profile, &items)
            .map_err(|error| match error {
                Error::Denied => "denied".into(),
                _ => error.to_string(),
            })
    }

    fn passwords_csv(&mut self, path: &Path) -> Result<(), String> {
        self.engine
            .import_passwords_csv(self.window, path)
            .map_err(|error| error.to_string())
    }

    fn status(&mut self) -> Status {
        let status = match self.engine.import_status() {
            Ok(status) => status,
            Err(error) => {
                return Status {
                    error: error.to_string(),
                    ..Status::default()
                };
            }
        };
        Status {
            state: status.state,
            browser: status.browser,
            profile: status.profile,
            items: status
                .items
                .into_iter()
                .map(|item| ItemStatus {
                    item: item.item.as_str().into(),
                    state: item.state,
                    done: item.done.into(),
                    skipped: item.skipped.into(),
                    total: item.total,
                    error: item.error,
                })
                .collect(),
            search_engine: (!status.search_engine.is_empty()).then_some(status.search_engine),
            sidebar: status.sidebar.map(|sidebar| Sidebar {
                favorites: sidebar
                    .favorites
                    .into_iter()
                    .map(|tab| SidebarTab {
                        title: tab.title,
                        url: tab.url,
                    })
                    .collect(),
                spaces: sidebar
                    .spaces
                    .into_iter()
                    .map(|space| SidebarSpace {
                        title: space.title,
                        emoji: (!space.emoji.is_empty()).then_some(space.emoji),
                        colors: space.colors,
                        intensity: space.intensity.map(|n| n as f32),
                        noise: space.noise.map(|n| n as f32),
                        items: space.items.into_iter().map(SidebarItem::from).collect(),
                        today: space
                            .today
                            .into_iter()
                            .map(|page| SidebarTab {
                                url: page.url,
                                title: page.title,
                            })
                            .collect(),
                    })
                    .collect(),
            }),
            passwords_csv: status.passwords_csv,
            passwords: status.passwords.map(|result| PasswordResult {
                added: result.added.into(),
                kept: result.kept.into(),
            }),
            error: status.error,
        }
    }
}

impl From<ArcItem> for SidebarItem {
    fn from(item: ArcItem) -> Self {
        match item {
            ArcItem::Tab { title, url, .. } => Self::Tab { title, url },
            ArcItem::Folder { title, items } => Self::Folder {
                title,
                items: items.into_iter().map(Self::from).collect(),
            },
        }
    }
}

/// A build without import: nothing is found, and setup says so.
pub struct NoImporter;

impl Importer for NoImporter {
    fn sources(&mut self) -> Option<Sources> {
        Some(Sources::default())
    }
    fn start(&mut self, _: &Request) -> Result<(), String> {
        Err("this build can't import".into())
    }
    fn passwords_csv(&mut self, _: &Path) -> Result<(), String> {
        Err("this build can't import".into())
    }
    fn status(&mut self) -> Status {
        Status {
            state: "idle".into(),
            ..Status::default()
        }
    }
}

/// The design's browsers (docs/design/proposals/2026-12-04-onboarding-a.html),
/// with an import that takes a few seconds. For working on the screens
/// before the engine imports; `JAAL_UI_FAKE_IMPORT=1` turns it on.
pub struct FakeImporter {
    sources: Sources,
    running: Option<(Request, Instant)>,
    csv: Option<(String, i64, Instant)>,
    /// How long one profile's import takes.
    pub length: Duration,
}

/// Where each kind finishes, as a share of the fake import: the design's
/// `TYPES[].end`.
const FAKE_ENDS: [(&str, f32); 7] = [
    ("tabs", 0.30),
    ("sidebar", 0.38),
    ("bookmarks", 0.55),
    ("search_engine", 0.6),
    ("passwords", 0.7),
    ("history", 0.88),
    ("extensions", 1.0),
];

impl Default for FakeImporter {
    fn default() -> Self {
        Self::new(fake_sources(now_seconds()))
    }
}

impl FakeImporter {
    pub fn new(sources: Sources) -> Self {
        FakeImporter {
            sources,
            running: None,
            csv: None,
            length: Duration::from_millis(5000),
        }
    }

    fn total(&self, request: &Request, item: &str) -> i64 {
        let browser = self
            .sources
            .browsers
            .iter()
            .find(|b| b.id == request.browser);
        let profile = browser.and_then(|b| b.profiles.iter().find(|p| p.dir == request.profile));
        let Some(profile) = profile else {
            return 0;
        };
        match item {
            "tabs" => profile.tabs.unwrap_or(0),
            "bookmarks" => profile.bookmarks.max(0),
            "history" => profile.history.max(0),
            "extensions" => profile.extensions.unwrap_or(0),
            "passwords" => profile.password_count.unwrap_or(0),
            "sidebar" => browser.and_then(|b| b.spaces).unwrap_or(0) as i64,
            _ => 1,
        }
    }
}

impl Importer for FakeImporter {
    fn sources(&mut self) -> Option<Sources> {
        Some(self.sources.clone())
    }

    fn start(&mut self, request: &Request) -> Result<(), String> {
        if self.is_running() {
            return Err("denied: another import runs".into());
        }
        self.running = Some((request.clone(), Instant::now()));
        Ok(())
    }

    fn passwords_csv(&mut self, path: &Path) -> Result<(), String> {
        let rows = count_csv_rows(&std::fs::read_to_string(path).map_err(|e| e.to_string())?);
        self.csv = Some((path.display().to_string(), rows, Instant::now()));
        Ok(())
    }

    fn status(&mut self) -> Status {
        if let Some((path, rows, since)) = &self.csv {
            let done = since.elapsed() > Duration::from_millis(600);
            return Status {
                state: if done { "done" } else { "running" }.into(),
                passwords_csv: Some(path.clone()),
                passwords: Some(PasswordResult {
                    added: *rows,
                    kept: 0,
                }),
                ..Status::default()
            };
        }
        let Some((request, since)) = &self.running else {
            return Status {
                state: "idle".into(),
                ..Status::default()
            };
        };
        let share = since.elapsed().as_secs_f32() / self.length.as_secs_f32();
        let items = request
            .items
            .iter()
            .map(|item| {
                let end = FAKE_ENDS
                    .iter()
                    .find(|(kind, _)| kind == item)
                    .map_or(1., |(_, end)| *end);
                let part = (share / end).min(1.);
                let total = self.total(request, item);
                ItemStatus {
                    item: item.clone(),
                    state: if part >= 1. { "done" } else { "running" }.into(),
                    done: (total as f32 * part).round() as i64,
                    skipped: 0,
                    total,
                    error: String::new(),
                }
            })
            .collect::<Vec<_>>();
        let done = items.iter().all(|item| item.state == "done");
        let sidebar = (done && request.items.iter().any(|item| item == "sidebar"))
            .then(|| fake_sidebar(&request.browser));
        Status {
            state: if done { "done" } else { "running" }.into(),
            browser: request.browser.clone(),
            profile: request.profile.clone(),
            items,
            search_engine: (request.browser == "chrome" && done).then(|| "Google".into()),
            sidebar,
            ..Status::default()
        }
    }
}

impl FakeImporter {
    fn is_running(&mut self) -> bool {
        self.status().state == "running"
    }
}

pub fn now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| time.as_secs() as i64)
        .unwrap_or(0)
}

/// Rows in a password CSV, without its header. A quoted field may hold a
/// line break, so this counts records, not lines.
pub fn count_csv_rows(text: &str) -> i64 {
    let mut rows = 0;
    let mut quoted = false;
    let mut row_has_text = false;
    for ch in text.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                row_has_text = true;
            }
            '\n' if !quoted => {
                if row_has_text {
                    rows += 1;
                }
                row_has_text = false;
            }
            '\r' => {}
            _ => row_has_text = true,
        }
    }
    if row_has_text {
        rows += 1;
    }
    (rows - 1).max(0)
}

const DAY: i64 = 86_400;

fn profile(dir: &str, name: &str, email: &str, counts: [i64; 5], passwords: &str) -> Profile {
    let [tabs, bookmarks, history, extensions, password_count] = counts;
    Profile {
        dir: dir.into(),
        name: name.into(),
        email: email.into(),
        last_used: dir == "Default",
        last_active: 0,
        bookmarks,
        history,
        passwords: passwords.into(),
        tabs: Some(tabs),
        extensions: Some(extensions),
        password_count: Some(password_count),
        ..Profile::default()
    }
}

/// The design's five browsers, with `now` for their "used" times.
pub fn fake_sources(now: i64) -> Sources {
    let chromium = |more: &[&str]| {
        let mut items: Vec<String> = [
            "tabs",
            "bookmarks",
            "history",
            "extensions",
            "search_engine",
        ]
        .iter()
        .map(|item| item.to_string())
        .collect();
        items.extend(more.iter().map(|item| item.to_string()));
        items
    };
    let gecko = || {
        ["tabs", "bookmarks", "history", "extensions", "passwords"]
            .iter()
            .map(|item| item.to_string())
            .collect::<Vec<_>>()
    };
    Sources {
        default_browser: Some("chrome".into()),
        last_used_browser: Some("chrome".into()),
        browsers: vec![
            Browser {
                id: "chrome".into(),
                name: "Chrome".into(),
                default: true,
                last_active: now - 3_600,
                items: chromium(&[]),
                profiles: vec![
                    profile(
                        "Default",
                        "Personal",
                        "maya.rao@gmail.com",
                        [21, 380, 12_900, 7, 160],
                        "locked",
                    ),
                    profile(
                        "Profile 1",
                        "Work",
                        "maya@lokha.app",
                        [8, 32, 1_308, 2, 26],
                        "locked",
                    ),
                ],
                spaces: None,
            },
            Browser {
                id: "arc".into(),
                name: "Arc".into(),
                default: false,
                last_active: now - DAY - 3_600,
                items: chromium(&["sidebar", "passwords"]),
                profiles: vec![profile(
                    "Default",
                    "Default",
                    "",
                    [37, 96, 3_410, 5, 61],
                    "readable",
                )],
                spaces: Some(4),
            },
            Browser {
                id: "zen".into(),
                name: "Zen".into(),
                default: false,
                last_active: now - 6 * DAY,
                items: {
                    let mut items = gecko();
                    items.push("sidebar".into());
                    items
                },
                profiles: vec![profile(
                    "Default",
                    "Default",
                    "",
                    [21, 40, 1_880, 4, 22],
                    "readable",
                )],
                spaces: Some(3),
            },
            Browser {
                id: "edge".into(),
                name: "Edge".into(),
                default: false,
                last_active: now - 21 * DAY,
                items: chromium(&[]),
                profiles: vec![profile(
                    "Default",
                    "Profile 1",
                    "",
                    [7, 58, 2_210, 2, 40],
                    "locked",
                )],
                spaces: None,
            },
            Browser {
                id: "firefox".into(),
                name: "Firefox".into(),
                default: false,
                last_active: now - 250 * DAY,
                items: gecko(),
                profiles: vec![profile(
                    "default-release",
                    "default-release",
                    "",
                    [4, 210, 5_120, 3, 75],
                    "unknown",
                )],
                spaces: None,
            },
        ],
    }
}

/// The spaces the design's Arc and Zen hold.
pub fn fake_sidebar(browser: &str) -> Sidebar {
    let tab = |title: &str, url: &str| SidebarItem::Tab {
        title: title.into(),
        url: url.into(),
    };
    let space =
        |title: &str, emoji: Option<&str>, color: &str, items: Vec<SidebarItem>| SidebarSpace {
            title: title.into(),
            emoji: emoji.map(String::from),
            colors: vec![color.into()],
            intensity: Some(0.5),
            noise: Some(0.2),
            items,
            today: Vec::new(),
        };
    match browser {
        "zen" => Sidebar {
            favorites: Vec::new(),
            spaces: vec![
                space(
                    "Focus",
                    None,
                    "#4f8fd8",
                    vec![tab("Zen docs", "https://docs.zen-browser.app/")],
                ),
                space("Study", None, "#3aa58c", Vec::new()),
                space("Fun", None, "#d0608e", Vec::new()),
            ],
        },
        _ => Sidebar {
            favorites: vec![
                SidebarTab {
                    title: "Figma".into(),
                    url: "https://www.figma.com/".into(),
                },
                SidebarTab {
                    title: "YouTube".into(),
                    url: "https://www.youtube.com/".into(),
                },
            ],
            spaces: vec![
                space(
                    "Studio",
                    Some("🎨"),
                    "#9a6ee6",
                    vec![
                        SidebarItem::Folder {
                            title: "Design".into(),
                            items: vec![
                                tab(
                                    "Onboarding · Figma",
                                    "https://www.figma.com/file/onboarding",
                                ),
                                tab("Type scale", "https://typescale.com/"),
                            ],
                        },
                        tab("Linear", "https://linear.app/"),
                    ],
                ),
                space(
                    "Side projects",
                    Some("🚀"),
                    "#3ba55c",
                    vec![tab("GitHub", "https://github.com/")],
                ),
                space("Reading", Some("📚"), "#d79a2b", Vec::new()),
                space("Home", None, "#e05a5a", Vec::new()),
            ],
        },
    }
}

/// "used today", "used yesterday", "last week", "3 weeks ago", "in March".
pub fn when(last_active: i64, now: i64) -> String {
    if last_active <= 0 {
        return String::new();
    }
    let days = (now - last_active).max(0) / DAY;
    match days {
        0 => "used today".into(),
        1 => "used yesterday".into(),
        2..=6 => format!("{days} days ago"),
        7..=13 => "last week".into(),
        14..=59 => format!("{} weeks ago", days / 7),
        _ => {
            const MONTHS: [&str; 12] = [
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ];
            // Days since 1970 to a civil month (Howard Hinnant's algorithm).
            let z = last_active / DAY + 719_468;
            let era = z.div_euclid(146_097);
            let doe = z - era * 146_097;
            let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let month = if mp < 10 { mp + 3 } else { mp - 9 };
            format!("in {}", MONTHS[(month - 1) as usize])
        }
    }
}

/// The kinds the screens show, in the order they finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Tabs,
    Spaces,
    Bookmarks,
    History,
    Extensions,
    Passwords,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Tabs,
        Kind::Spaces,
        Kind::Bookmarks,
        Kind::History,
        Kind::Extensions,
        Kind::Passwords,
    ];

    /// The engine's item name.
    pub fn item(self) -> &'static str {
        match self {
            Kind::Tabs => "tabs",
            Kind::Spaces => "sidebar",
            Kind::Bookmarks => "bookmarks",
            Kind::History => "history",
            Kind::Extensions => "extensions",
            Kind::Passwords => "passwords",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Tabs => "Open and pinned tabs",
            Kind::Spaces => "Spaces",
            Kind::Bookmarks => "Bookmarks",
            Kind::History => "History",
            Kind::Extensions => "Extensions",
            Kind::Passwords => "Passwords",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Kind::Tabs => "setup/tabs.svg",
            Kind::Spaces => "setup/planet.svg",
            Kind::Bookmarks => "setup/bookmark.svg",
            Kind::History => "setup/clock.svg",
            Kind::Extensions => "setup/puzzle.svg",
            Kind::Passwords => "setup/key.svg",
        }
    }
}

/// Several imports one after another (the engine runs one at a time), and
/// what they add up to.
#[derive(Default)]
pub struct Run {
    queue: VecDeque<Request>,
    current: Option<Request>,
    /// Statuses of the imports that finished.
    finished: Vec<Status>,
    /// The running import's last status.
    latest: Option<Status>,
    /// Imports that couldn't run or ended in an error, to try again.
    failed: Vec<(Request, String)>,
}

/// One kind's progress across the run.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Count {
    pub done: i64,
    pub skipped: i64,
    pub total: i64,
    pub finished: bool,
}

impl Run {
    pub fn new(requests: Vec<Request>) -> Self {
        Run {
            queue: requests.into(),
            ..Run::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty() && self.current.is_none() && self.finished.is_empty()
    }

    pub fn is_done(&self) -> bool {
        self.queue.is_empty() && self.current.is_none()
    }

    /// Moves the run on: reads the running import's status and starts the
    /// next when it ends. Returns whether anything changed.
    pub fn poll(&mut self, importer: &mut dyn Importer) -> bool {
        if let Some(request) = &self.current {
            let mut status = importer.status();
            let ended = status.state != "running";
            let changed = self.latest.as_ref() != Some(&status);
            if ended {
                if status.state == "done" && status.error.is_empty() {
                    let mut retry = request.clone();
                    retry.items.clear();
                    let mut error = String::new();
                    status.items.retain(|item| {
                        if item.state != "failed" {
                            return true;
                        }
                        retry.items.push(item.item.clone());
                        if error.is_empty() || item.error == "locked" {
                            error.clone_from(&item.error);
                        }
                        false
                    });
                    if !retry.items.is_empty() {
                        self.failed.push((retry, error));
                    }
                    self.finished.push(status);
                } else {
                    crate::log(&format!(
                        "ui: setup import of {} ended: {}",
                        request.browser, status.error
                    ));
                    self.failed.push((request.clone(), status.error));
                }
                self.latest = None;
                self.current = None;
            } else {
                self.latest = Some(status);
            }
            if !ended {
                return changed;
            }
        }
        while let Some(request) = self.queue.pop_front() {
            match importer.start(&request) {
                Ok(()) => {
                    self.current = Some(request);
                    return true;
                }
                // Another import (a password file) is running: wait for it.
                Err(error) if error.contains("denied") => {
                    self.queue.push_front(request);
                    return false;
                }
                Err(error) => {
                    crate::log(&format!("ui: setup could not import {request:?}: {error}"));
                    self.failed.push((request, error));
                }
            }
        }
        true
    }

    /// The browsers that couldn't be read, once each.
    pub fn failed_browsers(&self) -> Vec<String> {
        let mut browsers: Vec<String> = Vec::new();
        for (request, _) in &self.failed {
            if !browsers.contains(&request.browser) {
                browsers.push(request.browser.clone());
            }
        }
        browsers
    }

    pub fn failure_reason(&self, browser: &str) -> &str {
        self.failed
            .iter()
            .filter(|(request, _)| request.browser == browser)
            .map(|(_, error)| error.as_str())
            .max_by_key(|error| match *error {
                "locked" => 3,
                "primary_password" => 2,
                "missing" | "Invalid" => 1,
                _ => 0,
            })
            .unwrap_or_default()
    }

    /// Puts what failed back in the queue.
    pub fn retry_failed(&mut self) {
        for (request, _) in self.failed.drain(..) {
            self.queue.push_back(request);
        }
    }

    fn statuses(&self) -> impl Iterator<Item = &Status> {
        self.finished.iter().chain(self.latest.iter())
    }

    /// One kind across every import of the run, queued ones counted as not
    /// started.
    pub fn count(&self, kind: Kind) -> Count {
        let item = kind.item();
        let mut count = Count {
            finished: true,
            ..Count::default()
        };
        let mut seen = false;
        for status in self.statuses() {
            for one in status.items.iter().filter(|one| one.item == item) {
                seen = true;
                count.done += one.done.max(0);
                count.skipped += one.skipped.max(0);
                count.total += one.total.max(0);
                count.finished &= one.state == "done" || one.state == "failed";
            }
        }
        let waiting = self
            .current
            .iter()
            .filter(|_| self.latest.is_none())
            .chain(self.queue.iter())
            .any(|request| request.items.iter().any(|one| one == item));
        if waiting {
            count.finished = false;
            seen = true;
        }
        if !seen {
            count.finished = false;
        }
        count
    }

    /// The spaces the run's sidebars brought, with the browser each came
    /// from.
    pub fn sidebars(&self) -> Vec<(String, Sidebar)> {
        self.finished
            .iter()
            .filter_map(|status| {
                status
                    .sidebar
                    .clone()
                    .map(|sidebar| (status.browser.clone(), sidebar))
            })
            .collect()
    }

    pub fn search_engine(&self) -> Option<String> {
        self.statuses()
            .find_map(|status| status.search_engine.clone())
    }
}

/// `#rrggbb` as a color on the pad (look.rs).
pub fn dot_of_hex(hex: &str) -> Option<Dot> {
    let hex = hex.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let channel = |at: usize| {
        u8::from_str_radix(&hex[at..at + 2], 16)
            .ok()
            .map(|v| v as f32 / 255.)
    };
    let (r, g, b) = (channel(0)?, channel(2)?, channel(4)?);
    let (_, chroma, hue) = crate::theme::to_oklch(r, g, b);
    // The pad's strongest is 0.17 chroma; Arc's colors are often stronger.
    let y = (1. - chroma / 0.17).clamp(0.05, 1.);
    Some(Dot(hue.rem_euclid(360.) / 360., y))
}

/// Arc's or Zen's spaces as jaal spaces, after the layout's own. Pinned
/// tabs and folders keep their tree, favorites join jaal's favorites, and a
/// space's colors, intensity and grain become its look.
pub fn add_sidebar(layout: &mut Layout, sidebar: &Sidebar) -> Vec<crate::sidebar::Id> {
    let mut added = Vec::new();
    for space in &sidebar.spaces {
        // Importing again adds only what isn't there: a space with the same
        // name takes the pinned pages it lacks, and no second space is made.
        let title = space.title.trim();
        if !title.is_empty()
            && let Some(existing) = layout
                .spaces
                .iter()
                .position(|have| have.name.eq_ignore_ascii_case(title))
        {
            let mut have = Vec::new();
            urls(&layout.spaces[existing].pinned, &mut have);
            let missing = without_urls(&space.items, &have);
            let pinned = nodes(layout, &missing);
            layout.spaces[existing].pinned.extend(pinned);
            continue;
        }
        let id = layout.new_id();
        let mut look = Look::new(
            space
                .colors
                .first()
                .and_then(|hex| dot_of_hex(hex))
                .unwrap_or(NEW_SPACE_COLORS[layout.spaces.len() % NEW_SPACE_COLORS.len()]),
        );
        look.colors.extend(
            space
                .colors
                .iter()
                .skip(1)
                .take(crate::look::MAX_COLORS - 1)
                .filter_map(|hex| dot_of_hex(hex)),
        );
        // Arc's intensity spans the dial, as Zen maps it.
        if let Some(intensity) = space.intensity {
            look.opacity = (0.25 + intensity.clamp(0., 1.) * 0.55).max(crate::look::MIN_OPACITY);
        }
        if let Some(noise) = space.noise {
            look.grain = noise.clamp(0., 1.);
        }
        let icon = match space.emoji.as_deref().filter(|emoji| !emoji.is_empty()) {
            Some(emoji) => format!("emoji:{emoji}"),
            None => next_planet(layout),
        };
        let pinned = nodes(layout, &space.items);
        let name = if space.title.trim().is_empty() {
            format!("Space {}", layout.spaces.len() + 1)
        } else {
            space.title.trim().to_string()
        };
        layout.spaces.push(Space {
            id,
            name,
            icon,
            look,
            pinned,
        });
        added.push(id);
    }
    for favorite in &sidebar.favorites {
        if layout.favorites.iter().any(|have| have.url == favorite.url) {
            continue;
        }
        let id = layout.new_id();
        layout.favorites.push(Saved {
            id,
            url: favorite.url.clone(),
            title: favorite.title.clone(),
        });
    }
    added
}

/// Every page address in a pinned tree.
fn urls(nodes: &[Node], out: &mut Vec<String>) {
    for node in nodes {
        match node {
            Node::Item(saved) => out.push(saved.url.clone()),
            Node::Folder { children, .. } => urls(children, out),
        }
    }
}

/// The items whose pages aren't in `have`; folders keep what's new in them.
fn without_urls(items: &[SidebarItem], have: &[String]) -> Vec<SidebarItem> {
    items
        .iter()
        .filter_map(|item| match item {
            SidebarItem::Tab { url, .. } => (!have.contains(url)).then(|| item.clone()),
            SidebarItem::Folder { title, items } => {
                let items = without_urls(items, have);
                (!items.is_empty()).then(|| SidebarItem::Folder {
                    title: title.clone(),
                    items,
                })
            }
        })
        .collect()
}

fn next_planet(layout: &Layout) -> String {
    crate::space_icon::PLANETS
        .iter()
        .map(|kind| format!("planet:{kind}"))
        .find(|icon| !layout.spaces.iter().any(|space| space.icon == *icon))
        .unwrap_or_else(|| crate::space_icon::DEFAULT.into())
}

fn nodes(layout: &mut Layout, items: &[SidebarItem]) -> Vec<Node> {
    items
        .iter()
        .map(|item| match item {
            SidebarItem::Tab { title, url } => Node::Item(Saved {
                id: layout.new_id(),
                url: url.clone(),
                title: title.clone(),
            }),
            SidebarItem::Folder { title, items } => {
                let id = layout.new_id();
                Node::Folder {
                    id,
                    title: title.clone(),
                    open: false,
                    children: nodes(layout, items),
                    color: Default::default(),
                }
            }
        })
        .collect()
}

/// A browser's other profiles as empty spaces: Chrome's "Work" next to
/// "Personal". Spaces with the same name aren't made twice.
pub fn add_profile_spaces(layout: &mut Layout, names: &[String]) -> Vec<crate::sidebar::Id> {
    let mut added = Vec::new();
    for name in names {
        if layout.spaces.iter().any(|space| space.name == *name) {
            continue;
        }
        let id = layout.add_space();
        if let Some(space) = layout.space_mut(id) {
            space.name = name.clone();
        }
        added.push(id);
    }
    added
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engines_sources_json_reads() {
        let json = r#"{"default_browser": "chrome", "last_used_browser": "arc",
          "browsers": [{"id": "chrome", "name": "Chrome", "data_dir": "C:\\x", "default": true,
            "last_active": 1733300000, "items": ["bookmarks", "history", "search_engine"],
            "profiles": [{"dir": "Default", "name": "Work", "email": "a@b.c", "avatar_file": "",
              "avatar_index": 26, "last_used": true, "last_active": 1733300000,
              "bookmarks": 12, "history": 340, "passwords": "locked"}]}]}"#;
        let sources: Sources = serde_json::from_str(json).unwrap();
        assert_eq!(sources.last_used_browser.as_deref(), Some("arc"));
        let chrome = &sources.browsers[0];
        assert!(chrome.can("history") && !chrome.can("sidebar"));
        assert!(chrome.locks_passwords());
        assert_eq!(chrome.last_used_profile().unwrap().bookmarks, 12);
        assert_eq!(chrome.profiles[0].tabs, None);
    }

    #[test]
    fn the_engines_status_json_reads_with_arcs_sidebar() {
        let json = r##"{"state": "done", "browser": "arc", "profile": "Default",
          "items": [{"item": "bookmarks", "state": "done", "done": 3, "total": 12, "error": ""}],
          "search_engine": "Kagi",
          "sidebar": {"favorites": [{"title": "Figma", "url": "https://figma.com/", "profile": "Default"}],
            "spaces": [{"id": "1", "title": "Work", "emoji": "💼", "profile": "Default",
              "colors": ["#ff8800"], "intensity": 0.5, "noise": null, "overlay": null,
              "items": [{"kind": "tab", "title": "A", "url": "https://a.com/", "renamed": false},
                        {"kind": "folder", "title": "F", "items": [{"kind": "tab", "title": "B", "url": "https://b.com/"}]}]}]}}"##;
        let status: Status = serde_json::from_str(json).unwrap();
        assert_eq!(status.search_engine.as_deref(), Some("Kagi"));
        let sidebar = status.sidebar.unwrap();
        assert_eq!(sidebar.spaces[0].emoji.as_deref(), Some("💼"));
        assert_eq!(sidebar.spaces[0].noise, None);
        assert!(
            matches!(&sidebar.spaces[0].items[1], SidebarItem::Folder { items, .. } if items.len() == 1)
        );
    }

    #[test]
    fn arc_spaces_become_jaal_spaces_with_their_tree_and_colors() {
        let mut layout = Layout::default();
        let added = add_sidebar(&mut layout, &fake_sidebar("arc"));
        assert_eq!(added.len(), 4);
        let names: Vec<&str> = layout
            .spaces
            .iter()
            .map(|space| space.name.as_str())
            .collect();
        assert_eq!(
            names,
            ["Personal", "Studio", "Side projects", "Reading", "Home"]
        );
        let studio = layout.space(added[0]).unwrap();
        assert_eq!(studio.icon, "emoji:🎨");
        // #9a6ee6 is violet: about 300° in OKLCH.
        assert!(
            (studio.look.hue() - 300.).abs() < 15.,
            "hue {}",
            studio.look.hue()
        );
        assert!((studio.look.opacity - 0.525).abs() < 0.001);
        match &studio.pinned[0] {
            Node::Folder {
                title,
                children,
                open,
                ..
            } => {
                assert_eq!(title, "Design");
                assert_eq!(children.len(), 2);
                assert!(!open);
            }
            other => panic!("expected a folder, got {other:?}"),
        }
        // A space without an emoji takes a planet no other space has.
        let home = layout.space(added[3]).unwrap();
        assert!(home.icon.starts_with("planet:"));
        assert_eq!(layout.favorites.len(), 2);
        // IDs stay unique across everything that was added.
        let mut ids = vec![];
        for space in &layout.spaces {
            ids.push(space.id);
            collect(&space.pinned, &mut ids);
        }
        ids.extend(layout.favorites.iter().map(|f| f.id));
        let count = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), count);
    }

    fn collect(nodes: &[Node], ids: &mut Vec<u64>) {
        for node in nodes {
            ids.push(node.id());
            if let Node::Folder { children, .. } = node {
                collect(children, ids);
            }
        }
    }

    #[test]
    fn importing_the_same_favorites_twice_keeps_one() {
        let mut layout = Layout::default();
        add_sidebar(&mut layout, &fake_sidebar("arc"));
        add_sidebar(
            &mut layout,
            &Sidebar {
                favorites: fake_sidebar("arc").favorites,
                spaces: vec![],
            },
        );
        assert_eq!(layout.favorites.len(), 2);
    }

    #[test]
    fn other_profiles_become_empty_spaces_once() {
        let mut layout = Layout::default();
        let added = add_profile_spaces(&mut layout, &["Work".into(), "Personal".into()]);
        assert_eq!(added.len(), 1, "Personal is already there");
        assert_eq!(layout.space(added[0]).unwrap().name, "Work");
    }

    #[test]
    fn times_read_as_the_design_writes_them() {
        let now = 1_796_000_000; // 2026-11-30
        assert_eq!(when(now - 100, now), "used today");
        assert_eq!(when(now - DAY - 5, now), "used yesterday");
        assert_eq!(when(now - 8 * DAY, now), "last week");
        assert_eq!(when(now - 21 * DAY, now), "3 weeks ago");
        assert_eq!(when(1_773_000_000, now), "in March"); // 2026-03-08
        assert_eq!(when(0, now), "");
    }

    #[test]
    fn password_csv_rows_skip_the_header_and_respect_quotes() {
        let csv = "name,url,username,password,note\r\na,https://a/,u,p,\r\nb,https://b/,u,\"p\nq\",\"x\"\r\n";
        assert_eq!(count_csv_rows(csv), 2);
        assert_eq!(count_csv_rows("name,url,username,password\n"), 0);
    }

    #[test]
    fn a_run_imports_profiles_one_after_another_and_adds_them_up() {
        let mut importer = FakeImporter::new(fake_sources(0));
        importer.length = Duration::from_millis(30);
        let items = vec!["bookmarks".to_string(), "history".into()];
        let mut run = Run::new(vec![
            Request {
                browser: "chrome".into(),
                profile: "Default".into(),
                items: items.clone(),
            },
            Request {
                browser: "chrome".into(),
                profile: "Profile 1".into(),
                items,
            },
        ]);
        run.poll(&mut importer);
        assert!(!run.count(Kind::Bookmarks).finished);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !run.is_done() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
            run.poll(&mut importer);
        }
        assert!(run.is_done());
        let bookmarks = run.count(Kind::Bookmarks);
        assert_eq!(
            (bookmarks.done, bookmarks.total, bookmarks.finished),
            (412, 412, true)
        );
        assert_eq!(run.count(Kind::History).total, 14_208);
        assert!(!run.count(Kind::Extensions).finished, "never asked for");
    }

    #[test]
    fn a_build_without_import_finds_nothing() {
        let mut importer = NoImporter;
        assert!(importer.sources().unwrap().browsers.is_empty());
        let mut run = Run::new(vec![Request {
            browser: "x".into(),
            profile: "y".into(),
            items: vec![],
        }]);
        run.poll(&mut importer);
        assert!(run.is_done());
        assert_eq!(run.failed_browsers(), ["x"]);
        run.retry_failed();
        assert!(!run.is_done(), "queued again");
    }

    #[test]
    fn importing_arcs_spaces_twice_adds_nothing_the_second_time() {
        let mut layout = Layout::default();
        add_sidebar(&mut layout, &fake_sidebar("arc"));
        let once = serde_json::to_string(&layout.spaces).unwrap();
        let spaces = layout.spaces.len();
        let added = add_sidebar(&mut layout, &fake_sidebar("arc"));
        assert!(added.is_empty());
        assert_eq!(layout.spaces.len(), spaces);
        assert_eq!(serde_json::to_string(&layout.spaces).unwrap(), once);
        // A page Arc gained since is added to its space, once.
        let mut more = fake_sidebar("arc");
        if let SidebarItem::Folder { items, .. } = &mut more.spaces[0].items[0] {
            items.push(SidebarItem::Tab {
                title: "New".into(),
                url: "https://new.example/".into(),
            });
        }
        add_sidebar(&mut layout, &more);
        add_sidebar(&mut layout, &more);
        let mut all = Vec::new();
        urls(&layout.space(layout.spaces[1].id).unwrap().pinned, &mut all);
        assert_eq!(
            all.iter()
                .filter(|url| *url == "https://new.example/")
                .count(),
            1
        );
    }
}
