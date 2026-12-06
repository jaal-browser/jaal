//! Setup's steps and choices, apart from drawing them: which screen shows,
//! where Continue and Back go, what is picked, and what the import asks
//! for. The order is the design's (2026-12-04-onboarding-a.html › The
//! steps): A1 welcome, A2 bring your things, A3 what comes over (only by
//! its link), A4 coming over, A5 passwords (only for a browser that locks
//! them), A6 look, A7 search, A8 default browser, A9 how jaal works.

use std::collections::{BTreeSet, HashMap};

use super::import::{Browser, Kind, Request, Sources};
use crate::look::{Dot, Look, Mode as LookMode, PRESETS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Welcome,
    Import,
    Choose,
    Coming,
    Passwords,
    Look,
    Search,
    Default,
    Tour,
}

/// Why setup is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The profile's first start, before the browser window.
    FirstRun,
    /// "Set up jaal again" from the command bar: every step, over the
    /// browser.
    Again,
    /// "Import from another browser": only the import's screens.
    ImportOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
    System,
}

/// The password step for one browser: open its settings, the user exports
/// while jaal watches Downloads, the file is found, it is imported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordStage {
    Start,
    Opened,
    Found,
    Importing,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefaultStage {
    Ask,
    /// Windows Settings is open at jaal's page.
    Opened,
    Done,
    Later,
}

/// The first space's colors on the look step, after the design's
/// `COLORS`: name, whether it is the galaxy, the hue on the pad and how
/// strong (the design's `tint`).
pub struct Swatch {
    pub name: &'static str,
    pub galaxy: bool,
    /// The accent's hue (the design's `ha`).
    pub hue: f32,
    /// The hue the window's paper and greys lean toward (`h`).
    pub paper: f32,
    pub tint: f32,
}

pub const SWATCHES: [Swatch; 7] = [
    Swatch {
        name: "Galaxy",
        galaxy: true,
        hue: 345.,
        paper: 340.,
        tint: 1.,
    },
    // Clay is the icon's line: oklch(0.57 0.15 38) is #c4502a.
    Swatch {
        name: "Clay",
        galaxy: false,
        hue: 38.,
        paper: 62.,
        tint: 0.55,
    },
    Swatch {
        name: "Sand",
        galaxy: false,
        hue: 70.,
        paper: 78.,
        tint: 0.6,
    },
    Swatch {
        name: "Rose",
        galaxy: false,
        hue: 8.,
        paper: 10.,
        tint: 0.7,
    },
    Swatch {
        name: "Plum",
        galaxy: false,
        hue: 330.,
        paper: 335.,
        tint: 0.6,
    },
    Swatch {
        name: "Moss",
        galaxy: false,
        hue: 135.,
        paper: 120.,
        tint: 0.6,
    },
    Swatch {
        name: "Graphite",
        galaxy: false,
        hue: 38.,
        paper: 60.,
        tint: 0.12,
    },
];
pub const CLAY: usize = 1;

impl Swatch {
    /// The look the first space takes.
    pub fn look(&self, theme: Theme) -> Look {
        if self.galaxy {
            let mut look = Look::new(PRESETS[0].1[0]);
            look.colors = PRESETS[0].1.to_vec();
            look.galaxy = true;
            return look;
        }
        // Tint 1 is the strength new spaces start with (look.rs, y 0.55).
        // Graphite stays just strong enough to keep its own accent.
        let y = (1. - self.tint * 0.45).min(0.82);
        let mut look = Look::new(Dot(self.hue / 360., y));
        look.mode = match theme {
            Theme::Light => LookMode::Light,
            Theme::Dark => LookMode::Dark,
            Theme::System => LookMode::Auto,
        };
        look
    }
}

/// The built-in search engines offered by setup.
pub const ENGINES: [(&str, &str); 7] = [
    ("google", "Google"),
    ("bing", "Bing"),
    ("ddg", "DuckDuckGo"),
    ("brave", "Brave Search"),
    ("ecosia", "Ecosia"),
    ("kagi", "Kagi"),
    ("startpage", "Startpage"),
];

pub const TIPS: usize = 4;

