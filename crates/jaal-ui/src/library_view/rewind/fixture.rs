//! A scripted week for Rewind, the same one docs/design/2026-12-08's mockup
//! draws: yesterday's School stretch "TLBs and paging" with the Wikipedia
//! page in front at 3:40 PM and seven tabs open, and today up to now. The
//! mock shows it, the tests read it, and `rewind-fixture` writes it into a
//! real profile's store for the browser check.

use super::model::{AiName, Checkpoint, Day, HOUR, MINUTE, Visit, day_of, day_start};

/// One stretch: its space, its hours of the day, its sites, and the name
/// and recap the small model gave it.
type Script = (
    &'static str,
    f64,
    f64,
    &'static [&'static str],
    Option<(&'static str, &'static str)>,
);

const SCHOOL: &str = "School";
const DEV: &str = "Dev";
const PERSONAL: &str = "Personal";

/// The spaces the fixture's visits are in, with the hue of each one's
/// accent, as the mockup tints them.
pub const SPACES: [(&str, f32); 4] = [(SCHOOL, 42.), (DEV, 250.), (PERSONAL, 155.), ("Work", 300.)];

/// The scripted day's moment: 3:40 PM.
pub const MOMENT_HOUR: f64 = 15. + 40. / 60.;
pub const MOMENT_URL: &str = "https://en.wikipedia.org/wiki/Translation_lookaside_buffer";
/// The tabs open in School at that moment, in sidebar order.
pub const MOMENT_TABS: [(&str, &str); 7] = [
    (MOMENT_URL, "Translation lookaside buffer"),
    (
        "https://www.youtube.com/watch?v=tlb-explained",
        "Page tables and TLBs, explained",
    ),
    (
        "https://docs.google.com/document/d/cs3410-notes",
        "CS 3410 lecture notes",
    ),
    (
        "https://canvas.instructure.com/courses/3410/assignments/6",
        "Problem Set 6: Virtual memory",
    ),
    (
        "https://www.google.com/search?q=tlb+reach+formula",
        "tlb reach formula",
    ),
    (
        "https://stackoverflow.com/questions/tlb-reach",
        "How is TLB reach calculated?",
    ),
    ("https://open.spotify.com/playlist/deep-focus", "Deep Focus"),
];
pub const MOMENT_THREAD: &str = "Midterm study plan";
/// A phrase only the scripted day's pages hold.
pub const SEARCH_PHRASE: &str = "tlb miss";

const TLB: (&str, &str) = (
    "TLBs and paging",
    "Read about TLB misses and worked problem 3(b) of Problem Set 6.",
);

