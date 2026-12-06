//! What the command bar lists: option B of the address bar
//! (docs/design/proposals/2026-12-04-address-bar-try.html). One list ranked
//! best first under a big top hit, Chrome's search suggestions as one line
//! of chips, `>` for a list of commands, and with nothing typed the active
//! space's sites as tiles, then Continue from the Library.
//!
//! Only data: what each row shows and what Enter on it does. command_bar.rs
//! draws it and shell.rs carries it out.

use crate::icons;
use crate::menu::Action;
use crate::shell::Shortcut;
use crate::sidebar::{Id, Place};
use jaal_engine::{Suggestion, Suggestions, Tab, TabCommand};

/// Rows under the top hit, as in the design.
pub const MAX_ROWS: usize = 5;
pub const MAX_CHIPS: usize = 4;
/// One row of tiles: the design's grid has six columns.
pub const MAX_TILES: usize = 6;
pub const MAX_CONTINUE: usize = 3;

// Heights in DIPs, from the design's CSS.
pub const TOP_HIT_HEIGHT: i32 = 60;
pub const ROW_HEIGHT: i32 = 40;
pub const CHIPS_HEIGHT: i32 = 40;
/// A 72 DIP tile with 6 above and 4 below.
pub const TILES_HEIGHT: i32 = 82;
pub const SECTION_HEIGHT: i32 = 28;

/// How much an open tab outranks Chrome's own suggestion of the same page:
/// switching to it beats opening it a second time.
const TAB_BOOST: i32 = 100;
/// What Chrome would give an open tab it doesn't suggest itself, such as a
/// page it keeps out of history: about a good history match when a word of
/// its title or its address starts with the text, less when the text is
/// only somewhere inside.
const TAB_PREFIX_RELEVANCE: i32 = 1200;
const TAB_INSIDE_RELEVANCE: i32 = 800;

/// An open tab, as the bar matches it.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenTab {
    pub tab: Tab,
    pub title: String,
    pub url: String,
    /// It is a pinned item's or a favorite's tab, not a Today tab.
    pub pinned: bool,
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

/// A Library task to pick up again, for Continue.
#[derive(Debug, Clone, PartialEq)]
pub struct Resume {
    pub task: Id,
    pub title: String,
    pub url: String,
    /// "Closed", "Archived", or when it comes back from Later.
    pub kind: String,
}

/// What a command runs.
#[derive(Debug, Clone, PartialEq)]
pub enum Run {
    /// What the shortcut does, so the two never differ.
    Shortcut(Shortcut),
    /// What the sidebar's menu item does.
    Menu(Action),
    /// The Today list's Clear.
    ClearToday,
    /// A browser page in a new tab, such as chrome://settings.
    OpenPage(&'static str),
    SwitchSpace(Id),
    /// jaal's setup window, every step again (onboarding/).
    SetUpAgain,
    /// Setup's import screens only.
    ImportFromBrowser,
}

/// One entry of the `>` list.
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

/// What Enter on an entry does.
#[derive(Debug, Clone, PartialEq)]
pub enum Pick {
    SwitchTo(Tab),
    CopyAnswer(String),
    /// A page or a search to load: in a new tab or in this one, by the bar's
    /// mode. The text may be an address or a raw search query.
    Go(String),
    /// A favorite's or pinned item's page: its tab, or a new one in its
    /// place.
    OpenSite(Place, String),
    /// A Library task, opened again.
    Reopen(Id),
    Run(Run),
}

/// The icon at an entry's start.
#[derive(Debug, Clone, PartialEq)]
pub enum Lead {
    /// A page's favicon: its open tab's, or its site's letter.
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
    /// A command's shortcut.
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
    /// A line saying there is nothing, such as no matching command.
    Note(String),
}

impl Block {
    pub fn height(&self) -> i32 {
        match self {
            Block::TopHit(_) => TOP_HIT_HEIGHT,
            Block::Answer(_) => 96,
            Block::Row(_) | Block::Note(_) => ROW_HEIGHT,
            Block::Chips(_) => CHIPS_HEIGHT,
            Block::Tiles(_) => TILES_HEIGHT,
            Block::Section(_) => SECTION_HEIGHT,
        }
    }

