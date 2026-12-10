use super::*;
use crate::bar_model::{ActiveTab, CommandState, commands};
use crate::sidebar::Place;

const NOW: i64 = 1_719_878_400;

fn tab(slot: u32) -> jaal_engine::Tab {
    jaal_engine::Tab::from_raw(jaal_engine::sys::jaal_handle {
        slot,
        generation: 1,
    })
}

fn open(slot: u32, title: &str, url: &str) -> OpenTab {
    OpenTab {
        tab: tab(slot),
        title: title.into(),
        url: url.into(),
        pinned: false,
    }
}

fn page(source: Source, title: &str, url: &str, pick: Pick) -> Entry {
    Entry::new(source, title.into(), url.into(), pick, 1, NOW)
}

struct Fixture {
    tabs: Vec<OpenTab>,
    commands: Vec<Command>,
    catalog: Catalog,
    learning: Learning,
}

impl Fixture {
    fn new() -> Self {
        let tabs = vec![
            open(1, "Issue Tracker", "https://issues.example.org/"),
            open(2, "José River", "https://river.example.com/"),
            open(3, "Open Tabs?", "https://tools.example.net/tabs"),
            open(4, "Foobar", "https://otherexample.com/"),
        ];
        let commands = commands(&CommandState {
            sidebar_hidden: false,
            space_name: "Home".into(),
            today: 4,
            other_spaces: vec![(6, "Work".into()), (7, "École".into()), (8, "研究".into())],
            threads: true,
            tab: Some(ActiveTab {
                tab: tab(1),
                url: tabs[0].url.clone(),
                in_today: true,
            }),
        });
        let catalog = Catalog {
            pages: vec![
                page(
                    Source::History,
                    "Fresh Bread",
                    "https://bakery.foo/",
                    Pick::Go("https://bakery.foo/".into()),
                ),
                page(
                    Source::History,
                    "Yodel",
                    "https://yodel.test/",
                    Pick::Go("https://yodel.test/".into()),
                ),
                page(
                    Source::History,
                    "YouTube",
                    "https://www.youtube.com/",
                    Pick::Go("https://www.youtube.com/".into()),
                ),
                page(
                    Source::Bookmark,
                    "Tax Guide",
                    "https://book.test/taxes",
                    Pick::Go("https://book.test/taxes".into()),
                ),
                page(
                    Source::Later,
                    "Unfinished notes",
                    "https://later.test/notes",
                    Pick::Reopen(30),
                ),
                page(
                    Source::Pinned,
                    "Pinned Recipe",
                    "https://cook.test/",
                    Pick::OpenSite(Place::Pinned(31), "https://cook.test/".into()),
                ),
                page(
                    Source::Journal,
                    "Old Errand",
                    "https://journal.test/",
                    Pick::Reopen(32),
                ),
                page(
                    Source::Download,
                    "Résumé 2026.pdf",
                    "",
                    Pick::Run(Run::OpenDownload(33)),
                ),
            ],
            engines: vec![KeywordEngine {
                keyword: "!lib".into(),
                name: "My library".into(),
                home: "https://books.test/".into(),
                template: "https://books.test/find?title={searchTerms}".into(),
            }],
        };
        Self {
            tabs,
            commands,
            catalog,
            learning: Learning::default(),
        }
    }

    fn rank(&self, text: &str) -> Ranked {
        rank(Query {
            text,
            tabs: &self.tabs,
            close_targets: &self.tabs,
            commands: &self.commands,
            catalog: &self.catalog,
            library: &[],
            learning: &self.learning,
            this_tab: false,
            allow_ask: true,
            now: NOW,
        })
    }
}

fn top(ranked: &Ranked) -> &Row {
    match &ranked.results.blocks[0] {
        Block::TopHit(row) | Block::Answer(row) => row,
        _ => panic!("missing top row"),
    }
}

#[test]
fn at_filter_without_ai_only_switches_to_matching_tabs() {
    let fixture = Fixture::new();
    let query = |text| {
        rank(Query {
            text,
            tabs: &fixture.tabs,
            close_targets: &fixture.tabs,
            commands: &fixture.commands,
            catalog: &fixture.catalog,
            library: &[],
            learning: &fixture.learning,
            this_tab: false,
            allow_ask: false,
            now: NOW,
        })
    };

    assert_eq!(
        query("@issue").results.picks(),
        vec![&Pick::SwitchTo(tab(1))]
    );
    assert!(query("@fresh bread").results.picks().is_empty());
    assert_eq!(query("@").results.picks().len(), fixture.tabs.len());
}