pub struct Flow {
    pub mode: Mode,
    pub screen: Screen,
    pub sources: Sources,
    /// Browsers picked, by id.
    pub picked: BTreeSet<String>,
    /// Profiles picked, as (browser id, profile dir).
    pub profiles: BTreeSet<(String, String)>,
    pub items: HashMap<Kind, bool>,
    /// "Start fresh": nothing comes over.
    pub fresh_start: bool,
    /// Nothing was found, or the user chose "Import a file".
    pub show_files: bool,
    pub importing: bool,
    /// The locked browsers' password steps, in turn.
    pub password_index: usize,
    pub password_stage: PasswordStage,
    pub delete_csv: bool,
    pub passwords_in: i64,
    pub theme: Theme,
    pub swatch: usize,
    /// The engines in the order shown: the others shuffled once.
    pub engine_order: Vec<&'static str>,
    pub engine: &'static str,
    pub default: DefaultStage,
    pub tip: usize,
    pub ended: bool,
}

impl Flow {
    pub fn new(mode: Mode, sources: Sources, seed: u64) -> Self {
        let mut flow = Flow {
            mode,
            screen: if mode == Mode::ImportOnly {
                Screen::Import
            } else {
                Screen::Welcome
            },
            sources: Sources::default(),
            picked: BTreeSet::new(),
            profiles: BTreeSet::new(),
            items: Kind::ALL
                .iter()
                .map(|kind| (*kind, *kind != Kind::Extensions))
                .collect(),
            fresh_start: false,
            show_files: false,
            importing: false,
            password_index: 0,
            password_stage: PasswordStage::Start,
            delete_csv: true,
            passwords_in: 0,
            theme: Theme::System,
            swatch: CLAY,
            engine_order: shuffled(seed),
            engine: "google",
            default: DefaultStage::Ask,
            tip: 0,
            ended: false,
        };
        flow.set_sources(sources);
        flow
    }

    /// The scan's answer: the browser used last and all its profiles are
    /// picked, and its search engine leads.
    pub fn set_sources(&mut self, sources: Sources) {
        self.items.insert(Kind::Extensions, false);
        self.picked.clear();
        self.profiles.clear();
        let first = sources
            .last_used_browser
            .clone()
            .or_else(|| sources.default_browser.clone())
            .or_else(|| {
                sources
                    .browsers
                    .iter()
                    .max_by_key(|browser| browser.last_active)
                    .map(|browser| browser.id.clone())
            });
        if let Some(browser) = first.and_then(|id| sources.browsers.iter().find(|b| b.id == id)) {
            self.pick_all(browser);
        }
        self.show_files = sources.browsers.is_empty();
        self.sources = sources;
    }

    fn pick_all(&mut self, browser: &Browser) {
        self.picked.insert(browser.id.clone());
        for profile in &browser.profiles {
            self.profiles
                .insert((browser.id.clone(), profile.dir.clone()));
        }
    }

    pub fn browser(&self, id: &str) -> Option<&Browser> {
        self.sources
            .browsers
            .iter()
            .find(|browser| browser.id == id)
    }

    /// The picked browsers with at least one picked profile, in the scan's
    /// order. Empty after "Start fresh".
    pub fn chosen(&self) -> Vec<&Browser> {
        if self.fresh_start {
            return Vec::new();
        }
        self.sources
            .browsers
            .iter()
            .filter(|browser| {
                self.picked.contains(&browser.id) && !self.chosen_profiles(browser).is_empty()
            })
            .collect()
    }

