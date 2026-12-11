use super::{ActiveTab, Block, Command, Lead, Pick, Results, Row, Run};
use crate::{icons, menu::Action, shell::Shortcut, sidebar::Id};
use jaal_engine::TabCommand;

/// Whether a command answers to `query`: each typed word starts a word of
/// its title or of its other words.
fn command_matches(command: &Command, query: &str) -> bool {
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

pub fn for_setting(text: &str) -> Option<Results> {
    let (section, query) = crate::settings::composer_target(text)?;
    Some(Results {
        blocks: vec![Block::Row(Row {
            pick: Pick::Run(Run::Settings(section, query)),
            lead: Lead::Glyph(section.icon()),
            title: if query.is_empty() { "Settings" } else { query }.into(),
            detail: if query.is_empty() {
                String::new()
            } else {
                format!("Settings › {}", section.label())
            },
            kind: String::new(),
            keys: "",
            fill: String::new(),
        })],
    })
}

pub struct CommandState {
    pub sidebar_hidden: bool,
    pub space_name: String,
    /// Tabs in the active space's Today.
    pub today: usize,
    /// The other spaces, to switch to or move the tab to.
    pub other_spaces: Vec<(Id, String)>,
    /// AI threads are on, so "New thread" opens the thread page.
    pub threads: bool,
    pub tab: Option<ActiveTab>,
}

#[expect(clippy::too_many_lines, reason = "predates the slop gates")]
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
    if state.threads {
        list.push(command(
            Run::NewThread,
            "New thread",
            "ask ai agent chat",
            "",
            icons::SPARKLE,
        ));
    }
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
            "visited pages library journal",
            "Ctrl H",
            icons::CLOCK,
        ),
        command(
            Run::OpenPage("chrome://history"),
            "Chrome history",
            "visited pages chrome://history",
            "",
            icons::CLOCK,
        ),
        command(
            Run::Shortcut(Shortcut::ShowDownloads),
            "Downloads",
            "files library",
            "",
            icons::DOWNLOAD,
        ),
        command(
            Run::Settings(crate::settings::Section::General, ""),
            "Settings",
            "preferences options",
            "Ctrl ,",
            icons::SITE,
        ),
        command(
            Run::SetDarkMode,
            "Dark mode",
            "dark theme|enable dark mode",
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
    if let Some(ActiveTab { tab, url, in_today }) = &state.tab {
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
            command(
                Run::Menu(Action::MuteTab(*tab, true)),
                "Mute tab",
                "mute this tab|mute this",
                "",
                icons::SITE,
            ),
            command(
                Run::Menu(Action::MuteTab(*tab, false)),
                "Unmute tab",
                "unmute this tab|unmute this",
                "",
                icons::SITE,
            ),
        ]);
        if *in_today {
            list.push(command(
                Run::Menu(Action::PinTab(*tab)),
                "Pin this tab",
                "pin this",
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
            for choice in crate::library::snooze_choices(
                crate::library::now(),
                crate::library::local_offset(),
            ) {
                let when = choice.label.to_lowercase();
                let title = if when.starts_with("in ")
                    || when.starts_with("this ")
                    || when.starts_with("next ")
                    || when == "indefinitely"
                {
                    format!("Snooze this {when}")
                } else {
                    format!("Snooze this until {when}")
                };
                list.push(Command {
                    detail: choice.when,
                    ..command(
                        Run::Menu(Action::Snooze(*tab, choice.wake, choice.label)),
                        &title,
                        "later",
                        "",
                        icons::CLOCK,
                    )
                });
            }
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
        if let Some(active) = &state.tab {
            list.push(command(
                Run::Menu(Action::MoveTabToSpace(active.tab, *id)),
                &format!("Move this tab to {name}"),
                "space",
                "",
                icons::SPACE,
            ));
        }
    }
    list
}