/// Each day's stretches as the mockup's week has them, oldest first. The
/// last two are yesterday, the scripted day, and today.
const WEEK: [&[Script]; 7] = [
    &[
        (PERSONAL, 8.5, 9.1, &["mail.google.com", "nytimes.com"], None),
        (
            SCHOOL,
            9.4,
            12.1,
            &["docs.google.com", "canvas.instructure.com", "en.wikipedia.org", "youtube.com"],
            Some(("Lecture 13 and notes", "Went through lecture 13 on virtual memory.")),
        ),
        (
            DEV,
            13.2,
            16.8,
            &["github.com", "docs.rs", "rust-lang.org", "claude.ai"],
            Some(("jaal: favicon cache", "Made favicons borrow their site's icon.")),
        ),
        (
            PERSONAL,
            20.1,
            22.4,
            &["youtube.com", "reddit.com", "open.spotify.com"],
            Some(("Evening", "Videos and music.")),
        ),
    ],
    &[
        (
            DEV,
            10.2,
            12.6,
            &["github.com", "chromium.org", "docs.rs"],
            Some(("Chromium views reading", "Read how Chromium lays out views.")),
        ),
        (SCHOOL, 14.0, 15.6, &["canvas.instructure.com", "docs.google.com"], None),
        (PERSONAL, 18.6, 19.4, &["amazon.com", "reddit.com"], None),
        (
            SCHOOL,
            20.8,
            22.1,
            &["stackoverflow.com", "en.wikipedia.org", "google.com"],
            None,
        ),
    ],
    &[
        (PERSONAL, 11.0, 12.5, &["youtube.com", "nytimes.com", "reddit.com"], None),
        (
            DEV,
            15.5,
            18.2,
            &["github.com", "figma.com", "vercel.com", "claude.ai"],
            Some(("jaal site mockups", "Drew the landing page in Figma.")),
        ),
    ],
    &[
        (PERSONAL, 10.4, 11.3, &["open.spotify.com", "nytimes.com"], None),
        (
            SCHOOL,
            13.6,
            17.1,
            &["canvas.instructure.com", "docs.google.com", "youtube.com", "en.wikipedia.org"],
            Some(("Problem set 6", "Started problem set 6.")),
        ),
        (PERSONAL, 20.5, 21.6, &["youtube.com", "amazon.com"], None),
    ],
    &[
        (PERSONAL, 8.3, 8.8, &["mail.google.com", "calendar.google.com"], None),
        (
            DEV,
            9.2,
            12.4,
            &["github.com", "developer.mozilla.org", "docs.rs", "chromium.org"],
            Some(("jaal: Library design system", "Built the Library's rows and tokens.")),
        ),
        (
            DEV,
            13.35,
            14.8,
            &["github.com", "cloudflare.com", "vercel.com", "claude.ai"],
            Some(("Studi deploy", "Moved Studi's deploy to Vercel.")),
        ),
        (SCHOOL, 15.4, 17.0, &["canvas.instructure.com", "docs.google.com", "youtube.com"], None),
        (PERSONAL, 21.0, 22.2, &["youtube.com", "reddit.com"], None),
    ],
    &[
        (
            PERSONAL,
            8.17,
            8.7,
            &["mail.google.com", "nytimes.com", "reddit.com"],
            Some(("Morning mail and news", "Mail, then the news.")),
        ),
        (
            DEV,
            9.0,
            10.5,
            &["github.com", "developer.mozilla.org", "vercel.com", "docs.rs"],
            Some(("jaal: thread rows in Today", "Put AI threads in the sidebar's Today.")),
        ),
        (
            SCHOOL,
            10.75,
            11.85,
            &["canvas.instructure.com", "docs.google.com", "en.wikipedia.org"],
            Some(("Problem set 6", "Worked problems 1 to 3 of Problem Set 6.")),
        ),
        (
            PERSONAL,
            12.5,
            13.0,
            &["youtube.com", "open.spotify.com"],
            Some(("Lunch", "A video over lunch.")),
        ),
        (
            DEV,
            13.35,
            14.8,
            &["github.com", "cloudflare.com", "vercel.com", "claude.ai"],
            Some(("Vercel or Cloudflare", "Compared Vercel and Cloudflare for Studi.")),
        ),
        // 15.15 to 16.35: "TLBs and paging", scripted page by page below.
        (
            SCHOOL,
            16.7,
            17.5,
            &["ets.org", "amazon.com"],
            Some(("GRE prep books", "Looked at GRE prep books.")),
        ),
        (
            PERSONAL,
            19.5,
            21.0,
            &["youtube.com", "reddit.com", "amazon.com", "open.spotify.com"],
            Some(("Evening", "Videos, Reddit and an order.")),
        ),
        (
            DEV,
            21.25,
            22.5,
            &["github.com", "claude.ai", "docs.rs", "rust-lang.org"],
            Some(("jaal: sidebar drag", "Fixed how sidebar rows settle after a drag.")),
        ),
    ],
    &[
        (
            PERSONAL,
            8.4,
            9.0,
            &["mail.google.com", "nytimes.com"],
            Some(("Morning mail", "Mail and the news.")),
        ),
        (
            DEV,
            9.5,
            11.9,
            &["github.com", "docs.rs", "developer.mozilla.org", "chromium.org"],
            Some(("jaal: Library rows", "Laid out the Library's rows.")),
        ),
        (
            SCHOOL,
            12.2,
            12.9,
            &["canvas.instructure.com", "docs.google.com"],
            Some(("Lab 7 handout", "Read the Lab 7 handout.")),
        ),
        (
            DEV,
            13.1,
            14.17,
            &["github.com", "sqlite.org", "docs.rs", "claude.ai", "developer.mozilla.org"],
            Some((
                "Review the Rewind store",
                "Read PR #101 and the FTS5 docs; asked how checkpoints keep tabs.",
            )),
        ),
    ],
];

