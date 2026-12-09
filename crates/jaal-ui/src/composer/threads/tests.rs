use super::*;
use crate::bar_model::ThreadState;

fn thread(id: &str, title: &str) -> ThreadRow {
    ThreadRow {
        pick: Pick::OpenThread(id.into()),
        title: title.into(),
        provider: "claude".into(),
        state: ThreadState::Idle,
        pages: Vec::new(),
        top: false,
    }
}

fn search_top_hit(text: &str) -> Results {
    Results {
        blocks: vec![Block::TopHit(Row {
            pick: Pick::Search(text.into()),
            lead: Lead::Glyph(icons::SEARCH),
            title: text.into(),
            detail: String::new(),
            kind: "Search".into(),
            keys: "",
            fill: String::new(),
        })],
    }
}

#[test]
fn new_thread_shows_from_four_letters_of_thread_or_new_thread() {
    for text in [
        "thre",
        "thread",
        "Thread ",
        "new t",
        "new thread",
        "new  thread",
    ] {
        assert!(wants_new_thread(text), "{text}");
    }
    for text in [
        "the",
        "new",
        "news",
        "threads app",
        "new threads",
        "new tab",
    ] {
        assert!(!wants_new_thread(text), "{text}");
    }
}

#[test]
fn typing_thread_puts_new_thread_on_top_with_the_threads_under_it() {
    let threads = vec![
        thread("a", "Index fund growth"),
        thread("b", "File the favicon bug"),
    ];
    let mut results = search_top_hit("thread");
    assert!(add_threads(&mut results, &threads, "thread"));
    assert_eq!(
        results.picks(),
        vec![
            &Pick::NewThread,
            &Pick::OpenThread("a".into()),
            &Pick::OpenThread("b".into()),
            &Pick::Search("thread".into()),
        ]
    );
    assert_eq!(
        results.top_hit().map(|row| row.lead.clone()),
        Some(Lead::Glyph(icons::SPOOL))
    );
    assert_eq!(results.blocks[1], Block::Section("Threads"));
    assert_eq!(results.blocks[4], Block::Section("Search"));
}

#[test]
fn a_thread_matching_every_word_replaces_a_plain_search_on_top() {
    let threads = vec![
        thread("a", "Index fund growth"),
        thread("b", "Fund the roof"),
    ];
    let mut results = search_top_hit("index fund");
    assert!(add_threads(&mut results, &threads, "index fund"));
    assert_eq!(
        results.picks(),
        vec![
            &Pick::OpenThread("a".into()),
            &Pick::Search("index fund".into())
        ]
    );
    assert_eq!(results.kind_at(0), Some("Thread"));
    assert!(matches!(&results.blocks[0], Block::Thread(thread) if thread.top));
    assert!(matches!(&results.blocks[1], Block::Row(row) if row.kind == "Search"));
}

#[test]
fn a_matching_thread_sits_under_a_page_top_hit() {
    let mut results = search_top_hit("fund");
    if let Block::TopHit(row) = &mut results.blocks[0] {
        row.kind = "Tab".into();
        row.pick = Pick::Go("https://fund.example/".into());
    }
    let threads = vec![thread("a", "Index fund growth")];
    assert!(!add_threads(&mut results, &threads, "fund"));
    assert_eq!(
        results.picks(),
        vec![
            &Pick::Go("https://fund.example/".into()),
            &Pick::OpenThread("a".into())
        ]
    );
    assert!(!add_threads(&mut results, &threads, "roof"));
}

#[test]
fn typed_words_match_the_starts_of_title_words() {
    let threads = vec![
        thread("a", "How this list works"),
        thread("b", "Tabs pile-up"),
    ];
    let found = |text: &str| -> Vec<Pick> {
        matching(&threads, text)
            .into_iter()
            .map(|row| row.pick)
            .collect()
    };
    assert_eq!(found("is"), Vec::<Pick>::new());
    assert_eq!(found("how is"), Vec::<Pick>::new());
    assert_eq!(found("how li"), vec![Pick::OpenThread("a".into())]);
    assert_eq!(found("pile"), vec![Pick::OpenThread("b".into())]);
    assert_eq!(found("tabs up"), vec![Pick::OpenThread("b".into())]);
}
