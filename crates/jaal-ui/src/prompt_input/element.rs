//! Lays out and paints the prompt: wrapped lines, the chips under their
//! text, the selection and the caret.

use std::ops::Range;

use gpui::{
    App, AvailableSpace, Bounds, ContentMask, Corners, ElementId, ElementInputHandler, Entity,
    Font, GlobalElementId, Hsla, LayoutId, Pixels, Point, SharedString, Size, Style, TextAlign,
    TextRun, UnderlineStyle, Window, WrappedLine, fill, point, prelude::*, px, relative, size,
};

use super::PromptInput;

/// The field grows to this many lines, then scrolls.
const MAX_ROWS: usize = 8;
const CHIP_HEIGHT: f32 = 22.;
const CHIP_RADIUS: f32 = 6.;
const CHIP_ICON: f32 = 14.;
const CHIP_PAD: f32 = 5.;

struct Row {
    paragraph: usize,
    /// Offsets in the whole text.
    range: Range<usize>,
    /// Where the row starts in its paragraph's unwrapped line.
    x0: Pixels,
    top: Pixels,
}

/// The last frame's shape of the text, for the caret, the mouse and the
/// IME.
pub(crate) struct Layout {
    paragraphs: Vec<(usize, WrappedLine)>,
    rows: Vec<Row>,
    pub line_height: Pixels,
    origin: Point<Pixels>,
    scroll_y: Pixels,
}

