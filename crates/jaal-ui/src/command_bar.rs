//! The engine blurs the page in Chromium's compositor because GPUI cannot
//! read the page's pixels.

mod ask;
mod render;
mod suggestions;

use crate::ai::providers::{Choice, Instance};
use crate::bar_model::{self, ActiveTab, Block, Command, OpenTab, Pick, Results, Resume, Site};
use crate::composer::{self, BangChip, Catalog, Entry, Learning};
use crate::favicons::Favicons;
use crate::log;
use crate::shell::Shell;
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::Theme;
pub(crate) use ask::AskContext;
use gpui::{
    App, Bounds, Context, Entity, Focusable, KeyBinding, Subscription, Task, WeakEntity, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, actions,
    div, point, prelude::*, px, size,
};
use jaal_engine::NativeView;
use jaal_engine::{Engine, Placement, Suggestions, ViewOptions};

pub const BAR_WIDTH: i32 = 620;
// The shadow is dropped 28 DIPs down and fades out over three deviations of
// 32 DIPs, so it ends 124 DIPs below the bar. Anything less than this clips
// it at the window's edge.
const MARGIN: i32 = 128;
const BAR_TOP: i32 = 104;
const BAR_RADIUS: f32 = 12.;
const BLUR: f32 = 28.;

const INPUT_HEIGHT: i32 = 52;
/// Under a hairline: what Enter and Ctrl+Enter do.
const FOOTER_HEIGHT: i32 = 32;
/// Around the list, inside the glass: the rows' selection keeps this much
/// of the bar's edge, so its radius is the bar's less this.
const LIST_PADDING: i32 = 4;
const MAX_LIST_HEIGHT: i32 = 9 * bar_model::ROW_HEIGHT;
const TILE_ROW_PADDING: i32 = 8;
const TILE_GAP: i32 = 8;
const TILE_COLUMNS: i32 = bar_model::MAX_TILES as i32;
const TILE_ROW_WIDTH: i32 = BAR_WIDTH - 2 * (1 + LIST_PADDING + TILE_ROW_PADDING);
const TILE_WIDTH: f32 =
    (TILE_ROW_WIDTH - (TILE_COLUMNS - 1) * TILE_GAP) as f32 / TILE_COLUMNS as f32;

actions!(
    command_bar,
    [
        SelectNext,
        SelectPrevious,
        AcceptCompletion,
        OpenInNewTab,
        OpenInBackground,
        AskDraft,
        SearchLibrary,
        ChooseModel
    ]
);

const CONTEXT: &str = "CommandBar";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, Some(CONTEXT)),
        KeyBinding::new("up", SelectPrevious, Some(CONTEXT)),
        KeyBinding::new("alt-enter", OpenInNewTab, Some(CONTEXT)),
        KeyBinding::new("shift-enter", OpenInBackground, Some(CONTEXT)),
        KeyBinding::new("secondary-enter", AskDraft, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-enter", SearchLibrary, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-m", ChooseModel, Some(CONTEXT)),
        // The field has no Tab of its own, so it reaches the bar.
        KeyBinding::new("tab", AcceptCompletion, Some(CONTEXT)),
    ]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarMode {
    /// Ctrl+T: in a new tab, in the active space.
    NewTab,
    /// Ctrl+L or the sidebar's address: in this tab, starting from its
    /// address.
    ThisTab,
    /// Ctrl+K: in this tab, starting empty.
    Navigate,
}

pub(crate) struct BarContext {
    pub ai_available: bool,
    pub mode: BarMode,
    /// The window's open tabs, without the active one when the bar loads
    /// into it.
    pub tabs: Vec<OpenTab>,
    pub close_targets: Vec<OpenTab>,
    pub catalog: std::rc::Rc<Catalog>,
    pub learning: Learning,
    pub library: Vec<Entry>,
    pub favicons: Favicons,
    pub sites: Vec<Site>,
    pub resume: Vec<Resume>,
    pub commands: Vec<Command>,
    pub this_tab: Option<ActiveTab>,
    pub ask_tab: Option<jaal_engine::Tab>,
    /// The signed-in providers a thread may use, with their models.
    pub providers: Vec<Instance>,
    /// The provider list has been read: an empty `providers` means none
    /// is signed in, not that jaal hasn't looked yet.
    pub providers_known: bool,
    /// What a new thread runs on: the space's model or the default.
    pub default_model: Choice,
}

