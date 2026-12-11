use std::{
    collections::BTreeMap,
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{icons, look::Mode};

mod ai;
pub(crate) use ai::{AiSettings, ModelRef};

const VERSION: u32 = 1;
pub(crate) const APP_VERSION: &str = include_str!("../../../VERSION");

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct Settings {
    /// None preserves the theme chosen for each space, including at setup.
    pub theme: Option<Mode>,
    pub opaque: bool,
    pub archive: Archive,
    pub new_tabs_at_top: bool,
    /// App-wide, in the user data folder: providers are signed in once for
    /// every profile. Loaded by `load_ai`, saved by `AiSettings::save`.
    #[serde(skip)]
    pub ai: AiSettings,
    /// "Model for this space", by space ID. Spaces belong to a profile, so
    /// this stays in the profile's file. Absent: the app's default.
    pub space_models: BTreeMap<crate::sidebar::Id, ModelRef>,
    /// Before Settings → AI, one model for every provider, per profile.
    /// Read once into `ai.models` and never written again.
    #[serde(skip_serializing)]
    default_model: String,
    /// Clean up's AI switch before Settings → AI. Read once into
    /// `ai.enabled` and never written again.
    #[serde(skip_serializing)]
    ai_enabled: Option<bool>,
    pub rewind: crate::rewind::RecordingPolicy,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: None,
            opaque: false,
            archive: Archive::default(),
            new_tabs_at_top: true,
            ai: AiSettings::default(),
            space_models: BTreeMap::new(),
            default_model: String::new(),
            ai_enabled: None,
            rewind: crate::rewind::RecordingPolicy::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Archive {
    #[default]
    TwelveHours,
    OneDay,
    ThreeDays,
    OneWeek,
    Never,
}

impl Archive {
    pub fn seconds(self) -> Option<i64> {
        let hours = match self {
            Self::TwelveHours => return Some(crate::library::ARCHIVE_AFTER_SECS),
            Self::OneDay => 24,
            Self::ThreeDays => 72,
            Self::OneWeek => 168,
            Self::Never => return None,
        };
        Some(hours * 3600)
    }
}

#[derive(Deserialize, Serialize)]
struct File {
    #[serde(default)]
    version: u32,
    #[serde(flatten)]
    settings: Settings,
}

impl Settings {
    pub fn path(profile: &Path) -> PathBuf {
        profile.join("jaal-settings.json")
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let file: File = serde_json::from_slice(&bytes)?;
        match file.version {
            // An unversioned file uses the same fields. The next write adds
            // the version; absent fields take their current defaults.
            0 | VERSION => Ok(file.settings),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "settings were written by a newer version of jaal",
            )),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        // Settings are written on the UI thread. Chromium holds the profile
        // lock, so another process cannot write this profile at the same time.
        write_json(
            path,
            &File {
                version: VERSION,
                settings: self.clone(),
            },
        )
    }

    /// A profile's settings with the app's AI choices. On an error, the
    /// defaults and a message for Settings.
    pub fn load_profile(profile: &Path) -> (Self, Option<String>) {
        let mut errors = Vec::new();
        let mut settings = Self::load(&Self::path(profile)).unwrap_or_else(|error| {
            errors.push(format!("Could not read settings ({error})."));
            Self::default()
        });
        if let Err(error) = settings.load_ai(profile) {
            errors.push(format!("Could not read AI settings ({error})."));
        }
        errors.iter().for_each(|message| crate::log(message));
        (settings, errors.into_iter().next())
    }

    /// Reads the app-wide AI settings beside the profile folders. A profile
    /// from before them brings its default model along once.
    pub fn load_ai(&mut self, profile: &Path) -> io::Result<()> {
        self.ai = match std::fs::read(AiSettings::path(profile)) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let mut ai = AiSettings {
                    enabled: self.ai_enabled.take().unwrap_or(true),
                    ..AiSettings::default()
                };
                let model = std::mem::take(&mut self.default_model);
                if !model.is_empty() {
                    ai.models.insert(ai.provider.clone(), model);
                }
                ai
            }
            Err(error) => return Err(error),
        };
        Ok(())
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let temporary = path.with_extension("json.tmp");
    let result = (|| {
        let mut file = std::fs::File::create(&temporary)?;
        serde_json::to_writer_pretty(&mut file, value)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Section {
    #[default]
    General,
    Appearance,
    Tabs,
    Search,
    Privacy,
    Passwords,
    Extensions,
    Ai,
    Rewind,
    Updates,
    About,
}

impl Section {
    pub const ALL: [Self; 11] = [
        Self::General,
        Self::Appearance,
        Self::Tabs,
        Self::Search,
        Self::Privacy,
        Self::Rewind,
        Self::Passwords,
        Self::Extensions,
        Self::Ai,
        Self::Updates,
        Self::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Tabs => "Tabs & Spaces",
            Self::Search => "Search",
            Self::Privacy => "Privacy & Security",
            Self::Passwords => "Passwords",
            Self::Extensions => "Extensions",
            Self::Ai => "AI",
            Self::Rewind => "Rewind",
            Self::Updates => "Updates",
            Self::About => "About",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::General => icons::SITE,
            Self::Appearance => icons::SUN,
            Self::Tabs => icons::SPACES,
            Self::Search => icons::SEARCH,
            Self::Privacy => icons::LOCK,
            Self::Passwords => icons::BOOKMARK,
            Self::Extensions => icons::EXTENSION,
            Self::Ai => icons::SPARKLE,
            Self::Rewind => icons::REWIND,
            Self::Updates => icons::DOWNLOAD,
            Self::About => icons::ACTIVITY,
        }
    }

    /// Whether the section ends with a link to Chrome's own settings.
    pub fn chrome_advanced(self) -> bool {
        !matches!(self, Self::Ai | Self::Rewind)
    }

    pub fn chrome(self) -> &'static str {
        match self {
            Self::General => "chrome://settings/onStartup",
            Self::Appearance => "chrome://settings/appearance",
            Self::Tabs => "chrome://settings/manageProfile",
            Self::Search => "chrome://settings/searchEngines",
            Self::Privacy => "chrome://settings/privacy",
            Self::Passwords => "chrome://password-manager/settings",
            Self::Extensions => "chrome://extensions",
            Self::Ai | Self::Rewind => "chrome://settings",
            Self::Updates | Self::About => "chrome://version",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Setting {
    DefaultBrowser,
    Startup,
    Downloads,
    Theme,
    Transparency,
    SidebarSide,
    Compact,
    Archive,
    NewTabs,
    Spaces,
    Profiles,
    DefaultSearch,
    Bangs,
    Keywords,
    Autoplay,
    AdBlocking,
    ClearData,
    Cookies,
    Permissions,
    HttpsFirst,
    PasswordManager,
    SavePasswords,
    AgentAccess,
    AgentActivity,
    Import,
    Extensions,
    AiEnabled,
    Codex,
    Claude,
    DefaultModel,
    AiLastPick,
    SmallModel,
    AiThreads,
    AiBrowser,
    AiCleanup,
    Rewind,
    RewindRecord,
    RewindText,
    RewindCaptures,
    RewindSkipped,
    RewindStorage,
    AiOtherApps,
    AiTools,
    AiSkills,
    AiAgents,
    AiSites,
    AiData,
    Version,
    Channel,
    CheckUpdates,
    Chromium,
    Source,
}

pub(crate) struct Row {
    pub id: Setting,
    pub section: Section,
    pub label: &'static str,
    pub keywords: &'static str,
}

pub(crate) const ROWS: &[Row] = {
    use Section as Page;
    use Setting::*;
    &[
        Row {
            id: DefaultBrowser,
            section: Page::General,
            label: "Default browser",
            keywords: "system open links",
        },
        Row {
            id: Startup,
            section: Page::General,
            label: "On startup",
            keywords: "launch restore session new tab",
        },
        Row {
            id: Downloads,
            section: Page::General,
            label: "Downloads folder",
            keywords: "files save location directory",
        },
        Row {
            id: Theme,
            section: Page::Appearance,
            label: "Theme",
            keywords: "light dark system color",
        },
        Row {
            id: Transparency,
            section: Page::Appearance,
            label: "Transparency",
            keywords: "blur opaque glass",
        },
        Row {
            id: SidebarSide,
            section: Page::Appearance,
            label: "Sidebar side",
            keywords: "position left right",
        },
        Row {
            id: Compact,
            section: Page::Appearance,
            label: "Compact mode",
            keywords: "hide sidebar fullscreen",
        },
        Row {
            id: Archive,
            section: Page::Tabs,
            label: "Auto-archive Today tabs",
            keywords: "idle time library pinned close",
        },
        Row {
            id: NewTabs,
            section: Page::Tabs,
            label: "New tabs at the top",
            keywords: "today tab order newest",
        },
        Row {
            id: Spaces,
            section: Page::Tabs,
            label: "Spaces",
            keywords: "edit create workspace",
        },
        Row {
            id: Profiles,
            section: Page::Tabs,
            label: "Profiles",
            keywords: "account people profile name",
        },
        Row {
            id: DefaultSearch,
            section: Page::Search,
            label: "Default search engine",
            keywords: "google duckduckgo bing brave kagi",
        },
        Row {
            id: Bangs,
            section: Page::Search,
            label: "Bangs",
            keywords: "shortcuts site search exclamation",
        },
        Row {
            id: Keywords,
            section: Page::Search,
            label: "Custom keywords",
            keywords: "site search shortcuts engines",
        },
        Row {
            id: Autoplay,
            section: Page::Privacy,
            label: "Block autoplay",
            keywords: "audio video media play automatically",
        },
        Row {
            id: AdBlocking,
            section: Page::Privacy,
            label: "Ad blocking",
            keywords: "ads ublock origin trackers",
        },
        Row {
            id: ClearData,
            section: Page::Privacy,
            label: "Clear browsing data",
            keywords: "delete history cache cookies",
        },
        Row {
            id: Cookies,
            section: Page::Privacy,
            label: "Block third-party cookies",
            keywords: "tracking privacy cookies",
        },
        Row {
            id: Permissions,
            section: Page::Privacy,
            label: "Site permissions",
            keywords: "camera microphone location notifications",
        },
        Row {
            id: HttpsFirst,
            section: Page::Privacy,
            label: "HTTPS-first",
            keywords: "secure connections http warnings",
        },
        Row {
            id: PasswordManager,
            section: Page::Passwords,
            label: "Password manager",
            keywords: "chrome passwords passkeys credentials",
        },
        Row {
            id: SavePasswords,
            section: Page::Passwords,
            label: "Offer to save passwords",
            keywords: "passwords credentials",
        },
        Row {
            id: AgentAccess,
            section: Page::Passwords,
            label: "Agent access",
            keywords: "ai sign in logins codex claude vault allow never revoke lock",
        },
        Row {
            id: AgentActivity,
            section: Page::Passwords,
            label: "Agent activity",
            keywords: "ai sign in log history codex claude vault",
        },
        Row {
            id: Import,
            section: Page::Passwords,
            label: "Import passwords",
            keywords: "from another browser csv setup",
        },
        Row {
            id: Extensions,
            section: Page::Extensions,
            label: "Manage extensions",
            keywords: "add-ons installed web store",
        },
        Row {
            id: AiEnabled,
            section: Page::Ai,
            label: "AI",
            keywords: "turn off on ask clean up assistant",
        },
        Row {
            id: Codex,
            section: Page::Ai,
            label: "Codex",
            keywords: "provider sign in out chatgpt openai login account enable default",
        },
        Row {
            id: Claude,
            section: Page::Ai,
            label: "Claude Code",
            keywords: "provider sign in out anthropic login account enable default",
        },
        Row {
            id: DefaultModel,
            section: Page::Ai,
            label: "Default model",
            keywords: "threads ai model ask provider space reasoning thinking effort",
        },
        Row {
            id: AiLastPick,
            section: Page::Ai,
            label: "Use the last model and reasoning I picked",
            keywords: "remember default model reasoning thinking effort threads",
        },
        Row {
            id: SmallModel,
            section: Page::Ai,
            label: "Model for small jobs",
            keywords: "tab clean up titles fast ai model",
        },
        Row {
            id: AiThreads,
            section: Page::Ai,
            label: "Threads",
            keywords: "ask composer chat ai",
        },
        Row {
            id: AiBrowser,
            section: Page::Ai,
            label: "Browser use",
            keywords: "agent clicks forms tabs ai",
        },
        Row {
            id: AiCleanup,
            section: Page::Ai,
            label: "AI in Clean up",
            keywords: "tab cleanup tidy rules ai",
        },
        Row {
            id: AiOtherApps,
            section: Page::Ai,
            label: "Let other apps use jaal",
            keywords: "claude code codex agents cli mcp pairing",
        },
        Row {
            id: AiTools,
            section: Page::Ai,
            label: "Tools",
            keywords: "mcp servers tools ai sign in linear github",
        },
        Row {
            id: AiSkills,
            section: Page::Ai,
            label: "Skills",
            keywords: "skills skill.md slash commands instructions",
        },
        Row {
            id: AiAgents,
            section: Page::Ai,
            label: "Connected agents",
            keywords: "pairings apps claude code codex revoke",
        },
        Row {
            id: AiSites,
            section: Page::Ai,
            label: "Never for agents",
            keywords: "blocked sites bank agents browser use",
        },
        Row {
            id: AiData,
            section: Page::Ai,
            label: "What jaal sends",
            keywords: "ai privacy data openai anthropic",
        },
        Row {
            id: RewindRecord,
            section: Page::Rewind,
            label: "Record with Rewind",
            keywords: "rewind on off pause history timeline activity journal memory",
        },
        Row {
            id: RewindText,
            section: Page::Rewind,
            label: "Save page text for search",
            keywords: "rewind words full text index search",
        },
        Row {
            id: RewindCaptures,
            section: Page::Rewind,
            label: "Save a picture of each page",
            keywords: "rewind captures screenshots pictures images",
        },
        Row {
            id: RewindSkipped,
            section: Page::Rewind,
            label: "Sites Rewind skips",
            keywords: "rewind skip exclude never record private bank mail",
        },
        Row {
            id: Rewind,
            section: Page::Rewind,
            label: "Asking Rewind",
            keywords: "rewind ask ai questions threads",
        },
        Row {
            id: RewindStorage,
            section: Page::Rewind,
            label: "Space used",
            keywords: "rewind disk storage size delete erase clear everything",
        },
        Row {
            id: Version,
            section: Page::Updates,
            label: "Installed version",
            keywords: "release update",
        },
        Row {
            id: Channel,
            section: Page::Updates,
            label: "Update channel",
            keywords: "stable alpha beta",
        },
        Row {
            id: CheckUpdates,
            section: Page::Updates,
            label: "Check for updates",
            keywords: "install download velopack",
        },
        Row {
            id: Chromium,
            section: Page::About,
            label: "Chromium version",
            keywords: "browser engine build",
        },
        Row {
            id: Source,
            section: Page::About,
            label: "Source code",
            keywords: "github open source jaal",
        },
    ]
};

impl Row {
    pub fn matches(&self, query: &str) -> bool {
        let text =
            format!("{} {} {}", self.label, self.keywords, self.section.label()).to_lowercase();
        query
            .to_lowercase()
            .split_whitespace()
            .all(|term| text.contains(term))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct OptionItem(pub &'static str, pub &'static str);

#[derive(Clone)]
pub(crate) enum Control {
    BangCatalog,
    Switch {
        on: bool,
        editable: bool,
    },
    Select {
        value: String,
        items: &'static [OptionItem],
        editable: bool,
    },
    Text {
        value: String,
        placeholder: &'static str,
        editable: bool,
    },
    Button {
        value: String,
        label: &'static str,
        enabled: bool,
    },
    Status(String),
    /// Drawn by the AI section from `Snapshot::ai`.
    Ai,
}

impl Setting {
    /// The jaal-ai instance a provider row stands for.
    pub fn provider(self) -> Option<&'static str> {
        match self {
            Self::Codex => Some("codex"),
            Self::Claude => Some("claude"),
            _ => None,
        }
    }
}

/// Exact setting names and known short names open Settings. The Keywords
/// column is for searching within Settings.
pub(crate) fn composer_target(text: &str) -> Option<(Section, &'static str)> {
    let query = text.trim().to_lowercase();
    if query == "settings" || is_settings_url(&query) {
        return Some((Section::General, ""));
    }
    let query = if query == "autoplay" {
        "block autoplay"
    } else {
        &query
    };
    ROWS.iter()
        .find(|row| row.label.eq_ignore_ascii_case(query))
        .map(|row| (row.section, row.label))
}

pub(crate) fn is_settings_url(text: &str) -> bool {
    text.eq_ignore_ascii_case("jaal://settings") || text.eq_ignore_ascii_case("jaal://settings/")
}

#[cfg(test)]
mod tests;