impl Layout {
    fn shape(
        text: &str,
        font: &Font,
        font_size: Pixels,
        line_height: Pixels,
        width: Pixels,
        window: &Window,
    ) -> Self {
        let mut paragraphs = Vec::new();
        let mut rows = Vec::new();
        let mut start = 0;
        let mut top = Pixels::ZERO;
        for (index, paragraph) in text.split('\n').enumerate() {
            let run = TextRun {
                len: paragraph.len(),
                font: font.clone(),
                color: Hsla::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window
                .text_system()
                .shape_text(
                    SharedString::from(paragraph.to_owned()),
                    font_size,
                    &[run],
                    Some(width),
                    None,
                )
                .ok()
                .and_then(|lines| lines.into_iter().next());
            let Some(line) = shaped else { break };
            let unwrapped = &line.unwrapped_layout;
            let mut row_start = (0, Pixels::ZERO);
            for boundary in line.wrap_boundaries() {
                let glyph = &unwrapped.runs[boundary.run_ix].glyphs[boundary.glyph_ix];
                rows.push(Row {
                    paragraph: index,
                    range: start + row_start.0..start + glyph.index,
                    x0: row_start.1,
                    top,
                });
                top += line_height;
                row_start = (glyph.index, glyph.position.x);
            }
            rows.push(Row {
                paragraph: index,
                range: start + row_start.0..start + paragraph.len(),
                x0: row_start.1,
                top,
            });
            top += line_height;
            paragraphs.push((start, line));
            start += paragraph.len() + 1;
        }
        Self {
            paragraphs,
            rows,
            line_height,
            origin: Point::default(),
            scroll_y: Pixels::ZERO,
        }
    }

    pub fn height(&self) -> Pixels {
        self.line_height * self.rows.len().max(1) as f32
    }

    fn x(&self, row: &Row, index: usize) -> Pixels {
        let (start, line) = &self.paragraphs[row.paragraph];
        line.unwrapped_layout.x_for_index(index - start) - row.x0
    }

    /// The caret's place for `index`, from the text's top left. At a wrap,
    /// the caret goes to the start of the next row.
    pub fn position(&self, index: usize) -> Option<Point<Pixels>> {
        let row = self
            .rows
            .iter()
            .rev()
            .find(|row| row.range.start <= index && index <= row.range.end)?;
        Some(point(self.x(row, index), row.top))
    }

    pub fn index_for(&self, at: Point<Pixels>) -> usize {
        let Some(row) = self
            .rows
            .iter()
            .find(|row| at.y < row.top + self.line_height)
            .or(self.rows.last())
        else {
            return 0;
        };
        let (start, line) = &self.paragraphs[row.paragraph];
        let index = start + line.unwrapped_layout.closest_index_for_x(row.x0 + at.x);
        index.clamp(row.range.start, row.range.end)
    }

    pub fn index_for_window(&self, at: Point<Pixels>) -> usize {
        self.index_for(at - self.origin + point(Pixels::ZERO, self.scroll_y))
    }

    pub fn window_bounds(&self, range: Range<usize>) -> Option<Bounds<Pixels>> {
        let start = self.position(range.start)?;
        let end = self.position(range.end)?;
        let shift = self.origin - point(Pixels::ZERO, self.scroll_y);
        Some(Bounds::from_corners(
            start + shift,
            point(end.x, end.y + self.line_height) + shift,
        ))
    }

    /// One box per row that `range` covers, from the text's top left.
    fn boxes(&self, range: &Range<usize>) -> Vec<Bounds<Pixels>> {
        self.rows
            .iter()
            .filter(|row| row.range.start < range.end && range.start < row.range.end)
            .map(|row| {
                let left = self.x(row, range.start.max(row.range.start));
                let right = self.x(row, range.end.min(row.range.end));
                Bounds::from_corners(
                    point(left, row.top),
                    point(right, row.top + self.line_height),
                )
            })
            .collect()
    }
}

pub(super) struct PromptElement {
    input: Entity<PromptInput>,
}

impl PromptElement {
    pub fn new(input: Entity<PromptInput>) -> Self {
        Self { input }
    }
}

impl IntoElement for PromptElement {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for PromptElement {
    type RequestLayoutState = ();
    type PrepaintState = Option<Layout>;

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
        let style = window.text_style();
        let font = style.font();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let input = self.input.clone();
        let mut layout_style = Style::default();
        layout_style.size.width = relative(1.).into();
        let id = window.request_measured_layout(
            layout_style,
            move |known: Size<Option<Pixels>>, available: Size<AvailableSpace>, window, cx| {
                let width = known.width.unwrap_or(match available.width {
                    AvailableSpace::Definite(width) => width,
                    _ => px(600.),
                });
                let text = shown_text(input.read(cx));
                let rows = Layout::shape(&text, &font, font_size, line_height, width, window)
                    .rows
                    .len()
                    .clamp(1, MAX_ROWS);
                size(width, line_height * rows as f32)
            },
        );
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Layout> {
        let style = window.text_style();
        let input = self.input.read(cx);
        let text = shown_text(input);
        let mut layout = Layout::shape(
            &text,
            &style.font(),
            style.font_size.to_pixels(window.rem_size()),
            window.line_height(),
            bounds.size.width,
            window,
        );
        layout.origin = bounds.origin;
        // Keep the caret's row in view once the field stops growing.
        let previous = input
            .layout
            .as_ref()
            .map_or(Pixels::ZERO, |old| old.scroll_y);
        let caret = layout
            .position(input.draft.cursor())
            .map_or(Pixels::ZERO, |at| at.y);
        let most = (layout.height() - bounds.size.height).max(Pixels::ZERO);
        layout.scroll_y = previous
            .max(caret + layout.line_height - bounds.size.height)
            .min(caret)
            .clamp(Pixels::ZERO, most);
        Some(layout)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        layout: &mut Option<Layout>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(layout) = layout.take() else { return };
        let focus = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let focused = focus.is_focused(window);
        self.input.update(cx, |input, cx| {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                paint_content(&layout, input, focused, window, cx);
            });
            input.layout = Some(layout);
        });
    }
}

/// The placeholder while the field is empty, else the field's text.
fn shown_text(input: &PromptInput) -> String {
    if input.draft.content.is_empty() {
        input.placeholder.to_string()
    } else {
        input.draft.content.clone()
    }
}

