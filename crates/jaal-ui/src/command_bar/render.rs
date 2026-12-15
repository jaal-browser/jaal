//! The composer's look: docs/design/2026-12-07-polish.md, part 3. One
//! column of text: the field's icon, every row's icon and the chips line up
//! on the same left edge, and each row says on its right what it is.

mod threads;

use gpui::{AnimationExt, AnyElement, Context, Window, div, prelude::*, px, svg};
use jaal_engine::Tab;

use super::{
    AcceptCompletion, AskDraft, BAR_RADIUS, BLUR, BarMode, CONTEXT, CommandBar, ComposerTab,
    Disposition, FOOTER_HEIGHT, INPUT_HEIGHT, LIST_PADDING, OpenInBackground, OpenInNewTab,
    SearchLibrary, SelectNext, SelectPrevious, bar_height, glass_shadow,
};
use crate::bar_model::{self, Block, Chip, Lead, Pick, Row};
use crate::theme::{self, TypeScale, radius, size, space};
use crate::{icons, motion, ui};

/// The field's icon and every row's icon share this left edge.
const ROW_PADDING: f32 = space::S2;
/// Where row text starts, from the list's edge: icon slot and gap.
const TEXT_LEFT: f32 = ROW_PADDING + size::ICON + space::S3;

impl CommandBar {
    fn page_icon(
        &self,
        surface: &'static str,
        url: &str,
        tab: Option<Tab>,
        side: f32,
    ) -> AnyElement {
        let page = tab
            .and_then(|tab| {
                self.context
                    .close_targets
                    .iter()
                    .find(|open| open.tab == tab)
            })
            .map_or(url, |open| open.url.as_str());
        // Let Chrome's autocomplete finish its work on the history backend
        // before asking that backend for images for the resulting rows.
        let suggestions_pending = !self.typed.trim().is_empty()
            && (self.suggestions.text != self.typed || !self.suggestions.done);
        let image = if tab.is_some() || suggestions_pending {
            self.context.favicons.cached(page)
        } else {
            self.context.favicons.image(page)
        };
        self.context.favicons.render_page(
            surface,
            page,
            image.as_ref(),
            crate::favicons::Ground::of(&self.theme),
            side,
        )
    }

    fn lead(&self, lead: &Lead) -> AnyElement {
        let icon = match lead {
            Lead::Page { url, tab } => self.page_icon("composer-row", url, *tab, size::ICON),
            Lead::Glyph(path) => ui::icon(path, self.theme.ink_2).into_any_element(),
        };
        div()
            .size(px(size::ICON))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(icon)
            .into_any_element()
    }

    /// The row's right end: what it is, and its own shortcut if it has
    /// one. The selected row says instead what Enter does on it.
    pub(super) fn trailing(
        &self,
        pick: &Pick,
        kind: &str,
        keys: &'static str,
        selected: bool,
    ) -> AnyElement {
        let theme = &self.theme;
        let end = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .caption()
            .text_color(if selected { theme.ink_2 } else { theme.ink_3 });
        if selected {
            return end
                .when(!self.fit.compact(), |end| {
                    end.child(self.enter_word(pick, kind))
                })
                .child(ui::keycap("\u{21b5}", theme))
                .into_any_element();
        }
        end.when(
            !matches!(kind, "" | "Search") && !self.fit.compact(),
            |end| {
                end.child(
                    match pick {
                        Pick::SwitchTo(_) => "Switch to tab",
                        Pick::Reopen(_) => "Reopen",
                        _ => kind,
                    }
                    .to_owned(),
                )
            },
        )
        .when(!keys.is_empty(), |end| end.child(ui::keycap(keys, theme)))
        .into_any_element()
    }

    /// What Enter does on a row. With AI off, a new tab's bar only opens
    /// things.
    fn enter_word(&self, pick: &Pick, kind: &str) -> String {
        if !self.context.ai_available && self.context.mode == BarMode::NewTab && !self.commands_mode
        {
            "Open".to_owned()
        } else {
            action_word(pick, kind, self.context.mode)
        }
    }

