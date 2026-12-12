//! Takes a secret's value out of everything that goes back to an agent.
//!
//! A page or a server can echo a value in another spelling, so the matcher
//! reads text the way a decoder would: any character of the value may appear
//! as itself, percent-encoded, JSON-escaped or as an HTML entity, in any mix.
//! It also looks for the value in base64 (at any offset, as inside a Basic
//! `Authorization` header) and in hex, and for a value split across
//! neighbouring fields, as an accessibility tree splits a line of text.
//!
//! It can't catch a value that was changed rather than encoded: a hash,
//! another case, spaces or dashes put between its characters, a few of its
//! characters, or pixels in a screenshot. The seal on a filled tab covers
//! the screenshot, and nothing covers the rest.

use serde_json::{Map, Value};

/// A value shorter than this can't be a secret: hiding it would blank out
/// ordinary text, and leaving it would show it.
pub const SHORTEST: usize = 6;
/// A value this long is also looked for across fields and cut off at the end
/// of one. Shorter ones would match by accident.
const LONG: usize = 8;
/// How much of a cut-off value counts as a leak.
const PREFIX: usize = 8;

/// One secret, ready to be found in any spelling.
pub struct Needle {
    mark: String,
    /// The value, then its base64 and hex spellings.
    forms: Vec<Vec<char>>,
}

impl Drop for Needle {
    fn drop(&mut self) {
        for form in &mut self.forms {
            form.fill('\0');
            // Keeps the writes above from being dropped as dead.
            std::hint::black_box(&form[..]);
        }
    }
}

impl Needle {
    pub fn new(name: &str, value: &str) -> Self {
        let mut forms: Vec<Vec<char>> = vec![value.chars().collect()];
        for form in base64_forms(value.as_bytes()) {
            forms.push(form.chars().collect());
        }
        let hex = |upper: bool| -> Vec<char> {
            let digit = |nibble: u8| {
                let digit = char::from_digit(nibble.into(), 16).unwrap_or('0');
                if upper {
                    digit.to_ascii_uppercase()
                } else {
                    digit
                }
            };
            let bytes = value.bytes();
            bytes
                .flat_map(|byte| [digit(byte >> 4), digit(byte & 15)])
                .collect()
        };
        forms.push(hex(false));
        forms.push(hex(true));
        Self {
            mark: format!("[secret {name}]"),
            forms,
        }
    }

    fn value(&self) -> &[char] {
        &self.forms[0]
    }

    /// Where the secret sits in `text`, in order and without overlaps.
    fn find(&self, text: &[char]) -> Vec<(usize, usize)> {
        let mut found: Vec<(usize, usize)> = Vec::new();
        let mut at = 0;
        while at < text.len() {
            let ends = self.forms.iter().filter_map(|form| spelled(form, text, at));
            match ends.max() {
                Some(end) if end > at => {
                    found.push((at, end));
                    at = end;
                }
                _ => at += 1,
            }
        }
        if let Some(start) = self.cut_off(text)
            && found.last().is_none_or(|(_, end)| *end <= start)
        {
            found.push((start, text.len()));
        }
        found
    }

    /// Where a value that a page or a tool cut short starts, such as a long
    /// token in an 80-character name.
    fn cut_off(&self, text: &[char]) -> Option<usize> {
        let end = text
            .iter()
            .rposition(|c| !matches!(c, '…' | '.'))
            .map_or(0, |last| last + 1);
        if self.value().len() < LONG {
            return None;
        }
        let longest = end.min(self.value().len() - 1);
        (PREFIX..=longest)
            .rev()
            .map(|length| (end - length, length))
            .find(|(start, length)| text[*start..end] == self.value()[..*length])
            .map(|(start, _)| start)
    }
}

/// The end of `form` in `text` from `start`, if it is there in any spelling.
fn spelled(form: &[char], text: &[char], start: usize) -> Option<usize> {
    // Most positions stop here, before anything is allocated.
    let (first, found) = (form.first()?, text.get(start)?);
    let space = first.is_whitespace() && found.is_whitespace();
    if found != first && !space && !matches!(found, '%' | '\\' | '&' | '+') {
        return None;
    }
    let mut ends = vec![start];
    let mut wanted = form.iter().peekable();
    while let Some(&c) = wanted.next() {
        let mut next = Vec::new();
        for &at in &ends {
            spell(c, text, at, &mut next);
        }
        if c.is_whitespace() {
            // A page may collapse a run of white space to one space.
            while wanted.next_if(|c| c.is_whitespace()).is_some() {}
            let mut index = 0;
            while let Some(&at) = next.get(index) {
                for space in [' ', '\n', '\r', '\t'] {
                    spell(space, text, at, &mut next);
                }
                index += 1;
            }
        }
        if next.is_empty() {
            return None;
        }
        next.sort_unstable();
        next.dedup();
        ends = next;
    }
    ends.last().copied()
}

