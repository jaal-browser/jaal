//! The Markdown an agent writes, read into blocks the thread page draws.
//!
//! Only what replies use: paragraphs, headings, lists (one level of
//! nesting), quotes, fenced code, tables, rules, and inline strong,
//! emphasis, code and links. The reply streams in, so any prefix must
//! parse: an open fence is code to the end, an open `**` is plain text.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Span {
    Text(String),
    Strong(String),
    Emphasis(String),
    Code(String),
    Link { text: String, url: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// 0 at the margin, 1 for a nested item.
    pub depth: u8,
    /// "1." for an ordered item, empty for a bullet.
    pub marker: String,
    pub spans: Vec<Span>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Paragraph(Vec<Span>),
    Heading(u8, Vec<Span>),
    List(Vec<Item>),
    Quote(Vec<Span>),
    Code {
        language: String,
        text: String,
        /// The closing fence hasn't arrived yet.
        open: bool,
    },
    Table {
        head: Vec<Vec<Span>>,
        rows: Vec<Vec<Vec<Span>>>,
    },
    Rule,
}

pub fn parse(source: &str) -> Vec<Block> {
    let lines: Vec<&str> = source.lines().collect();
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let flush = |paragraph: &mut Vec<&str>, blocks: &mut Vec<Block>| {
        if !paragraph.is_empty() {
            blocks.push(Block::Paragraph(inline(&paragraph.join(" "))));
            paragraph.clear();
        }
    };
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        let trimmed = line.trim_start();
        if let Some(fence) = fence(trimmed) {
            flush(&mut paragraph, &mut blocks);
            let language = trimmed[fence.len()..].trim().to_owned();
            let mut text = Vec::new();
            let mut open = true;
            at += 1;
            while at < lines.len() {
                if lines[at].trim_start().starts_with(fence) && lines[at].trim() == fence {
                    open = false;
                    break;
                }
                text.push(lines[at]);
                at += 1;
            }
            blocks.push(Block::Code {
                language,
                text: text.join("\n"),
                open,
            });
            at += 1;
            continue;
        }
        if trimmed.is_empty() {
            flush(&mut paragraph, &mut blocks);
            at += 1;
            continue;
        }
        if let Some(level) = heading(trimmed) {
            flush(&mut paragraph, &mut blocks);
            let text = trimmed[level as usize..]
                .trim()
                .trim_end_matches('#')
                .trim();
            blocks.push(Block::Heading(level, inline(text)));
            at += 1;
            continue;
        }
        if is_rule(trimmed) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Rule);
            at += 1;
            continue;
        }
        if let Some(quote) = trimmed.strip_prefix('>') {
            flush(&mut paragraph, &mut blocks);
            let mut text = vec![quote.trim()];
            at += 1;
            while at < lines.len() {
                match lines[at].trim_start().strip_prefix('>') {
                    Some(more) => text.push(more.trim()),
                    None => break,
                }
                at += 1;
            }
            blocks.push(Block::Quote(inline(&text.join(" "))));
            continue;
        }
        if item(line).is_some() {
            flush(&mut paragraph, &mut blocks);
            let mut items: Vec<Item> = Vec::new();
            while at < lines.len() {
                if let Some(next) = item(lines[at]) {
                    items.push(next);
                } else if !lines[at].trim().is_empty()
                    && lines[at].starts_with([' ', '\t'])
                    && let Some(last) = items.last_mut()
                {
                    // A wrapped line of the item above.
                    last.spans.push(Span::Text(" ".into()));
                    last.spans.extend(inline(lines[at].trim()));
                } else {
                    break;
                }
                at += 1;
            }
            blocks.push(Block::List(items));
            continue;
        }
        if trimmed.starts_with('|')
            && let Some(divider) = lines.get(at + 1)
            && is_divider(divider)
        {
            flush(&mut paragraph, &mut blocks);
            let head = cells(trimmed);
            let mut rows = Vec::new();
            at += 2;
            while at < lines.len() && lines[at].trim_start().starts_with('|') {
                rows.push(cells(lines[at].trim()));
                at += 1;
            }
            blocks.push(Block::Table { head, rows });
            continue;
        }
        paragraph.push(trimmed.trim_end());
        at += 1;
    }
    flush(&mut paragraph, &mut blocks);
    blocks
}

