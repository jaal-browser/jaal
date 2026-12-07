use std::{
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
    pub default_model: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: None,
            opaque: false,
            archive: Archive::default(),
            new_tabs_at_top: true,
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
        let temporary = path.with_extension("json.tmp");
        let result = (|| {
            let mut file = std::fs::File::create(&temporary)?;
            serde_json::to_writer_pretty(
                &mut file,
                &File {
                    version: VERSION,
                    settings: self.clone(),
                },
            )?;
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
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Section {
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
    Codex,
    Claude,
    DefaultModel,
    Rewind,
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
            id: Codex,
            section: Page::Ai,
            label: "Codex",
            keywords: "provider sign in chatgpt login",
        },
        Row {
            id: Claude,
            section: Page::Ai,
            label: "Claude Code",
            keywords: "provider sign in anthropic login",
        },
        Row {
            id: DefaultModel,
            section: Page::Ai,
            label: "Default model",
            keywords: "threads ai model",
        },
        Row {
            id: Rewind,
            section: Page::Ai,
            label: "Rewind",
            keywords: "journal memory activity",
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
}

/// Exact setting names and single, unambiguous keywords get a composer
/// shortcut. Longer free-form searches still go to the search engine.
pub(crate) fn composer_target(text: &str) -> Option<(Section, &'static str)> {
    let query = text.trim().to_lowercase();
    if query == "settings" || is_settings_url(&query) {
        return Some((Section::General, ""));
    }
    if let Some(row) = ROWS
        .iter()
        .find(|row| row.label.eq_ignore_ascii_case(&query))
    {
        return Some((row.section, row.label));
    }
    if query.is_empty() || query.split_whitespace().count() != 1 {
        return None;
    }
    let mut matches = ROWS.iter().filter(|row| {
        row.keywords.split_whitespace().any(|word| word == query)
            || row
                .label
                .split_whitespace()
                .any(|word| word.eq_ignore_ascii_case(&query))
    });
    let row = matches.next()?;
    matches.next().is_none().then_some((row.section, row.label))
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
    }
}