/// The scripted day's stretch, page by page: minutes after 3:00 PM, the
/// page, and its tab, an index into MOMENT_TABS. The Wikipedia page opens
/// at 3:40 PM, so stepping visit by visit lands on it.
const TLB_PAGES: [(f64, f64, &str, &str, usize); 14] = [
    (9., 11., "https://www.google.com/search?q=tlb+reach+formula", "tlb reach formula", 4),
    (11., 15., "https://stackoverflow.com/questions/tlb-reach", "How is TLB reach calculated?", 5),
    (15., 21., "https://www.youtube.com/watch?v=tlb-explained", "Page tables and TLBs, explained", 1),
    (21., 26., "https://docs.google.com/document/d/cs3410-notes", "CS 3410 lecture notes", 2),
    (26., 31., "https://canvas.instructure.com/courses/3410/assignments/6", "Problem Set 6: Virtual memory", 3),
    (31., 40., "https://open.spotify.com/playlist/deep-focus", "Deep Focus", 6),
    (40., 53.4, MOMENT_URL, "Translation lookaside buffer", 0),
    (53.4, 58., "https://docs.google.com/document/d/cs3410-notes", "CS 3410 lecture notes", 2),
    (58., 60., "https://canvas.instructure.com/courses/3410/assignments/6", "Problem Set 6: Virtual memory", 3),
    (60., 62., "https://en.wikipedia.org/wiki/Page_table", "Page table", 0),
    (62., 68., "https://docs.google.com/document/d/cs3410-notes", "CS 3410 lecture notes", 2),
    (68., 73., "https://www.youtube.com/watch?v=multi-level", "Multi-level page tables", 1),
    (73., 77., "https://stackoverflow.com/questions/tlb-miss-cost", "Why does a TLB miss cost so much?", 5),
    (77., 81., "https://canvas.instructure.com/courses/3410/assignments/6", "Problem Set 6: Virtual memory", 3),
];

/// Page text the search finds: the visit's URL, the minute of the day it
/// starts, and its text. Other visits hold their title.
const TEXTS: [(&str, i64, &str); 5] = [
    (
        MOMENT_URL,
        15 * 60 + 40,
        "The TLB holds the translations used most recently. On a hit the physical address is          ready within a cycle or two. If the entry is missing, a TLB miss sends the processor          to walk the page table, store what it finds in the TLB, and run the instruction again.",
    ),
    (
        "https://docs.google.com/document/d/cs3410-notes",
        16 * 60 + 2,
        "Lecture 14. The cost of a TLB miss: one page-table walk, about 100 ns here.",
    ),
    (
        "https://canvas.instructure.com/courses/3410/assignments/6",
        10 * 60 + 45,
        "3(b) Find the TLB miss rate for the loop below with 4 KB pages.",
    ),
    (
        "https://stackoverflow.com/questions/tlb-reach",
        21 * 60 + 14,
        "Every TLB miss costs a walk, so reach matters more than raw entry count.",
    ),
    (
        "https://docs.google.com/document/d/lecture-13",
        12 * 60 + 9,
        "Lecture 13: a TLB miss is not a page fault: the page is in memory.",
    ),
];

/// The week, seven local days ending today, with today cut at `now`.
pub struct Week {
    pub days: Vec<Day>,
    /// Page text by visit id.
    pub texts: Vec<(i64, String)>,
    pub today: i64,
}

pub fn week(now: i64, offset: i64) -> Week {
    let today = day_of(now, offset);
    let mut builder = Builder::default();
    let days = WEEK
        .iter()
        .enumerate()
        .map(|(index, scripts)| {
            let day = today - 6 + index as i64;
            builder.day(day, offset, scripts, index == 5, now)
        })
        .collect();
    Week {
        days,
        texts: builder.texts,
        today,
    }
}