    pub fn chosen_profiles<'a>(&self, browser: &'a Browser) -> Vec<&'a super::import::Profile> {
        browser
            .profiles
            .iter()
            .filter(|profile| {
                self.profiles
                    .contains(&(browser.id.clone(), profile.dir.clone()))
            })
            .collect()
    }

    pub fn toggle_browser(&mut self, id: &str) -> bool {
        self.items.insert(Kind::Extensions, false);
        self.fresh_start = false;
        if self.picked.remove(id) {
            return false;
        }
        let Some(browser) = self.browser(id).cloned() else {
            return false;
        };
        self.picked.insert(browser.id.clone());
        if self.chosen_profiles(&browser).is_empty() {
            self.pick_all(&browser);
        }
        true
    }

    pub fn toggle_profile(&mut self, browser: &str, dir: &str) -> bool {
        self.items.insert(Kind::Extensions, false);
        let key = (browser.to_string(), dir.to_string());
        let on = if self.profiles.remove(&key) {
            false
        } else {
            self.profiles.insert(key);
            true
        };
        if let Some(found) = self.browser(browser).cloned()
            && self.chosen_profiles(&found).is_empty()
        {
            self.picked.remove(browser);
        }
        on
    }

    pub fn toggle_item(&mut self, kind: Kind) -> bool {
        let on = !self.item(kind);
        self.items.insert(kind, on);
        on
    }

    pub fn item(&self, kind: Kind) -> bool {
        self.items.get(&kind).copied().unwrap_or(false)
    }

    /// Sums a profile count over the chosen profiles.
    pub fn sum(&self, count: impl Fn(&super::import::Profile) -> i64) -> i64 {
        self.chosen()
            .iter()
            .flat_map(|browser| self.chosen_profiles(browser))
            .map(|profile| count(profile).max(0))
            .sum()
    }

    /// The chosen browsers that lock their passwords, for the CSV step.
    pub fn locked(&self) -> Vec<&Browser> {
        self.chosen()
            .into_iter()
            .filter(|browser| {
                self.chosen_profiles(browser)
                    .into_iter()
                    .any(|profile| browser.locks_passwords_of(profile))
            })
            .collect()
    }

    pub fn needs_passwords(&self) -> bool {
        self.item(Kind::Passwords) && !self.locked().is_empty()
    }

    pub fn password_browser(&self) -> Option<&Browser> {
        let locked = self.locked();
        locked.get(self.password_index).or(locked.first()).copied()
    }

    /// Spaces the import makes: every Arc and Zen space, and each Chrome
    /// profile when more than one comes over (the first stays the first
    /// space). Names and hues for the screens; hues are guesses until the
    /// sidebar is read.
    pub fn new_spaces(&self) -> Vec<(String, f32, bool)> {
        if !self.item(Kind::Spaces) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for browser in self.chosen() {
            if browser.can("sidebar") {
                let count = browser.spaces.map(i64::from).unwrap_or_else(|| {
                    self.chosen_profiles(browser)
                        .into_iter()
                        .filter_map(|profile| profile.spaces)
                        .sum()
                });
                for index in 0..count {
                    out.push((format!("{} space {}", browser.name, index + 1), 0., false));
                }
            } else {
                let profiles = self.chosen_profiles(browser);
                if profiles.len() > 1 {
                    for (index, profile) in profiles.iter().enumerate() {
                        out.push((profile.name.clone(), 0., index == 0));
                    }
                }
            }
        }
        out
    }

    /// What the import asks the engine for: one request per chosen profile,
    /// with the kinds that are on and that browser can bring.
    pub fn requests(&self) -> Vec<Request> {
        let mut requests = Vec::new();
        for browser in self.chosen() {
            let mut items: Vec<String> = Kind::ALL
                .iter()
                .filter(|kind| self.item(**kind) && browser.can(kind.item()))
                .map(|kind| kind.item().to_string())
                .collect();
            if browser.can("search_engine") {
                items.push("search_engine".into());
            }
            for (index, profile) in self.chosen_profiles(browser).into_iter().enumerate() {
                let items: Vec<_> = items
                    .iter()
                    .filter(|item| match item.as_str() {
                        // Arc keeps one sidebar for all of its profiles.
                        "sidebar" if browser.id == "arc" => index == 0,
                        "sidebar" if browser.id == "zen" => {
                            browser.spaces.is_some() || profile.has_sidebar
                        }
                        "extensions" => profile.extensions.unwrap_or(0) > 0,
                        // Zen with a Primary Password takes the CSV step.
                        "passwords" => profile.passwords == "readable",
                        _ => true,
                    })
                    .cloned()
                    .collect();
                if items.is_empty() {
                    continue;
                }
                requests.push(Request {
                    browser: browser.id.clone(),
                    profile: profile.dir.clone(),
                    items,
                });
            }
        }
        requests
    }

    /// The search engine of the browser the import comes from, if known.
    pub fn imported_engine(&self, from_import: Option<&str>) -> Option<&'static str> {
        let name = from_import?;
        ENGINES
            .iter()
            .find(|(_, engine)| engine.eq_ignore_ascii_case(name))
            .map(|(key, _)| *key)
    }

    pub fn first_space_look(&self) -> Look {
        SWATCHES[self.swatch].look(self.theme)
    }

    // ---------------------------------------------------------------- moving

    pub fn next(&self) -> Option<Screen> {
        use Screen::*;
        let none = self.chosen().is_empty();
        Some(match self.screen {
            Welcome => Import,
            Import if none => self.after_import()?,
            Import | Choose => Coming,
            Coming if self.needs_passwords() => Passwords,
            Coming | Passwords => self.after_import()?,
            Look => Search,
            Search => Default,
            Default => Tour,
            Tour => return None,
        })
    }

    /// Where the import's screens lead: the look, or the end when only the
    /// import was asked for.
    fn after_import(&self) -> Option<Screen> {
        match self.mode {
            Mode::ImportOnly => None,
            _ => Some(Screen::Look),
        }
    }

    pub fn back(&self) -> Option<Screen> {
        use Screen::*;
        let none = self.chosen().is_empty();
        Some(match self.screen {
            Welcome => return None,
            Import if self.mode == Mode::ImportOnly => return None,
            Import => Welcome,
            Choose | Coming => Import,
            Passwords => Coming,
            Look if none => Import,
            Look if self.needs_passwords() => Passwords,
            Look => Coming,
            Search => Look,
            Default => Search,
            Tour => Default,
        })
    }

    /// The progress line: which of its five parts the screen is in, and how
    /// far through the first part the import's screens are.
    pub fn progress(&self, screen: Screen) -> Option<(usize, f32)> {
        use Screen::*;
        if self.mode == Mode::ImportOnly {
            return None;
        }
        match screen {
            Welcome => None,
            Import => Some((0, 0.25)),
            Choose => Some((0, 0.45)),
            Coming => Some((0, 0.7)),
            Passwords => Some((0, 0.9)),
            Look => Some((1, 0.5)),
            Search => Some((2, 0.5)),
            Default => Some((3, 0.5)),
            Tour => Some((4, 0.5)),
        }
    }

    /// The step caption: "1 of 5".
    pub fn caption(&self, screen: Screen) -> Option<String> {
        self.progress(screen)
            .map(|(part, _)| format!("{} of 5", part + 1))
    }

    /// A step that finished one locked browser's passwords moves to the
    /// next locked browser, or on.
    pub fn next_password_browser(&mut self) -> bool {
        if self.password_index + 1 < self.locked().len() {
            self.password_index += 1;
            self.password_stage = PasswordStage::Start;
            true
        } else {
            false
        }
    }
}

