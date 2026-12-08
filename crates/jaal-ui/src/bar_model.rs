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
mod tests;
