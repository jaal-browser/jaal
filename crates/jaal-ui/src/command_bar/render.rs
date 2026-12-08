use gpui::{AnimationExt, AnyElement, Context, FontWeight, Window, div, prelude::*, px, svg};
use jaal_engine::Tab;

use super::{
    AcceptCompletion, AskDraft, BAR_RADIUS, BAR_WIDTH, BLUR, BarMode, CONTEXT, CommandBar,
    Disposition, FOOTER_HEIGHT, INPUT_HEIGHT, LIST_GAP, MARGIN, OpenInBackground, OpenInNewTab,
    PADDING, SelectNext, SelectPrevious, TILE_GAP, TILE_ROW_PADDING, TILE_WIDTH, bar_height,
    glass_shadow,
};
use crate::bar_model::{self, Block, Chip, Lead, Pick, Row, Tile};
use crate::{
    icons, motion, text_input,
    theme::{self, Theme},
};

impl CommandBar {
    fn page_icon(
        &self,
        surface: &'static str,
        url: &str,
        tab: Option<Tab>,
        size: f32,
    ) -> AnyElement {
        let page = tab
            .and_then(|tab| self.context.tabs.iter().find(|open| open.tab == tab))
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
            size,
        )
    }

    fn lead(&self, lead: &Lead, big: bool) -> AnyElement {
        let theme = &self.theme;
        match lead {
            Lead::Page { url, tab } => {
                self.page_icon("composer-row", url, *tab, if big { 26. } else { 16. })
            }
            Lead::Glyph(path) if big => div()
                .size(px(26.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .bg(theme.fill)
                .child(svg().path(*path).size(px(16.)).text_color(theme.ink_2))
                .into_any_element(),
            Lead::Glyph(path) => svg()
                .path(*path)
                .size(px(16.))
                .flex_none()
                .text_color(theme.ink_2)
                .into_any_element(),
        }
    }

    fn kind(&self, row: &Row, selected: bool) -> impl IntoElement + use<> {
        let theme = &self.theme;
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(12.))
            .text_color(if selected { theme.ink } else { theme.ink_3 })
            .when(!row.kind.is_empty(), |kind| kind.child(row.kind.clone()))
            .when(!row.keys.is_empty(), |kind| {
                kind.child(key_cap(row.keys, theme))
            })
            .when(row.keys.is_empty() && selected, |kind| {
                kind.child(key_cap("\u{21b5}", theme))
            })
    }

    fn render_row(&self, row: &Row, top: bool, selected: bool) -> gpui::Div {
        let theme = &self.theme;
        let text = if top {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .text_size(px(15.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(row.title.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(theme.ink_3)
                        .child(row.detail.clone()),
                )
        } else {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_baseline()
                .gap(px(6.))
                .overflow_hidden()
                .child(
                    div()
                        .flex_shrink()
                        .min_w_0()
                        .truncate()
                        .child(row.title.clone()),
                )
                .when(!row.detail.is_empty(), |text| {
                    text.child(
                        div()
                            .flex_shrink()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(theme.ink_3)
                            .child(format!("\u{2014} {}", row.detail)),
                    )
                })
        };
        div()
            .h(px(if top {
                bar_model::TOP_HIT_HEIGHT
            } else {
                bar_model::ROW_HEIGHT
            } as f32))
            .flex_none()
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(if top { 13. } else { 11. }))
            .rounded(px(10.))
            .text_size(px(13.5))
            .when(selected, |row| row.bg(theme.fill_press))
            .when(!selected, |row| {
                row.hover(|style| style.bg(theme.fill_hover))
            })
            .child(self.lead(&row.lead, top))
            .child(text)
            .child(self.kind(row, selected))
    }

    fn render_chip(&self, chip: &Chip, selected: bool) -> gpui::Div {
        let theme = &self.theme;
        div()
            .h(px(28.))
            .flex_none()
            .px(px(11.))
            .flex()
            .items_center()
            .rounded(px(9.))
            .text_size(px(12.5))
            .text_color(if selected { theme.ink } else { theme.ink_2 })
            .bg(if selected {
                theme.fill_press
            } else {
                theme.fill_hover
            })
            .border_1()
            .border_color(if selected {
                theme.accent
            } else {
                theme.tile_edge
            })
            .hover(|style| style.bg(theme.fill_press))
            .child(chip.text.clone())
    }

    fn render_tile(&self, tile: &Tile, selected: bool) -> gpui::Div {
        let theme = &self.theme;
        let (url, tab) = match &tile.lead {
            Lead::Page { url, tab } => (url.as_str(), *tab),
            Lead::Glyph(_) => ("", None),
        };
        div()
            .w(px(TILE_WIDTH))
            .h(px(72.))
            .flex_none()
            .px(px(6.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(7.))
            .rounded(px(12.))
            .bg(if selected {
                theme.fill_press
            } else {
                theme.tile
            })
            .border_1()
            .border_color(if selected {
                theme.accent
            } else {
                theme.tile_edge
            })
            .hover(|style| style.bg(theme.tile_hover))
            .text_size(px(11.5))
            .text_color(theme.ink_2)
            .child(self.page_icon("composer-tile", url, tab, 22.))
            .child(div().max_w_full().truncate().child(tile.title.clone()))
    }

    fn render_destination(&self) -> AnyElement {
        let theme = &self.theme;
        let pill = div()
            .h(px(26.))
            .flex_none()
            .pl(px(7.))
            .pr(px(10.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(13.))
            .bg(theme.fill)
            .text_size(px(12.))
            .text_color(theme.ink_2);
        match (self.context.mode, &self.context.this_tab) {
            (BarMode::NewTab | BarMode::Ask, _) => pill
                .child(
                    svg()
                        .path(icons::PLUS)
                        .size(px(14.))
                        .text_color(theme.ink_2),
                )
                .child("New tab in")
                .child(crate::space_icon::render(
                    &self.context.space_icon,
                    self.context.space_hue,
                    14.,
                    theme.accent,
                ))
                .child(self.context.space_name.clone())
                .into_any_element(),
            (_, Some(this_tab)) => pill
                .child(self.page_icon("composer-chip", &this_tab.url, Some(this_tab.tab), 14.))
                .child("This tab")
                .into_any_element(),
            (_, None) => pill
                .child(
                    svg()
                        .path(icons::FORWARD)
                        .size(px(14.))
                        .text_color(theme.ink_2),
                )
                .child("This tab")
                .into_any_element(),
        }
    }

    fn hints(&self) -> (Vec<(&'static str, &'static str)>, String) {
        let enter = match self.context.mode {
            BarMode::NewTab | BarMode::Ask => "Open",
            BarMode::ThisTab | BarMode::Navigate => "Load in this tab",
        };
        let enter = match self
            .selected
            .and_then(|at| self.results.picks().get(at).copied())
        {
            Some(Pick::CopyAnswer(_)) => "Copy",
            Some(Pick::Ask(_)) => "Ask",
            Some(Pick::Search(_)) => "Search",
            Some(Pick::Go(_))
                if self.context.ai_available
                    && self.selected.and_then(|index| self.results.kind_at(index))
                        == Some("Search") =>
            {
                "Search"
            }
            _ => enter,
        };
        let close = "Close".to_string();
        if self.commands_mode {
            let count = self.results.picks().len();
            return (
                vec![
                    ("\u{21b5}", "Run"),
                    ("\u{2191}\u{2193}", "Move"),
                    ("\u{232b}", "Leave commands"),
                ],
                format!("{count} command{}", if count == 1 { "" } else { "s" }),
            );
        }
        if !self.context.ai_available && self.context.mode == BarMode::NewTab {
            return (vec![("\u{21b5}", "Open")], close);
        }
        if self.original_address_selected {
            return (
                vec![
                    ("\u{21b5}", "Load in this tab"),
                    ("\u{2191}\u{2193}", "Move"),
                ],
                close,
            );
        }
        if self.typed.trim().is_empty() {
            let mut hints = vec![("\u{21b5}", enter)];
            if self.results.tiles() > 0 {
                hints.push(("\u{2190}\u{2192}\u{2191}\u{2193}", "Move"));
            } else {
                hints.push(("\u{2191}\u{2193}", "Move"));
            }
            hints.push((">", "Commands"));
            if self.context.mode == BarMode::NewTab {
                hints.push(("Ctrl L", "This tab's address"));
            }
            return (hints, close);
        }
        (
            vec![
                ("\u{21b5}", enter),
                ("\u{2191}\u{2193}", "Move"),
                (
                    "Tab",
                    if self.completion.is_empty() {
                        "Fill in"
                    } else {
                        "Accept"
                    },
                ),
            ],
            close,
        )
    }
}

fn key_cap(text: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .min_w(px(20.))
        .h(px(20.))
        .px(px(5.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .bg(theme.fill)
        .text_size(px(11.5))
        .text_color(theme.ink_2)
        .child(crate::shortcut_label(text))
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
                .on_hover(cx.listener(|this, over, _, _| {
                    this.manual_selection |= *over;
                }))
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
                    let card = div().h(px(96.)).py(px(4.)).flex_none().child(
                        div()
                            .size_full()
                            .px(px(16.))
                            .flex()
                            .items_center()
                            .gap(px(18.))
                            .rounded(px(12.))
                            .bg(theme.fill_press)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .text_size(px(34.))
                                            .line_height(px(36.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(row.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(theme.ink_3)
                                            .truncate()
                                            .child(row.detail.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .px(px(10.))
                                    .py(px(4.))
                                    .rounded(px(7.))
                                    .bg(theme.fill)
                                    .border_1()
                                    .border_color(if self.selected == Some(at) {
                                        theme.accent
                                    } else {
                                        theme.line
                                    })
                                    .child("Copy"),
                            ),
                    );
                    list.push(clickable(card, at, cx));
                }
                Block::TopHit(row) | Block::Row(row) => {
                    let at = next();
                    let top = matches!(block, Block::TopHit(_));
                    let element = self.render_row(row, top, self.selected == Some(at));
                    list.push(clickable(element, at, cx));
                }
                Block::Chips(chips) => {
                    let mut line = div()
                        .h(px(bar_model::CHIPS_HEIGHT as f32))
                        .flex_none()
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .gap(px(11.))
                        .text_size(px(13.5));
                    let mut row = div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .gap(px(6.))
                        .overflow_hidden();
                    let searches = chips.iter().any(|chip| matches!(chip.pick, Pick::Go(_)));
                    for chip in chips {
                        let at = next();
                        let element = self.render_chip(chip, self.selected == Some(at));
                        row = row.child(clickable(element, at, cx));
                    }
                    if searches {
                        line = line.child(
                            svg()
                                .path(icons::SEARCH)
                                .size(px(16.))
                                .flex_none()
                                .text_color(theme.ink_2),
                        );
                    }
                    line = line.child(row);
                    if searches {
                        line = line.child(
                            div()
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(theme.ink_3)
                                .child("Search"),
                        );
                    }
                    list.push(line.into_any_element());
                }
                Block::Tiles(tiles) => {
                    let mut row = div()
                        .h(px(bar_model::TILES_HEIGHT as f32))
                        .flex_none()
                        .pt(px(6.))
                        .px(px(TILE_ROW_PADDING as f32))
                        .flex()
                        .gap(px(TILE_GAP as f32));
                    for tile in tiles {
                        let at = next();
                        let element = self.render_tile(tile, self.selected == Some(at));
                        row = row.child(clickable(element, at, cx));
                    }
                    list.push(row.into_any_element());
                }
                Block::Section(title) => list.push(
                    div()
                        .h(px(bar_model::SECTION_HEIGHT as f32))
                        .flex_none()
                        .px(px(10.))
                        .pt(px(6.))
                        .flex()
                        .items_center()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.ink_3)
                        .child(*title)
                        .into_any_element(),
                ),
                Block::Note(text) => list.push(
                    div()
                        .h(px(bar_model::ROW_HEIGHT as f32))
                        .flex_none()
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .text_size(px(13.))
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
        let attach_tab = self.context.ask_tab.is_some()
            && self
                .results
                .picks()
                .iter()
                .any(|pick| matches!(pick, Pick::Ask(_)));
        let (hints, right) = self.hints();
        let simple_footer = !self.context.ai_available
            && self.context.mode == BarMode::NewTab
            && !self.commands_mode;
        if std::env::var_os("JAAL_UI_CHECK_AI_OFF").is_some() {
            let kinds: Vec<_> = (0..self.results.picks().len())
                .filter_map(|index| self.results.kind_at(index))
                .collect();
            crate::log(&format!(
                "ui: composer controls {:?} {hints:?} {kinds:?} attachment={attach_tab}",
                self.typed
            ));
        }
        let hint = |key: &'static str, label: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .child(key_cap(key, &theme))
                .child(label)
        };
        let lead: AnyElement = if self.commands_mode {
            div()
                .h(px(26.))
                .flex_none()
                .px(px(9.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(8.))
                .bg(theme.accent_fill)
                .text_color(theme.accent_ink)
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    svg()
                        .path(icons::SPARKLE)
                        .size(px(14.))
                        .text_color(theme.accent_ink),
                )
                .child("Commands")
                .into_any_element()
        } else if let Some(bang) = &self.bang {
            let image = self
                .bang_icon
                .clone()
                .or_else(|| self.context.favicons.image(&bang.url));
            div()
                .h(px(28.))
                .flex_none()
                .px(px(9.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(9.))
                .bg(theme.fill_hover)
                .border_1()
                .border_color(theme.tile_edge)
                .text_size(px(12.5))
                .child(self.context.favicons.render_page(
                    "composer-chip",
                    &bang.url,
                    image.as_ref(),
                    crate::favicons::Ground::of(&theme),
                    16.,
                ))
                .child(bang.text.clone())
                .into_any_element()
        } else {
            svg()
                .path(icons::SEARCH)
                .size(px(18.))
                .flex_none()
                .text_color(theme.ink_3)
                .into_any_element()
        };

        div()
            .size_full()
            .when(self.engine.is_mock(), |bar| {
                bar.h(px((bar_height(self.list_height()) + 2 * MARGIN) as f32))
            })
            .relative()
            // Room for the shadow. A click here is a click outside the bar.
            .p(px(MARGIN as f32))
            .children(glass_shadow(
                MARGIN as f32,
                BAR_WIDTH as f32,
                bar_height(self.list_height()) as f32,
                BAR_RADIUS,
                theme.glass_shadow.clone(),
            ))
            .font_family(theme::FONT)
            .text_size(px(13.))
            .line_height(px(17.))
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
                    .on_action(cx.listener(|this, _: &AcceptCompletion, _, cx| this.on_tab(cx)))
                    // The field lets these through only while it is empty.
                    .on_action(cx.listener(|this, _: &text_input::Left, _, cx| {
                        this.move_along_tiles(false, cx)
                    }))
                    .on_action(cx.listener(|this, _: &text_input::Right, _, cx| {
                        this.move_along_tiles(true, cx)
                    }))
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
                    .px(px(PADDING as f32))
                    .pb(px(PADDING as f32))
                    .rounded(px(BAR_RADIUS))
                    .when(self.view.is_none(), |bar| {
                        bar.occlude().relative().child(crate::overlay::body(
                            "command-bar",
                            BAR_RADIUS,
                            BLUR,
                        ))
                    })
                    // The glass: a tint over the page the engine blurred, with
                    // the design's hairline as its edge.
                    .bg(if self.engine.is_mock() {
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
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .text_size(px(17.))
                            .line_height(px(24.))
                            .child(lead)
                            .child(div().flex_1().min_w_0().child(self.input.clone()))
                            .when(attach_tab, |row| {
                                row.child(
                                    div()
                                        .id("remove-ask-tab")
                                        .flex_none()
                                        .cursor_pointer()
                                        .rounded(px(6.))
                                        .px(px(8.))
                                        .bg(theme.fill)
                                        .hover(|style| style.bg(theme.fill_hover))
                                        .text_size(px(12.))
                                        .text_color(theme.ink_2)
                                        .child("This tab ×")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.context.ask_tab = None;
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(self.render_destination()),
                    )
                    .when(!list.is_empty(), |bar| {
                        bar.child(div().h(px(1.)).flex_none().bg(theme.line))
                            .child(div().h(px(LIST_GAP as f32 - 1.)).flex_none())
                            .child(
                                div()
                                    .id("list")
                                    .h(px(self.list_height() as f32))
                                    .flex_none()
                                    .flex()
                                    .flex_col()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    .children(list),
                            )
                    })
                    .child(div().flex_1())
                    .child(
                        div()
                            .h(px(FOOTER_HEIGHT as f32))
                            .flex_none()
                            .px(px(10.))
                            .pt(px(8.))
                            .flex()
                            .items_center()
                            .gap(px(16.))
                            .border_t_1()
                            .border_color(theme.line)
                            .text_size(px(11.5))
                            .text_color(theme.ink_2)
                            .children(hints.into_iter().map(|(key, label)| hint(key, label)))
                            .child(div().flex_1())
                            .when(!simple_footer, |footer| {
                                footer.child(if self.commands_mode {
                                    div().child(right)
                                } else {
                                    hint("esc", "Close")
                                })
                            }),
                    ),
            )
            .with_animation("command-bar-in", motion::pop_in(), |bar, t| {
                let t = motion::pop(t);
                bar.opacity(t.clamp(0., 1.))
                    .relative()
                    .top(px(motion::mix(-8., 0., t)))
            })
    }
}