    fn render_row(&self, row: &Row, top: bool, selected: bool) -> gpui::Div {
        let theme = &self.theme;
        let plain_search =
            self.can_switch() && matches!(&row.pick, Pick::Search(query) if query == &row.title);
        let detail_text = row.detail.clone();
        let text = if plain_search {
            div().flex_1().truncate().body().child("Search the web")
        } else if top {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().truncate().body().strong().child(row.title.clone()))
                .when(!row.detail.is_empty(), |text| {
                    text.child(
                        div()
                            .truncate()
                            .caption()
                            .text_color(theme.ink_3)
                            .child(detail_text),
                    )
                })
        } else {
            let mut detail = div()
                .min_w_0()
                .max_w(gpui::relative(0.45))
                .truncate()
                .caption()
                .text_color(theme.ink_3)
                .child(detail_text);
            // When the row is short of room, the detail gives way long
            // before the title does.
            detail.style().flex_shrink = Some(16.);
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_baseline()
                .gap(px(space::S2))
                .overflow_hidden()
                .child(div().min_w_0().truncate().child(row.title.clone()))
                .when(!row.detail.is_empty(), |text| text.child(detail))
        };
        div()
            .h(px(if top {
                bar_model::TOP_HIT_HEIGHT
            } else {
                bar_model::ROW_HEIGHT
            } as f32))
            .flex_none()
            .px(px(ROW_PADDING))
            .flex()
            .items_center()
            .gap(px(space::S3))
            .rounded(px(radius::MEDIUM))
            .body()
            .when(selected, |row| row.bg(theme.selected))
            .child(if row.pick == Pick::NewThread {
                self.new_thread_badge()
            } else {
                self.lead(&row.lead)
            })
            .child(text)
            .child(self.trailing(&row.pick, &row.kind, row.keys, selected))
    }

    fn render_chip(&self, chip: &Chip, selected: bool) -> gpui::Div {
        let theme = &self.theme;
        div()
            .h(px(24.))
            .min_w_0()
            .px(px(space::S3 - 2.))
            .flex()
            .items_center()
            .rounded(px(radius::LARGE))
            .body()
            .text_color(if selected { theme.ink } else { theme.ink_2 })
            .bg(if selected { theme.selected } else { theme.fill })
            // The ring is always there, clear at rest, so selecting a chip
            // doesn't move the line.
            .border_1()
            .border_color(if selected {
                theme.accent
            } else {
                gpui::transparent_black().into()
            })
            .child(div().min_w_0().truncate().child(chip.text.clone()))
    }

    fn input_lead(&self) -> AnyElement {
        let theme = &self.theme;
        let mode_chip = || {
            div()
                .h(px(24.))
                .flex_none()
                .px(px(space::S2))
                .flex()
                .items_center()
                .gap(px(space::S1 + 2.))
                .rounded(px(radius::SMALL))
                .bg(theme.fill)
                .body()
                .text_color(theme.ink)
        };
        if self.asking {
            ui::icon(icons::SPOOL, theme.accent_ink).into_any_element()
        } else if self.commands_mode {
            mode_chip()
                .child(
                    svg()
                        .path(icons::SPARKLE)
                        .size(px(14.))
                        .text_color(theme.ink_2),
                )
                .child("Commands")
                .into_any_element()
        } else if let Some(bang) = &self.bang {
            let image = self
                .bang_icon
                .clone()
                .or_else(|| self.context.favicons.image(&bang.url));
            mode_chip()
                .child(self.context.favicons.render_page(
                    "composer-chip",
                    &bang.url,
                    image.as_ref(),
                    crate::favicons::Ground::of(theme),
                    14.,
                ))
                .child(bang.site.clone())
                .into_any_element()
        } else {
            div()
                .size(px(size::ICON))
                .flex_none()
                .child(ui::icon(icons::SEARCH, theme.ink_3))
                .into_any_element()
        }
    }

    fn mode_switch(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let (icon, target) = if self.asking {
            (icons::SEARCH, "Browser")
        } else {
            (icons::SPOOL, "Ask")
        };
        div()
            .id("composer-switch")
            .flex_none()
            .flex()
            .items_center()
            .h(px(size::CONTROL))
            .px(px(space::S2))
            .gap(px(space::S2))
            .rounded(px(radius::MEDIUM))
            .bg(theme.fill)
            .hover(|s| s.bg(theme.fill_hover))
            .active(|s| s.bg(theme.fill_press))
            .cursor_pointer()
            .text_color(theme.ink_2)
            .child(ui::icon(icon, theme.ink_2))
            .child(target)
            .child(ui::keycap("Tab", theme))
            .on_click(cx.listener(|this, _, _, cx| this.on_tab(cx)))
    }

    fn submit_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        div()
            .id("composer-submit")
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(px(size::CONTROL))
            .rounded_full()
            .bg(theme.accent)
            .cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .active(|s| s.opacity(0.8))
            .child(ui::icon(
                if self.asking {
                    icons::SEND
                } else {
                    icons::ARROW
                },
                theme.on_accent,
            ))
            .on_click(cx.listener(|this, _, _, cx| this.accept(Disposition::Current, cx)))
    }

    /// Under the list: the keys that do something other than Enter, which
    /// the selected row names.
    fn footer(&self) -> gpui::Div {
        let theme = &self.theme;
        if self.asking {
            let label = if self.context.mode == BarMode::Ask && self.context.ask_tab.is_some() {
                "This tab attached"
            } else {
                "New thread"
            };
            return div()
                .h(px(FOOTER_HEIGHT as f32))
                .px(px(space::S3))
                .flex()
                .items_center()
                .gap(px(space::S2))
                .caption()
                .text_color(theme.ink_2)
                .child(label)
                .child(ui::keycap("Enter", theme))
                .child("Send")
                .when(!self.fit.compact(), |row| {
                    row.child(ui::keycap("Ctrl Enter", theme))
                        .child("Review draft")
                });
        }
        let hint = |keys: &'static str, word: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(space::S1 + 2.))
                .child(ui::keycap(keys, theme))
                .child(word)
        };
        let picked = self
            .selected
            .and_then(|index| self.results.picks().get(index).map(|pick| (*pick).clone()));
        let kind = self
            .selected
            .and_then(|index| self.results.kind_at(index))
            .unwrap_or_default();
        let opens_page = matches!(
            picked,
            Some(Pick::Go(_) | Pick::Search(_) | Pick::OpenSite(..) | Pick::SwitchTo(_))
        );
        let hints: Vec<(&'static str, &'static str)> = if self.commands_mode {
            Vec::new()
        } else if self.typed.is_empty() && !self.original_address_selected {
            vec![(">", "Commands"), ("Ctrl H", "Library")]
        } else if !self.completion.is_empty() {
            vec![(if self.can_switch() { "→" } else { "Tab" }, "Complete")]
        } else if opens_page && !matches!(self.context.mode, BarMode::NewTab | BarMode::Ask) {
            vec![("Alt \u{21b5}", "Open in a new tab")]
        } else {
            Vec::new()
        };
        if std::env::var_os("JAAL_UI_CHECK_AI_OFF").is_some() {
            let enter = picked.as_ref().map(|pick| self.enter_word(pick, kind));
            self.log_controls(&hints, enter.as_deref());
        }
        let navigation = hints.is_empty() || self.fit.compact();
        div()
            .h(px(FOOTER_HEIGHT as f32))
            .flex_none()
            .px(px(LIST_PADDING as f32 + ROW_PADDING))
            .flex()
            .items_center()
            .gap(px(space::S4))
            .caption()
            .text_color(theme.ink_3)
            .children(
                hints
                    .into_iter()
                    .filter(|_| !self.fit.compact())
                    .map(|(keys, word)| hint(keys, word)),
            )
            .when(navigation, |footer| {
                footer
                    .when(self.results.picks().len() > 1, |row| {
                        row.child(hint("↑↓", "Move"))
                    })
                    .child(hint(
                        "Esc",
                        if self.escape_closes() {
                            "Close"
                        } else {
                            "Clear"
                        },
                    ))
            })
    }
}