#[derive(Default)]
struct Builder {
    /// The day being built.
    day_start: i64,
    next_id: i64,
    next_tab: i64,
    texts: Vec<(i64, String)>,
}

impl Builder {
    fn day(&mut self, day: i64, offset: i64, scripts: &[Script], scripted: bool, now: i64) -> Day {
        let start = day_start(day, offset);
        self.day_start = start;
        let at = |hour: f64| start + (hour * HOUR as f64) as i64;
        let mut out = Day {
            start,
            end: start + 24 * HOUR,
            ..Day::default()
        };
        let mut all: Vec<Script> = scripts.to_vec();
        if scripted {
            all.push((SCHOOL, 15.15, 16.35, &[], Some(TLB)));
            all.sort_by(|a, b| a.1.total_cmp(&b.1));
        }
        for &(space, from, to, sites, name) in &all {
            if at(to) > now {
                continue;
            }
            let first = self.next_id + 1;
            if sites.is_empty() {
                self.tlb(&mut out, at(15.));
            } else {
                self.stretch(&mut out, space, at(from), at(to), sites);
            }
            if let Some((name, recap)) = name {
                out.names.push(AiName {
                    visit: first,
                    name: name.into(),
                    recap: recap.into(),
                });
            }
        }
        if day == day_of(now, offset) - 6 {
            self.lecture_13(&mut out, at(12.15));
        }
        out.visits.sort_by_key(|visit| visit.started);
        out
    }

    fn visit(&mut self, url: &str, title: &str, space: &str, from: i64, to: i64, tab: i64) -> Visit {
        self.next_id += 1;
        let minute = (from - self.day_start) / MINUTE;
        let text = TEXTS
            .iter()
            .find(|(page, at, _)| *page == url && *at == minute)
            .map_or_else(|| format!("{title}."), |(.., text)| (*text).to_string());
        self.texts.push((self.next_id, text));
        Visit {
            id: self.next_id,
            url: url.into(),
            title: title.into(),
            started: from,
            ended: to,
            active_ms: (to - from) * 9 / 10,
            scroll: (0, ((self.next_id * 137) % 1800) as i32),
            space: Some(space.into()),
            tab: Some(tab),
        }
    }

    /// A page every eight minutes or so, round the stretch's sites, each
    /// site in its own tab, and a checkpoint once every site is open.
    fn stretch(&mut self, day: &mut Day, space: &str, from: i64, to: i64, sites: &[&str]) {
        let pages = ((to - from) / (8 * MINUTE)).max(sites.len() as i64) as usize;
        let each = (to - from) / pages as i64;
        let tabs: Vec<i64> = sites.iter().map(|_| self.take_tab()).collect();
        let mut opened: Vec<Visit> = Vec::new();
        for page in 0..pages {
            let site = page % sites.len();
            let (url, title) = page_for(sites[site], page / sites.len());
            let start = from + page as i64 * each;
            let visit = self.visit(&url, &title, space, start, start + each, tabs[site]);
            if page < sites.len() {
                opened.insert(0, visit.clone());
            }
            if page + 1 == sites.len() {
                day.checkpoints.push(Checkpoint {
                    at: start + each / 2,
                    tabs: opened.clone(),
                    threads: Vec::new(),
                });
            }
            day.visits.push(visit);
        }
    }

    /// "TLBs and paging", page by page, with its checkpoint at 3:35 PM
    /// holding the seven tabs, a Dev tab from earlier, and the thread.
    fn tlb(&mut self, day: &mut Day, three: i64) {
        let tabs: Vec<i64> = (0..7).map(|_| self.take_tab()).collect();
        let mut latest: Vec<Option<Visit>> = vec![None; 7];
        for &(from, to, url, title, tab) in &TLB_PAGES {
            let (start, end) = (three + (from * 60_000.) as i64, three + (to * 60_000.) as i64);
            let visit = self.visit(url, title, SCHOOL, start, end, tabs[tab]);
            if from < 35. {
                latest[tab] = Some(visit.clone());
            }
            day.visits.push(visit);
        }
        let mut open: Vec<Visit> = latest.into_iter().flatten().collect();
        if let Some(dev) = day.visits.iter().rfind(|visit| visit.space.as_deref() == Some(DEV)) {
            open.push(dev.clone());
        }
        day.checkpoints.push(Checkpoint {
            at: three + 35 * MINUTE,
            tabs: open,
            threads: vec![MOMENT_THREAD.into()],
        });
    }

