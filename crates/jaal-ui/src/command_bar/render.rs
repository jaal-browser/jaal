//! The composer's look: docs/design/2026-12-07-polish.md, part 3. One
//! column of text: the field's icon, every row's icon and the chips line up
//! on the same left edge, and each row says on its right what it is.

use gpui::{AnimationExt, AnyElement, Context, Window, div, prelude::*, px, svg};
use jaal_engine::Tab;

use super::{
    AcceptCompletion, AskDraft, BAR_RADIUS, BAR_WIDTH, BLUR, BarMode, CONTEXT, ChooseModel,
    CommandBar, Disposition, FOOTER_HEIGHT, INPUT_HEIGHT, LIST_PADDING, MARGIN, OpenInBackground,
    OpenInNewTab, SearchLibrary, SelectNext, SelectPrevious, TILE_GAP, TILE_ROW_PADDING,
    TILE_WIDTH, bar_height, glass_shadow,
};
use crate::bar_model::{self, Block, Chip, Lead, Pick, Row, Tile};
use crate::theme::{self, TypeScale, radius, size, space};
use crate::{icons, motion, text_input, ui};

/// The field's icon and every row's icon share this left edge.
const ROW_PADDING: f32 = space::S2;
/// Where row text starts, from the list's edge: icon slot and gap.
const TEXT_LEFT: f32 = ROW_PADDING + size::ICON + space::S3;
const TILE_HEIGHT: f32 = 44.;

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
    /// one. The footer says what Enter does.
    fn trailing(&self, row: &Row, selected: bool) -> AnyElement {
        let theme = &self.theme;
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .caption()
            .text_color(if selected { theme.ink_2 } else { theme.ink_3 })
            .when(!row.kind.is_empty(), |end| end.child(row.kind.clone()))
            .when(!row.keys.is_empty(), |end| {
                end.child(ui::keycap(row.keys, theme))
            })
            .into_any_element()
    }

    fn render_row(&self, row: &Row, top: bool, selected: bool) -> gpui::Div {
        let theme = &self.theme;
        let text = if top {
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
                            .child(row.detail.clone()),
                    )
                })
        } else {
            let mut detail = div()
                .min_w_0()
                .max_w(gpui::relative(0.45))
                .truncate()
                .caption()
                .text_color(theme.ink_3)
                .child(row.detail.clone());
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
            .when(!selected, |row| {
                row.hover(|style| style.bg(theme.fill_hover))
            })
            .child(self.lead(&row.lead))
            .child(text)
            .child(self.trailing(row, selected))
    }

    fn render_chip(&self, chip: &Chip, selected: bool) -> gpui::Div {
        let theme = &self.theme;
        div()
            .h(px(24.))
            .flex_none()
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
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(space::S1))
            .child(
                div()
                    .w_full()
                    .h(px(TILE_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(radius::MEDIUM + 2.))
                    .bg(if selected { theme.selected } else { theme.tile })
                    .border_1()
                    .border_color(if selected {
                        theme.accent
                    } else {
                        theme.tile_edge
                    })
                    .hover(|style| style.bg(theme.tile_hover))
                    .child(self.page_icon("composer-tile", url, tab, size::ICON + 2.)),
            )
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .caption()
                    .text_color(if selected { theme.ink } else { theme.ink_2 })
                    .child(tile.title.clone()),
            )
    }

    /// The tabs this Ask takes, as chips at the field's right end: the
    /// This tab chip, then each `@` tab, two at most and a count for more.
    fn context_chips(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let mut tabs: Vec<(Tab, String, String)> = Vec::new();
        if let Some(tab) = self.context.ask_tab {
            let url = self
                .context
                .close_targets
                .iter()
                .find(|open| open.tab == tab)
                .map(|open| open.url.clone())
                .unwrap_or_default();
            tabs.push((tab, "This tab".into(), url));
        }
        tabs.extend(self.mentions.iter().map(|open| {
            let title = if open.title.is_empty() {
                crate::shell::split_url(&open.url).0
            } else {
                open.title.clone()
            };
            (open.tab, title, open.url.clone())
        }));
        let more = tabs.len().saturating_sub(2);
        let mut chips: Vec<AnyElement> = tabs
            .into_iter()
            .take(2)
            .map(|(tab, title, url)| {
                div()
                    .id(("context-chip", tab.raw().slot as usize))
                    .h(px(24.))
                    .max_w(px(150.))
                    .flex_none()
                    .pl(px(space::S1 + 2.))
                    .pr(px(space::S1 / 2.))
                    .flex()
                    .items_center()
                    .gap(px(space::S1 + 2.))
                    .rounded(px(radius::SMALL))
                    .bg(theme.fill)
                    .caption()
                    .text_color(theme.ink_2)
                    .child(self.page_icon("composer-chip", &url, Some(tab), 14.))
                    .child(div().min_w_0().truncate().child(title))
                    .child(
                        div()
                            .id(("remove-context", tab.raw().slot as usize))
                            .size(px(18.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(radius::SMALL - 2.))
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.fill_press))
                            .child(
                                svg()
                                    .path(icons::CLOSE)
                                    .size(px(12.))
                                    .text_color(theme.ink_3),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.remove_context(tab, cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        if more > 0 {
            chips.push(
                ui::chip(format!("+{more}"), theme)
                    .h(px(24.))
                    .into_any_element(),
            );
        }
        chips
    }

    /// The model this thread will use; a click or Ctrl+Shift+M lists the
    /// others.
    fn model_chip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = &self.theme;
        let choice = self.current_model();
        if self.no_provider() {
            return None;
        }
        let choosable = self.choices().len() > 1;
        Some(
            div()
                .id("model-chip")
                .h(px(24.))
                .flex_none()
                .px(px(space::S2))
                .flex()
                .items_center()
                .gap(px(space::S1 + 2.))
                .rounded(px(radius::SMALL))
                .caption()
                .text_color(theme.ink_2)
                .when(self.choosing_model, |chip| chip.bg(theme.selected))
                .when(choosable, |chip| {
                    chip.cursor_pointer()
                        .hover(|style| style.bg(theme.fill_hover))
                        .on_click(cx.listener(|this, _, _, cx| this.choose_model(cx)))
                })
                .child(crate::ai::model_menu::logo(
                    &choice.provider,
                    theme.dark,
                    14.,
                ))
                .child(self.model_name(&choice))
                .when(choosable, |chip| {
                    chip.child(
                        svg()
                            .path(icons::DOWN)
                            .size(px(12.))
                            .text_color(theme.ink_3),
                    )
                })
                .into_any_element(),
        )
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
        if self.commands_mode {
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
                .child(ui::icon(
                    if self.mention.is_some() {
                        icons::PLUS
                    } else {
                        icons::SEARCH
                    },
                    theme.ink_3,
                ))
                .into_any_element()
        }
    }

    /// Under the list: what Enter does on the selected row, and that
    /// Ctrl+Enter asks the model on the chip.
    fn footer(&self) -> gpui::Div {
        let theme = &self.theme;
        let hint = |keys: &'static str, word: String| {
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
        let ask_word = if self.no_provider() {
            "Ask".to_owned()
        } else {
            format!("Ask {}", self.model_name(&self.current_model()))
        };
        let enter = picked.as_ref().map(|pick| match pick {
            Pick::Ask(_) => ask_word.clone(),
            _ => action_word(pick, kind, self.context.mode),
        });
        let can_ask = self.context.ai_available
            && !self.commands_mode
            && !self.choosing_model
            && !self.needs_provider
            && !matches!(picked, Some(Pick::Ask(_)));
        let left = if self.mention.is_some() {
            Some(hint("Esc", "Done adding tabs".into()))
        } else if self.typed.is_empty() && !self.commands_mode && !self.choosing_model {
            Some(hint(">", "Commands".into()))
        } else {
            None
        };
        div()
            .h(px(FOOTER_HEIGHT as f32))
            .flex_none()
            .px(px(LIST_PADDING as f32 + ROW_PADDING))
            .flex()
            .items_center()
            .gap(px(space::S3))
            .caption()
            .text_color(theme.ink_3)
            .children(left)
            .child(div().flex_1())
            .when_some(enter.filter(|word| !word.is_empty()), |footer, word| {
                footer.child(hint("\u{21b5}", word))
            })
            .when(can_ask, |footer| {
                footer
                    .child("\u{b7}")
                    .child(hint("Ctrl \u{21b5}", ask_word.clone()))
            })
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
        Pick::Go(_) | Pick::OpenSite(..) if mode != BarMode::NewTab => "Open here",
        Pick::Go(_) | Pick::OpenSite(..) => "Open",
        Pick::Reopen(_) => "Reopen",
        Pick::Run(_) => "Run",
        Pick::Mention(_) | Pick::MentionAll(_) => "Add",
        Pick::Model(_) => "Use for this thread",
        Pick::MakeDefault(_) => "Make default",
        Pick::ConnectAi => "Open Settings",
        Pick::OpenLibrary(..) => "Open the Library",
    }
    .into()
}

impl CommandBar {
    /// The model list's rows, from the menu Settings › AI uses too.
    fn model_menu_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let usable: Vec<&crate::ai::providers::Instance> = self.context.providers.iter().collect();
        let current = self.current_model();
        let bar = cx.entity().downgrade();
        crate::ai::model_menu::Menu {
            theme: &self.theme,
            usable: &usable,
            current: Some(&current),
            small: false,
            follow_default: false,
            prefix: "composer-model",
            trace: |_| None,
        }
        .rows(std::rc::Rc::new(move |pick, _, cx| {
            if let Some(choice) = pick {
                let _ = bar.update(cx, |bar, cx| bar.pick_model(choice, cx));
            }
        }))
    }

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn render_list(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        // The model list's headers and models come drawn, in block order.
        let mut menu = if self.choosing_model {
            self.model_menu_rows(cx)
        } else {
            Vec::new()
        }
        .into_iter();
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
                        .when(!selected, |card| {
                            card.hover(|style| style.bg(theme.fill_hover))
                        })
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
                        .child(self.trailing(row, selected));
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
                            .mx(px(-LIST_PADDING as f32))
                            .flex_none()
                            .bg(theme.line)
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
                Block::Tiles(tiles) => {
                    let mut row = div()
                        .h(px(bar_model::TILES_HEIGHT as f32))
                        .flex_none()
                        .pt(px(space::S2))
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
                Block::Group(_) if self.choosing_model => list.extend(menu.next()),
                Block::Choice(_) => {
                    let at = next();
                    list.push(
                        div()
                            .id(("pick", at))
                            .flex_none()
                            .rounded(px(radius::MEDIUM))
                            // The arrows' place; the menu checks the pick.
                            .when(self.selected == Some(at), |row| row.bg(theme.fill_hover))
                            .children(menu.next())
                            .into_any_element(),
                    );
                }
                Block::Section(_) | Block::Group(_) => list.push(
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
                        .child(match block {
                            Block::Group(title) => title.clone(),
                            Block::Section(title) => (*title).to_owned(),
                            _ => String::new(),
                        })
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
        let ask_route = self.on_ask_route() && self.context.ai_available;
        let context_chips = if ask_route {
            self.context_chips(cx)
        } else {
            Vec::new()
        };
        // The model is always in view where Ask is: Ctrl+Enter uses it.
        let model_chip = (self.context.ai_available && !self.commands_mode)
            .then(|| self.model_chip(cx))
            .flatten();
        let footer = self.footer();
        let height = bar_height(self.list_height()) as f32;

        div()
            .size_full()
            .when(self.engine.is_mock(), |bar| {
                bar.h(px(height + 2. * MARGIN as f32))
            })
            .relative()
            // Room for the shadow. A click here is a click outside the bar.
            .p(px(MARGIN as f32))
            .children(glass_shadow(
                MARGIN as f32,
                BAR_WIDTH as f32,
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
                    .on_action(cx.listener(|this, _: &ChooseModel, _, cx| this.choose_model(cx)))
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
                        theme.bar_fill()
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
                            .children(context_chips)
                            .children(model_chip),
                    )
                    .when(!list.is_empty(), |bar| {
                        bar.child(div().h(px(1.)).flex_none().bg(theme.line)).child(
                            div()
                                .id("list")
                                .h(px(self.list_height() as f32 + 2. * LIST_PADDING as f32))
                                .flex_none()
                                .p(px(LIST_PADDING as f32))
                                .flex()
                                .flex_col()
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .children(list),
                        )
                    })
                    .child(div().flex_1())
                    .child(div().h(px(1.)).flex_none().bg(theme.line))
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