#[test]
fn questions_put_ask_ahead_of_search_without_swallowing_urls_or_bangs() {
    let fixture = Fixture::new();
    for text in [
        "Who built it",
        "Should we switch",
        "Can GPUI do this",
        "Compare these",
    ] {
        assert_eq!(top(&fixture.rank(text)).pick, Pick::Ask(text.into()));
    }
    assert_eq!(top(&fixture.rank("https://example.net/?")).kind, "Go");
    assert_ne!(top(&fixture.rank("What happened !yt")).kind, "Ask");
}

#[test]
#[expect(clippy::too_many_lines, reason = "predates the slop gates")]
fn typed_intent_table() {
    let fixture = Fixture::new();
    let mut count = 0;
    let mut bangs = 0;
    let mut assert_cases = |inputs: &[&str], kind, pick: Pick| {
        count += inputs.len();
        for input in inputs {
            let ranked = fixture.rank(input);
            bangs += usize::from(ranked.bang.is_some());
            let row = top(&ranked);
            assert_eq!((&*row.kind, &row.pick), (kind, &pick), "{input:?}");
        }
    };

    use crate::{menu::Action, shell::Shortcut};
    assert_cases(
        &["new space", "NEW SPACE", "  New space "],
        "Command",
        Pick::Run(Run::Menu(Action::NewSpace)),
    );
    assert_cases(
        &["settings", "Settings", " settings ", "jaal://settings"],
        "Command",
        Pick::Run(Run::Settings(crate::settings::Section::General, "")),
    );
    assert_cases(
        &["clear today", "Clear Today in Home", "CLEAR TODAY"],
        "Command",
        Pick::Run(Run::ClearToday),
    );
    assert_cases(
        &["dark mode", "Dark theme", "enable dark mode"],
        "Command",
        Pick::Run(Run::SetDarkMode),
    );
    assert_cases(
        &["mute tab", "mute this tab", "Mute This"],
        "Command",
        Pick::Run(Run::Menu(Action::MuteTab(tab(1), true))),
    );
    assert_cases(
        &["unmute tab", "unmute this tab", "Unmute This"],
        "Command",
        Pick::Run(Run::Menu(Action::MuteTab(tab(1), false))),
    );
    assert_cases(
        &["pin this", "PIN THIS TAB", "pin this tab "],
        "Command",
        Pick::Run(Run::Menu(Action::PinTab(tab(1)))),
    );
    assert_cases(
        &[
            "move this tab to Work",
            "Move This To WORK",
            "move this tab to work",
        ],
        "Command",
        Pick::Run(Run::Menu(Action::MoveTabToSpace(tab(1), 6))),
    );
    assert_cases(
        &[
            "reopen closed tab",
            "Reopen Closed Tab",
            " REOPEN CLOSED TAB ",
        ],
        "Command",
        Pick::Run(Run::Shortcut(Shortcut::ReopenClosedTab)),
    );
    assert_cases(
        &[
            "close tabs from example.com",
            "Close tabs from WWW.EXAMPLE.COM",
            "close tabs from EXAMPLE.com ",
        ],
        "Command",
        Pick::Run(Run::CloseTabs {
            host: "example.com".into(),
            tabs: vec![tab(2)],
        }),
    );
    assert_cases(
        &["close tabs from example.net"],
        "Command",
        Pick::Run(Run::CloseTabs {
            host: "example.net".into(),
            tabs: vec![tab(3)],
        }),
    );
    assert_cases(
        &["work", "go to Work", "switch to Work", "WORK"],
        "Space",
        Pick::Run(Run::SwitchSpace(6)),
    );
    assert_cases(
        &["éCOLE", "go to École", "switch to ÉCOLE"],
        "Space",
        Pick::Run(Run::SwitchSpace(7)),
    );
    assert_cases(
        &["研究", "go to 研究", "switch to 研究"],
        "Space",
        Pick::Run(Run::SwitchSpace(8)),
    );
    assert_cases(
        &[
            "Issue Tracker",
            "issue tracker",
            "issues.example.org",
            "https://issues.example.org/",
        ],
        "Switch",
        Pick::SwitchTo(tab(1)),
    );
    assert_cases(
        &[
            "josé river",
            "JOSÉ",
            "river.example.com",
            "https://river.example.com/",
        ],
        "Switch",
        Pick::SwitchTo(tab(2)),
    );
    assert_cases(
        &["Open Tabs?", "open tabs?", "tools.example.net/tabs"],
        "Switch",
        Pick::SwitchTo(tab(3)),
    );
    assert_cases(
        &["Fresh Bread", "fresh br", "bakry", "bakery.foo"],
        "History",
        Pick::Go("https://bakery.foo/".into()),
    );
    assert_cases(
        &["Tax Guide", "tax gu", "book.test/taxes"],
        "Bookmark",
        Pick::Go("https://book.test/taxes".into()),
    );
    assert_cases(
        &["unfinished notes", "Unfinished", "later.test/notes"],
        "Later",
        Pick::Reopen(30),
    );
    assert_cases(
        &["pinned recipe", "pinned rec", "COOK.TEST"],
        "Pinned",
        Pick::OpenSite(Place::Pinned(31), "https://cook.test/".into()),
    );
    assert_cases(
        &["old errand", "OLD ERRAND", "journal.test"],
        // The polish spec's L1: a closed task says "Closed", with its time
        // when the shell knows it.
        "Closed",
        Pick::Reopen(32),
    );
    assert_cases(
        &["résumé", "RÉSUMÉ 2026", "Résumé 2026.pdf"],
        "Download",
        Pick::Run(Run::OpenDownload(33)),
    );
    assert_cases(
        &["2 + 2", "2*2", "9 - 5", "8÷2", "2^2", "(-2)^2", "2×2 ="],
        "Answer",
        Pick::CopyAnswer("4".into()),
    );
    assert_cases(
        &["2 km in m", "2 KM TO M", "2 kilometers in m"],
        "Answer",
        Pick::CopyAnswer("2000 m".into()),
    );
    assert_cases(
        &["32 f in c", "32 °F to c", "32 fahrenheit in c"],
        "Answer",
        Pick::CopyAnswer("0 c".into()),
    );
    assert_cases(
        &[
            "time in tokyo",
            "What time is it in Tokyo?",
            "TIME IN ASIA/TOKYO",
        ],
        "Answer",
        Pick::CopyAnswer("09:00 JST".into()),
    );
    assert_cases(
        &["day of 2024-07-04", "DAY OF 2024-07-04"],
        "Answer",
        Pick::CopyAnswer("Thursday, July  4, 2024".into()),
    );
    assert_cases(
        &["gh", "GitHub", "GITHBU"],
        "Go",
        Pick::Go("https://github.com/".into()),
    );
    assert_cases(
        &["youtbe", "YOUTBE", "YuoTube"],
        "History",
        Pick::Go("https://www.youtube.com/".into()),
    );
    assert_cases(
        &[
            "yt lofi",
            "YouTube lofi",
            "YT lofi",
            "!yt lofi",
            "lofi !yt",
            "  !YT  lofi  ",
            "lofi !youtube",
        ],
        "Search",
        Pick::Go("https://www.youtube.com/results?search_query=lofi".into()),
    );
    assert_cases(
        &["!yt", "!YT", "!YouTube"],
        "Go",
        Pick::Go("https://www.youtube.com/".into()),
    );
    assert_cases(
        &["!g café & tea", "café !g & tea", "café & tea !GOOGLE"],
        "Search",
        Pick::Go("https://www.google.com/search?q=caf%C3%A9+%26+tea".into()),
    );
    assert_cases(
        &["!w Kyoto", "Kyoto !w", "!wikipedia Kyoto"],
        "Search",
        Pick::Go("https://en.wikipedia.org/w/index.php?search=Kyoto".into()),
    );
    assert_cases(
        &["!gh rust", "rust !gh"],
        "Search",
        Pick::Go("https://github.com/search?q=rust".into()),
    );
    // Search terms retain the user's capitalization.
    assert_cases(
        &["!r cats", "cats !reddit"],
        "Search",
        Pick::Go("https://www.reddit.com/search/?q=cats".into()),
    );
    assert_cases(
        &["!a keyboard", "keyboard !amazon"],
        "Search",
        Pick::Go("https://www.amazon.com/s?k=keyboard".into()),
    );
    assert_cases(
        &["!maps NYC", "NYC !gmaps"],
        "Search",
        Pick::Go("https://www.google.com/maps/search/?api=1&query=NYC".into()),
    );
    assert_cases(
        &["!ddg 日本語", "日本語 !ddg"],
        "Search",
        Pick::Go("https://duckduckgo.com/?q=%E6%97%A5%E6%9C%AC%E8%AA%9E".into()),
    );
    assert_cases(
        &["!lib Rust", "Rust !LIB", "lib Rust"],
        "Search",
        Pick::Go("https://books.test/find?title=Rust".into()),
    );
    assert_cases(
        &["!lib", "!LIB"],
        "Go",
        Pick::Go("https://books.test/".into()),
    );

    for input in [
        "what is a compiler",
        "Why do tabs pile up?",
        "summarize this page",
        "Find me some shoes",
        "can you compare those",
        "where is Seoul",
        "What are borrow rules",
        "どこ?",
        "help me find 東京",
        "How do I open a tab",
        "explain spaces",
        "write me an email",
    ] {
        assert_cases(&[input], "Ask", Pick::Ask(input.into()));
    }
    for input in [
        "weather Rotterdam",
        "grocery list",
        "a keyboard",
        "!missing passage",
        "treat!yout",
        "research 日本語",
        "ice cream",
        "close tabs from nowhere.example",
        "very unusual words",
    ] {
        assert_cases(&[input], "Search", Pick::Search(input.into()));
    }
    for input in [
        "example.org",
        "https://example.net/windows",
        "localhost:3000",
        "chrome://settings/",
        "about:blank",
        "https://日本語.jp/",
        "https://example.test/?q=what?",
        "http://127.0.0.1:8080/",
    ] {
        assert_cases(&[input], "Go", Pick::Go(input.into()));
    }
    for input in [
        "snooze this until tomorrow",
        "Snooze This Until Tomorrow",
        " snooze this until tomorrow ",
    ] {
        let ranked = fixture.rank(input);
        let row = top(&ranked);
        assert_eq!(row.kind, "Command");
        assert!(
            matches!(&row.pick, Pick::Run(Run::Menu(Action::Snooze(tab_id, _, label))) if *tab_id == tab(1) && label == "Tomorrow")
        );
        count += 1;
    }
    assert!(count >= 120, "only {count} typed cases");
    assert!(bangs >= 20, "only {bangs} recognized bang cases");
    println!("{count} typed cases, including {bangs} recognized bangs");
}

