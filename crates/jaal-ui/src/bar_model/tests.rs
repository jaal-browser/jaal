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

fn found(kind: &str, contents: &str, description: &str, url: &str, relevance: i32) -> Suggestion {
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
            (
                "gard".into(),
                "Search".into(),
                Pick::Go("https://www.google.com/search?q=gard".into())
            ),
            (
                "gardening tips".into(),
                "Search".into(),
                Pick::Go("https://www.google.com/search?q=gardening+tips".into())
            ),
        ]
    );
    assert!(chips(&results).is_empty());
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
    // is the top hit and the search follows the page results.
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
            (
                "speed".into(),
                "Search".into(),
                Pick::Go("https://www.google.com/search?q=speed".into())
            ),
        ]
    );
    assert!(chips(&results).is_empty());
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
fn long_searches_have_their_own_keyboard_targets_and_preserve_provider_fill() {
    let query = "get my final grades";
    let mut matches = vec![found("search", query, "", "https://g/?q=grades", 2000)];
    for n in 1..=6 {
        let mut suggestion = found(
            "search",
            &format!("find my final grade calculator for course {n}"),
            "",
            &format!("https://g/?q=course{n}"),
            1000 - n,
        );
        suggestion.fill = format!("course {n}");
        matches.push(suggestion);
    }
    let results = for_typed(query, &[], &answer(query, matches), false, false);
    assert_eq!(results.height(), TOP_HIT_HEIGHT + 4 * ROW_HEIGHT);
    assert_eq!(results.picks().len(), 5);
    for index in 1..=4 {
        assert_eq!(results.block_of(index), Some(index));
        assert_eq!(
            results.fill(index),
            Some(format!("course {index}").as_str())
        );
        assert_eq!(
            results.picks()[index],
            &Pick::Go(format!("https://g/?q=course{index}"))
        );
    }
}

#[test]
fn page_and_search_rows_have_separate_limits_without_repeats() {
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
    let listed = rows(&results);
    assert_eq!(listed.len(), 1 + MAX_ROWS + 3);
    assert_eq!(
        listed[1 + MAX_ROWS..]
            .iter()
            .map(|row| row.0.as_str())
            .collect::<Vec<_>>(),
        ["a 0", "a 1", "a 2"]
    );
    assert!(chips(&results).is_empty());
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
        threads: true,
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
    assert_eq!(find("New thread").run, Run::NewThread);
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
        threads: false,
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
        "New thread",
    ] {
        assert!(
            !all.contains(&gone),
            "{gone} is listed without what it needs"
        );
    }
}

fn thread(id: &str, state: ThreadState) -> ThreadRow {
    ThreadRow {
        pick: Pick::OpenThread(id.into()),
        title: format!("Thread {id}"),
        provider: "codex".into(),
        state,
        pages: Vec::new(),
        top: false,
    }
}

fn closed(task: Id) -> Resume {
    Resume {
        task,
        title: format!("T{task}"),
        url: "https://t.example/".into(),
        kind: "Closed".into(),
    }
}

#[test]
fn with_nothing_typed_threads_lead_recent_then_tabs_then_closed() {
    let threads = vec![
        thread("a", ThreadState::Working("Reading Wikipedia".into())),
        thread("b", ThreadState::NeedsYou),
    ];
    let results = for_nothing(&threads, &tabs(), None, &[closed(3)]);
    assert_eq!(results.blocks[0], Block::Section("Recent"));
    assert_eq!(
        results.picks(),
        vec![
            &Pick::OpenThread("a".into()),
            &Pick::OpenThread("b".into()),
            &Pick::SwitchTo(tab(1)),
            &Pick::SwitchTo(tab(2)),
            &Pick::Reopen(3),
        ]
    );
    assert_eq!(
        results.section_titles("Recent"),
        vec![
            "Thread a",
            "Thread b",
            "How native apps draw",
            "Speedometer 3.1"
        ]
    );
    assert_eq!(results.section_titles("Closed"), vec!["T3"]);
    assert_eq!(results.kind_at(0), Some("Thread"));
    assert_eq!(results.kind_at(2), Some("Tab"));
    assert_eq!(results.height(), 2 * SECTION_HEIGHT + 5 * ROW_HEIGHT);
    // The tab you are on is not somewhere to go.
    assert_eq!(
        for_nothing(&[], &tabs(), Some(tab(1)), &[]).picks(),
        vec![&Pick::SwitchTo(tab(2))]
    );
    assert_eq!(for_nothing(&[], &[], None, &[]).blocks, vec![]);
}

#[test]
fn recent_holds_five_rows_and_at_most_three_threads() {
    let threads: Vec<ThreadRow> = ["a", "b", "c", "d"]
        .iter()
        .map(|id| thread(id, ThreadState::Idle))
        .collect();
    let many_tabs: Vec<OpenTab> = (1..=6)
        .map(|slot| OpenTab {
            tab: tab(slot),
            title: format!("Tab {slot}"),
            url: format!("https://t{slot}.example/"),
            pinned: false,
        })
        .collect();
    let results = for_nothing(&threads, &many_tabs, None, &[]);
    let picks = results.picks();
    assert_eq!(picks.len(), MAX_RECENT);
    assert_eq!(picks[2], &Pick::OpenThread("c".into()));
    assert_eq!(picks[3], &Pick::SwitchTo(tab(1)));
    assert_eq!(picks[4], &Pick::SwitchTo(tab(2)));
}

#[test]
fn an_entry_is_found_in_its_block_for_scrolling() {
    let results = for_nothing(&[thread("a", ThreadState::Idle)], &[], None, &[closed(9)]);
    // Blocks: "Recent", the thread, "Closed", the closed row.
    assert_eq!(results.block_of(0), Some(1));
    assert_eq!(results.block_of(1), Some(3));
    assert_eq!(results.block_of(2), None);
    assert_eq!(results.step(0, true), 1);
    assert_eq!(results.step(1, true), 1);
    assert_eq!(results.step(1, false), 0);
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
