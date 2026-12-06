//! The command bar: a see-through GPUI window the engine keeps over the
//! page, as a child of its own window. It is also the address bar: Ctrl+T
//! opens it for a new tab, Ctrl+L (or a click on the sidebar's address)
//! lifts the tab's address into it. What it lists is bar_model.rs's.
//!
//! GPUI can't draw over the page inside the sidebar's window, and it can't
//! read the page's pixels to blur them. So this is a second window, larger
//! than the bar by `MARGIN` on every side for its shadow, and the engine
//! blurs the page under the bar itself with a layer in Chrome's compositor.
//! Windows' own blur was tried first: it does nothing on current Windows 11
//! (bakeoff/results, M2).

use crate::bar_model::{
    self, Block, Chip, Command, Lead, OpenTab, Pick, Results, Resume, Row, Site, Tile,
};
use crate::icons;
use crate::log;
use crate::motion;
use crate::shell::Shell;
use crate::text_input::{self, TextInput, TextInputEvent};
use crate::theme::{self, Theme};
use gpui::AnimationExt;
use gpui::{
    AnyElement, App, Bounds, Context, Entity, Focusable, FontWeight, KeyBinding, RenderImage,
    Subscription, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle,
    WindowKind, WindowOptions, actions, div, point, prelude::*, px, size, svg,
};
use jaal_engine::NativeView;
use jaal_engine::{Engine, Placement, Suggestions, Tab, ViewOptions};
use std::collections::HashMap;
use std::sync::Arc;

/// The bar's width, and the room around it for its shadow, in DIPs. The
/// design's B bar is 620 wide, room for six tiles in a row.
pub const BAR_WIDTH: i32 = 620;
// The shadow is dropped 28 DIPs down and fades out over three deviations of
// 32 DIPs, so it ends 124 DIPs below the bar. Anything less than this clips
// it at the window's edge.
const MARGIN: i32 = 128;
/// Where the bar's top edge sits below the window's, as in the design.
const BAR_TOP: i32 = 104;
const BAR_RADIUS: f32 = 12.;
/// The blur the design's glass uses: `backdrop-filter: blur(28px)`.
const BLUR: f32 = 28.;

const INPUT_HEIGHT: i32 = 56;
/// Between the field's line and the list.
const LIST_GAP: i32 = 6;
const FOOTER_HEIGHT: i32 = 36;
/// The list's tallest, eight rows: the `>` list scrolls past it instead of
/// running off the window.
const MAX_LIST_HEIGHT: i32 = 8 * bar_model::ROW_HEIGHT;
const PADDING: i32 = 8;
/// A tile's width: the bar less its edge, its padding and the tile row's,
/// in six columns 6 DIPs apart.
const TILE_WIDTH: f32 = (BAR_WIDTH - 2 - 2 * PADDING - 4 - 5 * 6) as f32 / 6.;

actions!(
    command_bar,
    [SelectNext, SelectPrevious, AcceptCompletion, OpenInNewTab]
);

const CONTEXT: &str = "CommandBar";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, Some(CONTEXT)),
        KeyBinding::new("up", SelectPrevious, Some(CONTEXT)),
        KeyBinding::new("alt-enter", OpenInNewTab, Some(CONTEXT)),
        // The field has no Tab of its own, so it reaches the bar.
        KeyBinding::new("tab", AcceptCompletion, Some(CONTEXT)),
    ]);
}

/// Where what is picked opens.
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

/// The active tab, for Ctrl+L.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ThisTab {
    pub tab: Tab,
    pub url: String,
    /// A Today tab, which can be pinned or made a favorite.
    pub today: bool,
}

/// What the shell gives the bar as it opens.
pub(crate) struct BarContext {
    pub mode: BarMode,
    /// The window's open tabs, without the active one when the bar loads
    /// into it.
    pub tabs: Vec<OpenTab>,
    /// The favicons of the tabs that have one.
    pub icons: HashMap<Tab, Arc<RenderImage>>,
    pub sites: Vec<Site>,
    pub resume: Vec<Resume>,
    pub commands: Vec<Command>,
    /// The active space, for "New tab in".
    pub space_name: String,
    pub space_icon: String,
    pub space_hue: f32,
    pub this_tab: Option<ThisTab>,
}