#[test]
fn a_bang_exposes_the_sites_own_url_as_soon_as_it_matches() {
    let fixture = Fixture::new();
    assert_eq!(
        fixture.rank("café !Yt").bang,
        Some(BangChip {
            text: "!Yt".into(),
            site: "YouTube".into(),
            url: "https://www.youtube.com/".into()
        })
    );
    assert!(fixture.rank("what if !unknown").bang.is_none());
    assert!(fixture.rank("yt lofi").bang.is_none());
}

#[test]
fn a_history_host_has_an_inline_suffix_before_chrome_suggests() {
    let fixture = Fixture::new();
    for (typed, expected) in [
        ("bak", "ery.foo"),
        ("bakery.f", "oo"),
        ("https://bak", "ery.foo/"),
    ] {
        let results = fixture.rank(typed);
        assert_eq!(top(&results).pick, Pick::Go("https://bakery.foo/".into()));
        assert_eq!(
            results.results.fill(0).and_then(|fill| suffix(typed, fill)),
            Some(expected)
        );
    }
    for typed in ["book.test/tax", "https://book.test/tax"] {
        let results = fixture.rank(typed);
        assert_eq!(
            top(&results).pick,
            Pick::Go("https://book.test/taxes".into())
        );
        assert_eq!(
            results.results.fill(0).and_then(|fill| suffix(typed, fill)),
            Some("es")
        );
    }
}