impl CommandBar {
    /// What Enter does, the footer's hints and the list's kinds, for the
    /// AI-off check.
    fn log_controls(&self, footer: &[(&str, &str)], enter: Option<&str>) {
        let hints: Vec<(&str, &str)> = enter
            .filter(|word| !word.is_empty())
            .map(|word| ("\u{21b5}", word))
            .into_iter()
            .chain(footer.iter().copied())
            .collect();
        let kinds: Vec<_> = (0..self.results.picks().len())
            .filter_map(|index| self.results.kind_at(index))
            .collect();
        let attachment = self.context.ask_tab.is_some()
            && self
                .results
                .picks()
                .iter()
                .any(|pick| matches!(pick, Pick::Ask(_)));
        crate::log(&format!(
            "ui: composer controls {:?} {hints:?} {kinds:?} attachment={attachment}",
            self.typed
        ));
    }
}

/// What Enter does on the selected row, said in the footer.
fn action_word(pick: &Pick, kind: &str, mode: BarMode) -> String {
    match pick {
        Pick::SwitchTo(_) => "Switch to tab",
        Pick::CopyAnswer(_) => "Copy",
        Pick::Ask(_) => "Ask",
        Pick::Search(_) => "Search",
        Pick::Go(_) if kind == "Search" => "Search",
        Pick::Go(_) | Pick::OpenSite(..) if !matches!(mode, BarMode::NewTab | BarMode::Ask) => {
            "Open here"
        }
        Pick::Go(_) | Pick::OpenSite(..) => "Open",
        Pick::Reopen(_) => "Reopen",
        Pick::Run(_) => "Run",
        Pick::OpenLibrary(..) => "Open the Library",
        Pick::OpenThread(_) => "Go to thread",
        Pick::NewThread => "Start",
    }
    .into()
}

