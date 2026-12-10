//! Threads in the composer: typing a thread's words finds it, and typing
//! "thread" or "new thread" offers a fresh one.

use crate::bar_model::{Block, Lead, MAX_RECENT_THREADS, Pick, Results, Row, ThreadRow};
use crate::icons;

/// The text is on its way to "new thread" or "thread": "new th", "thre".
/// Three letters before it counts, so "the" stays a search.
pub(crate) fn wants_new_thread(text: &str) -> bool {
    let text = text.trim().to_lowercase();
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let on_the_way = |word: &str| text.len() >= 4 && word.starts_with(&text);
    on_the_way("thread") || on_the_way("new thread")
}

fn words(text: &str) -> Vec<String> {
    (text.split(|letter: char| !letter.is_alphanumeric()))
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Threads with a title word starting with each typed word, so "is" does
/// not find "this list".
pub(crate) fn matching(threads: &[ThreadRow], text: &str) -> Vec<ThreadRow> {
    let typed = words(text);
    if typed.is_empty() {
        return Vec::new();
    }
    threads
        .iter()
        .filter(|thread| {
            let title = words(&thread.title);
            typed
                .iter()
                .all(|word| title.iter().any(|start| start.starts_with(word.as_str())))
        })
        .take(MAX_RECENT_THREADS)
        .cloned()
        .collect()
}

pub(crate) fn new_thread_row() -> Row {
    Row {
        pick: Pick::NewThread,
        lead: Lead::Glyph(icons::SPOOL),
        title: "New thread".into(),
        detail: "Opens a thread page. You write the prompt there.".into(),
        kind: String::new(),
        keys: "",
        // "new th" completes to the words, as the field completes an address.
        fill: "new thread".into(),
    }
}

/// Folds the space's threads into the typed list. "thread" puts New thread
/// on top with every thread under it; otherwise matching threads sit under
/// the top hit, or take its place when it is only a web search. True when
/// the first row changed, so Chrome's answers must not replace it.
pub(crate) fn add_threads(results: &mut Results, threads: &[ThreadRow], text: &str) -> bool {
    if wants_new_thread(text) {
        if let Some(Block::TopHit(row)) = results.blocks.first().cloned() {
            results.blocks[0] = Block::Row(row);
        }
        results.blocks.insert(0, Block::TopHit(new_thread_row()));
        if !threads.is_empty() {
            let mut at = 1;
            results.blocks.insert(at, Block::Section("Threads"));
            for thread in threads.iter().take(MAX_RECENT_THREADS) {
                at += 1;
                results.blocks.insert(at, Block::Thread(thread.clone()));
            }
            // The web search and Chrome's rows below are not threads.
            if results.blocks.len() > at + 1 {
                results.blocks.insert(at + 1, Block::Section("Search"));
            }
        }
        return true;
    }
    let found = matching(threads, text);
    if found.is_empty() {
        return false;
    }
    let search_on_top =
        matches!(results.blocks.first(), Some(Block::TopHit(row)) if row.kind == "Search");
    let at = if search_on_top {
        if let Some(Block::TopHit(row)) = results.blocks.first().cloned() {
            results.blocks[0] = Block::Row(row);
        }
        0
    } else {
        usize::from(!results.blocks.is_empty())
    };
    for (offset, mut thread) in found.into_iter().enumerate() {
        thread.top = search_on_top && offset == 0;
        results.blocks.insert(at + offset, Block::Thread(thread));
    }
    search_on_top
}

#[cfg(test)]
mod tests;