#[test]
fn picks_rerank_a_prefix_decay_and_clear() {
    let fixture = Fixture::new();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/profiles")
        .join(format!("composer-learning-{}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    let choice = "https://www.youtube.com/";
    assert_eq!(
        top(&fixture.rank("yo")).pick,
        Pick::Go("https://yodel.test/".into())
    );
    let store = Learning::open(Some(&path));
    store.clear();
    store.remember("Yo", choice, NOW);
    assert_eq!(
        Learning::open(Some(&path)).scores("yo", NOW),
        vec![(choice.into(), 140)]
    );
    drop(store);
    let fixture = Fixture {
        learning: Learning::open(Some(&path)),
        ..fixture
    };
    assert_eq!(top(&fixture.rank("YO")).pick, Pick::Go(choice.into()));
    assert_eq!(
        fixture.learning.scores("yo", NOW + 14 * 86_400),
        vec![(choice.into(), 70)]
    );
    assert!(fixture.learning.scores("yo", NOW + 200 * 86_400).is_empty());
    fixture.learning.clear();
    drop(fixture);
    assert!(Learning::open(Some(&path)).scores("yo", NOW).is_empty());
    std::fs::remove_file(path.join("jaal-composer.json")).unwrap();
    std::fs::remove_dir(path).unwrap();
}

#[test]
fn selecting_youtube_for_a_prefix_works_without_a_history_visit() {
    let mut fixture = Fixture::new();
    fixture.catalog.pages.clear();
    let results = fixture.rank("yo");
    let url = "https://www.youtube.com/";
    assert_eq!(top(&results).pick, Pick::Search("yo".into()));
    assert!(results.results.picks().contains(&&Pick::Go(url.into())));
    fixture.learning.remember("yo", url, NOW);
    assert_eq!(top(&fixture.rank("yo")).pick, Pick::Go(url.into()));
}

#[test]
#[ignore = "microbenchmark; run optimized, without parallel tests"]
fn ranks_each_keystroke_with_ten_thousand_history_entries() {
    use std::{
        hint::black_box,
        time::{Duration, Instant},
    };
    let mut fixture = Fixture::new();
    fixture.catalog.pages.clear();
    for n in 0..10_000 {
        let url = format!("https://site{n}.example.org/garden/{n}");
        fixture.catalog.pages.push(page(
            Source::History,
            &format!("Garden notes {n}"),
            &url,
            Pick::Go(url.clone()),
        ));
    }
    let queries = [
        "g",
        "ga",
        "gard",
        "garden",
        "garden n",
        "garden note",
        "garden notes 17",
        "site501",
        "yt lofi",
        "!yt lofi",
        "how do tabs work",
    ];
    let signature = |input| top(&fixture.rank(input)).pick.clone();
    assert_eq!(
        signature("garden notes 17"),
        Pick::Go("https://site17.example.org/garden/17".into())
    );
    for query in queries {
        black_box(fixture.rank(query));
    }
    let mut worst = Duration::ZERO;
    for _ in 0..5 {
        let mut run = Vec::new();
        for query in queries.iter().cycle().take(220) {
            let start = Instant::now();
            black_box(fixture.rank(black_box(query)));
            run.push(start.elapsed());
        }
        run.sort_unstable();
        let max = *run.last().unwrap();
        worst = worst.max(max);
        println!(
            "p50 {:.3} ms, p95 {:.3} ms, max {:.3} ms",
            run[run.len() / 2].as_secs_f64() * 1000.,
            run[run.len() * 95 / 100].as_secs_f64() * 1000.,
            max.as_secs_f64() * 1000.
        );
    }
    assert!(
        worst < Duration::from_millis(16),
        "slowest sample: {worst:?}"
    );
}

#[test]
fn an_open_tab_keeps_its_row_over_its_closed_copy_and_the_library_row_opens_archive() {
    let fixture = Fixture::new();
    let library = [page(
        Source::Journal,
        "Issue Tracker",
        "https://issues.example.org/",
        Pick::Reopen(40),
    )];
    let ranked = rank(Query {
        text: "issue tracker",
        tabs: &fixture.tabs,
        close_targets: &fixture.tabs,
        commands: &fixture.commands,
        catalog: &fixture.catalog,
        library: &library,
        learning: &fixture.learning,
        this_tab: false,
        allow_ask: true,
        now: NOW,
    });
    // Enter switches to the open tab rather than reopening a second one.
    assert_eq!(top(&ranked).pick, Pick::SwitchTo(tab(1)));
    assert!(
        !ranked
            .results
            .picks()
            .iter()
            .any(|pick| **pick == Pick::Reopen(40))
    );
    // The closed task lists in the Library's Archive, not in Chrome's
    // History.
    let Some(Block::Library(row)) = ranked.results.blocks.last() else {
        panic!("no Library row");
    };
    assert_eq!(row.detail, "1 in Archive");
    assert_eq!(
        row.pick,
        Pick::OpenLibrary(Section::Archive, "issue tracker".into())
    );
}
