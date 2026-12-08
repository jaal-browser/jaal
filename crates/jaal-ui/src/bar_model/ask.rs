use super::{Lead, Pick, Row};

pub(crate) fn ask_row(text: &str, title: &str, keys: &'static str) -> Row {
    Row {
        pick: Pick::Ask(text.to_owned()),
        lead: Lead::Glyph(crate::icons::SPARKLE),
        title: title.to_owned(),
        detail: if text.is_empty() {
            String::new()
        } else {
            "Ask Codex in a new thread".into()
        },
        kind: "Ask".into(),
        keys,
        fill: String::new(),
    }
}

pub fn is_question(text: &str) -> bool {
    let text = text.trim();
    if text.split_whitespace().any(|word| word.starts_with('!'))
        || (!text.contains(char::is_whitespace) && jaal_shared::address_url(text).is_some())
    {
        return false;
    }
    let folded = text.to_ascii_lowercase();
    let first = folded
        .split(|ch: char| !ch.is_alphabetic())
        .next()
        .unwrap_or_default();
    text.ends_with('?')
        || matches!(
            first,
            "who"
                | "what"
                | "why"
                | "how"
                | "when"
                | "where"
                | "can"
                | "should"
                | "explain"
                | "summarize"
                | "summarise"
                | "compare"
        )
        || [
            "could you ",
            "find me ",
            "help me ",
            "write me ",
            "tell me ",
            "translate ",
        ]
        .iter()
        .any(|prefix| folded.starts_with(prefix))
}

#[cfg(test)]
#[test]
fn detects_questions_without_capturing_addresses_or_bangs() {
    for text in [
        "Who built this",
        "WHAT happened",
        "Why now",
        "How's it work?",
        "When will it ship",
        "Where was it",
        "Can it work",
        "Should it work",
        "Explain this",
        "Summarize the page",
        "Compare these",
        "Any ideas?",
    ] {
        assert!(is_question(text), "{text}");
    }
    for text in [
        "https://example.com/?",
        "what.example/?",
        "!w what is this?",
        "How !g",
        "candy",
        "weather",
    ] {
        assert!(!is_question(text), "{text}");
    }
}