impl CommandBar {
    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn render_list(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let mut index = 0;
        let mut next = || {
            index += 1;
            index - 1
        };
        let clickable = |element: gpui::Div, at: usize, cx: &mut Context<Self>| {
            element
                .id(("pick", at))
                .on_mouse_move(
                    cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                        this.point_at(at, event.position, cx);
                    }),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected = Some(at);
                    this.accept(Disposition::Current, cx);
                }))
                .into_any_element()
        };
        let mut list = Vec::new();
        for block in &self.results.blocks {
            match block {
                Block::Answer(row) => {
                    let at = next();
                    let selected = self.selected == Some(at);
                    let card = div()
                        .h(px(bar_model::ANSWER_HEIGHT as f32))
                        .flex_none()
                        .px(px(ROW_PADDING))
                        .flex()
                        .items_center()
                        .gap(px(space::S3))
                        .rounded(px(radius::MEDIUM))
                        .when(selected, |card| card.bg(theme.selected))
                        .child(self.lead(&row.lead))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(space::S1 / 2.))
                                .child(div().display().truncate().child(row.title.clone()))
                                .child(
                                    div()
                                        .caption()
                                        .text_color(theme.ink_3)
                                        .truncate()
                                        .child(row.detail.clone()),
                                ),
                        )
                        .child(self.trailing(&row.pick, &row.kind, row.keys, selected));
                    list.push(clickable(card, at, cx));
                }
                Block::TopHit(row) | Block::Row(row) => {
                    let at = next();
                    let top = matches!(block, Block::TopHit(_));
                    let element = self.render_row(row, top, self.selected == Some(at));
                    list.push(clickable(element, at, cx));
                }
                Block::Library(row) => {
                    let at = next();
                    list.push(
                        div()
                            .h(px(1.))
                            .my(px(space::S1))
                            .flex_none()
                            .into_any_element(),
                    );
                    let element = self.render_row(row, false, self.selected == Some(at));
                    list.push(clickable(element, at, cx));
                }
                Block::Chips(chips) => {
                    let mut line = div()
                        .h(px(bar_model::CHIPS_HEIGHT as f32))
                        .flex_none()
                        .pl(px(TEXT_LEFT))
                        .pr(px(ROW_PADDING))
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .overflow_hidden();
                    for chip in chips {
                        let at = next();
                        let element = self.render_chip(chip, self.selected == Some(at));
                        line = line.child(clickable(element, at, cx));
                    }
                    list.push(line.into_any_element());
                }
                Block::Thread(thread) => {
                    let at = next();
                    let element = self.render_thread(thread, self.selected == Some(at));
                    list.push(clickable(element, at, cx));
                }
                Block::Section(title) => list.push(
                    div()
                        .h(px(bar_model::SECTION_HEIGHT as f32))
                        .flex_none()
                        .px(px(ROW_PADDING))
                        .pb(px(space::S1))
                        .flex()
                        .items_end()
                        .caption()
                        .strong()
                        .text_color(theme.ink_3)
                        .child(*title)
                        .into_any_element(),
                ),
                Block::Note(text) => list.push(
                    div()
                        .h(px(bar_model::ROW_HEIGHT as f32))
                        .flex_none()
                        .pl(px(TEXT_LEFT))
                        .flex()
                        .items_center()
                        .body()
                        .text_color(theme.ink_3)
                        .child(text.clone())
                        .into_any_element(),
                ),
            }
        }
        list
    }
}

impl Render for CommandBar {
    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let list = self.render_list(cx);
        let footer = self.footer();
        let height = bar_height(self.list_height()) as f32;
        let margin = self.fit.margin as f32;

