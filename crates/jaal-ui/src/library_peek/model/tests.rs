use super::*;
use crate::library::{How, Page};
use jaal_engine::DownloadState;

const NOW: i64 = 1_765_300_000;

fn page(url: &str, title: &str) -> Page {
    Page {
        url: url.into(),
        title: title.into(),
        front_secs: 60,
    }
}

fn library() -> Library {
    let mut library = Library::default();
    let mut add = |url: &str, title: &str, closed: i64| {
        library
            .record(1, vec![page(url, title)], closed - 600, closed, How::Closed)
            .expect("a web page is recorded")
    };
    // In the order they closed, as the Library records them.
    let login = add(
        "https://github.com/jaal/pull/214",
        "Fix flaky login test",
        NOW - 9000,
    );
    add("https://example.com/old", "An older tab", NOW - 7200);
    add("https://vercel.com/pricing", "Pricing · Vercel", NOW - 3600);
    add(
        "https://en.wikipedia.org/wiki/TLB",
        "A survey of TLB designs",
        NOW - 720,
    );
    library.snooze(login, NOW + 3600, "In an hour");
    library
}

fn download(id: u32, name: &str, started: f64, state: DownloadState) -> Download {
    Download {
        id,
        name: name.into(),
        host: "example.com".into(),
        state,
        paused: false,
        received: 10.,
        total: 10.,
        seconds_left: None,
        dangerous: false,
        can_resume: false,
        file_exists: true,
        started,
        path: String::new(),
    }
}

fn visit(
    id: i64,
    url: &str,
    title: &str,
    start_min: i64,
    end_min: i64,
    active_min: i64,
) -> DayVisit {
    DayVisit {
        id,
        tab: None,
        space: None,
        url: url.into(),
        title: title.into(),
        start: start_min * 60_000,
        end: end_min * 60_000,
        active_ms: active_min * 60_000,
        x: 0,
        y: 0,
    }
}

fn task_title(library: &Library, item: &Item) -> String {
    match item {
        Item::Task(id) => library.task(*id).expect("listed task exists").title.clone(),
        other => format!("{other:?}"),
    }
}

#[test]
fn recent_lists_newest_files_then_later_then_just_closed_then_rewind() {
    let library = library();
    let downloads = [
        download(1, "old.zip", 100., DownloadState::Complete),
        download(2, "a.pdf", 500., DownloadState::Complete),
        download(3, "b.csv", 400., DownloadState::Complete),
        download(4, "c.png", 300., DownloadState::Complete),
        download(5, "d.zip", 200., DownloadState::InProgress),
    ];
    let stretch = stretches(&[visit(7, "https://github.com/a", "Repo", 60, 90, 20)]);
    let items = recent_items(&library, &downloads, &stretch);
    let titles: Vec<String> = items
        .iter()
        .map(|item| task_title(&library, item))
        .collect();
    assert_eq!(
        titles,
        [
            "Download(2)",
            "Download(3)",
            "Download(4)",
            "Download(5)",
            "Fix flaky login test",
            "A survey of TLB designs",
            "Pricing · Vercel",
            "Stretch(7)",
        ]
    );
}

#[test]
fn archive_leaves_out_tabs_waiting_in_later() {
    let library = library();
    let archive: Vec<&str> = archive(&library)
        .iter()
        .map(|task| task.title.as_str())
        .collect();
    assert_eq!(
        archive,
        [
            "A survey of TLB designs",
            "Pricing · Vercel",
            "An older tab"
        ]
    );
}

#[test]
fn a_pane_search_narrows_only_that_pane() {
    let library = library();
    let items = pane_items(Pane::Archive, &library, &[], &[], &[], &[], "tlb");
    let titles: Vec<String> = items
        .iter()
        .map(|item| task_title(&library, item))
        .collect();
    assert_eq!(titles, ["A survey of TLB designs"]);
    let downloads = [
        download(1, "tlb-notes.pdf", 10., DownloadState::Complete),
        download(2, "grades.csv", 20., DownloadState::Complete),
    ];
    assert_eq!(
        pane_items(Pane::Downloads, &library, &downloads, &[], &[], &[], "TLB"),
        [Item::Download(1)]
    );
}

#[test]
fn searching_from_recent_groups_matches_by_where_they_live() {
    let library = library();
    let history = [
        Visit {
            url: "https://youtube.com/watch?v=1".into(),
            title: "TLB shootdowns, explained".into(),
            at: NOW,
        },
        Visit {
            url: "https://example.com/cats".into(),
            title: "Cats".into(),
            at: NOW,
        },
    ];
    let downloads = [download(9, "tlb-notes.pdf", 10., DownloadState::Complete)];
    let rewind = ["https://en.wikipedia.org/wiki/Translation_lookaside_buffer".to_string()];
    let groups = search(&library, &downloads, &history, &rewind, "tlb");
    let shape: Vec<(Group, usize)> = groups
        .iter()
        .map(|(group, items)| (*group, items.len()))
        .collect();
    assert_eq!(
        shape,
        [
            (Group::Archive, 1),
            (Group::Rewind, 1),
            (Group::History, 1),
            (Group::Downloads, 1),
        ]
    );
    assert_eq!(
        groups[2].1,
        [Item::Page("https://youtube.com/watch?v=1".into())]
    );
    // Words match in any order, and every word must.
    assert_eq!(
        search(&library, &[], &history, &[], "explained shootdowns").len(),
        1
    );
    assert!(search(&library, &[], &history, &[], "tlb cats").is_empty());
}