/// The bar's height for a list `list` DIPs tall, in DIPs.
pub fn bar_height(list: i32) -> i32 {
    let list = if list == 0 { 0 } else { LIST_GAP + list };
    INPUT_HEIGHT + list + FOOTER_HEIGHT + PADDING
}

/// Where the bar's window goes: centered over the page, `BAR_TOP` below the
/// window's top, with room for the shadow all around.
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
    /// What the user typed, and the completion shown selected after it.
    typed: String,
    completion: String,
    /// Ctrl+L's address, still as it was: Enter loads it again.
    untouched: bool,
    /// After `>`: the list is commands.
    commands_mode: bool,
    /// The last edit took text away: Chrome is asked not to complete.
    prevent_inline: bool,
    /// Chrome's latest suggestions, which may be for text typed earlier.
    suggestions: Suggestions,
    results: Results,
    /// The list's scrolling, when it is taller than MAX_LIST_HEIGHT.
    scroll: gpui::ScrollHandle,
    /// The entry Enter takes; none while Ctrl+L's address is untouched.
    selected: Option<usize>,
    /// The command list last logged, so it is logged once per change.
    logged_commands: String,
    theme: Theme,
    /// The page's left and right insets, for centering the bar.
    page_insets: (i32, i32),
    /// Whether this window has had keyboard focus yet. It opens without it.
    was_active: bool,
    _subscriptions: Vec<Subscription>,
}

impl CommandBar {
    /// Opens the bar and gives it keyboard focus. Returns its window and
    /// native view.
    #[allow(clippy::too_many_arguments)]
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

