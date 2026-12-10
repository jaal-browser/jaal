//! The multi-line field: text wraps at the field's width, Shift+Enter
//! starts a new line, and the field grows to `max_lines` rows before it
//! scrolls. The thread page's follow-up box uses it.

use gpui::{
    App, AvailableSpace, Bounds, ContentMask, Context, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, GlobalElementId, LayoutId, PaintQuad, Pixels, Point, SharedString, Size,
    Style, TextAlign, TextRun, TextStyle, Window, WrappedLine, fill, point, prelude::*, px,
    relative, size,
};

use super::{LineDown, LineUp, Newline, TextInput};

/// One line of the text between newlines: where it starts, its wrapped
/// layout, and its top edge before scrolling.
pub(super) struct Row {
    start: usize,
    line: WrappedLine,
    top: Pixels,
}

fn shape(
    text: SharedString,
    run: TextRun,
    font_size: Pixels,
    line_height: Pixels,
    width: Pixels,
    window: &Window,
) -> Vec<Row> {
    let runs = [TextRun {
        len: text.len(),
        ..run
    }];
    let lines = window
        .text_system()
        .shape_text(text, font_size, &runs, Some(width), None)
        .unwrap_or_default();
    let mut rows = Vec::with_capacity(lines.len());
    let (mut start, mut top) = (0, px(0.));
    for line in lines {
        let height = line.size(line_height).height;
        let len = line.len();
        rows.push(Row { start, line, top });
        start += len + 1;
        top += height;
    }
    rows
}

fn height(rows: &[Row], line_height: Pixels) -> Pixels {
    rows.last().map_or(line_height, |row| {
        row.top + row.line.size(line_height).height
    })
}

/// Where the caret at byte `index` sits, from the field's top left before
/// scrolling.
pub(super) fn position(rows: &[Row], index: usize, line_height: Pixels) -> Point<Pixels> {
    rows.iter()
        .rev()
        .find(|row| row.start <= index)
        .and_then(|row| {
            let at = row
                .line
                .position_for_index(index - row.start, line_height)?;
            Some(point(at.x, at.y + row.top))
        })
        .unwrap_or_default()
}

/// The byte closest to `at`, from the field's top left before scrolling.
pub(super) fn index_at(rows: &[Row], at: Point<Pixels>, line_height: Pixels) -> usize {
    let Some(row) = rows
        .iter()
        .rev()
        .find(|row| row.top <= at.y)
        .or(rows.first())
    else {
        return 0;
    };
    let local = point(at.x, (at.y - row.top).max(px(0.)));
    let index = match row.line.closest_index_for_position(local, line_height) {
        Ok(index) | Err(index) => index,
    };
    row.start + index.min(row.line.len())
}

/// The byte one visual row above or below the caret, keeping its x.
pub(super) fn vertical(input: &TextInput, from: usize, down: bool) -> usize {
    let line_height = input.line_height;
    let at = position(&input.rows, from, line_height);
    let y = if down {
        at.y + line_height * 1.5
    } else {
        at.y - line_height * 0.5
    };
    if y < px(0.) {
        return 0;
    }
    if y >= height(&input.rows, line_height) {
        return input.content.len();
    }
    index_at(&input.rows, point(at.x, y), line_height)
}

/// The selection as one box per visual row it covers.
fn selection_boxes(
    rows: &[Row],
    range: &std::ops::Range<usize>,
    width: Pixels,
    line_height: Pixels,
) -> Vec<Bounds<Pixels>> {
    let start = position(rows, range.start, line_height);
    let end = position(rows, range.end, line_height);
    let mut boxes = Vec::new();
    let mut y = start.y;
    while y <= end.y {
        let left = if y == start.y { start.x } else { px(0.) };
        let right = if y == end.y { end.x } else { width };
        boxes.push(Bounds::from_corners(
            point(left, y),
            point(right.max(left + px(4.)), y + line_height),
        ));
        y += line_height;
    }
    boxes
}

pub(super) struct WrappedText {
    pub input: Entity<TextInput>,
}

pub(super) struct Prepaint {
    rows: Vec<Row>,
    scroll_y: Pixels,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
}