fn fence(line: &str) -> Option<&'static str> {
    ["```", "~~~"]
        .into_iter()
        .find(|fence| line.starts_with(fence))
}

fn heading(line: &str) -> Option<u8> {
    let level = line.bytes().take_while(|&byte| byte == b'#').count();
    ((1..=6).contains(&level) && line[level..].starts_with(' ')).then_some(level as u8)
}

fn is_rule(line: &str) -> bool {
    let line = line.trim_end();
    line.len() >= 3
        && ["-", "*", "_"].iter().any(|mark| {
            line.chars()
                .filter(|c| !c.is_whitespace())
                .all(|c| mark.starts_with(c))
        })
        && line.chars().filter(|c| !c.is_whitespace()).count() >= 3
}

fn item(line: &str) -> Option<Item> {
    let indent = line.len() - line.trim_start().len();
    let depth = u8::from(indent >= 2);
    let rest = line.trim_start();
    if let Some(text) = ["- ", "* ", "+ "]
        .iter()
        .find_map(|bullet| rest.strip_prefix(bullet))
    {
        return Some(Item {
            depth,
            marker: String::new(),
            spans: inline(text.trim()),
        });
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let after = &rest[digits..];
    if (1..=3).contains(&digits)
        && let Some(text) = after
            .strip_prefix(". ")
            .or_else(|| after.strip_prefix(") "))
    {
        return Some(Item {
            depth,
            marker: format!("{}.", &rest[..digits]),
            spans: inline(text.trim()),
        });
    }
    None
}

fn is_divider(line: &str) -> bool {
    let line = line.trim();
    line.starts_with('|')
        && line.contains('-')
        && line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

fn cells(line: &str) -> Vec<Vec<Span>> {
    let line = line.trim().trim_start_matches('|').trim_end_matches('|');
    line.split('|').map(|cell| inline(cell.trim())).collect()
}

/// Inline marks in one line of text. A mark without its closing half is
/// plain text, so a reply cut mid-word still reads.
pub fn inline(text: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    let push = |spans: &mut Vec<Span>, plain: &mut String, span: Span| {
        if !plain.is_empty() {
            spans.push(Span::Text(std::mem::take(plain)));
        }
        spans.push(span);
    };
    while let Some(c) = rest.chars().next() {
        if c == '`'
            && let Some(end) = rest[1..].find('`')
        {
            push(
                &mut spans,
                &mut plain,
                Span::Code(rest[1..1 + end].to_owned()),
            );
            rest = &rest[end + 2..];
            continue;
        }
        if let Some(mark) = ["**", "__"].into_iter().find(|mark| rest.starts_with(mark))
            && let Some(end) = rest[2..].find(mark)
            && end > 0
        {
            push(
                &mut spans,
                &mut plain,
                Span::Strong(rest[2..2 + end].to_owned()),
            );
            rest = &rest[end + 4..];
            continue;
        }
        if (c == '*' || c == '_')
            && rest[1..].starts_with(|next: char| !next.is_whitespace())
            // snake_case words keep their underscores.
            && (c == '*' || !plain.ends_with(char::is_alphanumeric))
            && let Some(end) = rest[1..].find(c)
            && end > 0
        {
            push(
                &mut spans,
                &mut plain,
                Span::Emphasis(rest[1..1 + end].to_owned()),
            );
            rest = &rest[end + 2..];
            continue;
        }
        if c == '['
            && let Some(close) = rest.find("](")
            && !rest[1..close].contains(['[', ']'])
            && let Some(end) = rest[close + 2..].find(')')
        {
            let url = &rest[close + 2..close + 2 + end];
            if url.starts_with("http://") || url.starts_with("https://") {
                push(
                    &mut spans,
                    &mut plain,
                    Span::Link {
                        text: rest[1..close].to_owned(),
                        url: url.to_owned(),
                    },
                );
                rest = &rest[close + 3 + end..];
                continue;
            }
        }
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest
                .find(|c: char| c.is_whitespace() || c == ')' || c == '>')
                .unwrap_or(rest.len());
            // A sentence's full stop isn't part of the address.
            let url = rest[..end].trim_end_matches(['.', ',', ';', ':']);
            push(
                &mut spans,
                &mut plain,
                Span::Link {
                    text: url.to_owned(),
                    url: url.to_owned(),
                },
            );
            rest = &rest[url.len()..];
            continue;
        }
        plain.push(c);
        rest = &rest[c.len_utf8()..];
    }
    if !plain.is_empty() {
        spans.push(Span::Text(plain));
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Span {
        Span::Text(value.into())
    }

    #[test]
    fn a_reply_reads_as_paragraphs_headings_lists_and_code() {
        let reply = "## Why tabs pile up\n\nEach tab is a **promise** to come back,\nand *most* aren't kept.\n\n1. Close what you finished.\n2. Move the rest to `Later`.\n   It waits there.\n- one\n  - nested\n\n```rust\nfn main() {}\n```\n\n> Quoted\n> line\n\n---";
        assert_eq!(
            parse(reply),
            vec![
                Block::Heading(2, vec![text("Why tabs pile up")]),
                Block::Paragraph(vec![
                    text("Each tab is a "),
                    Span::Strong("promise".into()),
                    text(" to come back, and "),
                    Span::Emphasis("most".into()),
                    text(" aren't kept."),
                ]),
                Block::List(vec![
                    Item {
                        depth: 0,
                        marker: "1.".into(),
                        spans: vec![text("Close what you finished.")],
                    },
                    Item {
                        depth: 0,
                        marker: "2.".into(),
                        spans: vec![
                            text("Move the rest to "),
                            Span::Code("Later".into()),
                            text("."),
                            text(" "),
                            text("It waits there."),
                        ],
                    },
                    Item {
                        depth: 0,
                        marker: String::new(),
                        spans: vec![text("one")],
                    },
                    Item {
                        depth: 1,
                        marker: String::new(),
                        spans: vec![text("nested")],
                    },
                ]),
                Block::Code {
                    language: "rust".into(),
                    text: "fn main() {}".into(),
                    open: false,
                },
                Block::Quote(vec![text("Quoted line")]),
                Block::Rule,
            ]
        );
    }

    #[test]
    fn any_prefix_of_a_streaming_reply_parses() {
        // An open fence is code to the end.
        assert_eq!(
            parse("Run this:\n\n```sh\nbun run che"),
            vec![
                Block::Paragraph(vec![text("Run this:")]),
                Block::Code {
                    language: "sh".into(),
                    text: "bun run che".into(),
                    open: true,
                },
            ]
        );
        // An open mark is plain text until it closes.
        assert_eq!(inline("a **bol"), vec![text("a **bol")]);
        assert_eq!(inline("see [the do"), vec![text("see [the do")]);
        // Every prefix of a long reply parses without a panic.
        let reply = "# T\n\n| a | b |\n|---|---|\n| `x` | **y** |\n\n- [link](https://jaal.app/) and https://example.com/a.\n\n```\ncode\n```";
        for end in (0..=reply.len()).filter(|end| reply.is_char_boundary(*end)) {
            parse(&reply[..end]);
        }
    }

    #[test]
    fn links_tables_and_words_with_underscores() {
        assert_eq!(
            inline("Read [the docs](https://docs.rs/gpui) or https://jaal.app/start."),
            vec![
                text("Read "),
                Span::Link {
                    text: "the docs".into(),
                    url: "https://docs.rs/gpui".into(),
                },
                text(" or "),
                Span::Link {
                    text: "https://jaal.app/start".into(),
                    url: "https://jaal.app/start".into(),
                },
                text("."),
            ]
        );
        // Only web links open; anything else stays text.
        assert_eq!(
            inline("[x](javascript:alert(1))"),
            vec![text("[x](javascript:alert(1))")]
        );
        assert_eq!(inline("snake_case_name"), vec![text("snake_case_name")]);
        assert_eq!(
            parse("| Plan | Price |\n| :-- | --: |\n| Pro | $20 |"),
            vec![Block::Table {
                head: vec![vec![text("Plan")], vec![text("Price")]],
                rows: vec![vec![vec![text("Pro")], vec![text("$20")]]],
            }]
        );
    }
}
