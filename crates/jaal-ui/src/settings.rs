use std::{
    collections::BTreeMap,
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{icons, look::Mode};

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
}

/// One provider's model. An empty model is the account's default.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct ModelRef {
    pub provider: String,
    pub model: String,
}

/// Which providers jaal's AI may use, the models it picks by default, and
/// which AI features are on. Provider IDs are jaal-ai's instance IDs
/// ("codex", "claude"). jaal-ai reads the same file for `mcpServers`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct AiSettings {
    /// Off: jaal-ai never starts and every AI surface is removed
    /// (docs/ai.md, section 9).
    pub enabled: bool,
    /// New threads use this provider.
    pub provider: String,
    /// The chosen model per provider. Missing or empty: the account's default.
    pub models: BTreeMap<String, String>,
    /// Tab cleanup and titles. An empty provider follows `provider`.
    pub small_provider: String,
    pub small_model: String,
    /// Providers the user turned off. Their threads stay readable.
    pub disabled: Vec<String>,
    /// One switch per AI feature, under the main switch.
    pub threads: bool,
    pub browser_use: bool,
    pub cleanup: bool,
    pub rewind_ask: bool,
    /// "Let other apps use jaal": off until the first pairing.
    pub other_apps: bool,
    /// The user's MCP servers in T3 Code's `mcpServers` shape, kept as
    /// written. Secrets live in the OS credential store, never here.
    pub mcp_servers: serde_json::Map<String, serde_json::Value>,
    /// Sites agents never lease, such as a bank.
    pub never_for_agents: Vec<String>,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            provider: "codex".into(),
            models: BTreeMap::new(),
            small_provider: String::new(),
            small_model: String::new(),
            disabled: Vec::new(),
            threads: true,
            browser_use: true,
            cleanup: true,
            rewind_ask: true,
            other_apps: false,
            mcp_servers: serde_json::Map::new(),
            never_for_agents: Vec::new(),
        }
    }
}

impl AiSettings {
    /// Whether the composer may start threads: AI and its Threads switch are on.
    pub fn threads_on(&self) -> bool {
        self.enabled && self.threads
    }

    pub fn is_enabled(&self, provider: &str) -> bool {
        !self.disabled.iter().any(|id| id == provider)
    }

    pub fn model(&self, provider: &str) -> &str {
        self.models.get(provider).map_or("", String::as_str)
    }

    pub fn small_provider(&self) -> &str {
        if self.small_provider.is_empty() {
            &self.provider
        } else {
            &self.small_provider
        }
    }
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

