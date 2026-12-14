//! The thread page's prompt: a field of several lines that wraps, where
//! a tab, a page or a file given with `@` sits in the text as one chip.
//! A chip is a run of the field's text (padding, then its title) that the
//! caret never enters and that one Backspace takes away whole; its rounded
//! fill and favicon are painted under and over that run.

mod draft;
mod element;

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, Hsla, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, SharedString, UTF16Selection, Window, actions, div, prelude::*,
};

use crate::text_input::{
    Backspace, Cancel, Copy, Cut, Delete, End, Home, Left, Paste, Right, SelectAll, SelectLeft,
    SelectRight, Submit,
};
use draft::Draft;
pub(crate) use draft::{Attachment, Source};
pub(crate) use draft::{page_label, page_tip};
use element::{Layout, PromptElement};

actions!(prompt_input, [Newline, Up, Down, SelectUp, SelectDown]);

const CONTEXT: &str = "PromptInput";

#[cfg_attr(
    not(any(target_os = "windows", feature = "mock")),
    expect(
        dead_code,
        reason = "keys bind only where the browser runs: Windows and the mock"
    )
)]
pub fn bind_keys(cx: &mut App) {
    let context = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new("secondary-a", SelectAll, context),
        KeyBinding::new("secondary-v", Paste, context),
        KeyBinding::new("secondary-c", Copy, context),
        KeyBinding::new("secondary-x", Cut, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
        KeyBinding::new("enter", Submit, context),
        // The command bar's Ctrl+Enter opens a thread with its words here;
        // pressing it again sends them.
        KeyBinding::new("secondary-enter", Submit, context),
        KeyBinding::new("shift-enter", Newline, context),
        KeyBinding::new("escape", Cancel, context),
    ]);
}

pub(crate) enum PromptEvent {
    /// Enter or Ctrl+Enter.
    Submit,
    Cancel,
    /// Typed, pasted or deleted text.
    Changed,
}

pub(crate) struct Colors {
    pub ink: Hsla,
    pub placeholder: Hsla,
    pub accent: Hsla,
    pub chip: Hsla,
}

pub(crate) struct PromptInput {
    focus_handle: FocusHandle,
    draft: Draft,
    placeholder: SharedString,
    colors: Colors,
    is_selecting: bool,
    layout: Option<Layout>,
    /// A list above or below the field is open: the arrows go to it.
    pub menu_open: bool,
}

impl EventEmitter<PromptEvent> for PromptInput {}

impl PromptInput {
    pub fn new(
        placeholder: impl Into<SharedString>,
        colors: Colors,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            draft: Draft::default(),
            placeholder: placeholder.into(),
            colors,
            is_selecting: false,
            layout: None,
            menu_open: false,
        }
    }

    pub fn set_colors(&mut self, colors: Colors, cx: &mut Context<Self>) {
        self.colors = colors;
        cx.notify();
    }

    pub fn set_placeholder(&mut self, placeholder: SharedString, cx: &mut Context<Self>) {
        if self.placeholder != placeholder {
            self.placeholder = placeholder;
            cx.notify();
        }
    }

    /// What the model reads: the words, with each chip as its title.
    pub fn plain_text(&self) -> String {
        self.draft.plain(0..self.draft.content.len())
    }

    pub fn attachments(&self) -> impl Iterator<Item = &Attachment> {
        self.draft.chips.iter().map(|chip| &chip.attachment)
    }

    /// Nothing to send: no words, though chips may wait for them.
    pub fn is_empty(&self) -> bool {
        !self.draft.has_words()
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.draft.set_text(text);
        cx.emit(PromptEvent::Changed);
        cx.notify();
    }

    /// The text from the `@` to the caret while an `@word` is being typed:
    /// what the `@` list filters by.
    pub fn mention_query(&self) -> Option<String> {
        self.draft.mention_query().map(str::to_owned)
    }

    /// Puts `attachment` at the caret as a chip, in place of the `@word`
    /// being typed.
    pub fn insert_chip(&mut self, attachment: Attachment, cx: &mut Context<Self>) {
        self.draft.insert_chip(attachment);
        cx.emit(PromptEvent::Changed);
        cx.notify();
    }

    /// Types `@` at the caret, as the `@` button and "Add tabs" do.
    pub fn start_mention(&mut self, cx: &mut Context<Self>) {
        if self.draft.mention_query().is_none() {
            let caret = self.draft.cursor();
            let space = caret > 0 && !self.draft.content[..caret].ends_with(char::is_whitespace);
            self.edit(caret..caret, if space { " @" } else { "@" }, cx);
        }
    }

    /// Takes away the `@word` being typed, as Esc does in the list.
    pub fn drop_mention_query(&mut self, cx: &mut Context<Self>) {
        self.draft.drop_mention_query();
        cx.emit(PromptEvent::Changed);
        cx.notify();
    }

    fn edit(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        self.draft.replace(range, text);
        cx.emit(PromptEvent::Changed);
        cx.notify();
    }

    fn move_to(&mut self, offset: usize, forward: bool, cx: &mut Context<Self>) {
        self.draft.move_to(offset, forward);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, forward: bool, cx: &mut Context<Self>) {
        self.draft.select_to(offset, forward);
        cx.notify();
    }

    /// The offset a line above or below the caret, or None past the first
    /// or last line.
    fn vertical(&self, down: bool) -> Option<usize> {
        let layout = self.layout.as_ref()?;
        let at = layout.position(self.draft.cursor())?;
        let line = layout.line_height;
        let y = if down {
            at.y + line * 1.5
        } else {
            at.y - line * 0.5
        };
        (y >= Pixels::ZERO && y < layout.height()).then(|| layout.index_for(gpui::point(at.x, y)))
    }
}

