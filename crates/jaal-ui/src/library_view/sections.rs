//! The Library's head: the search, and under it the six sections on one
//! row. The open section sits on a raised pill that slides to the next one
//! picked. When the row is too narrow for six names, only the open section
//! keeps its name and the rest show their icons.

use gpui::{
    AnimationExt, AnyElement, AnyView, App, Context, ParentElement, Render, SharedString, Styled,
    TextRun, Window, canvas, div, prelude::*, px,
};

use jaal_engine::DownloadState;

use super::{LibraryView, Section};
use crate::icons;
use crate::motion;
use crate::theme::{FONT, Theme, TypeScale, radius, size, space, text};
use crate::ui::{self, IconButton};

/// The search is the first thing in the Library, a step taller than a
/// control.
const SEARCH: f32 = size::CONTROL + space::S2;
const GAP: f32 = space::S1 / 2.;

impl Section {
    pub(super) fn icon(self) -> &'static str {
        match self {
            Self::History => icons::CLOCK,
            Self::Archive => icons::ARCHIVE,
            Self::Rewind => icons::ACTIVITY,
            Self::Later => icons::MOON,
            Self::Saved => icons::BOOKMARK,
            Self::Downloads => icons::DOWNLOAD,
        }
    }

    /// What the search field says while this section is open: History and
    /// Downloads search themselves, the rest search the tabs kept in
    /// Archive, Later and Saved together.
    pub(super) fn search_prompt(self) -> &'static str {
        match self {
            Self::History => "Search history",
            Self::Downloads => "Search downloads",
            _ => "Search Archive, Later and Saved",
        }
    }
}

/// One section's item on the row, measured: its name's width and its
/// count's, which is 0 without one.
#[derive(Clone, Copy)]
struct Pill {
    section: Section,
    name: f32,
    count: f32,
}

impl Pill {
    /// The icon sits on the Library's left edge like a row's, so the pill
    /// has a row's padding before it and a step more after its text.
    fn width(self, named: bool) -> f32 {
        let name = if named { space::S2 + self.name } else { 0. };
        let count = if self.count > 0. {
            space::S2 + self.count
        } else {
            0.
        };
        space::S2 + size::ICON + name + count + space::S3
    }
}

/// Where each pill goes on a row `available` wide: its left edge and its
/// width. With room, every section shows its name (`true`); without, only
/// `open` does.
fn place(pills: &[Pill], open: Section, available: f32) -> (bool, Vec<(f32, f32)>) {
    let lay = |named: &dyn Fn(Section) -> bool| {
        let mut left = 0.;
        pills
            .iter()
            .map(|pill| {
                let width = pill.width(named(pill.section));
                let placed = (left, width);
                left += width + GAP;
                placed
            })
            .collect::<Vec<_>>()
    };
    let named = lay(&|_| true);
    let fits = named
        .last()
        .is_none_or(|(left, width)| left + width <= available);
    if fits {
        (true, named)
    } else {
        (false, lay(&|section| section == open))
    }
}

fn text_width(window: &Window, label: &str, font_size: f32) -> f32 {
    let run = TextRun {
        len: label.len(),
        font: gpui::font(FONT),
        // Only measured, never drawn.
        color: gpui::Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        SharedString::from(label.to_owned()),
        px(font_size),
        &[run],
        None,
    );
    // Laid out, a line may be a fraction wider than it measures.
    f32::from(line.width).ceil() + 1.
}