/// The field, then under a hairline the list in its padding, then under
/// another the footer, inside the glass's 1 DIP edge.
pub fn bar_height(list: i32) -> i32 {
    let list = if list == 0 {
        0
    } else {
        1 + 2 * LIST_PADDING + list
    };
    2 + INPUT_HEIGHT + list + 1 + FOOTER_HEIGHT
}

fn view_options(list: i32, (page_left, page_right): (i32, i32)) -> ViewOptions {
    ViewOptions {
        placement: Placement {
            // Both page edges and a width center the bar between them.
            left: Some(page_left),
            right: Some(page_right),
            width: Some(BAR_WIDTH + 2 * MARGIN),
            top: Some(BAR_TOP - MARGIN),
            height: Some(bar_height(list) + 2 * MARGIN),
            bottom: None,
        },
        visible: true,
        backdrop_blur: BLUR,
        backdrop_inset: MARGIN,
        backdrop_corner_radius: BAR_RADIUS,
    }
}

pub struct CommandBar {
    shell: WeakEntity<Shell>,
    engine: Engine,
    engine_window: jaal_engine::Window,
    view: Option<NativeView>,
    context: BarContext,
    input: Entity<TextInput>,
    typed: String,
    completion: String,
    learning_prefix: Option<String>,
    /// Ctrl+L's address, still as it was: Enter loads it again.
    original_address_selected: bool,
    commands_mode: bool,
    /// The last edit took text away: Chrome is asked not to complete.
    prevent_inline: bool,
    /// Chrome's latest suggestions, which may be for text typed earlier.
    suggestions: Suggestions,
    suggest_task: Option<Task<()>>,
    results: Results,
    bang: Option<BangChip>,
    bang_icon: Option<std::sync::Arc<gpui::RenderImage>>,
    can_promote_chrome: bool,
    manual_selection: bool,
    draft_route: Option<&'static str>,
    /// Tabs given to the thread with `@`.
    mentions: Vec<OpenTab>,
    /// The words after an `@` being typed: the list shows open tabs.
    mention: Option<String>,
    /// The model chip's pick for this thread; None is the default.
    model: Option<Choice>,
    /// The model chip was clicked: the list shows the models.
    choosing_model: bool,
    /// Ctrl+Enter with no provider signed in: the list offers Settings › AI.
    needs_provider: bool,
    scroll: gpui::ScrollHandle,
    selected: Option<usize>,
    logged_commands: String,
    theme: Theme,
    page_insets: (i32, i32),
    // The engine shows the window before it receives focus.
    was_window_active: bool,
    _subscriptions: Vec<Subscription>,
}

impl CommandBar {
    #[expect(clippy::too_many_arguments, reason = "predates the slop gates")]
    pub(crate) fn open(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        context: BarContext,
        theme: Theme,
        page_insets: (i32, i32),
        owned: bool,
        cx: &mut App,
    ) -> Option<(WindowHandle<CommandBar>, NativeView)> {
        let bar = cx
            .open_window(
                child_window_options(BAR_WIDTH + 2 * MARGIN, bar_height(0) + 2 * MARGIN),
                |window, cx| {
                    cx.new(|cx| {
                        CommandBar::new(
                            shell,
                            engine,
                            engine_window,
                            context,
                            theme,
                            page_insets,
                            false,
                            window,
                            cx,
                        )
                    })
                },
            )
            .map_err(|error| log(&format!("ui: command bar window: {error}")))
            .ok()?;
        let (view, list) = bar
            .update(cx, |bar, window, _| {
                // Focus goes into the bar as it opens. The window takes
                // keyboard focus from the page once the engine has shown it.
                if !owned {
                    crate::activate(window);
                }
                (
                    bar.view.expect("dedicated command bar view"),
                    bar.list_height(),
                )
            })
            .ok()?;
        let options = view_options(list, page_insets);
        let attached = if owned {
            engine.attach_overlay_popup(engine_window, view, options, false)
        } else {
            engine.attach_view(engine_window, view, options)
        };
        if let Err(error) = attached {
            let _ = bar.update(cx, |_, window, _| window.remove_window());
            log(&format!("ui: attach command bar: {error}"));
            return None;
        }
        Some((bar, view))
    }

