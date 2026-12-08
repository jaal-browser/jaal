use super::super::fixture::{self, MOMENT_HOUR, MOMENT_TABS, MOMENT_THREAD, MOMENT_URL};
use super::*;

/// Wednesday 2024-10-02, 4 PM UTC, so yesterday is the scripted Tuesday.
const NOW: i64 = 19_998 * DAY + 16 * HOUR;

fn scripted_day() -> Day {
    fixture::week(NOW, 0).days.remove(5)
}

fn at_hour(day: &Day, hour: f64) -> i64 {
    day.start + (hour * HOUR as f64) as i64
}

#[test]
fn stretches_break_at_a_gap_over_ten_minutes_or_a_new_space() {
    let day = scripted_day();
    let all = stretches(&day);
    let names: Vec<&str> = all.iter().map(|stretch| stretch.name(true)).collect();
    assert_eq!(
        names,
        [
            "Morning mail and news",
            "jaal: thread rows in Today",
            "Problem set 6",
            "Lunch",
            "Vercel or Cloudflare",
            "TLBs and paging",
            "GRE prep books",
            "Evening",
            "jaal: sidebar drag",
        ]
    );
    let tlb = &all[5];
    assert_eq!(tlb.pages(), 14);
    assert_eq!(tlb.space.as_deref(), Some("School"));
    assert_eq!(span_line(tlb, 0), "3:09 – 4:21 PM · 1 h 12 min · 14 pages");
}

#[test]
fn with_ai_off_a_stretch_is_named_by_its_search_or_its_longest_page() {
    let day = scripted_day();
    let all = stretches(&day);
    let tlb = &all[5];
    assert_eq!(tlb.name(false), "“tlb reach formula”");
    assert!(tlb.from_search);
    assert_eq!(tlb.recap(false), None);
    assert_eq!(
        tlb.recap(true),
        Some("Read about TLB misses and worked problem 3(b) of Problem Set 6.")
    );
    let page = |id: i64, url: &str, title: &str, active_ms: i64| Visit {
        id,
        url: url.into(),
        title: title.into(),
        started: id * MINUTE,
        ended: (id + 1) * MINUTE,
        active_ms,
        scroll: (0, 0),
        space: None,
        tab: None,
    };
    let plain = Day {
        visits: vec![
            page(1, "https://a.example/", "Short", 10),
            page(2, "https://b.example/", "Longest", 50),
        ],
        ..Day::default()
    };
    let named = &stretches(&plain)[0];
    assert!(!named.from_search);
    assert_eq!(named.name(false), "Longest");
}

#[test]
fn a_stretch_lists_its_sites_by_active_time() {
    let day = scripted_day();
    let tlb = &stretches(&day)[5];
    let hosts: Vec<String> = tlb
        .sites
        .iter()
        .map(|url| crate::shell::split_url(url).0)
        .collect();
    assert_eq!(hosts[0], "docs.google.com");
    assert_eq!(hosts.len(), 7);
}

#[test]
fn the_moment_at_3_40_is_the_wikipedia_page_with_seven_tabs_and_a_thread() {
    let day = scripted_day();
    let at = at_hour(&day, MOMENT_HOUR);
    let moment = moment(&day, at);
    let front = &day.visits[moment.front.expect("a page was in front")];
    assert_eq!(front.url, MOMENT_URL);
    assert_eq!(duration(front.active_ms), "12 min");
    let urls: Vec<&str> = moment.tabs.iter().map(|tab| tab.url.as_str()).collect();
    let expected: Vec<&str> = MOMENT_TABS.iter().map(|(url, _)| *url).collect();
    assert_eq!(urls, expected);
    assert_eq!(moment.front_row(&day), Some(0));
    assert_eq!(moment.threads, [MOMENT_THREAD]);
}

#[test]
fn a_moment_follows_each_tab_to_its_latest_page() {
    let day = scripted_day();
    let moment = moment(&day, at_hour(&day, 16.04));
    assert_eq!(moment.tabs[0].url, "https://en.wikipedia.org/wiki/Page_table");
    assert_eq!(moment.front_row(&day), Some(2));
    assert_eq!(moment.tabs.len(), 7);
}

#[test]
fn before_the_first_visit_there_is_no_moment() {
    let day = scripted_day();
    assert_eq!(moment(&day, day.start), Moment::default());
}