/// With JAAL_UI_LOG set, logs where a section's item is, in window pixels,
/// so screens.ts and the checks find it wherever the row put it.
fn trace(name: &'static str) -> Option<impl IntoElement> {
    std::env::var_os("JAAL_UI_LOG")?;
    Some(
        canvas(
            move |bounds, window, _| {
                let center = bounds.center();
                let pixel =
                    |value: gpui::Pixels| (f32::from(value) * window.scale_factor()).round();
                crate::log(&format!(
                    "ui: library section {name} {} {}",
                    pixel(center.x),
                    pixel(center.y)
                ));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
}

impl LibraryView {
    /// The search, as wide as the rows under it, with its icon over theirs.
    pub(super) fn render_search(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let focused = self.query.focus_handle(cx).is_focused(window);
        div()
            .h(px(SEARCH))
            .flex_none()
            // The ring is always drawn, so focusing moves nothing.
            .pl(px(space::S2 - 1.))
            .pr(px(space::S2 - 1.))
            .flex()
            .items_center()
            .gap(px(space::S3))
            .rounded(px(radius::LARGE))
            .bg(theme.fill)
            .border_1()
            .border_color(if focused {
                theme.accent
            } else {
                gpui::transparent_black().into()
            })
            .body()
            .child(ui::icon(icons::SEARCH, theme.ink_3))
            .child(div().flex_1().min_w_0().child(self.query.clone()))
            .when(self.searching(), |field| {
                field.child(
                    IconButton::new("library-search-clear", icons::CLOSE, "Clear", theme).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.clear_search(cx);
                            this.focus_search(window, cx);
                        }),
                    ),
                )
            })
            .into_any_element()
    }

    /// The row of sections, `available` wide.
    pub(super) fn render_sections(
        &mut self,
        available: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pills: Vec<Pill> = Section::ALL
            .into_iter()
            .map(|section| Pill {
                section,
                name: text_width(window, section.label(), text::BODY),
                count: match self.section_count(section) {
                    0 => 0.,
                    n => text_width(window, &n.to_string(), text::CAPTION),
                },
            })
            .collect();
        let (named, places) = place(&pills, self.section, available);
        if std::env::var_os("JAAL_UI_LOG").is_some() {
            // screens.ts reads which sections are on the row; all of them
            // are, at any width, and none in a More menu.
            let names: Vec<_> = Section::ALL.iter().map(|section| section.label()).collect();
            crate::log(&format!("ui: library row {} more ", names.join(",")));
        }
        let theme = self.data.theme.clone();
        let index = |section: Section| {
            Section::ALL
                .iter()
                .position(|each| *each == section)
                .unwrap_or(0)
        };
        let (from, to) = (index(self.section_from), index(self.section));
        // A search across Archive, Later and Saved belongs to no one
        // section, so the pill steps away while it runs.
        let pill = (!self.searching_tasks()).then(|| {
            let ((from_left, from_width), (to_left, to_width)) = (places[from], places[to]);
            div()
                .absolute()
                .top_0()
                .h(px(size::CONTROL))
                .rounded(px(radius::MEDIUM))
                .bg(theme.raised)
                .shadow(theme.raised_shadow.clone())
                .with_animation(
                    ("library-pill", from * Section::ALL.len() + to),
                    motion::REORDER.animation(),
                    move |pill, t| {
                        let t = motion::REORDER.ease(t);
                        pill.left(px(motion::mix(from_left, to_left, t)))
                            .w(px(motion::mix(from_width, to_width, t)))
                    },
                )
        });
        div()
            .relative()
            .h(px(size::CONTROL))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(GAP))
            .children(pill)
            .children(pills.into_iter().zip(places).map(|(pill, (_, width))| {
                self.render_pill(pill, width, named, &theme, cx)
            }))
            .into_any_element()
    }

    fn render_pill(
        &self,
        pill: Pill,
        width: f32,
        named: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let section = pill.section;
        let open = self.section == section && !self.searching_tasks();
        let named = named || self.section == section;
        let count = self.section_count(section);
        let ink = if open { theme.ink } else { theme.ink_2 };
        let hover = theme.fill_hover;
        let tip = Tip::colors(theme);
        // Downloads' icon turns into how far along they are while any runs.
        let mark = match self.downloading() {
            Some(done) if section == Section::Downloads => {
                super::downloads_list::progress_ring(done, theme).into_any_element()
            }
            _ => ui::icon(
                section.icon(),
                if open { theme.ink } else { theme.ink_3 },
            )
            .into_any_element(),
        };
        div()
            .id(section.id())
            .relative()
            .h(px(size::CONTROL))
            .w(px(width))
            .flex_none()
            .pl(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(radius::MEDIUM))
            .body()
            .text_color(ink)
            .when(!open, |item| item.hover(|style| style.bg(hover)))
            .child(mark)
            .when(named, |item| item.child(section.label()))
            .when(count > 0, |item| item.child(ui::count(count, theme)))
            // An icon alone names itself after a pause.
            .when(!named, |item| {
                item.tooltip(move |_, cx| tip.clone().view(section.label(), cx))
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.pick_section(section, window, cx);
            }))
            .children(trace(section.label()))
            .into_any_element()
    }

    /// The number after a section's name: Later's waiting tasks, and the
    /// downloads running now.
    fn section_count(&self, section: Section) -> usize {
        match section {
            Section::Later => self.data.library.waiting().len(),
            Section::Downloads => self
                .data
                .downloads
                .iter()
                .filter(|download| download.state == DownloadState::InProgress)
                .count(),
            _ => 0,
        }
    }

    /// How far along the running downloads are together, from 0 to 1, or
    /// `None` when none runs.
    fn downloading(&self) -> Option<f32> {
        let running: Vec<_> = self
            .data
            .downloads
            .iter()
            .filter_map(crate::downloads::progress)
            .collect();
        (!running.is_empty()).then(|| running.iter().sum::<f32>() / running.len() as f32)
    }

    fn pick_section(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_search(cx);
        self.show_section(section, cx);
        window.focus(&self.focus_handle);
    }
}

