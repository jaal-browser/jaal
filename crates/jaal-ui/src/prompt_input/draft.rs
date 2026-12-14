//! The prompt's text and its chips, without any drawing: what an edit
//! does to them, where the caret may go, and what is sent.

use std::{ops::Range, sync::Arc};

use gpui::RenderImage;
use unicode_segmentation::UnicodeSegmentation;

/// Room before a chip's title for its favicon, and after it. Spaces of a
/// known width keep the chip in the text's own layout, so it wraps and
/// moves with the words around it.
const CHIP_LEAD: &str = "\u{2003}\u{2002}";
const CHIP_TAIL: &str = "\u{2009}";
/// A chip's title stops here so one long page title can't take the line.
const CHIP_TITLE_CHARS: usize = 36;

/// What a chip gives the thread when the prompt is sent.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Source {
    /// An open tab: its page is read when the prompt is sent.
    Tab(jaal_engine::Tab),
    /// A page from the Library, by its address and title alone.
    Page,
    /// A text file's contents, read when it was added.
    File { text: String },
}

#[derive(Clone)]
pub(crate) struct Attachment {
    pub source: Source,
    pub url: String,
    pub title: String,
    pub icon: Option<Arc<RenderImage>>,
}

/// Chromium supplies an address in place of the title on untitled pages.
pub(crate) fn page_label<'a>(title: &'a str, url: &str) -> &'a str {
    let title = title.trim();
    let Ok(parsed) = url::Url::parse(url) else {
        return title;
    };
    let origin = parsed.origin().ascii_serialization();
    fn bare(s: &str) -> &str {
        s.trim_end_matches('/')
            .trim_start_matches("https://")
            .trim_start_matches("http://")
    }
    if !title.is_empty() && bare(title) != bare(url) && bare(title) != bare(&origin) {
        return title;
    }
    match parsed.host() {
        Some(url::Host::Domain("localhost")) => "Local page",
        Some(url::Host::Ipv4(ip)) if ip.is_loopback() => "Local page",
        Some(url::Host::Ipv6(ip)) if ip.is_loopback() => "Local page",
        _ if !title.is_empty() && bare(title) == bare(&origin) => title,
        _ => "Untitled page",
    }
}

pub(crate) fn page_tip(title: &str, url: &str) -> String {
    let name = page_label(title, url).chars().take(50).collect::<String>();
    match url::Url::parse(url) {
        Ok(page) if page.has_host() => format!("{name} · {}", page.origin().ascii_serialization()),
        _ => name,
    }
}

impl Attachment {
    // Keep the words we send consistent with the draft. The attachment still
    // carries its original URL and title separately.
    fn label(&self) -> &str {
        match &self.source {
            Source::File { .. } => &self.title,
            _ => page_label(&self.title, &self.url),
        }
    }
}

#[derive(Clone)]
pub(super) struct Chip {
    pub range: Range<usize>,
    pub attachment: Attachment,
}

#[derive(Default)]
pub(super) struct Draft {
    pub content: String,
    pub chips: Vec<Chip>,
    pub selected_range: Range<usize>,
    pub selection_reversed: bool,
    pub marked_range: Option<Range<usize>>,
}

impl Draft {
    /// The words, with each chip as its title.
    pub fn plain(&self, range: Range<usize>) -> String {
        let mut text = String::new();
        let mut at = range.start;
        for chip in &self.chips {
            if chip.range.end <= range.start || chip.range.start >= range.end {
                continue;
            }
            text.push_str(&self.content[at..chip.range.start.max(at)]);
            text.push_str(chip.attachment.label());
            at = chip.range.end.min(range.end);
        }
        text.push_str(&self.content[at.min(range.end)..range.end]);
        text
    }

    /// Whether anything but chips was typed: a prompt needs words of its
    /// own, or the model gets only the chips' titles as the question.
    pub fn has_words(&self) -> bool {
        let mut at = 0;
        for chip in &self.chips {
            if !self.content[at..chip.range.start.max(at)].trim().is_empty() {
                return true;
            }
            at = at.max(chip.range.end);
        }
        !self.content[at..].trim().is_empty()
    }

    pub fn set_text(&mut self, text: &str) {
        *self = Self {
            content: text.to_owned(),
            selected_range: text.len()..text.len(),
            ..Self::default()
        };
    }