/// The engines with Google first and the rest shuffled, as Helium does, so
/// position isn't a ranking. `seed` 0 keeps the design's order, for the
/// checks' screenshots.
pub fn shuffled(seed: u64) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = ENGINES.iter().map(|(key, _)| *key).collect();
    if seed == 0 {
        return keys;
    }
    let mut state = seed;
    for index in (1..keys.len()).rev() {
        // xorshift64
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        keys.swap(index, (state % (index as u64 + 1)) as usize);
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::onboarding::import::fake_sources;

    fn flow() -> Flow {
        Flow::new(Mode::FirstRun, fake_sources(1_796_000_000), 0)
    }

    #[test]
    fn the_browser_used_last_and_all_its_profiles_start_picked() {
        let flow = flow();
        let chosen: Vec<&str> = flow.chosen().iter().map(|b| b.id.as_str()).collect();
        assert_eq!(chosen, ["chrome"]);
        assert_eq!(
            flow.chosen_profiles(flow.browser("chrome").unwrap()).len(),
            2
        );
        assert_eq!(flow.screen, Screen::Welcome);
    }

    #[test]
    fn continue_goes_through_the_design_order_with_chrome_locked() {
        let mut flow = flow();
        let mut seen = vec![flow.screen];
        while let Some(next) = flow.next() {
            flow.screen = next;
            seen.push(next);
        }
        use Screen::*;
        assert_eq!(
            seen,
            [
                Welcome, Import, Coming, Passwords, Look, Search, Default, Tour
            ]
        );
    }

    #[test]
    fn a_browser_with_readable_passwords_skips_the_password_step() {
        let mut flow = flow();
        flow.toggle_browser("chrome");
        flow.toggle_browser("arc");
        flow.screen = Screen::Coming;
        assert_eq!(flow.next(), Some(Screen::Look));
        flow.screen = Screen::Look;
        assert_eq!(flow.back(), Some(Screen::Coming));
    }

    #[test]
    fn start_fresh_goes_straight_to_the_look_and_back() {
        let mut flow = flow();
        flow.screen = Screen::Import;
        flow.fresh_start = true;
        assert_eq!(flow.next(), Some(Screen::Look));
        flow.screen = Screen::Look;
        assert_eq!(flow.back(), Some(Screen::Import));
        assert!(flow.requests().is_empty());
    }

    #[test]
    fn unpicking_every_profile_unpicks_the_browser() {
        let mut flow = flow();
        flow.toggle_profile("chrome", "Default");
        assert_eq!(flow.chosen().len(), 1);
        flow.toggle_profile("chrome", "Profile 1");
        assert!(flow.chosen().is_empty());
        assert!(!flow.picked.contains("chrome"));
        // Picking it again picks its profiles again.
        flow.toggle_browser("chrome");
        assert_eq!(
            flow.chosen_profiles(flow.browser("chrome").unwrap()).len(),
            2
        );
    }

    #[test]
    fn requests_name_each_profile_and_only_what_its_browser_brings() {
        let mut flow = flow();
        flow.toggle_browser("arc");
        flow.toggle_item(Kind::History);
        let requests = flow.requests();
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[0].profile, "Default");
        assert!(!requests[0].items.contains(&"history".to_string()));
        assert!(!requests[0].items.contains(&"sidebar".to_string()));
        let arc = requests.iter().find(|r| r.browser == "arc").unwrap();
        assert!(arc.items.contains(&"sidebar".to_string()));
        assert!(arc.items.contains(&"search_engine".to_string()));
    }

    #[test]
    fn changing_the_profiles_requires_extension_consent_again() {
        let mut flow = flow();
        let extension_profiles = |flow: &Flow| {
            flow.requests()
                .into_iter()
                .filter(|request| request.items.iter().any(|item| item == "extensions"))
                .map(|request| request.profile)
                .collect::<Vec<_>>()
        };
        assert_eq!(extension_profiles(&flow), Vec::<String>::new());
        flow.toggle_item(Kind::Extensions);
        assert_eq!(extension_profiles(&flow), ["Default", "Profile 1"]);
        flow.toggle_profile("chrome", "Profile 1");
        assert_eq!(extension_profiles(&flow), Vec::<String>::new());
        flow.toggle_item(Kind::Extensions);
        assert_eq!(extension_profiles(&flow), ["Default"]);
    }

    #[test]
    fn two_chrome_profiles_and_arcs_spaces_are_new_spaces() {
        let mut flow = flow();
        flow.toggle_browser("arc");
        let spaces = flow.new_spaces();
        assert_eq!(spaces.len(), 2 + 4);
        assert!(
            spaces[0].2,
            "Chrome's last-used profile stays the first space"
        );
        flow.toggle_item(Kind::Spaces);
        assert!(flow.new_spaces().is_empty());
    }

    #[test]
    fn import_only_ends_after_the_import() {
        let mut flow = Flow::new(Mode::ImportOnly, fake_sources(0), 0);
        assert_eq!(flow.screen, Screen::Import);
        assert_eq!(flow.back(), None);
        flow.screen = Screen::Passwords;
        assert_eq!(flow.next(), None);
        assert_eq!(flow.progress(flow.screen), None);
    }

    #[test]
    fn nothing_found_shows_the_file_imports() {
        let flow = Flow::new(Mode::FirstRun, Sources::default(), 0);
        assert!(flow.show_files);
        assert!(flow.chosen().is_empty());
    }

    #[test]
    fn two_locked_browsers_take_two_files_in_turn() {
        let mut flow = flow();
        flow.toggle_browser("edge");
        assert_eq!(flow.locked().len(), 2);
        assert_eq!(flow.password_browser().unwrap().id, "chrome");
        assert!(flow.next_password_browser());
        assert_eq!(flow.password_browser().unwrap().id, "edge");
        assert!(!flow.next_password_browser());
    }

    #[test]
    fn the_first_space_starts_clay_and_follows_the_theme() {
        let mut flow = flow();
        let look = flow.first_space_look();
        assert!((look.hue() - 38.).abs() < 0.5);
        assert_eq!(look.mode, LookMode::Auto);
        flow.theme = Theme::Dark;
        assert_eq!(flow.first_space_look().mode, LookMode::Dark);
        flow.swatch = 0;
        assert!(flow.first_space_look().galaxy);
        // Graphite is grey but keeps a warm accent, not the grey spaces' blue.
        flow.swatch = 6;
        assert!((flow.first_space_look().accent_hue() - 38.).abs() < 0.5);
    }

    #[test]
    fn the_shuffle_keeps_every_engine() {
        let mut order = shuffled(12345);
        assert_ne!(order, shuffled(0));
        order.sort();
        let mut all: Vec<&str> = ENGINES.iter().map(|(key, _)| *key).collect();
        all.sort();
        assert_eq!(order, all);
    }

    #[test]
    fn the_caption_counts_five_steps() {
        let mut flow = flow();
        assert_eq!(flow.caption(flow.screen), None);
        flow.screen = Screen::Passwords;
        assert_eq!(flow.caption(flow.screen).as_deref(), Some("1 of 5"));
        flow.screen = Screen::Tour;
        assert_eq!(flow.caption(flow.screen).as_deref(), Some("5 of 5"));
    }
}