    /// Thursday's lecture notes, a search hit four days back.
    fn lecture_13(&mut self, day: &mut Day, at: i64) {
        let tab = self.take_tab();
        let visit = self.visit(
            "https://docs.google.com/document/d/lecture-13",
            "Lecture 13: Virtual memory",
            SCHOOL,
            at,
            at + 2 * MINUTE,
            tab,
        );
        day.visits.push(visit);
    }

    fn take_tab(&mut self) -> i64 {
        self.next_tab += 1;
        self.next_tab
    }
}

/// A page on `host` and its title; `round` picks another page on the same
/// site for a later visit.
fn page_for(host: &str, round: usize) -> (String, String) {
    let pages: &[(&str, &str)] = match host {
        "mail.google.com" => &[("/mail/u/0/#inbox", "Inbox (3)")],
        "nytimes.com" => &[("/", "The New York Times"), ("/section/technology", "Technology")],
        "reddit.com" => &[("/r/rust/", "r/rust"), ("/r/programming/", "r/programming")],
        "github.com" => &[
            ("/jaal-browser/jaal/pull/101", "Add the local Rewind activity and text store #101"),
            ("/jaal-browser/jaal/pulls", "Pull requests · jaal-browser/jaal"),
            ("/jaal-browser/jaal", "jaal-browser/jaal"),
        ],
        "developer.mozilla.org" => &[("/en-US/docs/Web/API/Element/scroll", "Element: scroll() method")],
        "vercel.com" => &[("/studi/studi-web/deployments", "studi-web · Deployments")],
        "docs.rs" => &[("/rusqlite/latest/rusqlite/struct.Connection.html", "rusqlite::Connection")],
        "canvas.instructure.com" => &[
            ("/courses/3410/assignments/6", "Problem Set 6: Virtual memory"),
            ("/courses/3410/assignments/7", "Lab 7: Caches"),
        ],
        "docs.google.com" => &[
            ("/document/d/cs3410-notes", "CS 3410 lecture notes"),
            ("/document/d/lab7", "Lab 7 handout"),
        ],
        "en.wikipedia.org" => &[("/wiki/Virtual_memory", "Virtual memory")],
        "youtube.com" => &[("/watch?v=lecture", "Lecture 13: Virtual memory"), ("/", "YouTube")],
        "open.spotify.com" => &[("/playlist/deep-focus", "Deep Focus")],
        "cloudflare.com" => &[("/plans/", "Our plans | Cloudflare")],
        "claude.ai" => &[("/chat/checkpoints", "Checkpoint tabs or visits?")],
        "rust-lang.org" => &[("/learn", "Learn Rust")],
        "chromium.org" => &[("/developers/design-documents/", "Design documents")],
        "figma.com" => &[("/design/jaal-site", "jaal site")],
        "amazon.com" => &[("/s?k=gre+prep", "Amazon.com: gre prep")],
        "ets.org" => &[("/gre.html", "GRE General Test")],
        "calendar.google.com" => &[("/calendar/u/0/r/week", "Calendar · December")],
        "sqlite.org" => &[("/fts5.html", "The FTS5 extension")],
        "stackoverflow.com" => &[("/questions/tlb-reach", "How is TLB reach calculated?")],
        "google.com" => &[("/search?q=page+table+size", "page table size")],
        _ => &[("/", "Home")],
    };
    let (path, title) = pages[round % pages.len()];
    let www = matches!(host, "nytimes.com" | "reddit.com" | "youtube.com" | "amazon.com" | "google.com");
    let prefix = if www { "https://www." } else { "https://" };
    (format!("{prefix}{host}{path}"), title.into())
}
