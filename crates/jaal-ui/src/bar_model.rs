mod ask;
pub(crate) use ask::ask_row;
pub use ask::is_question;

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
pub const MAX_CONTINUE: usize = 3;
/// The empty bar's Recent rows: running threads first, then open tabs.
pub const MAX_RECENT: usize = 5;
pub const MAX_RECENT_THREADS: usize = 3;

// Heights in DIPs, from the design (docs/design/2026-12-07-polish.md).
pub const TOP_HIT_HEIGHT: i32 = 56;
pub const ROW_HEIGHT: i32 = 40;
pub const CHIPS_HEIGHT: i32 = 36;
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
    /// An AI thread of this space, by id: its page.
    OpenThread(String),
    /// A fresh thread page, its prompt still to be written.
    NewThread,
}

/// What a thread is doing, as its row says it.
#[derive(Debug, Clone, PartialEq)]
pub enum ThreadState {
    /// The agent's current step, such as "Reading Wikipedia".
    Working(String),
    /// An agent tab waits on an approval or a sign-in.
    NeedsYou,
    Idle,
}

/// An existing thread, drawn with its lab's logo, its state and the
/// favicons of the tabs it works in.
#[derive(Debug, Clone, PartialEq)]
pub struct ThreadRow {
    pub pick: Pick,
    pub title: String,
    pub provider: String,
    pub state: ThreadState,
    /// Up to three of its tabs' pages.
    pub pages: Vec<String>,
    /// It is the best match for the typed words, drawn as the top hit.
    pub top: bool,
}

/// Keep Chrome's navigation matches and add Ask to the same keyboard list.
#[cfg(test)]
fn with_ask(mut results: Results, text: &str) -> Results {
    let text = text.trim();
    if text.is_empty() {
        return results;
    }
    let ask = ask_row(text, text, "");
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
pub enum Block {
    /// The best result, taller, with a line under its title.
    TopHit(Row),
    Answer(Row),
    Row(Row),
    /// Chrome's search suggestions, one line.
    Chips(Vec<Chip>),
    Thread(ThreadRow),
    Section(&'static str),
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
            Block::Thread(thread) if thread.top => TOP_HIT_HEIGHT,
            Block::Row(_) | Block::Thread(_) | Block::Note(_) => ROW_HEIGHT,
            Block::Library(_) => LIBRARY_HEIGHT,
            Block::Chips(_) => CHIPS_HEIGHT,
            Block::Section(_) => SECTION_HEIGHT,
        }
    }

    /// The entries the arrows move between, in reading order.
    fn picks(&self) -> Vec<&Pick> {
        match self {
            Block::Answer(row) | Block::TopHit(row) | Block::Row(row) | Block::Library(row) => {
                vec![&row.pick]
            }
            Block::Chips(chips) => chips.iter().map(|chip| &chip.pick).collect(),
            Block::Thread(thread) => vec![&thread.pick],
            Block::Section(_) | Block::Note(_) => Vec::new(),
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
            Block::Thread(_) => Some("Thread"),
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

    /// The titles listed under a section's heading, for the logs.
    pub fn section_titles(&self, section: &str) -> Vec<&str> {
        self.blocks
            .iter()
            .skip_while(|block| !matches!(block, Block::Section(name) if *name == section))
            .skip(1)
            .map_while(|block| match block {
                Block::Row(row) => Some(row.title.as_str()),
                Block::Thread(thread) => Some(thread.title.as_str()),
                _ => None,
            })
            .collect()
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
                Block::Answer(row) | Block::TopHit(row) | Block::Row(row) | Block::Library(row) => {
                    vec![row.fill.as_str()]
                }
                Block::Chips(chips) => chips.iter().map(|chip| chip.fill.as_str()).collect(),
                Block::Thread(thread) => vec![thread.title.as_str()],
                Block::Section(_) | Block::Note(_) => Vec::new(),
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

    /// Where Up or Down goes from `selected`.
    pub fn step(&self, selected: usize, down: bool) -> usize {
        let count = self.picks().len();
        if count == 0 {
            0
        } else if down {
            (selected + 1).min(count - 1)
        } else {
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

/// With threads on, the field says it also finds them.
pub fn placeholder_with_threads(commands: bool, threads: bool) -> &'static str {
    if threads && !commands {
        "Search, or go to a tab or thread"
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

/// The empty bar: what you were just doing (threads, then open tabs other
/// than the one you are on), and what you closed.
pub fn for_nothing(
    threads: &[ThreadRow],
    tabs: &[OpenTab],
    current: Option<Tab>,
    resume: &[Resume],
) -> Results {
    let mut recent: Vec<Block> = threads
        .iter()
        .take(MAX_RECENT_THREADS)
        .cloned()
        .map(Block::Thread)
        .collect();
    let room = MAX_RECENT.saturating_sub(recent.len());
    recent.extend(
        tabs.iter()
            .filter(|open| Some(open.tab) != current)
            .take(room)
            .map(|open| Block::Row(tab_row(open))),
    );
    let mut blocks = Vec::new();
    if !recent.is_empty() {
        blocks.push(Block::Section("Recent"));
        blocks.extend(recent);
    }
    if !resume.is_empty() {
        blocks.push(Block::Section("Closed"));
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