        div()
            .size_full()
            .when(self.engine.is_mock(), |bar| bar.h(px(height + 2. * margin)))
            .relative()
            // Room for the shadow. A click here is a click outside the bar.
            .p(px(margin))
            .children(glass_shadow(
                margin,
                self.fit.width as f32,
                height,
                BAR_RADIUS,
                theme.glass_shadow.clone(),
            ))
            .font_family(theme::FONT)
            .body()
            .text_color(theme.ink)
            .when(self.view.is_some(), |bar| {
                bar.on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.close(true, cx)),
                )
            })
            .child(
                div()
                    .key_context(CONTEXT)
                    .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.select(true, cx)))
                    .on_action(
                        cx.listener(|this, _: &SelectPrevious, _, cx| this.select(false, cx)),
                    )
                    .on_action(cx.listener(|this, _: &OpenInNewTab, _, cx| {
                        this.accept(Disposition::NewTab, cx)
                    }))
                    .on_action(cx.listener(|this, _: &OpenInBackground, _, cx| {
                        this.accept(Disposition::Background, cx)
                    }))
                    .on_action(
                        cx.listener(|this, _: &AskDraft, _, cx| this.accept(Disposition::Ask, cx)),
                    )
                    .on_action(
                        cx.listener(|this, _: &SearchLibrary, _, cx| this.search_library(cx)),
                    )
                    .on_action(cx.listener(|this, _: &ComposerTab, _, cx| this.on_tab(cx)))
                    .on_action(
                        cx.listener(|this, _: &AcceptCompletion, _, cx| this.accept_completion(cx)),
                    )
                    .on_action(
                        cx.listener(|this, _: &crate::shell::ToggleCommandBar, _, cx| {
                            this.close(true, cx)
                        }),
                    )
                    .on_action(cx.listener(|this, _: &crate::shell::NewTab, _, cx| {
                        this.hand_to_shell(crate::shell::Shortcut::NewTab, cx)
                    }))
                    .on_action(cx.listener(|this, _: &crate::shell::OpenAsk, _, cx| {
                        this.hand_to_shell(crate::shell::Shortcut::OpenAsk, cx)
                    }))
                    .on_action(cx.listener(|this, _: &crate::shell::FocusAddress, _, cx| {
                        this.hand_to_shell(crate::shell::Shortcut::FocusAddress, cx)
                    }))
                    .on_action(cx.listener(|this, _: &crate::shell::ShowHistory, _, cx| {
                        let history = crate::library_view::Section::History;
                        this.open_library(history, String::new(), cx)
                    }))
                    .on_action(cx.listener(|this, _: &crate::shell::OpenSettings, _, cx| {
                        this.hand_to_shell(crate::shell::Shortcut::OpenSettings, cx)
                    }))
                    .on_action(cx.listener(|this, _: &crate::shell::ToggleSidebar, _, cx| {
                        this.close(true, cx);
                        this.hand_to_shell(crate::shell::Shortcut::ToggleSidebar, cx)
                    }))
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .size_full()
                    .flex()
                    .flex_col()
                    .rounded(px(BAR_RADIUS))
                    .when(self.view.is_none(), |bar| {
                        bar.occlude().relative().child(crate::overlay::body(
                            "command-bar",
                            BAR_RADIUS,
                            BLUR,
                        ))
                    })
                    // The sidebar and page have different backdrops. Keep
                    // their seam from cutting through a narrow composer.
                    .bg(if self.engine.is_mock() || self.fit.over_sidebar {
                        theme.menu
                    } else {
                        theme.glass
                    })
                    .border_1()
                    .border_color(theme.glass_edge)
                    .child(
                        div()
                            .h(px(INPUT_HEIGHT as f32))
                            .flex_none()
                            .px(px(LIST_PADDING as f32 + ROW_PADDING))
                            .flex()
                            .items_center()
                            .gap(px(space::S3))
                            .child(self.input_lead())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .title()
                                    .regular()
                                    .child(self.input.clone()),
                            )
                            .when(self.can_switch(), |row| {
                                row.child(self.mode_switch(cx))
                                    .when(!self.typed.trim().is_empty(), |row| {
                                        row.child(self.submit_button(cx))
                                    })
                            }),
                    )
                    .when(!list.is_empty(), |bar| {
                        bar.child(
                            div()
                                .id("list")
                                .h(px(self.list_height() as f32
                                    + 2. * LIST_PADDING as f32
                                    + 1.))
                                .flex_none()
                                .p(px(LIST_PADDING as f32))
                                .pt(px(LIST_PADDING as f32 + 1.))
                                .flex()
                                .flex_col()
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .children(list),
                        )
                    })
                    .child(div().flex_1())
                    .child(footer),
            )
            .with_animation(
                "command-bar-in",
                gpui::Animation::new(motion::duration(motion::FAST)),
                |bar, t| {
                    let t = motion::ease_out(t);
                    bar.opacity(t).relative().top(px(motion::mix(-4., 0., t)))
                },
            )
    }
}