    /// The entries the arrows move between, in reading order.
    fn picks(&self) -> Vec<&Pick> {
        match self {
            Block::Answer(row) | Block::TopHit(row) | Block::Row(row) => vec![&row.pick],
            Block::Chips(chips) => chips.iter().map(|chip| &chip.pick).collect(),
            Block::Tiles(tiles) => tiles.iter().map(|tile| &tile.pick).collect(),
            Block::Section(_) | Block::Note(_) => Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Results {
    pub blocks: Vec<Block>,
}

impl Results {
    pub fn picks(&self) -> Vec<&Pick> {
        self.blocks.iter().flat_map(Block::picks).collect()
    }

    pub fn height(&self) -> i32 {
        self.blocks.iter().map(Block::height).sum()
    }

    /// The block the entry at `index` is in.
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

    /// How many of the first entries are tiles.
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

    /// What Tab fills in for the entry at `index`.
    pub fn fill(&self, index: usize) -> Option<&str> {
        let mut at = 0;
        for block in &self.blocks {
            let fills: Vec<&str> = match block {
                Block::Answer(row) | Block::TopHit(row) | Block::Row(row) => {
                    vec![row.fill.as_str()]
                }
                Block::Chips(chips) => chips.iter().map(|chip| chip.fill.as_str()).collect(),
                Block::Tiles(tiles) => tiles.iter().map(|_| "").collect(),
                Block::Section(_) | Block::Note(_) => Vec::new(),
            };
            if index < at + fills.len() {
                return Some(fills[index - at]).filter(|fill| !fill.is_empty());
            }
            at += fills.len();
        }
        None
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

/// Alt+Enter duplicates even an already-open hit in the current space.
pub fn new_tab_address(pick: Pick, tabs: &[OpenTab]) -> Option<String> {
    match pick {
        Pick::Go(url) => Some(url),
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

fn same_page(a: &str, b: &str) -> bool {
    !a.is_empty() && plain_address(a) == plain_address(b)
}

/// Whether `needle` starts the text or one of its words.
fn starts_a_word(text: &str, needle: &str) -> bool {
    text.starts_with(needle)
        || text
            .match_indices(needle)
            .any(|(at, _)| !text[..at].ends_with(|c: char| c.is_alphanumeric()))
}

/// The completion to show after `typed`, selected: what Chrome inlines for
/// its default suggestion, once its suggestions are for exactly this text.
pub fn inline_completion(typed: &str, suggestions: &Suggestions) -> String {
    if typed.is_empty() || suggestions.text != typed {
        return String::new();
    }
    suggestions
        .matches
        .iter()
        .find(|found| found.default)
        .map(|found| found.inline.clone())
        .unwrap_or_default()
}

/// What is left of a shown completion once more was typed. Typing the next
/// letters of it keeps the rest selected while Chrome works out its new
/// suggestions, so the completion doesn't flicker away and back.
pub fn carry_completion(typed: &str, completion: &str, now: &str) -> String {
    let full = format!("{typed}{completion}");
    if completion.is_empty()
        || now.len() <= typed.len()
        || now.len() >= full.len()
        || !full.is_char_boundary(now.len())
        || !full[..now.len()].eq_ignore_ascii_case(now)
    {
        return String::new();
    }
    full[now.len()..].to_string()
}

/// How a suggestion of Chrome's shows as a row: its kind word, its icon, its
/// title and the line under or after it.
fn suggestion_row(found: &Suggestion) -> Row {
    let (kind, icon) = match found.kind.as_str() {
        "history" => ("History", icons::CLOCK),
        "bookmark" => ("Bookmark", icons::BOOKMARK),
        "open_tab" => ("Tab", icons::LINK),
        "address" => ("Go", icons::LINK),
        "search" => ("Search", icons::SEARCH),
        "answer" => ("Answer", icons::SPARKLE),
        _ => ("Open", icons::LINK),
    };
    let page = matches!(found.kind.as_str(), "history" | "bookmark" | "open_tab");
    let (title, detail) = if page && !found.description.is_empty() {
        (found.description.clone(), host(&found.url))
    } else {
        (found.contents.clone(), found.description.clone())
    };
    Row {
        pick: Pick::Go(found.url.clone()),
        lead: if page {
            Lead::Page {
                url: found.url.clone(),
                tab: None,
            }
        } else {
            Lead::Glyph(icon)
        },
        title,
        detail,
        kind: kind.into(),
        keys: "",
        fill: found.fill.clone(),
    }
}

fn tab_row(tab: &OpenTab) -> Row {
    Row {
        pick: Pick::SwitchTo(tab.tab),
        lead: Lead::Page {
            url: tab.url.clone(),
            tab: Some(tab.tab),
        },
        title: if tab.title.is_empty() {
            plain_address(&tab.url).to_string()
        } else {
            tab.title.clone()
        },
        detail: host(&tab.url),
        kind: if tab.pinned { "Pinned" } else { "Tab" }.into(),
        keys: "",
        fill: plain_address(&tab.url).to_string(),
    }
}

/// The row for the text itself, until Chrome has answered for it.
fn typed_row(query: &str) -> Row {
    let is_search = jaal_shared::address_url(query).is_none();
    Row {
        pick: Pick::Go(query.to_string()),
        lead: Lead::Glyph(if is_search {
            icons::SEARCH
        } else {
            icons::LINK
        }),
        title: query.to_string(),
        detail: String::new(),
        kind: if is_search { "Search" } else { "Go" }.into(),
        keys: "",
        fill: String::new(),
    }
}

/// The top hit's row: the row with its kind word turned into what Enter
/// does, and the line under its title saying what it is.
fn top_hit(mut row: Row, completed: bool, this_tab: bool) -> Row {
    let what = row.kind.clone();
    row.kind = match &row.pick {
        Pick::SwitchTo(_) => "Switch".into(),
        _ if what == "Search" => "Search".into(),
        _ if this_tab => "Load here".into(),
        _ => "Go".into(),
    };
    row.detail = match what.as_str() {
        "Tab" => format!("Open tab \u{b7} {}", row.detail),
        "Pinned" => format!("Pinned tab \u{b7} {}", row.detail),
        "Search" => "Search the web".into(),
        "Go" => "Go to this address".into(),
        _ if completed => format!("{what} \u{b7} {}", row.title),
        _ if row.detail.is_empty() => what,
        _ => format!("{what} \u{b7} {}", row.detail),
    };
    // With the address completed in the field, the top hit shows the same
    // address, so the field and the row agree.
    if completed && let Pick::Go(url) = &row.pick {
        row.title = plain_address(url).to_string();
    }
    row
}

/// The results for typed text: the top hit, the rest ranked by Chrome's
/// relevance with open tabs above their own history rows, then Chrome's
/// searches as chips. Until Chrome has answered for this text, the matching
/// tabs under the text itself.
///
/// `completed`: the field shows an inline completion of the top hit.
pub fn for_typed(
    query: &str,
    tabs: &[OpenTab],
    suggestions: &Suggestions,
    completed: bool,
    this_tab: bool,
) -> Results {
    let query = query.trim();
    let needle = query.to_lowercase();
    let mut tab_hits: Vec<(&OpenTab, bool)> = tabs
        .iter()
        .filter_map(|tab| {
            let title = tab.title.to_lowercase();
            let address = plain_address(&tab.url).to_lowercase();
            let prefix = starts_a_word(&title, &needle) || address.starts_with(&needle);
            (prefix || title.contains(&needle) || address.contains(&needle))
                .then_some((tab, prefix))
        })
        .collect();
    // Prefix matches first; otherwise the sidebar's order.
    tab_hits.sort_by_key(|(_, prefix)| !prefix);

    let fresh = suggestions.text.trim() == query && !suggestions.matches.is_empty();
    if !fresh {
        let mut blocks = vec![Block::TopHit(top_hit(typed_row(query), false, this_tab))];
        blocks.extend(
            tab_hits
                .iter()
                .take(MAX_ROWS)
                .map(|(tab, _)| Block::Row(tab_row(tab))),
        );
        return Results { blocks };
    }

    let default = suggestions
        .matches
        .iter()
        .position(|found| found.default && found.kind != "answer")
        .or_else(|| {
            suggestions
                .matches
                .iter()
                .position(|found| found.kind != "answer")
        });
    let open_tab_for = |url: &str| tab_hits.iter().find(|(tab, _)| same_page(&tab.url, url));

    // Every page Chrome suggests, as a row; an open tab takes its page's
    // place, a little higher.
    let mut ranked: Vec<(i32, Row)> = Vec::new();
    let mut chips: Vec<Chip> = Vec::new();
    let mut top: Option<Row> = None;
    let mut card = None;
    for (index, found) in suggestions.matches.iter().enumerate() {
        if found.kind == "answer" {
            // Desktop Chromium sends "expression = result". A cached answer
            // can belong to a different expression than the current query.
            let (expression, value) = found.contents.rsplit_once('=').map_or(
                (query, found.contents.as_str()),
                |(expression, value)| {
                    (
                        if expression.trim().is_empty() {
                            query
                        } else {
                            expression.trim()
                        },
                        value,
                    )
                },
            );
            let value = value.trim();
            if !value.is_empty() && card.is_none() {
                let mut row = suggestion_row(found);
                row.title = value.to_owned();
                row.detail = expression.to_owned();
                row.pick = Pick::CopyAnswer(row.title.clone());
                card = Some(row);
            }
            continue;
        }
        let (relevance, row) = match open_tab_for(&found.url) {
            Some((tab, _)) => (found.relevance + TAB_BOOST, tab_row(tab)),
            None => (found.relevance, suggestion_row(found)),
        };
        if Some(index) == default {
            top = Some(row);
        } else if found.kind == "search" {
            chips.push(Chip {
                pick: Pick::Go(found.url.clone()),
                text: found.contents.clone(),
                fill: found.fill.clone(),
            });
        } else {
            ranked.push((relevance, row));
        }
    }
    // Tabs Chrome didn't suggest.
    for (tab, prefix) in &tab_hits {
        let listed = ranked
            .iter()
            .any(|(_, row)| row.pick == Pick::SwitchTo(tab.tab))
            || top
                .as_ref()
                .is_some_and(|row| row.pick == Pick::SwitchTo(tab.tab));
        if !listed {
            let relevance = if *prefix {
                TAB_PREFIX_RELEVANCE
            } else {
                TAB_INSIDE_RELEVANCE
            };
            ranked.push((relevance, tab_row(tab)));
        }
    }
    let mut top = top.unwrap_or_else(|| typed_row(query));
    // When Chrome's best is a search, a tab whose title or address starts
    // with the text is the better guess, as in the design: the search moves
    // to the chips.
    if top.kind == "Search"
        && let Some((tab, _)) = tab_hits.iter().find(|(_, prefix)| *prefix)
    {
        if let Pick::Go(url) = &top.pick {
            chips.insert(
                0,
                Chip {
                    pick: Pick::Go(url.clone()),
                    text: top.title.clone(),
                    fill: top.fill.clone(),
                },
            );
        }
        ranked.retain(|(_, row)| row.pick != Pick::SwitchTo(tab.tab));
        top = tab_row(tab);
    }
    ranked.sort_by_key(|(relevance, _)| std::cmp::Reverse(*relevance));
    let mut rows: Vec<Row> = Vec::new();
    for (_, row) in ranked {
        let repeats = |other: &Row| {
            other.pick == row.pick
                || matches!((&other.lead, &row.lead),
                    (Lead::Page { url: a, .. }, Lead::Page { url: b, .. }) if same_page(a, b))
        };
        if rows.len() < MAX_ROWS && !repeats(&top) && !rows.iter().any(repeats) {
            rows.push(row);
        }
    }
    let mut blocks = Vec::new();
    if let Some(answer) = card {
        blocks.push(Block::Answer(answer));
        if top.kind == "Search"
            && let Pick::Go(url) = &top.pick
        {
            chips.insert(
                0,
                Chip {
                    pick: Pick::Go(url.clone()),
                    text: top.title,
                    fill: top.fill,
                },
            );
        } else {
            blocks.push(Block::Row(top));
        }
    } else {
        blocks.push(Block::TopHit(top_hit(top, completed, this_tab)));
    }
    let mut seen = Vec::new();
    chips.retain(|chip| {
        let text = chip.text.to_lowercase();
        let keep = !seen.contains(&text);
        seen.push(text);
        keep
    });
    chips.truncate(MAX_CHIPS);

    blocks.extend(rows.into_iter().map(Block::Row));
    if !chips.is_empty() {
        blocks.push(Block::Chips(chips));
    }
    Results { blocks }
}

/// With nothing typed: the space's sites as tiles, then Continue.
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

/// This tab's address, selected and not yet changed (Ctrl+L): what can be
/// done with the page, as chips.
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

/// Whether a command answers to `query`: each typed word starts a word of
/// its title or of its other words.
pub fn command_matches(command: &Command, query: &str) -> bool {
    let words: Vec<String> = format!("{} {}", command.title, command.words)
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|typed| words.iter().any(|word| word.starts_with(typed)))
}

/// After `>`: the commands that answer to the text.
pub fn for_commands(query: &str, commands: &[Command]) -> Results {
    let rows: Vec<Block> = commands
        .iter()
        .filter(|command| command_matches(command, query))
        .map(|command| {
            Block::Row(Row {
                pick: Pick::Run(command.run.clone()),
                lead: Lead::Glyph(command.icon),
                title: command.title.clone(),
                detail: command.detail.clone(),
                kind: String::new(),
                keys: command.keys,
                fill: String::new(),
            })
        })
        .collect();
    if rows.is_empty() {
        return Results {
            blocks: vec![Block::Note(format!(
                "No command matches \u{201c}{}\u{201d}",
                query.trim()
            ))],
        };
    }
    Results { blocks: rows }
}

/// What the commands depend on.
pub struct CommandState {
    pub sidebar_hidden: bool,
    pub space_name: String,
    /// Tabs in the active space's Today.
    pub today: usize,
    /// The other spaces, to switch to or move the tab to.
    pub other_spaces: Vec<(Id, String)>,
    /// The active tab: its address, and whether it is a Today tab.
    pub tab: Option<(Tab, String, bool)>,
}

/// The `>` list: what jaal's shortcuts, menus and the Today list already do,
/// with each one's shortcut.
pub fn commands(state: &CommandState) -> Vec<Command> {
    let command = |run: Run, title: &str, words: &'static str, keys: &'static str, icon| Command {
        run,
        title: title.into(),
        detail: String::new(),
        words,
        keys,
        icon,
    };
    let tab_command = |command: TabCommand| Run::Shortcut(Shortcut::Command(command));
    let mut list = vec![
        command(
            Run::Shortcut(Shortcut::ToggleSidebar),
            if state.sidebar_hidden {
                "Show sidebar"
            } else {
                "Hide sidebar"
            },
            "toggle sidebar compact",
            "Ctrl S",
            icons::SIDEBAR,
        ),
        command(
            Run::Menu(Action::NewSpace),
            "New space",
            "add create",
            "",
            icons::PLUS,
        ),
    ];
    if state.today > 0 {
        list.push(Command {
            detail: format!(
                "{} tab{} go to the Library",
                state.today,
                if state.today == 1 { "" } else { "s" }
            ),
            ..command(
                Run::ClearToday,
                &format!("Clear Today in {}", state.space_name),
                "archive close tabs",
                "",
                icons::LIBRARY,
            )
        });
    }
    list.extend([
        command(
            Run::Shortcut(Shortcut::ReopenClosedTab),
            "Reopen closed tab",
            "undo restore",
            "Ctrl Shift T",
            icons::BACK,
        ),
        command(
            Run::Shortcut(Shortcut::ShowHistory),
            "Open history",
            "visited pages",
            "Ctrl H",
            icons::CLOCK,
        ),
        command(
            Run::Shortcut(Shortcut::ShowDownloads),
            "Downloads",
            "files library",
            "Ctrl J",
            icons::DOWNLOAD,
        ),
        command(
            Run::OpenPage("chrome://settings"),
            "Settings",
            "preferences options",
            "",
            icons::SITE,
        ),
        command(
            Run::ImportFromBrowser,
            "Import from another browser",
            "bring bookmarks history passwords arc chrome edge firefox zen",
            "",
            icons::DOWNLOAD,
        ),
        command(
            Run::SetUpAgain,
            "Set up jaal again",
            "setup onboarding welcome first run",
            "",
            icons::SPARKLE,
        ),
        command(
            Run::OpenPage("chrome://extensions"),
            "Extensions",
            "add-ons manage",
            "",
            icons::EXTENSION,
        ),
        command(
            Run::Shortcut(Shortcut::ClearBrowsingData),
            "Delete browsing data",
            "clear history cookies cache",
            "Ctrl Shift Del",
            icons::TRASH,
        ),
        command(
            Run::Shortcut(Shortcut::Command(TabCommand::TaskManager)),
            "Task manager",
            "processes memory",
            "Shift Esc",
            icons::ACTIVITY,
        ),
        command(
            Run::Shortcut(Shortcut::ToggleFullscreen),
            "Full screen",
            "fullscreen",
            "F11",
            icons::WINDOW_MAXIMIZE,
        ),
    ]);
    if let Some((tab, url, today)) = &state.tab {
        list.extend([
            command(
                Run::Shortcut(Shortcut::Find),
                "Find in page",
                "search text",
                "Ctrl F",
                icons::SEARCH,
            ),
            command(
                Run::Shortcut(Shortcut::Reload),
                "Reload",
                "refresh",
                "Ctrl R",
                icons::RELOAD,
            ),
            command(
                tab_command(TabCommand::Print),
                "Print",
                "pdf",
                "Ctrl P",
                icons::PRINT,
            ),
            command(
                tab_command(TabCommand::DevTools),
                "Developer tools",
                "devtools inspect console",
                "F12",
                icons::CODE,
            ),
            command(
                tab_command(TabCommand::ZoomIn),
                "Zoom in",
                "bigger larger",
                "Ctrl +",
                icons::PLUS,
            ),
            command(
                tab_command(TabCommand::ZoomOut),
                "Zoom out",
                "smaller",
                "Ctrl \u{2212}",
                icons::MINUS,
            ),
            command(
                tab_command(TabCommand::ZoomReset),
                "Reset zoom",
                "actual size 100",
                "Ctrl 0",
                icons::SEARCH,
            ),
            command(
                tab_command(TabCommand::ViewSource),
                "View source",
                "html code",
                "Ctrl U",
                icons::CODE,
            ),
            command(
                Run::Menu(Action::CopyLink(url.clone())),
                "Copy link",
                "url address",
                "",
                icons::LINK,
            ),
            command(
                Run::Shortcut(Shortcut::CloseTab),
                "Close tab",
                "",
                "Ctrl W",
                icons::CLOSE,
            ),
        ]);
        if *today {
            list.push(command(
                Run::Menu(Action::PinTab(*tab)),
                "Pin this tab",
                "",
                "",
                icons::PIN,
            ));
            list.push(command(
                Run::Menu(Action::FavoriteTab(*tab)),
                "Add this tab to favorites",
                "favorite star",
                "",
                icons::STAR,
            ));
        }
    }
    for (id, name) in &state.other_spaces {
        list.push(command(
            Run::SwitchSpace(*id),
            &format!("Switch to {name}"),
            "go space",
            "",
            icons::SPACES,
        ));
        if let Some((tab, _, _)) = &state.tab {
            list.push(command(
                Run::Menu(Action::MoveTabToSpace(*tab, *id)),
                &format!("Move this tab to {name}"),
                "space",
                "",
                icons::SPACE,
            ));
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use jaal_engine::sys;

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
            tab: Some((tab(1), "https://jaal.app/".into(), true)),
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
        assert_eq!(find("Settings").run, Run::OpenPage("chrome://settings"));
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
}