#[test]
fn a_page_rewind_found_is_not_listed_again_under_history() {
    let library = Library::default();
    let history = [Visit {
        url: "https://docs.rs/tokio".into(),
        title: "tokio docs".into(),
        at: NOW,
    }];
    let rewind = ["https://docs.rs/tokio".to_string()];
    assert_eq!(
        search(&library, &[], &history, &rewind, "tokio"),
        [(
            Group::Rewind,
            vec![Item::Page("https://docs.rs/tokio".into())]
        )]
    );
}

#[test]
fn searching_the_rewind_pane_lists_what_the_store_found_on_pages() {
    let library = Library::default();
    let rewind = ["https://docs.rs/tokio".to_string()];
    assert_eq!(
        pane_items(
            Pane::Rewind,
            &library,
            &[],
            &[],
            &[],
            &rewind,
            "spawn_blocking"
        ),
        [Item::Page("https://docs.rs/tokio".into())]
    );
}

#[test]
fn visits_ten_minutes_apart_or_less_are_one_stretch_named_for_the_longest_page() {
    let visits = [
        visit(
            1,
            "https://github.com/jaal/issues/1",
            "Favicon bug",
            600,
            640,
            30,
        ),
        visit(2, "https://en.wikipedia.org/wiki/TLB", "TLB", 645, 700, 50),
        visit(3, "https://github.com/jaal/pull/2", "PR", 705, 720, 10),
        // Eleven minutes after the last ended: a new stretch.
        visit(
            4,
            "https://docs.google.com/lab7",
            "Lab 7 handout",
            731,
            760,
            25,
        ),
    ];
    let found = stretches(&visits);
    assert_eq!(found.len(), 2);
    assert_eq!(
        (found[0].key, found[0].start, found[0].end),
        (1, 600 * 60_000, 720 * 60_000)
    );
    assert_eq!(found[0].title, "TLB");
    // One page per site, the site with the most active time first.
    assert_eq!(
        found[0].urls,
        [
            "https://en.wikipedia.org/wiki/TLB",
            "https://github.com/jaal/issues/1"
        ]
    );
    assert_eq!(found[0].active_ms, 90 * 60_000);
    assert_eq!(found[1].title, "Lab 7 handout");
}

#[test]
fn the_strip_shows_8_to_8_at_least_and_an_hour_past_now() {
    let hour = 60 * 60_000;
    assert_eq!(strip_hours(0, &[], 10 * hour), (8 * hour, 20 * hour));
    let early = stretches(&[visit(1, "https://a.com", "A", 6 * 60 + 30, 7 * 60, 20)]);
    assert_eq!(strip_hours(0, &early, 21 * hour + 5), (6 * hour, 23 * hour));
}

#[test]
fn durations_read_in_hours_and_minutes() {
    assert_eq!(duration(25 * 60_000), "25 min");
    assert_eq!(duration(120 * 60_000), "2 h");
    assert_eq!(duration(400 * 60_000), "6 h 40 min");
}

#[test]
fn only_a_file_finished_in_the_last_ten_minutes_is_new() {
    let fresh = download(1, "a.pdf", (NOW - 60) as f64, DownloadState::Complete);
    let stale = download(2, "b.pdf", (NOW - 3600) as f64, DownloadState::Complete);
    let running = download(3, "c.pdf", (NOW - 60) as f64, DownloadState::InProgress);
    let unknown = download(4, "d.pdf", 0., DownloadState::Complete);
    assert!(is_new(&fresh, NOW));
    assert!(!is_new(&stale, NOW));
    assert!(!is_new(&running, NOW));
    assert!(!is_new(&unknown, NOW));
}

#[test]
fn downloads_split_into_today_and_earlier_only_when_both_are_there() {
    let today = NOW - 3600;
    let list = [
        download(1, "new.pdf", (NOW - 60) as f64, DownloadState::Complete),
        download(2, "old.pdf", (today - 60) as f64, DownloadState::Complete),
    ];
    let items = [Item::Download(1), Item::Download(2)];
    assert_eq!(earlier_from(&items, &list, today), Some(1));
    assert_eq!(earlier_from(&items[..1], &list, today), None);
    assert_eq!(earlier_from(&items[1..], &list, today), None);
    let unknown = [
        download(1, "new.pdf", 0., DownloadState::Complete),
        download(2, "old.pdf", (today - 60) as f64, DownloadState::Complete),
    ];
    assert_eq!(earlier_from(&items, &unknown, today), None);
}