impl IntoElement for WrappedText {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl WrappedText {
    /// The rows at `width` in `style`. The caller reads the style: layout
    /// measures after the element's text style is popped.
    fn shaped(
        &self,
        width: Pixels,
        (style, line_height): (&TextStyle, Pixels),
        window: &Window,
        cx: &App,
    ) -> Vec<Row> {
        let input = self.input.read(cx);
        let (text, color) = if input.content.is_empty() {
            (input.placeholder.clone(), input.placeholder_color)
        } else {
            (input.content.clone(), input.text_color)
        };
        let run = TextRun {
            len: 0,
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        shape(text, run, font_size, line_height, width, window)
    }
}

impl Element for WrappedText {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let this = WrappedText {
            input: self.input.clone(),
        };
        // GPUI runs the measure at the root's layout, after this element's
        // text style is popped, so the style is read here.
        let text_style = window.text_style();
        let line_height = window.line_height();
        let layout = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                _ => px(10_000.),
            });
            let rows = this.shaped(width, (&text_style, line_height), window, cx);
            let lines = this.input.read(cx).max_lines.max(1);
            let full = height(&rows, line_height);
            Size {
                width,
                height: full.min(line_height * lines as f32),
            }
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let line_height = window.line_height();
        let rows = self.shaped(
            bounds.size.width,
            (&window.text_style(), line_height),
            window,
            cx,
        );
        let input = self.input.read(cx);
        let range = input.selected_range.clone();
        let caret = position(&rows, input.cursor_offset(), line_height);
        // Keep the caret's row in view, as the one-line field keeps its x.
        let scroll_y = input
            .scroll_y
            .max((caret.y + line_height - bounds.size.height).max(px(0.)))
            .min(caret.y)
            .min((height(&rows, line_height) - bounds.size.height).max(px(0.)));
        let origin = bounds.origin - point(px(0.), scroll_y);
        let (cursor, selection) = if range.is_empty() || input.content.is_empty() {
            let cursor = fill(
                Bounds::new(origin + caret, size(px(1.5), line_height)),
                input.accent,
            );
            (Some(cursor), Vec::new())
        } else {
            let boxes = selection_boxes(&rows, &range, bounds.size.width, line_height);
            let wash = input.accent.opacity(0.25);
            let quads = boxes
                .into_iter()
                .map(|area| fill(Bounds::new(origin + area.origin, area.size), wash))
                .collect();
            (None, quads)
        };
        Prepaint {
            rows,
            scroll_y,
            cursor,
            selection,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let line_height = window.line_height();
        let origin = bounds.origin - point(px(0.), prepaint.scroll_y);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for quad in prepaint.selection.drain(..) {
                window.paint_quad(quad);
            }
            for row in &prepaint.rows {
                let _ = row.line.paint(
                    origin + point(px(0.), row.top),
                    line_height,
                    TextAlign::Left,
                    Some(bounds),
                    window,
                    cx,
                );
            }
            if focus_handle.is_focused(window)
                && let Some(cursor) = prepaint.cursor.take()
            {
                window.paint_quad(cursor);
            }
        });
        let rows = std::mem::take(&mut prepaint.rows);
        let scroll_y = prepaint.scroll_y;
        self.input.update(cx, |input, _| {
            // An empty field draws its placeholder, but the caret and mouse
            // must never land inside text that isn't there.
            input.rows = if input.content.is_empty() {
                Vec::new()
            } else {
                rows
            };
            input.line_height = line_height;
            input.last_bounds = Some(bounds);
            input.scroll_y = scroll_y;
        });
    }
}

impl TextInput {
    /// Wraps at the field's width, and Shift+Enter adds a line. The field
    /// grows to `max_lines` rows, then scrolls.
    pub fn multiline(mut self, max_lines: usize) -> Self {
        self.max_lines = max_lines.max(2);
        self
    }

    pub(super) fn is_multiline(&self) -> bool {
        self.max_lines > 1
    }

    pub(super) fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, "\n", window, cx);
    }

    pub(super) fn line_up(&mut self, _: &LineUp, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(vertical(self, self.cursor_offset(), false), cx);
    }

    pub(super) fn line_down(&mut self, _: &LineDown, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(vertical(self, self.cursor_offset(), true), cx);
    }
}