fn paint_content(
    layout: &Layout,
    input: &PromptInput,
    focused: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let shift = layout.origin - point(Pixels::ZERO, layout.scroll_y);
    let line_height = layout.line_height;
    let inset = (line_height - px(CHIP_HEIGHT)) / 2.;
    if !input.draft.content.is_empty() {
        for chip in &input.draft.chips {
            for area in layout.boxes(&chip.range) {
                let area = Bounds::from_corners(
                    area.origin + shift + point(Pixels::ZERO, inset),
                    area.bottom_right() + shift - point(Pixels::ZERO, inset),
                );
                window.paint_quad(fill(area, input.colors.chip).corner_radii(px(CHIP_RADIUS)));
            }
        }
        for area in layout.boxes(&input.draft.selected_range) {
            window.paint_quad(fill(
                Bounds::new(area.origin + shift, area.size),
                input.colors.accent.opacity(0.25),
            ));
        }
    }
    let style = window.text_style();
    for (index, (start, line)) in layout.paragraphs.iter().enumerate() {
        let top = layout
            .rows
            .iter()
            .find(|row| row.paragraph == index)
            .map_or(Pixels::ZERO, |row| row.top);
        let color = if input.draft.content.is_empty() {
            input.colors.placeholder
        } else {
            input.colors.ink
        };
        let mut runs = vec![TextRun {
            len: line.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
        if let Some(marked) = input.draft.marked_range.as_ref() {
            runs = marked_runs(&runs[0], *start, marked);
        }
        // Reshaped with colors: the layout pass shaped with none.
        let shaped = window
            .text_system()
            .shape_text(
                line.text.clone(),
                style.font_size.to_pixels(window.rem_size()),
                &runs,
                line.wrap_width,
                None,
            )
            .ok()
            .and_then(|lines| lines.into_iter().next());
        if let Some(shaped) = shaped {
            let _ = shaped.paint(
                point(Pixels::ZERO, top) + shift,
                line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
    }
    paint_icons(layout, input, shift, window, cx);
    if focused && input.draft.selected_range.is_empty() {
        let caret = layout.position(input.draft.cursor()).unwrap_or_default();
        window.paint_quad(fill(
            Bounds::new(caret + shift, size(px(1.5), line_height)),
            input.colors.accent,
        ));
    }
}

fn marked_runs(run: &TextRun, start: usize, marked: &Range<usize>) -> Vec<TextRun> {
    let end = start + run.len;
    let from = marked.start.clamp(start, end) - start;
    let to = marked.end.clamp(start, end) - start;
    [
        TextRun {
            len: from,
            ..run.clone()
        },
        TextRun {
            len: to - from,
            underline: Some(UnderlineStyle {
                color: Some(run.color),
                thickness: px(1.),
                wavy: false,
            }),
            ..run.clone()
        },
        TextRun {
            len: run.len - to,
            ..run.clone()
        },
    ]
    .into_iter()
    .filter(|run| run.len > 0)
    .collect()
}

fn paint_icons(
    layout: &Layout,
    input: &PromptInput,
    shift: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    if input.draft.content.is_empty() {
        return;
    }
    for chip in &input.draft.chips {
        let Some(at) = layout.position(chip.range.start) else {
            continue;
        };
        let icon = Bounds::new(
            at + shift + point(px(CHIP_PAD), (layout.line_height - px(CHIP_ICON)) / 2.),
            size(px(CHIP_ICON), px(CHIP_ICON)),
        );
        match &chip.attachment.icon {
            Some(image) => {
                let _ = window.paint_image(icon, Corners::all(px(3.)), image.clone(), 0, false);
            }
            None => {
                let glyph = match chip.attachment.source {
                    super::Source::File { .. } => crate::icons::FILE,
                    _ => crate::icons::SITE,
                };
                let _ = window.paint_svg(
                    icon,
                    glyph.into(),
                    gpui::TransformationMatrix::unit(),
                    input.colors.placeholder,
                    cx,
                );
            }
        }
    }
}