    #[cfg(feature = "mock")]
    pub(crate) fn inline(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        context: BarContext,
        theme: Theme,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            Self::new(
                shell,
                engine,
                engine_window,
                context,
                theme,
                (0, 0),
                false,
                window,
                cx,
            )
        })
    }

    #[cfg(feature = "mock")]
    pub(crate) fn inline_bounds() -> (i32, i32) {
        (BAR_WIDTH + 2 * MARGIN, BAR_TOP - MARGIN)
    }

    #[allow(clippy::too_many_arguments)]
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
        let input = cx.new(|cx| {
            TextInput::new(
                bar_model::placeholder(false),
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            )
        });
        let untouched = context.mode == BarMode::ThisTab && context.this_tab.is_some();
        if let (true, Some(this_tab)) = (untouched, &context.this_tab) {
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
                    TextInputEvent::Submit(_) => this.accept(false, cx),
                    TextInputEvent::Cancel => this.close(true, cx),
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
                if this.was_active && !window.is_window_active() {
                    this.close(false, cx);
                }
                this.was_active = window.is_window_active();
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
            untouched,
            commands_mode: false,
            prevent_inline: false,
            suggestions: Suggestions::default(),
            results: Results::default(),
            scroll: gpui::ScrollHandle::new(),
            selected: None,
            logged_commands: String::new(),
            theme,
            page_insets,
            was_active: false,
            _subscriptions: subscriptions,
        };
        bar.results = bar.list();
        bar.selected = (!untouched && !bar.results.picks().is_empty()).then_some(0);
        if !untouched {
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

    /// How tall the list is drawn.
    fn list_height(&self) -> i32 {
        self.results.height().min(MAX_LIST_HEIGHT)
    }

    pub(crate) fn placement(&self, page_insets: (i32, i32)) -> Placement {
        view_options(self.list_height(), page_insets).placement
    }

    /// Scrolls the list to the selected entry's block.
    fn reveal_selected(&self) {
        if let Some(index) = self.selected {
            self.scroll
                .scroll_to_item(self.results.block_of(index).unwrap_or(0));
        }
    }

    /// What the bar lists now.
    fn list(&self) -> Results {
        if self.commands_mode {
            return bar_model::for_commands(&self.typed, &self.context.commands);
        }
        if self.untouched
            && let Some(this_tab) = &self.context.this_tab
        {
            return bar_model::for_this_tab(this_tab.tab, &this_tab.url, this_tab.today);
        }
        if self.typed.trim().is_empty() {
            return bar_model::for_nothing(&self.context.sites, &self.context.resume);
        }
        bar_model::for_typed(
            &self.typed,
            &self.context.tabs,
            &self.suggestions,
            !self.completion.is_empty(),
            self.context.mode != BarMode::NewTab,
        )
    }

    /// The field changed by typing, pasting or deleting.
    fn on_typed(&mut self, text: &str, deleted: bool, cx: &mut Context<Self>) {
        self.untouched = false;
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
        let carried = if deleted || self.commands_mode {
            String::new()
        } else {
            bar_model::carry_completion(&self.typed, &self.completion, &text)
        };
        self.typed = text;
        self.completion = String::new();
        self.show_completion(carried, cx);
        let caret_at_end = self.input.read(cx).selected_range().start >= self.typed.len();
        self.prevent_inline = deleted || !caret_at_end;
        self.ask_chrome();
        self.selected = Some(0);
        self.show_results(cx);
    }

    fn update_placeholder(&self, cx: &mut Context<Self>) {
        let prompt = bar_model::placeholder(self.commands_mode);
        self.input
            .update(cx, |input, cx| input.set_placeholder(prompt, cx));
        log(&format!("ui: bar placeholder {prompt}"));
    }

    /// Asks Chrome for suggestions for the typed text, or stops it.
    fn ask_chrome(&mut self) {
        let asked = if self.commands_mode || self.typed.trim().is_empty() {
            self.engine.stop_suggesting(self.engine_window)
        } else {
            self.engine.suggest(
                self.engine_window,
                &self.typed,
                self.typed.len(),
                self.prevent_inline,
            )
        };
        if let Err(error) = asked {
            log(&format!("ui: suggestions: {error}"));
        }
    }

    /// Shows `completion` selected after the typed text, or takes the shown
    /// one away.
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
        self.typed = format!("{}{}", self.typed, self.completion);
        self.completion = String::new();
        log(&format!("ui: bar took the completion \"{}\"", self.typed));
        let full = self.typed.clone();
        self.input.update(cx, |input, cx| input.set_text(full, cx));
        self.prevent_inline = true;
        self.ask_chrome();
        self.show_results(cx);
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
        self.untouched = false;
        self.typed = fill.clone();
        self.input.update(cx, |input, cx| input.set_text(fill, cx));
        self.prevent_inline = true;
        self.ask_chrome();
        self.selected = Some(0);
        self.show_results(cx);
    }

    /// New suggestions from Chrome, for the text typed now or a moment ago.
    pub fn set_suggestions(&mut self, suggestions: Suggestions, cx: &mut Context<Self>) {
        if suggestions.done {
            let kinds: Vec<String> = suggestions
                .matches
                .iter()
                .map(|found| format!("{} {}", found.kind, found.url))
                .collect();
            log(&format!(
                "ui: suggestions for \"{}\": {}",
                suggestions.text,
                kinds.join(", ")
            ));
        }
        let fresh = suggestions.text == self.typed;
        self.suggestions = suggestions;
        if self.commands_mode || self.untouched {
            return;
        }
        if fresh {
            let completion = if self.prevent_inline {
                String::new()
            } else {
                bar_model::inline_completion(&self.typed, &self.suggestions)
            };
            self.show_completion(completion, cx);
        }
        self.show_results(cx);
        if fresh
            && self.suggestions.done
            && let Some(Block::Answer(row)) = self.results.blocks.first()
        {
            log(&format!(
                "ui: bar answer card {} = {}",
                row.detail, row.title
            ));
        }
        if fresh
            && self.suggestions.done
            && let Some(top) = self.results.top_hit()
        {
            log(&format!(
                "ui: bar top hit {} \"{}\" ({:?}), completion \"{}\"",
                top.kind, top.title, top.pick, self.completion
            ));
        }
    }

    fn show_results(&mut self, cx: &mut Context<Self>) {
        let before = self.list_height();
        let was_selected = self
            .selected
            .filter(|index| *index > 0)
            .and_then(|index| self.results.picks().get(index).map(|pick| (*pick).clone()));
        self.results = self.list();
        let picks = self.results.picks();
        // A row below the top hit stays selected as Chrome's answers reorder
        // the list, so Enter opens what the user moved to.
        self.selected = match was_selected {
            Some(pick) => Some(picks.iter().position(|p| **p == pick).unwrap_or(0)),
            None => self
                .selected
                .filter(|_| !picks.is_empty())
                .map(|index| index.min(picks.len() - 1)),
        };
        if self.commands_mode {
            let titles: Vec<String> = self
                .results
                .blocks
                .iter()
                .filter_map(|block| match block {
                    Block::Row(row) => Some(row.title.clone()),
                    _ => None,
                })
                .collect();
            let titles = titles.join(", ");
            if titles != self.logged_commands {
                log(&format!("ui: bar commands: {titles}"));
                self.logged_commands = titles;
            }
        }
        self.reveal_selected();
        if self.list_height() != before
            && !self.engine.is_mock()
            && let Some(view) = self.view
        {
            // The engine resizes the window and the blur under it together.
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
        self.reveal_selected();
        cx.notify();
    }

    /// Left or Right with nothing typed: along the tiles.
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

    fn accept(&mut self, new_tab: bool, cx: &mut Context<Self>) {
        if new_tab && !self.untouched && self.typed.trim().is_empty() {
            return;
        }
        let picked = self
            .selected
            .and_then(|index| self.results.picks().get(index).map(|pick| (*pick).clone()));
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
            // No command matches: Enter does nothing rather than search.
            (None, _) if self.commands_mode => return,
            // Ctrl+L's address as it was: load it again.
            (None, Some(this_tab)) if self.untouched => Pick::Go(this_tab.url.clone()),
            (None, _) if !self.typed.trim().is_empty() => Pick::Go(self.typed.clone()),
            (None, _) => return self.close(true, cx),
        };
        log(&format!("ui: bar picked {pick:?}"));
        let (pick, mode) = if new_tab {
            let Some(url) = bar_model::new_tab_address(pick, &self.context.tabs) else {
                return;
            };
            (Pick::Go(url), BarMode::NewTab)
        } else {
            (pick, self.context.mode)
        };
        let this_tab = self.context.this_tab.as_ref().map(|this_tab| this_tab.tab);
        let _ = self.engine.stop_suggesting(self.engine_window);
        let _ = self.shell.update(cx, |shell, cx| {
            match pick {
                Pick::CopyAnswer(value) => {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(value))
                }
                Pick::SwitchTo(tab) => shell.activate_tab(tab, cx),
                Pick::Go(text) => match mode {
                    BarMode::NewTab => shell.open_in_new_tab(&text),
                    // The tab Ctrl+L was pressed in, even if another became
                    // active while the bar was open.
                    BarMode::ThisTab => match this_tab {
                        Some(tab) => shell.navigate_in(tab, &text),
                        None => shell.navigate(&text, cx),
                    },
                    BarMode::Navigate => shell.navigate(&text, cx),
                },
                Pick::OpenSite(place, url) => shell.open_place(place, &url, cx),
                Pick::Reopen(task) => shell.open_task(task, cx),
                Pick::Run(run) => shell.run_bar_command(run, cx),
            }
            shell.close_command_bar(true, cx);
        });
    }

    fn close(&mut self, refocus_page: bool, cx: &mut Context<Self>) {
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

    // Drawing ------------------------------------------------------------

    /// A page's icon at `size`: its open tab's favicon, or its site's letter.
    fn page_icon(&self, url: &str, tab: Option<Tab>, size: f32) -> AnyElement {
        let image = tab
            .and_then(|tab| self.context.icons.get(&tab))
            .or_else(|| {
                self.context
                    .tabs
                    .iter()
                    .find(|open| {
                        bar_model::plain_address(&open.url) == bar_model::plain_address(url)
                    })
                    .and_then(|open| self.context.icons.get(&open.tab))
            });
        crate::shell::favicon_sized(&crate::shell::split_url(url).0, image, &self.theme, size)
    }

    fn lead(&self, lead: &Lead, big: bool) -> AnyElement {
        let theme = &self.theme;
        match lead {
            Lead::Page { url, tab } => self.page_icon(url, *tab, if big { 26. } else { 16. }),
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

    /// The kind word at a row's end, and Enter's key while it is selected or
    /// a command's shortcut.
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
            .child(self.page_icon(url, tab, 22.))
            .child(div().max_w_full().truncate().child(tile.title.clone()))
    }

    /// The pill at the field's end: where Enter opens things.
    fn render_where(&self) -> AnyElement {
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
            (BarMode::NewTab, _) => pill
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
                .child(self.page_icon(&this_tab.url, Some(this_tab.tab), 14.))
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

    /// The footer's hints for what is shown.
    fn hints(&self) -> (Vec<(&'static str, &'static str)>, String) {
        let enter = match self.context.mode {
            BarMode::NewTab => "Open",
            BarMode::ThisTab | BarMode::Navigate => "Load in this tab",
        };
        let enter = if self
            .selected
            .and_then(|at| self.results.picks().get(at).copied())
            .is_some_and(|pick| matches!(pick, Pick::CopyAnswer(_)))
        {
            "Copy"
        } else {
            enter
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
        if self.untouched {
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

/// A key as the design draws it: a small rounded cap.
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
        .child(text)
}

/// Options for a GPUI window the engine will adopt as a child of its own.
/// It starts hidden: the engine parents, places and shows it.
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

/// The shadow of a see-through box `width` by `height`, `margin` in from its
/// window's edges.
///
/// CSS draws a box's shadow only outside the box. GPUI draws it under the box
/// as well, and glass is see-through, so the shadow would grey it. A twin of
/// the box casts the shadow instead, and it shows only through four openings
/// around the box. Each opening reaches a few DIPs under the box's edge, to
/// cover the corners its rounding leaves open.
pub(crate) fn glass_shadow(
    margin: f32,
    width: f32,
    height: f32,
    radius: f32,
    shadow: Vec<gpui::BoxShadow>,
) -> [gpui::Div; 4] {
    // The openings stop at the box's edge. Reaching under it (they once
    // went 3 DIPs in, to fill the rounded corners) darkened the see-through
    // glass along its edge into a heavy border.
    let under = 0.;
    let through = |left: f32, top: f32, opening_width: f32, opening_height: f32| {
        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(opening_width))
            .h(px(opening_height))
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
    [
        through(0., 0., width + 2. * margin, margin + under),
        through(
            0.,
            margin + height - under,
            width + 2. * margin,
            margin + under,
        ),
        through(0., margin + under, margin + under, height - 2. * under),
        through(
            margin + width - under,
            margin + under,
            margin + under,
            height - 2. * under,
        ),
    ]
}

impl CommandBar {
    /// The list: each block, its entries clickable by their place in
    /// reading order.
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
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected = Some(at);
                    this.accept(false, cx);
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
                        .px(px(2.))
                        .flex()
                        .gap(px(6.));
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let list = self.render_list(cx);
        let (hints, right) = self.hints();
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
                    .on_action(cx.listener(|this, _: &OpenInNewTab, _, cx| this.accept(true, cx)))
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
                            .child(self.render_where()),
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
                            .child(if self.commands_mode {
                                div().child(right)
                            } else {
                                hint("esc", "Close")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_grows_with_its_list() {
        // Just the field and the footer.
        assert_eq!(bar_height(0), 100);
        // A top hit and two rows.
        assert_eq!(
            bar_height(bar_model::TOP_HIT_HEIGHT + 2 * bar_model::ROW_HEIGHT),
            246
        );
    }

    #[test]
    fn the_bars_window_is_centered_over_the_page_with_room_for_its_shadow() {
        let options = view_options(120, (236, 8));
        assert_eq!(
            options.placement,
            Placement {
                left: Some(236),
                right: Some(8),
                width: Some(876),
                top: Some(-24),
                height: Some(482),
                bottom: None,
            }
        );
        // The blurred area is the bar itself, inside the shadow's margin.
        assert_eq!(options.backdrop_inset, 128);
        assert_eq!(options.backdrop_blur, 28.);
    }

    #[test]
    fn with_the_sidebar_hidden_the_bar_centers_over_the_wider_page() {
        let options = view_options(120, (8, 8));
        assert_eq!(options.placement.left, Some(8));
        assert_eq!(options.placement.right, Some(8));
        assert_eq!(options.placement.width, Some(876));
    }

    #[test]
    fn the_bar_is_centered_between_the_page_edges_with_a_right_sidebar() {
        let options = view_options(120, (8, 236));
        assert_eq!(options.placement.left, Some(8));
        assert_eq!(options.placement.right, Some(236));
    }

    #[test]
    fn six_tiles_fill_the_bars_width() {
        // Six tiles and five gaps, inside the bar's edge, its padding and
        // the row's.
        let inside = (BAR_WIDTH - 2 - 2 * PADDING) as f32;
        assert!((6. * TILE_WIDTH + 5. * 6. + 4. - inside).abs() < 0.01);
    }
}