/// Adds the ends of every spelling of `c` at `at`.
fn spell(c: char, text: &[char], at: usize, ends: &mut Vec<usize>) {
    let mut add = |end: usize| {
        if !ends.contains(&end) {
            ends.push(end);
        }
    };
    let same = |found: char| found == c || (c.is_whitespace() && found.is_whitespace());
    let Some(&first) = text.get(at) else { return };
    if same(first) || (c == ' ' && first == '+') {
        add(at + 1);
    }
    match first {
        '%' => percent(c, text, at, &mut add),
        '\\' => {
            // Text escaped twice has two or more backslashes.
            let slashes = text[at..].iter().take_while(|c| **c == '\\').count();
            if c == '\\' {
                (1..=slashes).for_each(|count| add(at + count));
            }
            let escape = at + slashes;
            let (found, end) = match text.get(escape) {
                Some('n') => ('\n', escape + 1),
                Some('r') => ('\r', escape + 1),
                Some('t') => ('\t', escape + 1),
                Some('u') => match unicode(text, escape) {
                    Some(found) => found,
                    None => return,
                },
                Some('x') => match digits(text, escape + 1, 2, 16) {
                    Some(code) => (char::from_u32(code).unwrap_or('\0'), escape + 3),
                    None => return,
                },
                Some(&other) => (other, escape + 1),
                None => return,
            };
            if same(found) {
                add(end);
            }
        }
        '&' => {
            // `&amp;lt;` is `<` escaped twice.
            let mut name = at + 1;
            loop {
                if let Some((found, end)) = entity(text, name)
                    && same(found)
                {
                    add(end);
                }
                if !text[name..].starts_with(&['a', 'm', 'p', ';']) {
                    return;
                }
                name += 4;
            }
        }
        _ => {}
    }
}

/// `c` as percent-encoded UTF-8, once or more: `%2F` or `%252F`.
fn percent(c: char, text: &[char], mut at: usize, add: &mut impl FnMut(usize)) {
    let again = |at: usize| text.get(at..at + 2) == Some(&['2', '5']);
    let mut buffer = [0; 4];
    for byte in c.encode_utf8(&mut buffer).bytes() {
        if text.get(at) != Some(&'%') {
            return;
        }
        at += 1;
        while again(at) {
            at += 2;
            if byte == b'%' {
                add(at);
            }
        }
        if byte == b'%' || digits(text, at, 2, 16) != Some(byte.into()) {
            return;
        }
        at += 2;
    }
    add(at);
}

/// `\u00e9`, or a surrogate pair, from the `u`.
fn unicode(text: &[char], at: usize) -> Option<(char, usize)> {
    let high = digits(text, at + 1, 4, 16)?;
    if let Some(c) = char::from_u32(high) {
        return Some((c, at + 5));
    }
    let next = text[at + 5..].iter().take_while(|c| **c == '\\').count() + at + 5;
    let low = digits(text, next + 1, 4, 16)?;
    let code = 0x10000 + (high.checked_sub(0xd800)? << 10) + low.checked_sub(0xdc00)?;
    Some((char::from_u32(code)?, next + 5))
}

/// The character an HTML entity stands for, from after its `&`.
fn entity(text: &[char], at: usize) -> Option<(char, usize)> {
    let length = text[at..].iter().take(10).position(|c| *c == ';')?;
    let name: String = text[at..at + length].iter().collect();
    let found = match name.as_str() {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        name => {
            let code = name.strip_prefix('#')?;
            let code = match code.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => code.parse(),
            };
            char::from_u32(code.ok()?)?
        }
    };
    Some((found, at + length + 1))
}

fn digits(text: &[char], at: usize, count: usize, radix: u32) -> Option<u32> {
    text.get(at..at + count)?
        .iter()
        .try_fold(0, |sum, c| Some(sum * radix + c.to_digit(radix)?))
}

/// The part of the value's base64 that stays the same whatever comes before
/// and after it, for each of the three ways it can line up.
fn base64_forms(value: &[u8]) -> Vec<String> {
    const STANDARD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut forms = Vec::new();
    for offset in 0..3usize {
        let bits = value.len() * 8;
        let first = (offset * 8).div_ceil(6);
        let last = (offset * 8 + bits) / 6;
        let sextet = |index: usize| {
            (0..6).fold(0, |sum, bit| {
                let at = index * 6 + bit - offset * 8;
                sum << 1 | usize::from(value[at / 8] >> (7 - at % 8) & 1)
            })
        };
        let text: String = (first..last)
            .map(|index| char::from(STANDARD[sextet(index)]))
            .collect();
        let url = text.replace('+', "-").replace('/', "_");
        if url != text {
            forms.push(url);
        }
        forms.push(text);
    }
    forms
}

