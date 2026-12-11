//! An agent's reply, drawn from its Markdown. It redraws as text streams
//! in; markdown.rs reads any prefix of a reply.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, ClipboardItem, FontStyle, HighlightStyle, InteractiveText, SharedString,
    StyledText, UnderlineStyle, Window, div, prelude::*, px,
};

use crate::markdown::{Block, Item, Span};
use crate::theme::{MONO, Theme, TypeScale, radius, space, text};
use crate::ui::Button;

pub(super) type OnLink = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Spans as one string, with a style per range and each link's range.
struct Line {
    text: String,
    styles: Vec<(Range<usize>, HighlightStyle)>,
    links: Vec<(Range<usize>, String)>,
}

fn styled(spans: &[Span], theme: &Theme) -> Line {
    let mut out = String::new();
    let mut styles = Vec::new();
    let mut links = Vec::new();
    for span in spans {
        let start = out.len();
        let style = match span {
            Span::Text(words) => {
                out.push_str(words);
                None
            }
            Span::Strong(words) => {
                out.push_str(words);
                Some(HighlightStyle {
                    font_weight: Some(text::STRONG),
                    ..HighlightStyle::default()
                })
            }
            Span::Emphasis(words) => {
                out.push_str(words);
                Some(HighlightStyle {
                    font_style: Some(FontStyle::Italic),
                    ..HighlightStyle::default()
                })
            }
            // GPUI's highlights can't change the font inside a line, so
            // inline code reads by its tone; blocks use the mono font.
            Span::Code(words) => {
                out.push_str(words);
                Some(HighlightStyle {
                    background_color: Some(theme.fill.into()),
                    color: Some(theme.ink.into()),
                    ..HighlightStyle::default()
                })
            }
            // Links read as underlined words, not accent text (jaal-design).
            Span::Link { text: words, url } => {
                out.push_str(words);
                links.push((start..out.len(), url.clone()));
                Some(HighlightStyle {
                    underline: Some(UnderlineStyle {
                        thickness: px(1.),
                        color: Some(theme.ink_3.into()),
                        wavy: false,
                    }),
                    ..HighlightStyle::default()
                })
            }
        };
        if let Some(style) = style
            && start < out.len()
        {
            styles.push((start..out.len(), style));
        }
    }
    Line {
        text: out,
        styles,
        links,
    }
}

fn line(id: SharedString, spans: &[Span], theme: &Theme, on_link: &OnLink) -> AnyElement {
    let Line {
        text: words,
        styles,
        links,
    } = styled(spans, theme);
    let text = StyledText::new(words).with_highlights(styles);
    if links.is_empty() {
        return text.into_any_element();
    }
    let (ranges, urls): (Vec<_>, Vec<_>) = links.into_iter().unzip();
    let on_link = on_link.clone();
    InteractiveText::new(id, text)
        .on_click(ranges, move |index, window, cx| {
            on_link(&urls[index], window, cx)
        })
        .into_any_element()
}

fn list(id: &str, items: &[Item], theme: &Theme, on_link: &OnLink) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .children(items.iter().enumerate().map(|(index, item)| {
            let marker = if item.marker.is_empty() {
                "\u{2022}".to_owned()
            } else {
                item.marker.clone()
            };
            div()
                .flex()
                .pl(px(space::S4 * f32::from(item.depth)))
                .child(
                    div()
                        .w(px(space::S6))
                        .flex_none()
                        .text_color(theme.ink_3)
                        .child(marker),
                )
                .child(div().flex_1().min_w_0().child(line(
                    format!("{id}-{index}").into(),
                    &item.spans,
                    theme,
                    on_link,
                )))
        }))
        .into_any_element()
}

/// A fenced block in the mono font, with Copy once its closing fence is in.
fn code(id: &str, language: &str, source: &str, open: bool, theme: &Theme) -> AnyElement {
    let copied: SharedString = source.to_owned().into();
    div()
        .flex()
        .flex_col()
        .rounded(px(radius::MEDIUM))
        .bg(theme.surface_2)
        .child(
            div()
                .h(px(space::S8))
                .pl(px(space::S3))
                .pr(px(space::S1))
                .flex()
                .items_center()
                .justify_between()
                .caption()
                .text_color(theme.ink_3)
                .child(
                    (if language.is_empty() {
                        "Code"
                    } else {
                        language
                    })
                    .to_owned(),
                )
                .when(!open, |header| {
                    header.child(
                        Button::ghost(SharedString::from(format!("{id}-copy")), "Copy", theme)
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()))
                            }),
                    )
                }),
        )
        .child(
            // Long lines scroll sideways instead of wrapping, so the code
            // keeps its shape.
            div()
                .id(SharedString::from(format!("{id}-lines")))
                .overflow_x_scroll()
                .px(px(space::S3))
                .pb(px(space::S3))
                .font_family(MONO)
                .caption()
                .text_color(theme.ink)
                .children(source.lines().map(|text| {
                    div()
                        .whitespace_nowrap()
                        .min_h(px(16.))
                        .child(text.to_owned())
                })),
        )
        .into_any_element()
}

fn table(
    id: &str,
    head: &[Vec<Span>],
    rows: &[Vec<Vec<Span>>],
    theme: &Theme,
    on_link: &OnLink,
) -> AnyElement {
    let columns = head.len().max(1);
    let row = |key: String, cells: &[Vec<Span>], header: bool| {
        div()
            .flex()
            .gap(px(space::S3))
            .py(px(space::S2))
            .border_b_1()
            .border_color(theme.line)
            .when(header, |row| row.caption().strong().text_color(theme.ink_2))
            .children((0..columns).map(|column| {
                let spans = cells.get(column).map(Vec::as_slice).unwrap_or_default();
                div().flex_1().min_w_0().child(line(
                    format!("{key}-{column}").into(),
                    spans,
                    theme,
                    on_link,
                ))
            }))
    };
    div()
        .flex()
        .flex_col()
        .child(row(format!("{id}-head"), head, true))
        .children(
            rows.iter()
                .enumerate()
                .map(|(index, cells)| row(format!("{id}-{index}"), cells, false)),
        )
        .into_any_element()
}

/// The reply's blocks, top to bottom, with a paragraph's spacing between.
pub(super) fn render(id: &str, blocks: &[Block], theme: &Theme, on_link: &OnLink) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(space::S3))
        .body()
        .text_color(theme.ink)
        .children(blocks.iter().enumerate().map(|(index, block)| {
            let id = format!("{id}-{index}");
            match block {
                Block::Paragraph(spans) => line(id.into(), spans, theme, on_link),
                Block::Heading(level, spans) => div()
                    .pt(px(space::S2))
                    .map(|heading| {
                        if *level <= 2 {
                            heading.title()
                        } else {
                            heading.strong()
                        }
                    })
                    .child(line(id.into(), spans, theme, on_link))
                    .into_any_element(),
                Block::List(items) => list(&id, items, theme, on_link),
                Block::Quote(spans) => div()
                    .pl(px(space::S3))
                    .border_l_2()
                    .border_color(theme.line_strong)
                    .text_color(theme.ink_2)
                    .child(line(id.into(), spans, theme, on_link))
                    .into_any_element(),
                Block::Code {
                    language,
                    text,
                    open,
                } => code(&id, language, text, *open, theme),
                Block::Table { head, rows } => table(&id, head, rows, theme, on_link),
                Block::Rule => div().h(px(1.)).bg(theme.line).into_any_element(),
            }
        }))
        .into_any_element()
}
