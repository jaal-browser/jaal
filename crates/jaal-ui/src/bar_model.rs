mod commands;
mod suggestions;

pub use commands::{CommandState, commands, for_commands, for_setting};
pub use suggestions::{carry_completion, for_typed, inline_completion};
pub(crate) use suggestions::{same_page, tab_row, top_hit, typed_row};

use crate::menu::Action;
use crate::shell::Shortcut;
use crate::sidebar::{Id, Place};
use jaal_engine::Tab;

pub const MAX_ROWS: usize = 5;
pub const MAX_CHIPS: usize = 4;
pub const MAX_TILES: usize = 6;
pub const MAX_CONTINUE: usize = 3;

// Heights in DIPs, from the design (docs/design/2026-12-07-polish.md).
pub const TOP_HIT_HEIGHT: i32 = 56;
/// A model row: `theme::size::CONTROL`, as the shared model menu draws it.
pub const CHOICE_HEIGHT: i32 = 32;
pub const ROW_HEIGHT: i32 = 40;
pub const CHIPS_HEIGHT: i32 = 36;
/// A 44 DIP tile and its 16 DIP label, with 8 above and 4 below.
pub const TILES_HEIGHT: i32 = 76;
pub const SECTION_HEIGHT: i32 = 28;
/// The Library row and the rule above it.
pub const LIBRARY_HEIGHT: i32 = ROW_HEIGHT + 9;
pub const ANSWER_HEIGHT: i32 = 88;