/// Replaces every needle in `text`.
pub fn scrub_text(needles: &[&Needle], text: &mut String) {
    for needle in needles {
        let chars: Vec<char> = text.chars().collect();
        let found = needle.find(&chars);
        if !found.is_empty() {
            *text = replace(&chars, &found, &needle.mark);
        }
    }
}

fn replace(text: &[char], found: &[(usize, usize)], mark: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    for &(start, end) in found {
        out.extend(&text[at..start]);
        out.push_str(mark);
        at = end;
    }
    out.extend(&text[at..]);
    out
}

/// Replaces every needle in a reply: in each string, number and key, then
/// across the strings that the reply splits one line of text into.
pub fn scrub(needles: &[&Needle], value: &mut Value) {
    if needles.is_empty() {
        return;
    }
    scrub_leaves(needles, value);
    for needle in needles.iter().filter(|needle| needle.value().len() >= LONG) {
        // Fields that continue each other have the same key and role, such
        // as the `name` of every `StaticText` node.
        let mut streams: Vec<(String, Vec<char>)> = Vec::new();
        visit(value, "", &mut |field, text| {
            let index = stream(&mut streams, field);
            streams[index].1.extend(text.chars());
        });
        let mut marked: Vec<(Vec<(usize, usize)>, usize)> = streams
            .iter()
            .map(|(_, text)| (needle.find(text), 0))
            .collect();
        if marked.iter().all(|(found, _)| found.is_empty()) {
            continue;
        }
        visit(value, "", &mut |field, text| {
            let index = stream(&mut streams, field);
            let (found, at) = &mut marked[index];
            let chars: Vec<char> = text.chars().collect();
            let (start, end) = (*at, *at + chars.len());
            *at = end;
            let inside: Vec<_> = found
                .iter()
                .filter(|(from, to)| *from < end && *to > start)
                .map(|(from, to)| (from.max(&start) - start, to.min(&end) - start))
                .collect();
            if !inside.is_empty() {
                *text = replace(&chars, &inside, &needle.mark);
            }
        });
    }
}

fn stream(streams: &mut Vec<(String, Vec<char>)>, field: &str) -> usize {
    streams
        .iter()
        .position(|(name, _)| name == field)
        .unwrap_or_else(|| {
            streams.push((field.to_owned(), Vec::new()));
            streams.len() - 1
        })
}

/// Calls `each` with every string and the kind of field it is in.
fn visit(value: &mut Value, field: &str, each: &mut impl FnMut(&str, &mut String)) {
    match value {
        Value::String(text) => each(field, text),
        Value::Array(items) => items.iter_mut().for_each(|item| visit(item, field, each)),
        Value::Object(map) => {
            let role = map.get("role").and_then(Value::as_str).unwrap_or_default();
            let role = role.to_owned();
            for (key, item) in map {
                visit(item, &format!("{role}/{key}"), each);
            }
        }
        _ => {}
    }
}

