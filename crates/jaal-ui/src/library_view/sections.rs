//! The Library's row of sections. It stays one line at every width: below
//! COMPACT_BELOW its items tighten and Rewind's "Soon" chip goes, and the
//! sections that still don't fit move into a More menu.

use gpui::{
    AnyElement, Context, Corner, MouseButton, ParentElement, SharedString, Styled, TextRun, Window,
    anchored, canvas, deferred, div, prelude::*, px, relative,
};

use jaal_engine::DownloadState;

use super::{LibraryView, Section};
use crate::icons;
use crate::theme::{FONT, size, space, text};
use crate::ui::{self, MenuItem, NavItem};

/// Below this Library width the section items tighten and drop the chip.
const COMPACT_BELOW: f32 = 700.;

/// More's mark while a section in it is working.
const DOT: f32 = 6.;

/// The order sections leave the row for More. Rewind goes first, as it
/// holds nothing yet; then the rest from the end of the row.
const LEAVE_FIRST: [Section; 5] = [
    Section::Rewind,
    Section::Downloads,
    Section::Saved,
    Section::Later,
    Section::Archive,
];

/// Splits the row's sections, given with their widths in row order, into
/// those on the row and those in More. The open section never leaves the
/// row, and neither does History. `more` is More's width.
fn fit(
    items: &[(Section, f32)],
    open: Section,
    available: f32,
    more: f32,
) -> (Vec<Section>, Vec<Section>) {
    let row_width = |shown: &[(Section, f32)], extra: f32| {
        shown.iter().map(|(_, width)| width).sum::<f32>()
            + space::S1 * shown.len().saturating_sub(1) as f32
            + extra
    };
    let mut shown = items.to_vec();
    let mut hidden = Vec::new();
    for section in LEAVE_FIRST {
        let extra = if hidden.is_empty() {
            0.
        } else {
            more + space::S1
        };
        if row_width(&shown, extra) <= available {
            break;
        }
        if section != open {
            shown.retain(|(shown, _)| *shown != section);
            hidden.push(section);
        }
    }
    let hidden = Section::ALL
        .into_iter()
        .filter(|section| hidden.contains(section))
        .collect();
    (
        shown.into_iter().map(|(section, _)| section).collect(),
        hidden,
    )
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
    f32::from(line.width)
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
    /// The row of sections, `available` wide, for a Library `width` wide.
    pub(super) fn render_sections(
        &mut self,
        width: f32,
        available: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let compact = width < COMPACT_BELOW;
        let pad = if compact { space::S2 } else { space::S3 };
        let soon = |section: Section| !compact && section == Section::Rewind;
        let badge = |n: usize| space::S2 + text_width(window, &n.to_string(), text::CAPTION);
        let items: Vec<(Section, f32)> = Section::ALL
            .into_iter()
            .map(|section| {
                let n = self.section_count(section);
                let mut item = 2. * pad + text_width(window, section.label(), text::BODY);
                if n > 0 {
                    item += badge(n);
                }
                if soon(section) {
                    item += space::S2 * 3. + text_width(window, "Soon", text::CAPTION);
                }
                (section, item)
            })
            .collect();
        let downloading = self.section_count(Section::Downloads) > 0;
        let more_width = 2. * pad
            + text_width(window, "More", text::BODY)
            + space::S2
            + size::ICON
            + if downloading { space::S1 + DOT } else { 0. };
        let (shown, hidden) = fit(&items, self.section, available, more_width);
        if hidden.is_empty() {
            self.sections_menu = false;
        }
        let theme = &self.data.theme;
        if std::env::var_os("JAAL_UI_LOG").is_some() {
            let names = |sections: &[Section]| {
                sections
                    .iter()
                    .map(|section| section.label())
                    .collect::<Vec<_>>()
                    .join(",")
            };
            crate::log(&format!(
                "ui: library row {} more {}",
                names(&shown),
                names(&hidden)
            ));
        }
        let live = downloading && hidden.contains(&Section::Downloads);
        let searching = self.searching_tasks();
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(space::S1))
            .children(shown.into_iter().map(|section| {
                let n = self.section_count(section);
                div()
                    .relative()
                    .child(
                        NavItem::new(section.id(), section.label(), theme)
                            .compact(compact)
                            .selected(self.section == section && !searching)
                            .when(n > 0, |item| item.badge(ui::count(n, theme)))
                            .when(soon(section), |item| item.badge(ui::chip("Soon", theme)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pick_section(section, window, cx);
                            })),
                    )
                    .children(trace(section.label()))
            }))
            .when(!hidden.is_empty(), |row| {
                row.child(self.render_more(hidden, live, width, cx))
            })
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

    fn pick_section(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.query
            .update(cx, |input, cx| input.set_text(String::new(), cx));
        self.query_text.clear();
        self.sections_menu = false;
        self.show_section(section, cx);
        window.focus(&self.focus_handle);
    }

    /// More, and under it while open, the sections that didn't fit. `live`
    /// marks More with a dot while a section in it is working.
    fn render_more(
        &self,
        hidden: Vec<Section>,
        live: bool,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.data.theme;
        let compact = width < COMPACT_BELOW;
        let open = self.sections_menu;
        let menu = open.then(|| {
            let items = hidden.into_iter().map(|section| {
                let n = self.section_count(section);
                div()
                    .relative()
                    .child(
                        MenuItem::new(
                            ("library-more-section", section as usize),
                            section.label(),
                            theme,
                        )
                        .when(n > 0, |item| item.hint(n.to_string()))
                        .when(section == Section::Rewind, |item| item.hint("Soon"))
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.pick_section(section, window, cx);
                            },
                        )),
                    )
                    .children(trace(section.label()))
            });
            // Deferred, so the menu draws over the list below; it hangs
            // from More's bottom left edge.
            div().absolute().top(relative(1.)).left_0().child(deferred(
                anchored()
                    .anchor(Corner::TopLeft)
                    .snap_to_window_with_margin(px(space::S2))
                    .child(
                        ui::menu(theme)
                            // Fully opaque: the Library's lines under it
                            // still read through the 98% menu fill.
                            .bg(gpui::Rgba {
                                a: 1.,
                                ..theme.menu
                            })
                            .id("library-more-menu")
                            .mt(px(space::S1))
                            // In a Library narrower than a menu, it keeps a margin.
                            .w(px(crate::menu::WIDTH.min(width - 2. * space::S2)))
                            .occlude()
                            // A press on More itself toggles the menu there.
                            .on_mouse_down_out(cx.listener(
                                |this, event: &gpui::MouseDownEvent, _, cx| {
                                    let on_more = this
                                        .more_bounds
                                        .get()
                                        .is_some_and(|more| more.contains(&event.position));
                                    if !on_more {
                                        this.sections_menu = false;
                                        cx.notify();
                                    }
                                },
                            ))
                            .children(items),
                    ),
            ))
        });
        let badge = div()
            .flex()
            .items_center()
            .gap(px(space::S1))
            .when(live, |badge| {
                badge.child(div().size(px(DOT)).rounded_full().bg(theme.accent))
            })
            .child(ui::icon(icons::CHEVRON_DOWN, theme.ink_3));
        let more_bounds = self.more_bounds.clone();
        div()
            .relative()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.sections_menu = !this.sections_menu;
                    cx.notify();
                }),
            )
            .child(
                canvas(
                    move |bounds, _, _| more_bounds.set(Some(bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                NavItem::new("library-more", "More", theme)
                    .compact(compact)
                    .selected(open)
                    .badge(badge),
            )
            .children(trace("More"))
            .children(menu)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> Vec<(Section, f32)> {
        Section::ALL
            .into_iter()
            .map(|section| (section, 80.))
            .collect()
    }

    #[test]
    fn every_section_stays_on_the_row_when_there_is_room() {
        let (shown, hidden) = fit(&row(), Section::History, 1000., 70.);
        assert_eq!(shown, Section::ALL);
        assert!(hidden.is_empty());
    }

    #[test]
    fn rewind_leaves_first_then_the_sections_from_the_end() {
        // Six at 80 with 4 px gaps take 500; four and More take 70 + 4 more.
        let (shown, hidden) = fit(&row(), Section::History, 420., 70.);
        assert_eq!(
            shown,
            [
                Section::History,
                Section::Archive,
                Section::Later,
                Section::Saved
            ]
        );
        assert_eq!(hidden, [Section::Rewind, Section::Downloads]);
    }

    #[test]
    fn the_open_section_keeps_its_place_on_the_row() {
        let (shown, hidden) = fit(&row(), Section::Downloads, 420., 70.);
        assert_eq!(
            shown,
            [
                Section::History,
                Section::Archive,
                Section::Later,
                Section::Downloads
            ]
        );
        assert_eq!(hidden, [Section::Rewind, Section::Saved]);
    }

    #[test]
    fn history_stays_when_nothing_else_fits() {
        let (shown, hidden) = fit(&row(), Section::History, 100., 70.);
        assert_eq!(shown, [Section::History]);
        assert_eq!(hidden.len(), 5);
    }
}