/// The small label beside the pointer that names an icon-only section, as
/// ui::IconButton's names its action.
#[derive(Clone)]
struct Tip {
    label: SharedString,
    theme: Theme,
}

impl Tip {
    fn colors(theme: &Theme) -> Self {
        Self {
            label: SharedString::default(),
            theme: theme.clone(),
        }
    }

    fn view(mut self, label: &'static str, cx: &mut App) -> AnyView {
        self.label = label.into();
        cx.new(|_| self).into()
    }
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(space::S2))
            .py(px(space::S1))
            .rounded(px(radius::SMALL))
            .bg(self.theme.menu)
            .border_1()
            .border_color(self.theme.glass_edge)
            .shadow(self.theme.pop_shadow.clone())
            .font_family(FONT)
            .caption()
            .text_color(self.theme.ink)
            .child(self.label.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pills() -> Vec<Pill> {
        Section::ALL
            .into_iter()
            .map(|section| Pill {
                section,
                name: 60.,
                count: 0.,
            })
            .collect()
    }

    /// The row's right edge: where its last pill ends.
    fn row_end(places: &[(f32, f32)]) -> f32 {
        places.last().map_or(0., |(left, width)| left + width)
    }

    #[test]
    fn every_section_keeps_its_name_when_there_is_room() {
        let (named, places) = place(&pills(), Section::History, 700.);
        assert!(named);
        assert_eq!(places.len(), 6);
        // Six pills of 8 + 16 + 8 + 60 + 12, with 2 between them.
        assert_eq!(places[1], (106., 104.));
        assert_eq!(row_end(&places), 634.);
    }

    #[test]
    fn in_a_narrow_library_only_the_open_section_keeps_its_name() {
        let (named, places) = place(&pills(), Section::Later, 400.);
        assert!(!named);
        let widths: Vec<f32> = places.iter().map(|(_, width)| *width).collect();
        assert_eq!(widths, [36., 36., 36., 104., 36., 36.]);
        assert!(
            row_end(&places) <= 400.,
            "the row still fits: {}",
            row_end(&places)
        );
    }

    #[test]
    fn all_six_sections_stay_on_the_row_at_the_narrowest_library() {
        // The narrowest Library is the window's least width less the
        // sidebar: about 400 DIPs. Real names are up to 70 wide.
        let mut pills = pills();
        for pill in &mut pills {
            pill.name = 70.;
            pill.count = 8.;
        }
        for open in Section::ALL {
            let (_, places) = place(&pills, open, 400. - 2. * space::S4);
            assert_eq!(places.len(), 6);
            assert!(row_end(&places) <= 368., "{open:?}: {}", row_end(&places));
        }
    }

    #[test]
    fn a_count_makes_its_pill_wider_by_the_count_and_its_gap() {
        let mut pills = pills();
        pills[3].count = 7.;
        let (_, places) = place(&pills, Section::History, 700.);
        assert_eq!(places[3].1, 104. + 8. + 7.);
        assert_eq!(places[4].0, places[3].0 + places[3].1 + 2.);
    }
}