fn scrub_leaves(needles: &[&Needle], value: &mut Value) {
    match value {
        Value::String(text) => scrub_text(needles, text),
        Value::Number(number) => {
            let before = number.to_string();
            let mut text = before.clone();
            scrub_text(needles, &mut text);
            if text != before {
                *value = Value::String(text);
            }
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| scrub_leaves(needles, item)),
        Value::Object(map) => {
            *map = std::mem::take(map)
                .into_iter()
                .map(|(mut key, mut item)| {
                    scrub_text(needles, &mut key);
                    scrub_leaves(needles, &mut item);
                    (key, item)
                })
                .collect::<Map<_, _>>();
        }
        Value::Null | Value::Bool(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const VALUE: &str = "p4\"s s&w<é/+=\\x";

    fn clean(value: &str, text: &str) -> String {
        let needle = Needle::new("KEY", value);
        let mut text = text.to_owned();
        scrub_text(&[&needle], &mut text);
        text
    }

    fn percent_all(text: &str) -> String {
        text.bytes().map(|byte| format!("%{byte:02X}")).collect()
    }

    fn base64(bytes: &[u8]) -> String {
        let mut padded = bytes.to_vec();
        let pad = (3 - bytes.len() % 3) % 3;
        padded.extend(std::iter::repeat_n(0, pad));
        // Offset 0 of a value whose length is a multiple of 3 is its whole
        // base64, so this doesn't depend on the trimmed forms.
        let mut text = base64_forms(&padded).into_iter().next().unwrap();
        if text.contains(['-', '_']) {
            text = text.replace('-', "+").replace('_', "/");
        }
        text.truncate(text.len() - pad);
        text + &"=".repeat(pad)
    }

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"light w"), "bGlnaHQgdw==");
        assert_eq!(base64(b"user:pass"), "dXNlcjpwYXNz");
    }

    #[test]
    fn a_value_is_found_in_every_spelling() {
        let json = serde_json::to_string(VALUE).unwrap();
        let twice = serde_json::to_string(&json).unwrap();
        let ascii = VALUE.replace('"', "\\\"").replace('é', "\\u00e9");
        let html = VALUE
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('"', "&quot;")
            .replace('é', "&#233;");
        let form = "p4%22s+s%26w%3C%C3%A9%2F%2B%3D%5Cx";
        for (kind, text) in [
            ("as it is", VALUE.to_owned()),
            ("in JSON", json),
            ("in JSON in JSON", twice),
            ("in ASCII JSON", ascii),
            ("in HTML", html.clone()),
            ("in HTML twice", html.replace('&', "&amp;")),
            ("in a form body", form.to_owned()),
            ("in lower-case percents", form.to_lowercase()),
            ("in a nested URL", form.replace('%', "%25")),
            ("in a URL three deep", form.replace('%', "%2525")),
            ("fully percent-encoded", percent_all(VALUE)),
        ] {
            let found = clean(VALUE, &format!("before {text} after"));
            assert!(found.contains("[secret KEY]"), "{kind}: {found}");
            assert!(
                found.starts_with("before ") && found.ends_with(" after"),
                "{kind}: {found}"
            );
            for part in ["p4", "s&w", "%C3", "é"] {
                assert!(!found.contains(part), "{kind}: {found}");
            }
        }
    }

    #[test]
    fn a_percent_sign_in_the_value_is_found_encoded() {
        for text in ["50%25off!", "50%2525off!", "50%off!", "50%25off%21"] {
            assert_eq!(clean("50%off!", text), "[secret KEY]", "{text}");
        }
    }

    #[test]
    fn base64_is_found_at_every_offset() {
        let key = "sk-live-0123456789";
        for before in ["", "u", "us", "user:"] {
            for after in ["", ":", "::", "more text"] {
                let text = base64(format!("{before}{key}{after}").as_bytes());
                let found = clean(key, &text);
                assert!(found.contains("[secret KEY]"), "{before}|{after}: {found}");
                let url = text.replace('+', "-").replace('/', "_");
                assert!(clean(key, &url).contains("[secret KEY]"));
            }
        }
        let hex: String = key.bytes().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(clean(key, &hex), "[secret KEY]");
        assert_eq!(clean(key, &hex.to_uppercase()), "[secret KEY]");
    }

    #[test]
    fn a_value_split_across_fields_is_found() {
        let needle = Needle::new("KEY", "hunter2hunter2");
        let mut reply = json!({"nodes":[
            {"ref":"e1","role":"StaticText","name":"Your key is hunt"},
            {"ref":"e2","role":"InlineTextBox","name":"Your key"},
            {"ref":"e3","role":"StaticText","name":"er2hun"},
            {"ref":"e4","role":"InlineTextBox","name":" is"},
            {"ref":"e5","role":"StaticText","name":"ter2. Copy it"},
        ]});
        scrub(&[&needle], &mut reply);
        let names: Vec<_> = reply["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "Your key is [secret KEY]",
                "Your key",
                "[secret KEY]",
                " is",
                "[secret KEY]. Copy it"
            ]
        );
    }

    #[test]
    fn keys_numbers_and_nested_values_are_cleaned() {
        let needle = Needle::new("PIN", "90417265");
        let mut reply = json!({"90417265":[{"a":90417265,"b":"x90417265y","c":[true,null,12]}]});
        scrub(&[&needle], &mut reply);
        assert_eq!(
            reply,
            json!({"[secret PIN]":[{"a":"[secret PIN]","b":"x[secret PIN]y","c":[true,null,12]}]})
        );
    }

    #[test]
    fn a_cut_off_value_is_found_at_the_end() {
        let key = "ghp_abcdefghijklmnopqrstuvwxyz012345";
        assert_eq!(clean(key, "token ghp_abcdefghijkl"), "token [secret KEY]");
        assert_eq!(clean(key, "token ghp_abcdefghijkl…"), "token [secret KEY]");
        assert_eq!(clean(key, "token ghp_abc"), "token ghp_abc", "too little");
    }

    #[test]
    fn collapsed_white_space_still_matches() {
        assert_eq!(
            clean("line one\n  line two", "x line one line two y"),
            "x [secret KEY] y"
        );
    }

    #[test]
    fn ordinary_text_stays() {
        let text = "100% sure & 3\\4 of p4 %zz &unknown; \\u12 \\";
        assert_eq!(clean(VALUE, text), text);
        assert_eq!(clean("hunter2", ""), "");
        let slashes = "\\".repeat(200);
        assert_eq!(clean(&"\\".repeat(64), "a"), "a");
        assert!(clean(&"\\".repeat(64), &slashes).starts_with("[secret KEY]"));
    }
}