    pub fn cursor(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    /// The `@word` from its start to the caret, while it is being typed.
    pub fn mention_query(&self) -> Option<&str> {
        let caret = self.cursor();
        let after_chip = self.chips.iter().any(|chip| chip.range.end == caret);
        if !self.selected_range.is_empty() || after_chip {
            return None;
        }
        crate::composer::mention_query(&self.content[..caret])
    }

    /// Puts `attachment` at the caret as a chip, in place of the `@word`
    /// being typed, with a space after it.
    pub fn insert_chip(&mut self, attachment: Attachment) {
        let caret = self.cursor();
        let start = self
            .mention_query()
            .map_or(caret, |query| caret - query.len() - 1);
        let title: String = attachment.label().chars().take(CHIP_TITLE_CHARS).collect();
        let shown = format!("{CHIP_LEAD}{title}{CHIP_TAIL}");
        let needs_space = start > 0 && !self.content[..start].ends_with(char::is_whitespace);
        let text = format!("{}{shown} ", if needs_space { " " } else { "" });
        self.replace(start..caret, &text);
        let chip_start = start + usize::from(needs_space);
        let chip = Chip {
            range: chip_start..chip_start + shown.len(),
            attachment,
        };
        let at = self
            .chips
            .partition_point(|other| other.range.start < chip.range.start);
        self.chips.insert(at, chip);
    }

    pub fn drop_mention_query(&mut self) {
        if let Some(query) = self.mention_query() {
            let caret = self.cursor();
            let start = caret - query.len() - 1;
            self.replace(start..caret, "");
        }
    }

    /// `index` moved out of a chip, to the end nearer `forward`.
    pub fn outside_chip(&self, index: usize, forward: bool) -> usize {
        let index = index.min(self.content.len());
        match self
            .chips
            .iter()
            .find(|chip| chip.range.start < index && index < chip.range.end)
        {
            Some(chip) if forward => chip.range.end,
            Some(chip) => chip.range.start,
            None => index,
        }
    }

    /// Replaces `range`, widened to whole chips, with `text`, moves the
    /// chips after it, and puts the caret after the new text.
    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        let len = self.content.len();
        let mut range = range.start.min(len)..range.end.min(len);
        for chip in &self.chips {
            if chip.range.start < range.end && range.start < chip.range.end {
                range.start = range.start.min(chip.range.start);
                range.end = range.end.max(chip.range.end);
            }
        }
        self.chips
            .retain(|chip| chip.range.end <= range.start || chip.range.start >= range.end);
        for chip in &mut self.chips {
            if chip.range.start >= range.end {
                chip.range.start = chip.range.start - range.len() + text.len();
                chip.range.end = chip.range.end - range.len() + text.len();
            }
        }
        self.content.replace_range(range.clone(), text);
        let caret = range.start + text.len();
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
    }

    pub fn move_to(&mut self, offset: usize, forward: bool) {
        let offset = self.outside_chip(offset, forward);
        self.selected_range = offset..offset;
        self.selection_reversed = false;
    }

    pub fn select_to(&mut self, offset: usize, forward: bool) {
        let offset = self.outside_chip(offset, forward);
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
    }

    pub fn previous_boundary(&self, offset: usize) -> usize {
        if let Some(chip) = self.chips.iter().find(|chip| chip.range.end == offset) {
            return chip.range.start;
        }
        let at = self
            .content
            .grapheme_indices(true)
            .rev()
            .find_map(|(index, _)| (index < offset).then_some(index))
            .unwrap_or(0);
        self.outside_chip(at, false)
    }

    pub fn next_boundary(&self, offset: usize) -> usize {
        if let Some(chip) = self.chips.iter().find(|chip| chip.range.start == offset) {
            return chip.range.end;
        }
        let at = self
            .content
            .grapheme_indices(true)
            .find_map(|(index, _)| (index > offset).then_some(index))
            .unwrap_or(self.content.len());
        self.outside_chip(at, true)
    }

    /// The start or end of the caret's line.
    pub fn line_edge(&self, forward: bool) -> usize {
        let caret = self.cursor();
        if forward {
            self.content[caret..]
                .find('\n')
                .map_or(self.content.len(), |at| caret + at)
        } else {
            self.content[..caret].rfind('\n').map_or(0, |at| at + 1)
        }
    }

    /// What Backspace takes: the selection, or the grapheme or chip before
    /// the caret.
    pub fn backspace_range(&self) -> Range<usize> {
        if self.selected_range.is_empty() {
            self.previous_boundary(self.cursor())..self.cursor()
        } else {
            self.selected_range.clone()
        }
    }

    pub fn delete_range(&self) -> Range<usize> {
        if self.selected_range.is_empty() {
            self.cursor()..self.next_boundary(self.cursor())
        } else {
            self.selected_range.clone()
        }
    }
}