#[test]
fn arrows_step_from_visit_to_visit_and_stretch_to_stretch() {
    let day = scripted_day();
    let three_forty = at_hour(&day, MOMENT_HOUR);
    let back = step_visit(&day, three_forty, -1).expect("a visit before");
    assert_eq!(clock(back, 0), "3:31 PM");
    assert_eq!(step_visit(&day, back, 1), Some(three_forty));
    let all = stretches(&day);
    assert_eq!(step_stretch(&all, three_forty, -1), Some(all[5].start));
    assert_eq!(step_stretch(&all, three_forty, 1), Some(all[6].start));
    assert_eq!(step_stretch(&all, all[8].start, 1), None);
}

#[test]
fn a_press_near_a_visit_snaps_to_its_start() {
    let day = scripted_day();
    let three_forty = at_hour(&day, MOMENT_HOUR);
    assert_eq!(snap(&day, three_forty + 30_000, MINUTE), three_forty);
    let far = at_hour(&day, 3.);
    assert_eq!(snap(&day, far, MINUTE), far);
}

#[test]
fn the_track_covers_8_am_to_8_pm_at_least_and_an_hour_past_now_today() {
    let empty = Day {
        start: 0,
        end: DAY,
        ..Day::default()
    };
    assert_eq!(hour_range(&[&empty], 10 * DAY), (8, 20));
    assert_eq!(hour_range(&[&empty], 21 * HOUR + 5 * MINUTE), (8, 23));
    let day = scripted_day();
    assert_eq!(hour_range(&[&day], NOW), (8, 23));
}

#[test]
fn hour_labels_drop_ones_near_the_ends_and_thin_out_when_tight() {
    let wide = hour_labels((8, 20), 1644.);
    assert_eq!(wide.first().map(|(_, label)| label.as_str()), Some("9 AM"));
    assert_eq!(wide.len(), 11);
    let tight = hour_labels((8, 20), 1000.);
    let labels: Vec<&str> = tight.iter().map(|(_, label)| label.as_str()).collect();
    assert_eq!(labels, ["10 AM", "12 PM", "2 PM", "4 PM", "6 PM"]);
}

#[test]
fn a_track_maps_times_to_x_and_back() {
    let range = (8, 20);
    let x = x_of(14 * HOUR, 0, range, 1200.);
    assert!((x - 600.).abs() < 0.01);
    assert_eq!(at_x(600., 0, range, 1200.), 14 * HOUR);
    assert_eq!(x_of(-HOUR, 0, range, 1200.), 0.);
}

#[test]
fn a_block_shows_its_name_only_with_room_after_three_icons() {
    assert_eq!(block_contents(300., 5, true), (3, true));
    assert_eq!(block_contents(150., 5, true), (3, false));
    assert_eq!(block_contents(60., 5, true), (2, false));
    assert_eq!(block_contents(10., 5, true), (0, false));
}

#[test]
fn days_and_weeks_read_as_the_mockup_writes_them() {
    let today = 20_431;
    assert_eq!(day_title(today - 1, today), "Tuesday, Dec 8");
    assert_eq!(day_title(today, today), "Today, Dec 9");
    assert_eq!(lane_title(today - 6, today), "Thu, Dec 3");
    assert_eq!(lane_title(today, today), "Today");
    assert_eq!(moment_day(today - 1, today), "Tuesday, Dec 8");
    assert_eq!(week_title(today - 6, today), "Dec 3 – 9");
    assert_eq!(week_title(today - 9, today - 3), "Nov 30 – Dec 6");
    assert_eq!(duration(72 * MINUTE), "1 h 12 min");
    assert_eq!(count(1, "page", "pages"), "1 page");
}

#[test]
fn search_marks_become_runs_with_a_phrase_kept_whole() {
    let snippet = format!("…a {MARK_START}TLB{MARK_END} {MARK_START}miss{MARK_END} sends");
    assert_eq!(
        runs(&snippet),
        [
            ("…a ".to_string(), false),
            ("TLB miss".to_string(), true),
            (" sends".to_string(), false)
        ]
    );
}

#[test]
fn a_typed_query_becomes_quoted_words_with_a_prefix_on_the_last() {
    assert_eq!(fts_query("tlb mi").as_deref(), Some("\"tlb\" \"mi\"*"));
    assert_eq!(fts_query("say \"hi\"").as_deref(), Some("\"say\" \"hi\"*"));
    assert_eq!(fts_query("   "), None);
}
