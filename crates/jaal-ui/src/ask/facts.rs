//! A held request in the user's words: where it goes, the button that sends
//! it and what it carries. Every field stays reachable; the page names them,
//! so machine fields sort last instead of being dropped.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Fact {
    pub name: String,
    pub value: String,
    /// The engine withheld the value: a password, a card, a code.
    pub hidden: bool,
}

/// What the browser holds until the user decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Something the page would send.
    Write,
    /// A file the page would save.
    Download,
    /// Files the page asks for, which only the user can pick.
    Upload { multiple: bool },
}

pub(super) fn kind(request: &Value) -> Kind {
    match request["kind"].as_str() {
        Some("download") => Kind::Download,
        Some("upload") => Kind::Upload {
            multiple: request["upload"]["multiple"] == true,
        },
        _ => Kind::Write,
    }
}

/// A download's name and the site it comes from. The middle of a long name
/// goes, so its type stays in sight.
pub(super) fn file(request: &Value) -> (String, String) {
    let file = &request["file"];
    let name: Vec<char> = file["name"].as_str().unwrap_or("a file").chars().collect();
    let name = if name.len() <= NAME {
        name.into_iter().collect()
    } else {
        let start: String = name[..NAME - 13].iter().collect();
        let end: String = name[name.len() - 12..].iter().collect();
        format!("{start}\u{2026}{end}")
    };
    let from = file["host"].as_str().filter(|host| !host.is_empty());
    (name, from.map_or_else(|| host(request), str::to_owned))
}

const NAME: usize = 40;
const PATH: usize = 56;

pub(super) fn host(request: &Value) -> String {
    let site = |key: &str| {
        let url = url::Url::parse(request[key].as_str()?).ok()?;
        let host = url.host_str()?;
        let host = host.strip_prefix("www.").unwrap_or(host);
        Some(
            url.port()
                .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}")),
        )
    };
    // A frame the page wrote itself has no address. Its origin is the page
    // that gets what it's given.
    site("url")
        .or_else(|| site("origin"))
        .unwrap_or_else(|| request["url"].as_str().unwrap_or_default().to_owned())
}

/// The address it goes to, when that says more than the site.
pub(super) fn path(request: &Value) -> Option<String> {
    let url = url::Url::parse(request["url"].as_str()?).ok()?;
    let path = url.path();
    (path != "/").then(|| format!("{}{}", host(request), clip(path, PATH)))
}

/// The words on the button the agent pressed. The page writes them, so a
/// long label is cut rather than left to push the site off the line.
pub(super) fn button(request: &Value) -> Option<String> {
    let label = request["button"].as_str()?;
    let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
    (!label.is_empty()).then(|| clip(&label, NAME))
}

pub(super) fn facts(request: &Value) -> Vec<Fact> {
    let kind = kind(request);
    let mut facts: Vec<(bool, Fact)> = request["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|field| {
            let name = field["label"].as_str().or_else(|| field["name"].as_str())?;
            let value = field["value"].as_str()?;
            // The question itself names a file and where it comes from.
            if kind != Kind::Write && !matches!(name, "Size" | "Type" | "Accepts") {
                return None;
            }
            let hidden = field["sensitive"] == true || value == "[redacted]";
            let machine = value.is_empty() || machine_name(name);
            let value = match value {
                _ if hidden => "Hidden".into(),
                "" => "Empty".into(),
                value if kind != Kind::Write => file_types(value),
                value => value.split_whitespace().collect::<Vec<_>>().join(" "),
            };
            let fact = Fact {
                name: clip(&readable(name), NAME),
                value,
                hidden,
            };
            Some((machine, fact))
        })
        .collect();
    facts.sort_by_key(|(machine, _)| *machine);
    facts.into_iter().map(|(_, fact)| fact).collect()
}