#[derive(Debug, Clone, PartialEq)]
pub struct OpenTab {
    pub tab: Tab,
    pub title: String,
    pub url: String,
    /// It is a pinned item's or a favorite's tab, not a Today tab.
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActiveTab {
    pub tab: Tab,
    pub url: String,
    pub in_today: bool,
}

/// A favorite or a pinned item of the active space: a tile when nothing is
/// typed.
#[derive(Debug, Clone, PartialEq)]
pub struct Site {
    pub place: Place,
    pub title: String,
    pub url: String,
    /// Its open tab, for the favicon.
    pub tab: Option<Tab>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resume {
    pub task: Id,
    pub title: String,
    pub url: String,
    /// "Closed", "Archived", or when it comes back from Later.
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Run {
    Settings(crate::settings::Section, &'static str),
    Shortcut(Shortcut),
    Menu(Action),
    ClearToday,
    OpenPage(&'static str),
    SwitchSpace(Id),
    SetDarkMode,
    CloseTabs { host: String, tabs: Vec<Tab> },
    OpenDownload(u32),
    SetUpAgain,
    ImportFromBrowser,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub run: Run,
    pub title: String,
    pub detail: String,
    /// More words it answers to, besides its title's.
    pub words: &'static str,
    /// Its shortcut, as the bar shows it; empty when it has none.
    pub keys: &'static str,
    pub icon: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Pick {
    SwitchTo(Tab),
    CopyAnswer(String),
    /// A page or a search to load: in a new tab or in this one, by the bar's
    /// mode. The text may be an address or a raw search query.
    Go(String),
    Search(String),
    Ask(String),
    /// A favorite's or pinned item's page: its tab, or a new one in its
    /// place.
    OpenSite(Place, String),
    Reopen(Id),
    Run(Run),
    /// The Library at a section, with this search typed.
    OpenLibrary(crate::library_view::Section, String),
    /// `@`: give this tab to the thread as context.
    Mention(Tab),
    /// `@`'s last row: every Today tab at once.
    MentionAll(Vec<Tab>),
    /// The model chip's list: ask with this model.
    Model(usize),
    /// The model list's last row: new threads use this model.
    MakeDefault(crate::ai::providers::Choice),
    /// Ask with no provider signed in: Settings › AI, keeping the prompt.
    ConnectAi,
}

/// Keep Chrome's navigation matches and add Ask to the same keyboard list.
#[cfg(test)]
fn with_ask(mut results: Results, text: &str) -> Results {
    let text = text.trim();
    if text.is_empty() {
        return results;
    }
    let ask = Row {
        pick: Pick::Ask(text.to_owned()),
        lead: Lead::Glyph(crate::icons::SPARKLE),
        title: text.to_owned(),
        detail: "Ask Codex in a new thread".into(),
        kind: "Ask".into(),
        keys: "",
        fill: String::new(),
    };
    if is_question(text)
        && matches!(results.blocks.first(), Some(Block::TopHit(row)) if row.kind == "Search")
    {
        if let Block::TopHit(search) = results.blocks.remove(0) {
            results.blocks.insert(0, Block::Row(search));
        }
        results.blocks.insert(0, Block::TopHit(ask));
    } else {
        let at = usize::from(!results.blocks.is_empty());
        results.blocks.insert(at, Block::Row(ask));
    }
    results
}

pub fn is_question(text: &str) -> bool {
    let text = text.trim();
    let folded = text.to_lowercase();
    (text.ends_with('?')
        && (text.contains(char::is_whitespace) || jaal_shared::address_url(text).is_none()))
        || [
            "who is ",
            "who was ",
            "what is ",
            "what are ",
            "what's ",
            "when did ",
            "when is ",
            "where is ",
            "why ",
            "how do ",
            "how can ",
            "how to ",
            "can you ",
            "could you ",
            "summarize ",
            "summarise ",
            "explain ",
            "find me ",
            "compare ",
            "help me ",
            "write me ",
            "tell me ",
            "translate ",
        ]
        .iter()
        .any(|prefix| folded.starts_with(prefix))
}

#[derive(Debug, Clone, PartialEq)]
pub enum Lead {
    /// A page's favicon, with its open tab when available.
    Page {
        url: String,
        tab: Option<Tab>,
    },
    Glyph(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub pick: Pick,
    pub lead: Lead,
    pub title: String,
    pub detail: String,
    /// The kind word at the row's end: Tab, History, Bookmark...
    pub kind: String,
    pub keys: &'static str,
    /// What Tab puts in the field while the row is selected.
    pub fill: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chip {
    pub pick: Pick,
    pub text: String,
    pub fill: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    pub pick: Pick,
    pub lead: Lead,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// The best result, taller, with a line under its title.
    TopHit(Row),
    Answer(Row),
    Row(Row),
    /// Chrome's search suggestions, one line.
    Chips(Vec<Chip>),
    Tiles(Vec<Tile>),
    Section(&'static str),
    /// A heading made from data, such as a provider's name.
    Group(String),
    /// A model in the model chip's list, drawn by `ai::model_menu`.
    Choice(Row),
    Note(String),
    /// "Search the Library for …" or "Open the Library": always last,
    /// under a rule.
    Library(Row),
}

impl Block {
    pub fn height(&self) -> i32 {
        match self {
            Block::TopHit(_) => TOP_HIT_HEIGHT,
            Block::Answer(_) => ANSWER_HEIGHT,
            Block::Row(_) | Block::Note(_) => ROW_HEIGHT,
            Block::Library(_) => LIBRARY_HEIGHT,
            Block::Chips(_) => CHIPS_HEIGHT,
            Block::Tiles(_) => TILES_HEIGHT,
            Block::Section(_) | Block::Group(_) => SECTION_HEIGHT,
            Block::Choice(_) => CHOICE_HEIGHT,
        }
    }

    /// The entries the arrows move between, in reading order.
    fn picks(&self) -> Vec<&Pick> {
        match self {
            Block::Answer(row)
            | Block::TopHit(row)
            | Block::Row(row)
            | Block::Library(row)
            | Block::Choice(row) => {
                vec![&row.pick]
            }
            Block::Chips(chips) => chips.iter().map(|chip| &chip.pick).collect(),
            Block::Tiles(tiles) => tiles.iter().map(|tile| &tile.pick).collect(),
            Block::Section(_) | Block::Group(_) | Block::Note(_) => Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Results {
    pub blocks: Vec<Block>,
}

impl Results {
    pub fn kind_at(&self, selected: usize) -> Option<&str> {
        match self.blocks.get(self.block_of(selected)?)? {
            Block::TopHit(row) | Block::Row(row) | Block::Answer(row) => Some(&row.kind),
            Block::Library(_) => Some("Library"),
            Block::Chips(_) => Some("Search"),
            _ => None,
        }
    }

    pub fn picks(&self) -> Vec<&Pick> {
        self.blocks.iter().flat_map(Block::picks).collect()
    }

    pub fn height(&self) -> i32 {
        self.blocks.iter().map(Block::height).sum()
    }

    pub fn block_of(&self, index: usize) -> Option<usize> {
        let mut at = 0;
        for (block_index, block) in self.blocks.iter().enumerate() {
            at += block.picks().len();
            if index < at {
                return Some(block_index);
            }
        }
        None
    }

    pub fn tiles(&self) -> usize {
        match self.blocks.first() {
            Some(Block::Tiles(tiles)) => tiles.len(),
            _ => 0,
        }
    }

    pub fn top_hit(&self) -> Option<&Row> {
        self.blocks.iter().find_map(|block| match block {
            Block::TopHit(row) => Some(row),
            _ => None,
        })
    }

    pub fn fill(&self, index: usize) -> Option<&str> {
        let mut at = 0;
        for block in &self.blocks {
            let fills: Vec<&str> = match block {
                Block::Answer(row)
                | Block::TopHit(row)
                | Block::Row(row)
                | Block::Library(row)
                | Block::Choice(row) => {
                    vec![row.fill.as_str()]
                }
                Block::Chips(chips) => chips.iter().map(|chip| chip.fill.as_str()).collect(),
                Block::Tiles(tiles) => tiles.iter().map(|_| "").collect(),
                Block::Section(_) | Block::Group(_) | Block::Note(_) => Vec::new(),
            };
            if index < at + fills.len() {
                return Some(fills[index - at]).filter(|fill| !fill.is_empty());
            }
            at += fills.len();
        }
        None
    }

    pub(crate) fn page_url(&self, index: usize) -> Option<&str> {
        match self.blocks.get(self.block_of(index)?)? {
            Block::TopHit(Row {
                lead: Lead::Page { url, .. },
                ..
            })
            | Block::Row(Row {
                lead: Lead::Page { url, .. },
                ..
            }) => Some(url),
            _ => None,
        }
    }

    /// Where Up or Down goes from `selected`. The tiles are one row: Down
    /// from any tile goes to the first entry under them, and Up from there
    /// comes back to the first tile.
    pub fn step(&self, selected: usize, down: bool) -> usize {
        let count = self.picks().len();
        let tiles = self.tiles();
        if count == 0 {
            return 0;
        }
        if down {
            if selected < tiles {
                return if tiles < count { tiles } else { selected };
            }
            (selected + 1).min(count - 1)
        } else {
            if tiles > 0 && selected == tiles {
                return 0;
            }
            if selected < tiles {
                return selected;
            }
            selected.saturating_sub(1)
        }
    }
}

pub fn placeholder(commands: bool) -> &'static str {
    if commands {
        "Type a command"
    } else {
        "Search or enter address"
    }
}

/// With Ask available, the empty field says all three things Enter does.
pub fn placeholder_with_ask(commands: bool, ask: bool) -> &'static str {
    if ask && !commands {
        "Search, open or ask"
    } else {
        placeholder(commands)
    }
}

/// Alt+Enter duplicates even an already-open hit in the current space.
pub fn new_tab_address(pick: Pick, tabs: &[OpenTab]) -> Option<String> {
    match pick {
        Pick::Go(url) => Some(url),
        Pick::OpenSite(_, url) => Some(url),
        Pick::SwitchTo(tab) => tabs
            .iter()
            .find(|hit| hit.tab == tab)
            .map(|hit| hit.url.clone()),
        _ => None,
    }
}

/// An address as the bar shows it: no scheme, no trailing slash.
pub fn plain_address(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    rest.strip_suffix('/').unwrap_or(rest)
}

fn host(url: &str) -> String {
    crate::shell::split_url(url).0
}

/// The empty bar's last row.
pub fn open_library_row() -> Row {
    Row {
        pick: Pick::OpenLibrary(crate::library_view::Section::History, String::new()),
        lead: Lead::Glyph(crate::icons::LIBRARY),
        title: "Open the Library".into(),
        detail: "History, Later, Saved, Downloads".into(),
        kind: String::new(),
        keys: "Ctrl H",
        fill: String::new(),
    }
}

pub fn for_nothing(sites: &[Site], resume: &[Resume]) -> Results {
    let mut blocks = Vec::new();
    if !sites.is_empty() {
        blocks.push(Block::Tiles(
            sites
                .iter()
                .take(MAX_TILES)
                .map(|site| Tile {
                    pick: Pick::OpenSite(site.place, site.url.clone()),
                    lead: Lead::Page {
                        url: site.url.clone(),
                        tab: site.tab,
                    },
                    title: if site.title.is_empty() {
                        host(&site.url)
                    } else {
                        site.title.clone()
                    },
                })
                .collect(),
        ));
    }
    if !resume.is_empty() {
        blocks.push(Block::Section("Continue"));
        blocks.extend(resume.iter().take(MAX_CONTINUE).map(|task| {
            Block::Row(Row {
                pick: Pick::Reopen(task.task),
                lead: Lead::Page {
                    url: task.url.clone(),
                    tab: None,
                },
                title: task.title.clone(),
                detail: host(&task.url),
                kind: task.kind.clone(),
                keys: "",
                fill: String::new(),
            })
        }));
    }
    Results { blocks }
}

pub fn for_this_tab(tab: Tab, url: &str, today: bool) -> Results {
    let mut chips = vec![Chip {
        pick: Pick::Run(Run::Menu(Action::CopyLink(url.to_string()))),
        text: "Copy link".into(),
        fill: String::new(),
    }];
    if today {
        chips.push(Chip {
            pick: Pick::Run(Run::Menu(Action::PinTab(tab))),
            text: "Pin".into(),
            fill: String::new(),
        });
        chips.push(Chip {
            pick: Pick::Run(Run::Menu(Action::FavoriteTab(tab))),
            text: "Favorite".into(),
            fill: String::new(),
        });
    }
    Results {
        blocks: vec![Block::Chips(chips)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jaal_engine::{Suggestion, Suggestions, TabCommand, sys};

    fn tab(slot: u32) -> Tab {
        Tab::from_raw(sys::jaal_handle {
            slot,
            generation: 1,
        })
    }

    fn tabs() -> Vec<OpenTab> {
        vec![
            OpenTab {
                tab: tab(1),
                title: "How native apps draw".into(),
                url: "https://jaal.app/research".into(),
                pinned: false,
            },
            OpenTab {
                tab: tab(2),
                title: "Speedometer 3.1".into(),
                url: "https://browserbench.org/Speedometer3.1/".into(),
                pinned: true,
            },
        ]
    }

    fn found(
        kind: &str,
        contents: &str,
        description: &str,
        url: &str,
        relevance: i32,
    ) -> Suggestion {
        Suggestion {
            kind: kind.into(),
            match_type: String::new(),
            contents: contents.into(),
            description: description.into(),
            url: url.into(),
            fill: contents.into(),
            inline: String::new(),
            default: false,
            relevance,
            open_tab: false,
        }
    }

    fn answer(text: &str, mut matches: Vec<Suggestion>) -> Suggestions {
        matches[0].default = true;
        Suggestions {
            text: text.into(),
            done: true,
            matches,
        }
    }

    fn rows(results: &Results) -> Vec<(String, String, Pick)> {
        results
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Answer(row) | Block::TopHit(row) | Block::Row(row) => {
                    Some((row.title.clone(), row.kind.clone(), row.pick.clone()))
                }
                _ => None,
            })
            .collect()
    }

    fn chips(results: &Results) -> Vec<String> {
        results
            .blocks
            .iter()
            .flat_map(|block| match block {
                Block::Chips(chips) => chips.iter().map(|chip| chip.text.clone()).collect(),
                _ => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn alt_enter_opens_the_typed_or_selected_address_even_for_an_open_tab() {
        let tabs = tabs();
        let pick = Pick::Go("example.org".into());
        assert_eq!(new_tab_address(pick, &tabs).as_deref(), Some("example.org"));
        assert_eq!(new_tab_address(Pick::CopyAnswer("42".into()), &tabs), None);
        assert_eq!(
            new_tab_address(Pick::SwitchTo(tabs[0].tab), &tabs),
            Some(tabs[0].url.clone())
        );
    }

    #[test]
    fn command_mode_changes_the_empty_fields_prompt() {
        assert_eq!(placeholder(true), "Type a command");
        assert_eq!(placeholder(false), "Search or enter address");
    }

    #[test]
    fn a_calculator_answer_leads_the_list_and_copies_only_the_result() {
        let search = found("search", "7*6", "", "https://search.test/?q=7*6", 1500);
        let calc = found("answer", "7*6 = 42", "", "https://search.test/?q=42", 900);
        for matches in [
            vec![search.clone(), calc.clone()],
            vec![calc.clone(), search.clone()],
        ] {
            let results = for_typed("7*6", &[], &answer("7*6", matches), false, true);
            assert!(
                matches!(&results.blocks[0], Block::Answer(row) if row.title == "42" && row.detail == "7*6")
            );
            assert_eq!(results.picks()[0], &Pick::CopyAnswer("42".into()));
            assert!(
                results
                    .picks()
                    .contains(&&Pick::Go("https://search.test/?q=7*6".into()))
            );
        }
    }

    #[test]
    fn chromes_default_is_the_top_hit_and_the_rest_rank_by_relevance() {
        let mut garden = found(
            "history",
            "garden.example/notes",
            "Garden notes",
            "https://garden.example/notes",
            1400,
        );
        garden.inline = "en.example/notes".into();
        let suggestions = answer(
            "gard",
            vec![
                garden,
                found(
                    "search",
                    "gard",
                    "",
                    "https://www.google.com/search?q=gard",
                    1300,
                ),
                found(
                    "bookmark",
                    "gardenia.org",
                    "Gardenias",
                    "https://gardenia.org/",
                    900,
                ),
                found("history", "guard.dev", "Guard", "https://guard.dev/", 1100),
                found(
                    "search",
                    "gardening tips",
                    "",
                    "https://www.google.com/search?q=gardening+tips",
                    600,
                ),
            ],
        );
        let results = for_typed("gard", &tabs(), &suggestions, true, false);
        assert_eq!(
            rows(&results),
            vec![
                // Completed in the field, so the row shows the same address.
                (
                    "garden.example/notes".into(),
                    "Go".into(),
                    Pick::Go("https://garden.example/notes".into())
                ),
                (
                    "Guard".into(),
                    "History".into(),
                    Pick::Go("https://guard.dev/".into())
                ),
                (
                    "Gardenias".into(),
                    "Bookmark".into(),
                    Pick::Go("https://gardenia.org/".into())
                ),
            ]
        );
        assert_eq!(chips(&results), vec!["gard", "gardening tips"]);
        assert_eq!(
            results.top_hit().map(|row| row.detail.as_str()),
            // The address is the title, so the line under it is the page's.
            Some("History \u{b7} Garden notes")
        );
    }

    #[test]
    fn an_open_tab_takes_its_history_rows_place_a_little_higher() {
        let mut speed = found(
            "history",
            "browserbench.org/Speedometer3.1",
            "Speedometer 3.1",
            "https://browserbench.org/Speedometer3.1/",
            1000,
        );
        speed.open_tab = true;
        let suggestions = answer(
            "speed",
            vec![
                found(
                    "search",
                    "speed",
                    "",
                    "https://www.google.com/search?q=speed",
                    1300,
                ),
                found(
                    "history",
                    "speed.cloudflare.com",
                    "Internet speed test",
                    "https://speed.cloudflare.com/",
                    1050,
                ),
                speed,
            ],
        );
        let results = for_typed("speed", &tabs(), &suggestions, false, false);
        // Chrome's best is a search, but a tab starts with the text: the tab
        // is the top hit and the search becomes the first chip.
        assert_eq!(
            rows(&results),
            vec![
                (
                    "Speedometer 3.1".into(),
                    "Switch".into(),
                    Pick::SwitchTo(tab(2))
                ),
                (
                    "Internet speed test".into(),
                    "History".into(),
                    Pick::Go("https://speed.cloudflare.com/".into())
                ),
            ]
        );
        assert_eq!(chips(&results), vec!["speed"]);
        assert_eq!(
            results.top_hit().map(|row| row.detail.as_str()),
            Some("Pinned tab \u{b7} browserbench.org")
        );
    }

    #[test]
    fn a_tab_chrome_does_not_suggest_still_ranks_among_its_suggestions() {
        let suggestions = answer(
            "ative",
            vec![
                found(
                    "search",
                    "ative",
                    "",
                    "https://www.google.com/search?q=ative",
                    1300,
                ),
                found(
                    "history",
                    "native.dev",
                    "Native",
                    "https://native.dev/",
                    900,
                ),
            ],
        );
        // "ative" is inside a word of the tab's title, not at a word's start:
        // Chrome's search stays the top hit, and the tab ranks under the
        // history row by TAB_INSIDE_RELEVANCE.
        let results = for_typed("ative", &tabs(), &suggestions, false, false);
        assert_eq!(rows(&results)[0].1, "Search");
        assert_eq!(
            rows(&results)[1..],
            [
                (
                    "Native".into(),
                    "History".into(),
                    Pick::Go("https://native.dev/".into())
                ),
                (
                    "How native apps draw".into(),
                    "Tab".into(),
                    Pick::SwitchTo(tab(1))
                ),
            ]
        );
    }

    #[test]
    fn until_chrome_answers_for_this_text_the_text_and_the_tabs_show() {
        let late = answer(
            "spe",
            vec![found("search", "spe", "", "https://g/?q=spe", 1300)],
        );
        let results = for_typed("speed", &tabs(), &late, false, false);
        assert_eq!(
            rows(&results),
            vec![
                ("speed".into(), "Search".into(), Pick::Go("speed".into())),
                (
                    "Speedometer 3.1".into(),
                    "Pinned".into(),
                    Pick::SwitchTo(tab(2))
                ),
            ]
        );
        let address = for_typed(
            "example.com/docs",
            &[],
            &Suggestions::default(),
            false,
            true,
        );
        assert_eq!(
            rows(&address),
            vec![(
                "example.com/docs".into(),
                "Load here".into(),
                Pick::Go("example.com/docs".into())
            )]
        );
    }

    #[test]
    fn rows_stop_at_five_and_chips_at_four_without_repeats() {
        let mut matches = vec![found("search", "a", "", "https://g/?q=a", 2000)];
        for n in 0..8 {
            matches.push(found(
                "history",
                &format!("a{n}.com"),
                &format!("A {n}"),
                &format!("https://a{n}.com/"),
                1000 - n,
            ));
            matches.push(found(
                "search",
                &format!("a {}", n % 3),
                "",
                &format!("https://g/?q=a+{n}"),
                500,
            ));
        }
        let results = for_typed("a", &[], &answer("a", matches), false, false);
        assert_eq!(rows(&results).len(), 1 + MAX_ROWS);
        assert_eq!(chips(&results), vec!["a 0", "a 1", "a 2"]);
    }

    #[test]
    fn the_inline_completion_is_chromes_for_this_exact_text() {
        let mut first = found(
            "history",
            "garden.example",
            "Garden",
            "https://garden.example/",
            1400,
        );
        first.inline = "en.example".into();
        let suggestions = answer("gard", vec![first]);
        assert_eq!(inline_completion("gard", &suggestions), "en.example");
        // Suggestions for other text, or none flagged default, complete nothing.
        assert_eq!(inline_completion("gar", &suggestions), "");
        let mut not_default = suggestions.clone();
        not_default.matches[0].default = false;
        assert_eq!(inline_completion("gard", &not_default), "");
    }

    #[test]
    fn typing_the_next_letters_of_a_completion_keeps_the_rest() {
        assert_eq!(carry_completion("gard", "en.example", "garde"), "n.example");
        // Case as typed: the field keeps what the user typed.
        assert_eq!(carry_completion("gard", "en.example", "GARDE"), "n.example");
        // Another letter, a deletion, or the whole of it: nothing left.
        assert_eq!(carry_completion("gard", "en.example", "gardx"), "");
        assert_eq!(carry_completion("gard", "en.example", "gar"), "");
        assert_eq!(carry_completion("gard", "en.example", "garden.example"), "");
        assert_eq!(carry_completion("gard", "", "garde"), "");
    }

    fn state() -> CommandState {
        CommandState {
            sidebar_hidden: false,
            space_name: "Work".into(),
            today: 2,
            other_spaces: vec![(7, "Personal".into())],
            tab: Some(ActiveTab {
                tab: tab(1),
                url: "https://jaal.app/".into(),
                in_today: true,
            }),
        }
    }

    fn titles(results: &Results) -> Vec<String> {
        rows(results)
            .into_iter()
            .map(|(title, _, _)| title)
            .collect()
    }

    #[test]
    fn commands_match_word_starts_of_their_title_and_words() {
        let list = commands(&state());
        assert_eq!(titles(&for_commands("side", &list)), vec!["Hide sidebar"]);
        assert_eq!(
            titles(&for_commands("toggle sid", &list)),
            vec!["Hide sidebar"]
        );
        assert_eq!(
            titles(&for_commands("zoom", &list)),
            vec!["Zoom in", "Zoom out", "Reset zoom"]
        );
        assert_eq!(
            titles(&for_commands("pers", &list)),
            vec!["Switch to Personal", "Move this tab to Personal"]
        );
        // Inside a word is not a match: "ide" is in "Hide" and "sidebar".
        assert!(!titles(&for_commands("ide", &list)).contains(&"Hide sidebar".to_string()));
        assert_eq!(
            for_commands("xyzzy", &list).blocks,
            vec![Block::Note(
                "No command matches \u{201c}xyzzy\u{201d}".into()
            )]
        );
        // Nothing after > lists them all.
        assert_eq!(for_commands("", &list).picks().len(), list.len());
    }

    #[test]
    fn commands_run_what_the_shortcuts_and_menus_do_and_show_the_keys() {
        let list = commands(&state());
        let find = |title: &str| list.iter().find(|command| command.title == title).unwrap();
        assert_eq!(
            find("Hide sidebar").run,
            Run::Shortcut(Shortcut::ToggleSidebar)
        );
        assert_eq!(find("Hide sidebar").keys, "Ctrl S");
        assert_eq!(find("Open history").keys, "Ctrl H");
        assert_eq!(
            find("Downloads").run,
            Run::Shortcut(Shortcut::ShowDownloads)
        );
        assert_eq!(
            find("Settings").run,
            Run::Settings(crate::settings::Section::General, "")
        );
        assert_eq!(find("Set up jaal again").run, Run::SetUpAgain);
        assert_eq!(
            find("Import from another browser").run,
            Run::ImportFromBrowser
        );
        assert_eq!(
            find("Zoom in").run,
            Run::Shortcut(Shortcut::Command(TabCommand::ZoomIn))
        );
        assert_eq!(
            find("Clear Today in Work").detail,
            "2 tabs go to the Library"
        );
        assert_eq!(find("Pin this tab").run, Run::Menu(Action::PinTab(tab(1))));
    }

    #[test]
    fn commands_that_need_a_tab_or_tabs_to_clear_leave_the_list_without_one() {
        let list = commands(&CommandState {
            sidebar_hidden: true,
            today: 0,
            tab: None,
            ..state()
        });
        let all: Vec<&str> = list.iter().map(|command| command.title.as_str()).collect();
        assert!(all.contains(&"Show sidebar"));
        assert!(all.contains(&"Switch to Personal"));
        for gone in [
            "Clear Today in Work",
            "Print",
            "Zoom in",
            "Move this tab to Personal",
            "Pin this tab",
        ] {
            assert!(!all.contains(&gone), "{gone} is listed without a tab");
        }
    }

    fn site(id: Id, title: &str) -> Site {
        Site {
            place: Place::Pinned(id),
            title: title.into(),
            url: format!("https://{}.com/", title.to_lowercase()),
            tab: None,
        }
    }

    #[test]
    fn with_nothing_typed_the_sites_are_tiles_then_continue() {
        let sites: Vec<Site> = (1..=8).map(|n| site(n, &format!("Site{n}"))).collect();
        let resume = vec![Resume {
            task: 3,
            title: "Garden notes".into(),
            url: "https://garden.example/notes".into(),
            kind: "Closed".into(),
        }];
        let results = for_nothing(&sites, &resume);
        assert_eq!(results.tiles(), MAX_TILES);
        assert_eq!(results.blocks[1], Block::Section("Continue"));
        assert_eq!(results.picks().last(), Some(&&Pick::Reopen(3)));
        assert_eq!(
            results.picks()[0],
            &Pick::OpenSite(Place::Pinned(1), "https://site1.com/".into())
        );
        assert_eq!(results.height(), TILES_HEIGHT + SECTION_HEIGHT + ROW_HEIGHT);
        // Nothing to show: no blocks at all.
        assert_eq!(for_nothing(&[], &[]).blocks, vec![]);
    }

    #[test]
    fn an_entry_is_found_in_its_block_for_scrolling() {
        let sites: Vec<Site> = (1..=3).map(|n| site(n, &format!("S{n}"))).collect();
        let resume = vec![Resume {
            task: 9,
            title: "T".into(),
            url: "https://t.example/".into(),
            kind: "Closed".into(),
        }];
        let results = for_nothing(&sites, &resume);
        // Blocks: the tiles, "Continue", the row.
        assert_eq!(results.block_of(2), Some(0));
        assert_eq!(results.block_of(3), Some(2));
        assert_eq!(results.block_of(4), None);
    }

    #[test]
    fn the_arrows_cross_the_tiles_as_one_row() {
        let sites: Vec<Site> = (1..=3).map(|n| site(n, &format!("S{n}"))).collect();
        let resume: Vec<Resume> = (10..12)
            .map(|task| Resume {
                task,
                title: format!("T{task}"),
                url: "https://t.example/".into(),
                kind: "Closed".into(),
            })
            .collect();
        let results = for_nothing(&sites, &resume);
        // Tiles are 0..3, Continue rows 3 and 4.
        assert_eq!(results.step(1, true), 3);
        assert_eq!(results.step(3, false), 0);
        assert_eq!(results.step(3, true), 4);
        assert_eq!(results.step(4, true), 4);
        assert_eq!(results.step(0, false), 0);
    }

    #[test]
    fn ctrl_l_offers_the_pages_actions_until_the_address_changes() {
        let today = for_this_tab(tab(1), "https://jaal.app/", true);
        assert_eq!(chips(&today), vec!["Copy link", "Pin", "Favorite"]);
        let pinned = for_this_tab(tab(1), "https://jaal.app/", false);
        assert_eq!(
            pinned.picks(),
            vec![&Pick::Run(Run::Menu(Action::CopyLink(
                "https://jaal.app/".into()
            )))]
        );
    }

    #[test]
    fn tab_fills_in_the_selected_rows_address() {
        let suggestions = answer(
            "speed",
            vec![
                found("search", "speed", "", "https://g/?q=speed", 1300),
                found(
                    "history",
                    "speed.cloudflare.com",
                    "Internet speed test",
                    "https://speed.cloudflare.com/",
                    1050,
                ),
            ],
        );
        let results = for_typed("speed", &tabs(), &suggestions, false, false);
        assert_eq!(results.fill(0), Some("browserbench.org/Speedometer3.1"));
        assert_eq!(results.fill(1), Some("speed.cloudflare.com"));
        assert_eq!(results.fill(2), Some("speed"));
        assert_eq!(results.fill(3), None);
    }

    #[test]
    fn composer_ranks_an_address_a_search_and_a_question_locally() {
        let ranked = |text| {
            with_ask(
                for_typed(text, &[], &Suggestions::default(), false, false),
                text,
            )
        };
        let address = ranked("example.org");
        assert_eq!(
            address.picks(),
            vec![
                &Pick::Go("example.org".into()),
                &Pick::Ask("example.org".into()),
            ]
        );
        assert_eq!(ranked("browser tabs").kind_at(0), Some("Search"));
        let question = ranked("Why do tabs pile up?");
        assert_eq!(question.top_hit().unwrap().kind, "Ask");
        assert_eq!(question.kind_at(1), Some("Search"));
    }
}