    #[expect(clippy::too_many_arguments, reason = "predates the slop gates")]
    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    pub(crate) fn new(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        context: BarContext,
        theme: Theme,
        page_insets: (i32, i32),
        shared: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ask = context.ai_available;
        let input = cx.new(|cx| {
            TextInput::new(
                bar_model::placeholder_with_ask(false, ask),
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            )
        });
        let original_address_selected =
            context.mode == BarMode::ThisTab && context.this_tab.is_some();
        if let (true, Some(this_tab)) = (original_address_selected, &context.this_tab) {
            let url = this_tab.url.clone();
            input.update(cx, |input, cx| {
                let all = 0..url.len();
                input.set_text_selecting(url.clone(), all, cx)
            });
            log(&format!(
                "ui: bar field \"{}\" selected 0..{}",
                this_tab.url,
                this_tab.url.len()
            ));
        }
        window.focus(&input.read(cx).focus_handle(cx));
        let subscriptions = vec![
            cx.subscribe_in(
                &input,
                window,
                |this, input, event: &TextInputEvent, _, cx| match event {
                    TextInputEvent::Changed(text) => {
                        let deleted = input.read(cx).last_edit_deleted();
                        this.on_typed(text, deleted, cx)
                    }
                    TextInputEvent::Submit(_) => this.accept(Disposition::Current, cx),
                    TextInputEvent::Cancel => this.cancel(cx),
                },
            ),
            // Right or End at the end of a completion takes it, as Tab does.
            cx.observe(&input, |this, input, cx| {
                let input = input.read(cx);
                let full = format!("{}{}", this.typed, this.completion);
                if !this.completion.is_empty()
                    && input.text() == full
                    && input.selected_range() == (full.len()..full.len())
                {
                    this.take_completion(cx);
                }
            }),
            // Clicking anywhere else takes keyboard focus away, which closes
            // the bar. Focus is already where the user put it.
            cx.observe_window_activation(window, |this, window, cx| {
                if this.was_window_active && !window.is_window_active() {
                    this.close(false, cx);
                }
                this.was_window_active = window.is_window_active();
            }),
        ];
        let mut bar = Self {
            shell,
            engine,
            engine_window,
            view: (!shared).then(|| {
                if engine.is_mock() {
                    NativeView::from_raw(std::ptr::null_mut())
                } else {
                    crate::native_view(window)
                }
            }),
            context,
            input,
            typed: String::new(),
            completion: String::new(),
            learning_prefix: None,
            original_address_selected,
            commands_mode: false,
            prevent_inline: false,
            suggestions: Suggestions::default(),
            suggest_task: None,
            results: Results::default(),
            bang: None,
            bang_icon: None,
            can_promote_chrome: false,
            manual_selection: false,
            draft_route: None,
            mentions: Vec::new(),
            mention: None,
            model: None,
            choosing_model: false,
            needs_provider: false,
            scroll: gpui::ScrollHandle::new(),
            selected: None,
            logged_commands: String::new(),
            theme,
            page_insets,
            was_window_active: false,
            _subscriptions: subscriptions,
        };
        bar.results = bar.list();
        bar.selected = (!original_address_selected && !bar.results.picks().is_empty()).then_some(0);
        if !original_address_selected {
            let titles = |blocks: &[Block], tiles: bool| -> Vec<String> {
                blocks
                    .iter()
                    .flat_map(|block| match block {
                        Block::Tiles(list) if tiles => {
                            list.iter().map(|tile| tile.title.clone()).collect()
                        }
                        Block::Row(row) if !tiles => vec![row.title.clone()],
                        _ => Vec::new(),
                    })
                    .collect()
            };
            log(&format!(
                "ui: bar empty: tiles [{}], continue [{}]",
                titles(&bar.results.blocks, true).join(", "),
                titles(&bar.results.blocks, false).join(", ")
            ));
        }
        bar
    }

    fn list_height(&self) -> i32 {
        self.results.height().min(MAX_LIST_HEIGHT)
    }

    pub(crate) fn placement(&self, page_insets: (i32, i32)) -> Placement {
        view_options(self.list_height(), page_insets).placement
    }

    fn reveal_selected(&self) {
        if let Some(index) = self.selected {
            self.scroll
                .scroll_to_item(self.results.block_of(index).unwrap_or(0));
        }
    }

