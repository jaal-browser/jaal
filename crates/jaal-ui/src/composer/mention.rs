//! `@` matching shared by the thread page's prompt box: where an `@word`
//! starts, and how well its letters find a tab or page.

/// The most tabs one Ask carries: jaal-ai gives the model no more
/// (`ai/main.ts`).
pub(crate) const MAX_TABS: usize = 8;

/// The words after an `@` that starts the field's last word, while it is
/// being typed: "summarize @git" is "git", "a@b.c" is nothing.
pub(crate) fn mention_query(text: &str) -> Option<&str> {
    text.rsplit(char::is_whitespace).next()?.strip_prefix('@')
}

/// How well `query` finds `text`: at the start, at a word, anywhere, or as
/// letters in order. None when it doesn't.
pub(crate) fn score(text: &str, query: &str) -> Option<u32> {
    if query.is_empty() {
        return Some(0);
    }
    let text = text.to_lowercase();
    if text.starts_with(query) {
        return Some(400);
    }
    if let Some(at) = text.find(query) {
        let word = text[..at].ends_with(|c: char| !c.is_alphanumeric());
        return Some(if word { 300 } else { 200 });
    }
    let mut letters = text.chars();
    query
        .chars()
        .all(|wanted| letters.any(|c| c == wanted))
        .then_some(100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_at_sign_starting_the_last_word_asks_for_a_tab() {
        assert_eq!(mention_query("compare @git"), Some("git"));
        assert_eq!(mention_query("@"), Some(""));
        assert_eq!(mention_query("mail me@example.com"), None);
        assert_eq!(mention_query("compare @git and"), None);
    }

    #[test]
    fn wide_whitespace_before_an_at_sign_still_finds_the_word() {
        // A no-break space pasted from a page is two bytes; an ideographic
        // space is three.
        assert_eq!(mention_query("summarize\u{a0}@git"), Some("git"));
        assert_eq!(mention_query("要約\u{3000}@git"), Some("git"));
        assert_eq!(mention_query("foo\u{a0}bar"), None);
    }

    #[test]
    fn typed_letters_find_a_title_best_first() {
        assert_eq!(score("Pricing · Vercel", "pric"), Some(400));
        assert_eq!(score("Workers pricing", "pric"), Some(300));
        assert_eq!(score("workers pricing", "wkrs"), Some(100));
        assert_eq!(score("GitHub", "xyz"), None);
    }
}