    /// Reads the app-wide AI settings beside the profile folders. A profile
    /// from before them brings its default model along once.
    pub fn load_ai(&mut self, profile: &Path) -> io::Result<()> {
        self.ai = match std::fs::read(AiSettings::path(profile)) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let mut ai = AiSettings::default();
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

impl AiSettings {
    /// `<user data>/jaal-ai/settings.json`, beside the profile folders and
    /// jaal-ai's provider list.
    pub fn path(profile: &Path) -> PathBuf {
        profile
            .parent()
            .unwrap_or(profile)
            .join("jaal-ai")
            .join("settings.json")
    }

    /// Profiles in one user data folder share one browser process, and
    /// settings are written on its UI thread, so writes don't race.
    pub fn save(&self, profile: &Path) -> io::Result<()> {
        let path = Self::path(profile);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        write_json(&path, self)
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
    Updates,
    About,
}

impl Section {
    pub const ALL: [Self; 10] = [
        Self::General,
        Self::Appearance,
        Self::Tabs,
        Self::Search,
        Self::Privacy,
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
            Self::Updates => icons::DOWNLOAD,
            Self::About => icons::ACTIVITY,
        }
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
            Self::Ai => "chrome://settings",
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
    SidebarWidth,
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
    Import,
    Extensions,
    AiEnabled,
    Codex,
    Claude,
    DefaultModel,
    SmallModel,
    AiThreads,
    AiBrowser,
    AiCleanup,
    Rewind,
    AiOtherApps,
    AiTools,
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
            id: SidebarWidth,
            section: Page::Appearance,
            label: "Sidebar width",
            keywords: "size resize narrow wide",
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
            keywords: "threads ai model ask provider space",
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
            id: Rewind,
            section: Page::Ai,
            label: "Ask Rewind",
            keywords: "rewind journal memory activity search ai",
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
            keywords: "mcp servers tools ai",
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
mod tests {
    use super::*;

    #[test]
    fn an_old_profile_keeps_its_space_theme_and_archive_default() {
        let profile =
            std::env::temp_dir().join(format!("jaal-settings-old-{}", std::process::id()));
        std::fs::create_dir_all(&profile).unwrap();
        let path = Settings::path(&profile);
        let _ = std::fs::remove_file(&path);
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        std::fs::write(&path, r#"{"opaque": true}"#).unwrap();
        let settings = Settings::load(&path).unwrap();
        assert!(settings.opaque);
        assert_eq!(settings.theme, None);
        assert_eq!(settings.archive.seconds(), Some(43_200));
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap()["version"],
            VERSION
        );
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(profile).unwrap();
    }

    #[test]
    fn ai_settings_are_shared_by_profiles_and_keep_an_old_default_model() {
        let root = std::env::temp_dir().join(format!("jaal-ai-settings-{}", std::process::id()));
        let (work, home) = (root.join("Work"), root.join("Default"));
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(Settings::path(&work), r#"{"default_model": "gpt-6-luna"}"#).unwrap();

        let mut settings = Settings::load(&Settings::path(&work)).unwrap();
        settings.load_ai(&work).unwrap();
        assert!(settings.ai.enabled);
        assert_eq!(settings.ai.provider, "codex");
        assert_eq!(settings.ai.model("codex"), "gpt-6-luna");

        settings.ai.provider = "claude".into();
        settings.ai.disabled.push("codex".into());
        settings.ai.save(&work).unwrap();
        settings.save(&Settings::path(&work)).unwrap();
        let written = std::fs::read_to_string(Settings::path(&work)).unwrap();
        assert!(!written.contains("default_model") && !written.contains("claude"));

        let mut other = Settings::default();
        other.load_ai(&home).unwrap();
        assert_eq!(other.ai.provider, "claude");
        assert!(!other.ai.is_enabled("codex"));
        assert_eq!(other.ai.small_provider(), "claude");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ai_settings_keep_the_users_mcp_servers_in_jaal_ais_file() {
        let root = std::env::temp_dir().join(format!("jaal-ai-mcp-{}", std::process::id()));
        let profile = root.join("Default");
        std::fs::create_dir_all(root.join("jaal-ai")).unwrap();
        std::fs::write(
            AiSettings::path(&profile),
            r#"{"cleanup": false, "mcpServers": {"linear": {"url": "https://mcp.linear.app/sse", "headers": {"Authorization": "Bearer ${LINEAR_TOKEN}"}}}}"#,
        )
        .unwrap();

        let mut settings = Settings::default();
        settings.load_ai(&profile).unwrap();
        assert!(settings.ai.threads && settings.ai.browser_use && settings.ai.rewind_ask);
        assert!(!settings.ai.cleanup && !settings.ai.other_apps);
        settings.ai.never_for_agents.push("bank.example".into());
        settings.ai.save(&profile).unwrap();

        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(AiSettings::path(&profile)).unwrap()).unwrap();
        assert_eq!(
            written["mcpServers"]["linear"]["headers"]["Authorization"],
            "Bearer ${LINEAR_TOKEN}"
        );
        assert_eq!(written["neverForAgents"][0], "bank.example");
        assert_eq!(written["browserUse"], true);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_newer_file_is_reported_to_the_caller() {
        let path =
            std::env::temp_dir().join(format!("jaal-settings-newer-{}.json", std::process::id()));
        std::fs::write(&path, r#"{"version": 900}"#).unwrap();
        assert_eq!(
            Settings::load(&path).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn composer_finds_a_setting_by_its_name_or_keyword() {
        assert_eq!(
            composer_target("autoplay"),
            Some((Section::Privacy, "Block autoplay"))
        );
        assert_eq!(
            composer_target("sidebar side"),
            Some((Section::Appearance, "Sidebar side"))
        );
        assert_eq!(composer_target("how do birds fly"), None);
        assert_eq!(composer_target("google"), None);
    }
}