    fn list(&mut self) -> Results {
        self.can_promote_chrome = false;
        if self.choosing_model {
            self.set_bang(None);
            return self.model_list();
        }
        if self.needs_provider {
            self.set_bang(None);
            return Results {
                blocks: vec![Block::Row(bar_model::Row {
                    pick: Pick::ConnectAi,
                    lead: bar_model::Lead::Glyph(crate::icons::SPARKLE),
                    title: "Connect ChatGPT or Claude".into(),
                    detail: "Settings \u{203a} AI. Your prompt waits here.".into(),
                    kind: String::new(),
                    keys: "",
                    fill: String::new(),
                })],
            };
        }
        if let Some(query) = self.mention.clone() {
            self.set_bang(None);
            return composer::mention_rows(
                &query,
                &self.context.close_targets,
                &self.mentioned(),
                self.context.this_tab.as_ref().map(|this_tab| this_tab.tab),
            );
        }
        if self.commands_mode {
            self.set_bang(None);
            if let Some(settings) = bar_model::for_setting(&self.typed) {
                return settings;
            }
            let mut commands = bar_model::for_commands(&self.typed, &self.context.commands);
            if let Some(row) = composer::close_tabs(
                &self.typed.trim().to_lowercase(),
                &self.context.close_targets,
            ) {
                commands
                    .blocks
                    .retain(|block| !matches!(block, Block::Note(_)));
                commands.blocks.insert(0, Block::Row(row));
            }
            return commands;
        }
        if self.original_address_selected
            && let Some(this_tab) = &self.context.this_tab
        {
            return bar_model::for_this_tab(this_tab.tab, &this_tab.url, this_tab.in_today);
        }
        if self.typed.trim().is_empty() {
            self.set_bang(None);
            let mut results = bar_model::for_nothing(&self.context.sites, &self.context.resume);
            results
                .blocks
                .push(Block::Library(bar_model::open_library_row()));
            return results;
        }
        let ranked = composer::rank(composer::Query {
            text: &self.typed,
            tabs: &self.context.tabs,
            close_targets: &self.context.close_targets,
            commands: &self.context.commands,
            catalog: &self.context.catalog,
            library: &self.context.library,
            learning: &self.context.learning,
            this_tab: self.context.mode != BarMode::NewTab,
            allow_ask: self.context.ai_available,
            now: crate::library::now(),
        });
        self.set_bang(ranked.bang);
        self.can_promote_chrome = ranked.can_promote_chrome;
        ranked.results
    }

    fn set_bang(&mut self, bang: Option<BangChip>) {
        if self.bang.as_ref().map(|chip| &chip.url) != bang.as_ref().map(|chip| &chip.url) {
            self.bang_icon = bang
                .as_ref()
                .and_then(|chip| composer::builtin_icon(&chip.url));
        }
        self.bang = bang;
    }

    fn on_typed(&mut self, text: &str, deleted: bool, cx: &mut Context<Self>) {
        self.original_address_selected = false;
        self.learning_prefix = None;
        let mut text = text.to_string();
        if !self.commands_mode && text.starts_with('>') {
            // `>` turns the bar into the command list; the field keeps what
            // follows it.
            self.commands_mode = true;
            text.remove(0);
            let rest = text.clone();
            self.input.update(cx, |input, cx| input.set_text(rest, cx));
            self.update_placeholder(cx);
            log("ui: bar commands mode");
        } else if self.commands_mode && deleted && text.is_empty() && self.typed.is_empty() {
            // Backspace in the empty field leaves the commands.
            self.commands_mode = false;
            self.update_placeholder(cx);
            log("ui: bar left commands mode");
        }
        if deleted && self.suggestions.text == text {
            // Chrome's answer for this text was asked with inline
            // completion; until it answers again without, its top hit is
            // the page just deleted from the field.
            self.suggestions = Suggestions::default();
        }
        if text.trim().is_empty() || self.commands_mode {
            self.draft_route = None;
        }
        // Backspace in the empty field takes back the last tab given.
        if !self.commands_mode && deleted && text.is_empty() && self.typed.is_empty() {
            if let Some(open) = self.mentions.pop() {
                log(&format!("ui: bar removed {:?}", open.title));
            } else if self.on_ask_route() {
                self.context.ask_tab = None;
            }
        }
        // `@` at the start of the last word lists the open tabs.
        self.mention = (!self.commands_mode && self.context.ai_available)
            .then(|| composer::mention_query(&text))
            .flatten()
            .map(str::to_owned);
        self.choosing_model = false;
        self.needs_provider = false;
        let carried = if deleted || self.commands_mode {
            String::new()
        } else {
            bar_model::carry_completion(&self.typed, &self.completion, &text)
        };
        self.typed = text;
        self.completion = String::new();
        let caret_at_end = self.input.read(cx).selected_range().start >= self.typed.len();
        self.prevent_inline = deleted || !caret_at_end;
        self.manual_selection = false;
        self.selected = Some(0);
        self.show_results(cx);
        self.show_local_completion(carried, cx);
        if let Some(top) = self.results.top_hit() {
            log(&format!(
                "ui: composer local {} {:?} {}",
                top.kind, top.title, top.detail
            ));
        }
        self.ask_chrome(cx);
    }