/// "application/pdf" as "PDF", and "image/*" as "images".
fn file_types(types: &str) -> String {
    types
        .split(',')
        .map(str::trim)
        .map(|kind| match kind.split_once('/') {
            Some(("image", "*")) => "images".into(),
            Some(("video", "*")) => "videos".into(),
            Some(("audio", "*")) => "audio".into(),
            Some(("application" | "image", name @ ("pdf" | "zip" | "png" | "jpeg" | "gif"))) => {
                name.to_uppercase()
            }
            _ => kind.to_owned(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A token the site put in its own form, which tells the user nothing.
fn machine_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with('_')
        || ["csrf", "xsrf", "nonce", "token", "viewstate", "utf8"]
            .iter()
            .any(|part| name.contains(part))
}

/// "start_time" and "startTime" as "Start time".
fn readable(name: &str) -> String {
    let name = name
        .rsplit(['[', '.'])
        .find(|part| !part.trim_end_matches(']').is_empty());
    let name = name.unwrap_or_default().trim_end_matches(']');
    let mut words = String::new();
    let mut last_lower = false;
    for letter in name.chars() {
        if matches!(letter, '_' | '-' | ' ') {
            if !words.is_empty() && !words.ends_with(' ') {
                words.push(' ');
            }
            last_lower = false;
            continue;
        }
        if letter.is_uppercase() && last_lower {
            words.push(' ');
        }
        last_lower = letter.is_lowercase();
        if words.is_empty() {
            words.extend(letter.to_uppercase());
        } else {
            words.extend(letter.to_lowercase());
        }
    }
    words.trim_end().to_owned()
}

fn clip(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(most - 1).collect();
    cut.push('\u{2026}');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_frame_without_an_address_names_the_page_it_is_in() {
        let request = json!({ "url": "about:", "origin": "https://www.olin.edu" });
        assert_eq!(host(&request), "olin.edu");
    }

    #[test]
    fn file_types_read_as_words() {
        assert_eq!(file_types("application/pdf"), "PDF");
        assert_eq!(file_types(".docx, image/*"), ".docx, images");
        assert_eq!(file_types("application/x-tar"), "application/x-tar");
    }

    #[test]
    fn a_form_reads_as_its_fields_with_the_tokens_last() {
        let request = json!({ "fields": [
            { "name": "csrf_token", "value": "a81f" },
            { "name": "booking[room]", "value": "204" },
            { "label": "startTime", "name": "startTime", "value": "4:00 PM" },
            { "name": "card_number", "value": "[redacted]", "sensitive": true },
            { "name": "note", "value": "" },
        ]});
        let shown: Vec<(String, String)> = facts(&request)
            .into_iter()
            .map(|fact| (fact.name, fact.value))
            .collect();
        let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        assert_eq!(
            shown,
            [
                pair("Room", "204"),
                pair("Start time", "4:00 PM"),
                pair("Card number", "Hidden"),
                pair("Csrf token", "a81f"),
                pair("Note", "Empty"),
            ]
        );
    }

    #[test]
    fn the_question_names_where_the_request_goes() {
        let request = json!({ "url": "https://www.library.olin.edu/rooms/reserve?x=1" });
        assert_eq!(host(&request), "library.olin.edu");
        assert_eq!(
            path(&request).as_deref(),
            Some("library.olin.edu/rooms/reserve")
        );
        let home = json!({ "url": "http://127.0.0.1:8080/" });
        assert_eq!(host(&home), "127.0.0.1:8080");
        assert_eq!(path(&home), None);
    }

    #[test]
    fn a_file_shows_its_size_and_type_and_keeps_its_ending() {
        let request = json!({
            "kind": "download",
            "url": "https://files.example.com/x",
            "file": { "name": format!("{}.pdf", "statement-".repeat(12)), "host": "bank.example" },
            "fields": [
                { "name": "File", "value": "statement.pdf" },
                { "name": "Size", "value": "1.2 MB" },
                { "name": "Type", "value": "application/pdf" },
                { "name": "From", "value": "bank.example" },
            ],
        });
        assert_eq!(kind(&request), Kind::Download);
        let (name, from) = file(&request);
        assert!(name.starts_with("statement-") && name.ends_with(".pdf"));
        assert_eq!(name.chars().count(), NAME);
        assert_eq!(from, "bank.example");
        let names: Vec<String> = facts(&request).into_iter().map(|fact| fact.name).collect();
        assert_eq!(names, ["Size", "Type"]);
    }

    #[test]
    fn a_page_cannot_push_the_site_away_with_a_long_button() {
        let request = json!({ "button": format!("  Pay\n{}", "now ".repeat(60)) });
        let label = button(&request).unwrap();
        assert!(label.starts_with("Pay now"));
        assert_eq!(label.chars().count(), NAME);
        assert_eq!(button(&json!({ "button": "  " })), None);
    }
}