impl PromptInput {
    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let draft = &self.draft;
        let to = if draft.selected_range.is_empty() {
            draft.previous_boundary(draft.cursor())
        } else {
            draft.selected_range.start
        };
        self.move_to(to, false, cx);
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        let draft = &self.draft;
        let to = if draft.selected_range.is_empty() {
            draft.next_boundary(draft.selected_range.end)
        } else {
            draft.selected_range.end
        };
        self.move_to(to, true, cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        match self.vertical(false).filter(|_| !self.menu_open) {
            Some(offset) => self.move_to(offset, false, cx),
            None => cx.propagate(),
        }
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        match self.vertical(true).filter(|_| !self.menu_open) {
            Some(offset) => self.move_to(offset, true, cx),
            None => cx.propagate(),
        }
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        let offset = self.vertical(false).unwrap_or(0);
        self.select_to(offset, false, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        let offset = self.vertical(true).unwrap_or(self.draft.content.len());
        self.select_to(offset, true, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        let to = self.draft.previous_boundary(self.draft.cursor());
        self.select_to(to, false, cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        let to = self.draft.next_boundary(self.draft.cursor());
        self.select_to(to, true, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.draft.selected_range = 0..self.draft.content.len();
        self.draft.selection_reversed = false;
        cx.notify();
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.draft.line_edge(false), false, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.draft.line_edge(true), true, cx);
    }

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(self.draft.backspace_range(), "", cx);
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(self.draft.delete_range(), "", cx);
    }

    fn newline(&mut self, _: &Newline, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(self.draft.selected_range.clone(), "\n", cx);
    }

    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PromptEvent::Submit);
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PromptEvent::Cancel);
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.edit(
                self.draft.selected_range.clone(),
                &text.replace("\r\n", "\n"),
                cx,
            );
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.draft.selected_range.is_empty() {
            let text = self.draft.plain(self.draft.selected_range.clone());
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if !self.draft.selected_range.is_empty() {
            let range = self.draft.selected_range.clone();
            cx.write_to_clipboard(ClipboardItem::new_string(self.draft.plain(range.clone())));
            self.edit(range, "", cx);
        }
    }

    fn index_for_mouse(&self, position: Point<Pixels>) -> usize {
        self.layout
            .as_ref()
            .map_or(self.draft.content.len(), |layout| {
                layout.index_for_window(position)
            })
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.is_selecting = true;
        let index = self.index_for_mouse(event.position);
        if event.modifiers.shift {
            self.select_to(index, true, cx);
        } else {
            self.move_to(index, true, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse(event.position), true, cx);
        }
    }

    fn to_utf16(&self, offset: usize) -> usize {
        let content = &self.draft.content;
        content[..offset.min(content.len())]
            .chars()
            .map(char::len_utf16)
            .sum()
    }

    fn offset_of_utf16(&self, offset: usize) -> usize {
        let mut units = 0;
        for (index, ch) in self.draft.content.char_indices() {
            if units >= offset {
                return index;
            }
            units += ch.len_utf16();
        }
        self.draft.content.len()
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_of_utf16(range.start)..self.offset_of_utf16(range.end)
    }

    fn input_range(&self, range_utf16: Option<&Range<usize>>) -> Range<usize> {
        range_utf16
            .map(|range| self.range_from_utf16(range))
            .or(self.draft.marked_range.clone())
            .unwrap_or(self.draft.selected_range.clone())
    }
}

impl EntityInputHandler for PromptInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.to_utf16(range.start)..self.to_utf16(range.end));
        Some(self.draft.content[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let range = &self.draft.selected_range;
        Some(UTF16Selection {
            range: self.to_utf16(range.start)..self.to_utf16(range.end),
            reversed: self.draft.selection_reversed,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.draft
            .marked_range
            .as_ref()
            .map(|range| self.to_utf16(range.start)..self.to_utf16(range.end))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.draft.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.input_range(range_utf16.as_ref());
        self.edit(range, text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        selected_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.input_range(range_utf16.as_ref());
        let start = range.start.min(self.draft.content.len());
        self.edit(range, text, cx);
        self.draft.marked_range = (!text.is_empty()).then(|| start..start + text.len());
        if let Some(selected) = selected_utf16 {
            let local = |units: usize| {
                text.char_indices()
                    .scan(0, |seen, (index, ch)| {
                        let here = *seen;
                        *seen += ch.len_utf16();
                        Some((here, index))
                    })
                    .find(|(seen, _)| *seen >= units)
                    .map_or(text.len(), |(_, index)| index)
            };
            self.draft.selected_range = start + local(selected.start)..start + local(selected.end);
        }
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        self.layout.as_ref()?.window_bounds(range)
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let index = self.layout.as_ref()?.index_for_window(point);
        Some(self.to_utf16(index))
    }
}

impl Render for PromptInput {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::cancel))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(PromptElement::new(cx.entity()))
    }
}

impl Focusable for PromptInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod tests;