    fn show_local_completion(&mut self, carried: String, cx: &mut Context<Self>) {
        if !self.prevent_inline && !self.commands_mode && self.selected == Some(0) {
            let suffix = self
                .results
                .fill(0)
                .filter(|_| !matches!(self.results.kind_at(0), Some("Search")))
                .and_then(|fill| composer::suffix(&self.typed, fill))
                .map_or_else(
                    || {
                        if self.can_promote_chrome {
                            carried
                        } else {
                            String::new()
                        }
                    },
                    str::to_owned,
                );
            self.show_completion(suffix, cx);
        }
    }

    pub(crate) fn buffered_input(
        &mut self,
        text: &str,
        key: jaal_engine::Key,
        cx: &mut Context<Self>,
    ) -> bool {
        match key.code {
            13 => {
                let disposition = if key.ctrl {
                    Disposition::Ask
                } else if key.shift {
                    Disposition::Background
                } else if key.alt {
                    Disposition::NewTab
                } else {
                    Disposition::Current
                };
                self.accept(disposition, cx);
                true
            }
            27 => {
                self.cancel(cx);
                true
            }
            8 => {
                use unicode_segmentation::UnicodeSegmentation;
                let mut typed = self.typed.clone();
                if let Some((at, _)) = typed.grapheme_indices(true).next_back() {
                    typed.truncate(at);
                }
                self.input
                    .update(cx, |input, cx| input.set_text(typed.clone(), cx));
                self.on_typed(&typed, true, cx);
                false
            }
            _ if !text.is_empty() => {
                let typed = format!("{}{text}", self.typed);
                self.input
                    .update(cx, |input, cx| input.set_text(typed.clone(), cx));
                self.on_typed(&typed, false, cx);
                false
            }
            _ => false,
        }
    }

    pub(crate) fn set_catalog(&mut self, catalog: std::rc::Rc<Catalog>, cx: &mut Context<Self>) {
        self.context.catalog = catalog;
        if self.typed.trim().is_empty() || self.commands_mode || self.original_address_selected {
            return;
        }
        let previous_bang = self.bang.clone();
        let can_promote = self.can_promote_chrome;
        let results = self.list();
        let resolved_bang = previous_bang != self.bang && self.bang.is_some();
        let resolved_address = can_promote
            && !self.can_promote_chrome
            && results
                .fill(0)
                .and_then(|full| composer::suffix(&self.typed, full))
                .is_some();
        // A provisional default can finish resolving while the user is
        // still on it. Once the user moves, append below existing choices.
        let before = self.list_height();
        if (resolved_bang || resolved_address)
            && !self.manual_selection
            && self.draft_route.is_none()
        {
            self.results = results;
            self.show_local_completion(String::new(), cx);
        } else {
            self.can_promote_chrome = can_promote;
            self.append_suggestions(results);
        }
        self.update_view(before, cx);
    }

    fn update_placeholder(&self, cx: &mut Context<Self>) {
        let prompt = bar_model::placeholder_with_ask(self.commands_mode, self.context.ai_available);
        self.input
            .update(cx, |input, cx| input.set_placeholder(prompt, cx));
        log(&format!("ui: bar placeholder {prompt}"));
    }

    fn ask_chrome(&mut self, cx: &mut Context<Self>) {
        self.suggest_task = None;
        let local_only = self.results.top_hit().is_some_and(|row| {
            matches!(row.kind.as_str(), "Command" | "Space" | "Ask")
                || (row.kind == "Search" && matches!(row.lead, bar_model::Lead::Page { .. }))
        });
        if self.commands_mode
            || self.typed.trim().is_empty()
            || local_only
            || self
                .typed
                .split_whitespace()
                .any(|word| word.starts_with('!'))
        {
            let _ = self.engine.stop_suggesting(self.engine_window);
            return;
        }
        // Chromium starts its providers synchronously. Let the local list
        // paint first, and skip requests superseded by the next keystroke.
        self.suggest_task = Some(cx.spawn(async move |bar, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(20))
                .await;
            let _ = bar.update(cx, |bar, _| {
                if let Err(error) = bar.engine.suggest(
                    bar.engine_window,
                    &bar.typed,
                    bar.typed.len(),
                    bar.prevent_inline,
                ) {
                    log(&format!("ui: suggestions: {error}"));
                }
            });
        }));
    }

    fn show_completion(&mut self, completion: String, cx: &mut Context<Self>) {
        if completion == self.completion {
            return;
        }
        let shown = format!("{}{}", self.typed, self.completion);
        let field = self.input.read(cx);
        // Only while the field still shows what the bar put there: the user
        // may have moved the caret or selected something else meanwhile.
        if field.text() != shown || field.selected_range().start < self.typed.len() {
            return;
        }
        self.completion = completion;
        let full = format!("{}{}", self.typed, self.completion);
        let selected = self.typed.len()..full.len();
        log(&format!(
            "ui: bar field \"{full}\" selected {}..{}",
            selected.start, selected.end
        ));
        self.input
            .update(cx, |input, cx| input.set_text_selecting(full, selected, cx));
    }

    /// Tab, Right or End took the completion: the field holds the whole of
    /// it, and Chrome is asked again for that.
    fn take_completion(&mut self, cx: &mut Context<Self>) {
        self.learning_prefix
            .get_or_insert_with(|| self.typed.clone());
        self.typed = format!("{}{}", self.typed, self.completion);
        self.completion = String::new();
        log(&format!("ui: bar took the completion \"{}\"", self.typed));
        let full = self.typed.clone();
        self.input.update(cx, |input, cx| input.set_text(full, cx));
        self.prevent_inline = true;
        self.show_results(cx);
        self.ask_chrome(cx);
    }

    /// Tab: takes the completion, or fills in the selected entry's address.
    fn on_tab(&mut self, cx: &mut Context<Self>) {
        if !self.completion.is_empty() {
            return self.take_completion(cx);
        }
        let Some(fill) = self
            .selected
            .and_then(|index| self.results.fill(index))
            .map(str::to_string)
        else {
            return;
        };
        self.original_address_selected = false;
        self.learning_prefix
            .get_or_insert_with(|| self.typed.clone());
        self.typed = fill.clone();
        self.input.update(cx, |input, cx| input.set_text(fill, cx));
        self.prevent_inline = true;
        self.selected = Some(0);
        self.show_results(cx);
        self.ask_chrome(cx);
    }

    fn update_view(&self, before: i32, cx: &mut Context<Self>) {
        if self.list_height() != before
            && !self.engine.is_mock()
            && let Some(view) = self.view
        {
            let _ = self.engine.update_view(
                self.engine_window,
                view,
                view_options(self.list_height(), self.page_insets),
            );
        }
        cx.notify();
    }

    fn select(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.results.picks().is_empty() {
            return;
        }
        self.selected = Some(match self.selected {
            Some(index) => self.results.step(index, down),
            None => 0,
        });
        self.manual_selection = true;
        self.draft_route = match self.selected.and_then(|index| self.results.kind_at(index)) {
            Some("Ask") => Some("Ask"),
            Some("Search") => Some("Search"),
            _ => None,
        };
        self.reveal_selected();
        cx.notify();
    }

    fn move_along_tiles(&mut self, right: bool, cx: &mut Context<Self>) {
        let tiles = self.results.tiles();
        match self.selected {
            Some(index) if index < tiles => {
                self.selected = Some(if right {
                    (index + 1).min(tiles - 1)
                } else {
                    index.saturating_sub(1)
                });
                cx.notify();
            }
            _ => {}
        }
    }

    /// Esc leaves the model list or an `@` before it closes the bar.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.choosing_model {
            return self.choose_model(cx);
        }
        if self.needs_provider {
            self.needs_provider = false;
            return self.show_results(cx);
        }
        if self.mention.is_some() {
            let text = composer::without_mention(&self.typed);
            self.input
                .update(cx, |input, cx| input.set_text(text.clone(), cx));
            return self.on_typed(&text, true, cx);
        }
        self.close(true, cx);
    }

    fn search_library(&mut self, cx: &mut Context<Self>) {
        let query = self.typed.trim().to_owned();
        let pick = self
            .results
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Library(row) if !query.is_empty() => Some(row.pick.clone()),
                _ => None,
            })
            .unwrap_or(Pick::OpenLibrary(
                crate::library_view::Section::History,
                query,
            ));
        self.finish(pick, cx);
    }

    fn finish(&mut self, pick: Pick, cx: &mut Context<Self>) {
        self.suggest_task = None;
        let _ = self.engine.stop_suggesting(self.engine_window);
        let prompt = self.typed.trim().to_owned();
        let ask = self.ask_context();
        let _ = self.shell.update(cx, |shell, cx| match pick {
            Pick::OpenLibrary(section, query) => {
                log(&format!(
                    "ui: bar opens the Library at {section:?} for {query:?}"
                ));
                shell.close_command_bar(false, cx);
                shell.open_library_query(section, query, cx);
            }
            Pick::ConnectAi => {
                log("ui: bar asks to connect a provider");
                shell.close_command_bar(false, cx);
                shell.ask_after_connecting(prompt, ask, cx);
            }
            _ => {}
        });
    }

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn accept(&mut self, disposition: Disposition, cx: &mut Context<Self>) {
        // With AI off there is nothing to ask: Ctrl+Enter is Enter.
        let disposition = if disposition == Disposition::Ask && !self.context.ai_available {
            Disposition::Current
        } else {
            disposition
        };
        let chosen = self
            .selected
            .and_then(|index| self.results.picks().get(index).map(|pick| (*pick).clone()));
        match chosen {
            Some(Pick::Model(at)) if disposition != Disposition::Ask => {
                if let Some(choice) = self.choices().get(at).cloned() {
                    return self.pick_model(choice, cx);
                }
            }
            Some(Pick::Mention(tab)) if disposition != Disposition::Ask => {
                return self.add_mention(&[tab], cx);
            }
            Some(Pick::MentionAll(tabs)) if disposition != Disposition::Ask => {
                return self.add_mention(&tabs, cx);
            }
            Some(Pick::MakeDefault(choice)) if disposition != Disposition::Ask => {
                return self.make_default(choice, cx);
            }
            Some(pick @ Pick::OpenLibrary(..)) if disposition != Disposition::Ask => {
                return self.finish(pick, cx);
            }
            Some(pick @ Pick::ConnectAi) => return self.finish(pick, cx),
            _ => {}
        }
        if self.choosing_model || self.mention.is_some() {
            if disposition != Disposition::Ask {
                return;
            }
            self.choosing_model = false;
            let text = composer::without_mention(&self.typed);
            self.typed = text;
        }
        let picked = if disposition == Disposition::Ask {
            if !self.context.ai_available || self.typed.trim().is_empty() {
                return;
            }
            if self.no_provider() {
                // Nothing to ask yet: offer to connect, keeping the words.
                self.needs_provider = true;
                self.selected = Some(0);
                return self.show_results(cx);
            }
            Some(Pick::Ask(self.typed.trim().to_owned()))
        } else {
            self.selected
                .and_then(|index| self.results.picks().get(index).map(|pick| (*pick).clone()))
        };
        let new_tab = matches!(disposition, Disposition::NewTab | Disposition::Background);
        if new_tab
            && !self.original_address_selected
            && self.typed.trim().is_empty()
            && disposition != Disposition::Background
        {
            return;
        }
        let pick = match (picked, &self.context.this_tab) {
            // The top hit is still the typed text while Chrome answers for
            // the latest key, but the field shows a completion: Enter goes
            // where the field says, as Chrome's own field does.
            (Some(Pick::Go(text)), _)
                if self.selected == Some(0)
                    && !self.completion.is_empty()
                    && text == self.typed.trim() =>
            {
                Pick::Go(format!("{}{}", self.typed, self.completion))
            }
            (Some(pick), _) => pick,
            (None, _) if self.commands_mode => return,
            // Ctrl+L's address as it was: load it again.
            (None, Some(this_tab)) if self.original_address_selected => {
                Pick::Go(this_tab.url.clone())
            }
            (None, _) if !self.typed.trim().is_empty() => Pick::Go(self.typed.clone()),
            (None, _) => return self.close(true, cx),
        };
        let kind = self
            .selected
            .and_then(|index| self.results.kind_at(index))
            .unwrap_or_default();
        if let Some(action) = composer::learning_action(&pick, kind, &self.context.tabs) {
            let prefix = self.learning_prefix.as_deref().unwrap_or(&self.typed);
            self.context
                .learning
                .remember(prefix, &action, crate::library::now());
        }
        if matches!(pick, Pick::Ask(_)) {
            log("ui: bar picked Ask");
        } else {
            log(&format!("ui: bar picked {pick:?}"));
        }
        let (pick, mode) = if new_tab && matches!(pick, Pick::Search(_)) {
            (pick, BarMode::NewTab)
        } else if new_tab {
            let url = if matches!(pick, Pick::Reopen(_)) {
                self.selected
                    .and_then(|index| self.results.page_url(index))
                    .map(str::to_owned)
            } else {
                bar_model::new_tab_address(pick, &self.context.tabs)
            };
            let Some(url) = url else {
                return;
            };
            (Pick::Go(url), BarMode::NewTab)
        } else {
            (pick, self.context.mode)
        };
        let this_tab = self.context.this_tab.as_ref().map(|this_tab| this_tab.tab);
        let ask = self.ask_context();
        self.suggest_task = None;
        let _ = self.engine.stop_suggesting(self.engine_window);
        let _ = self.shell.update(cx, |shell, cx| {
            let search = matches!(&pick, Pick::Search(_));
            match pick {
                Pick::Ask(text) => {
                    shell.close_command_bar(false, cx);
                    shell.ask(text, ask, cx);
                    return;
                }
                // Handled above, without leaving the bar.
                Pick::Model(_)
                | Pick::MakeDefault(_)
                | Pick::Mention(_)
                | Pick::MentionAll(_)
                | Pick::OpenLibrary(..)
                | Pick::ConnectAi => return,
                Pick::CopyAnswer(value) => {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(value))
                }
                Pick::SwitchTo(tab) => shell.activate_tab(tab, cx),
                Pick::Go(text) | Pick::Search(text) => {
                    let text = if search {
                        let Some(url) = shell.resolve_search(&text) else {
                            return;
                        };
                        url
                    } else {
                        text
                    };
                    let foreground = disposition != Disposition::Background;
                    if foreground {
                        shell.hide_thread(false, cx);
                    }
                    match mode {
                        BarMode::NewTab => shell.open_in_new_tab(&text, foreground),
                        // The tab Ctrl+L was pressed in, even if another became
                        // active while the bar was open.
                        BarMode::ThisTab => match this_tab {
                            Some(tab) => shell.navigate_in(tab, &text),
                            None => shell.navigate(&text, cx),
                        },
                        BarMode::Navigate => shell.navigate(&text, cx),
                    }
                }
                Pick::OpenSite(place, url) => shell.open_place(place, &url, cx),
                Pick::Reopen(task) => shell.open_task(task, cx),
                Pick::Run(run) => shell.run_bar_command(run, cx),
            }
            shell.close_command_bar(true, cx);
        });
    }

    fn close(&mut self, refocus_page: bool, cx: &mut Context<Self>) {
        self.suggest_task = None;
        let _ = self.engine.stop_suggesting(self.engine_window);
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.close_command_bar(refocus_page, cx));
    }

    /// Ctrl+T, Ctrl+L or Ctrl+S while the bar is open: the shell does what
    /// it does from the page, once this window's update is over.
    fn hand_to_shell(&mut self, shortcut: crate::shell::Shortcut, cx: &mut Context<Self>) {
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            let _ = shell.update(cx, |shell, cx| shell.run_shortcut_later(shortcut, cx));
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Disposition {
    Current,
    NewTab,
    Background,
    Ask,
}

pub fn child_window_options(width: i32, height: i32) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(width as f32), px(height as f32)),
        ))),
        // With no title bar asked for, GPUI treats the top edge as a caption
        // it draws itself and takes the frame out of the client area.
        titlebar: Some(gpui::TitlebarOptions {
            title: None,
            appears_transparent: false,
            traffic_light_position: None,
        }),
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        // Even for a see-through window. A child window's surface already
        // blends over the page by its own alpha; GPUI's "transparent" mode
        // adds a DWM accent on top, which paints a pale wash over it.
        window_background: WindowBackgroundAppearance::Opaque,
        ..Default::default()
    }
}

/// GPUI draws shadows behind their boxes. Clip the shadow to the area
/// outside the glass so it does not darken the fill.
pub(crate) fn glass_shadow(
    margin: f32,
    width: f32,
    height: f32,
    radius: f32,
    shadow: Vec<gpui::BoxShadow>,
) -> [gpui::Div; 4] {
    let clip_shadow = |left: f32, top: f32, clip_width: f32, clip_height: f32| {
        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(clip_width))
            .h(px(clip_height))
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left(px(margin - left))
                    .top(px(margin - top))
                    .w(px(width))
                    .h(px(height))
                    .rounded(px(radius))
                    .shadow(shadow.clone()),
            )
    };
    let window_width = width + 2. * margin;
    [
        clip_shadow(0., 0., window_width, margin),
        clip_shadow(0., margin + height, window_width, margin),
        clip_shadow(0., margin, margin, height),
        clip_shadow(margin + width, margin, margin, height),
    ]
}

#[cfg(test)]
mod tests;
