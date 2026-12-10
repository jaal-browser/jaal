//! A thread's page, drawn over the page area like the Library (design 1A).
//! Its one job is the conversation: what the user asked, the steps the
//! agent took as quiet lines, the tabs it drives, the reply in Markdown,
//! and the follow-up box, whose Enter is the primary action.

mod composer;
mod reply;
mod rewind;
mod transcript;

use std::{
    collections::HashSet,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

use gpui::{
    AnyElement, App, ClickEvent, ClipboardItem, Context, Entity, Focusable, ScrollHandle,
    SharedString, Subscription, WeakEntity, Window, WindowHandle, actions, div, prelude::*, px,
};
use jaal_engine::{Engine, NativeView, Placement, Tab, ViewOptions};
use serde_json::{Value, json};

use crate::{
    ai::{
        Receipt, Thread, Transcript, Turn, model_menu,
        providers::{Choice, Instance},
    },
    bar_model::{Block, Lead, OpenTab, Pick},
    composer::mention,
    favicons::{Favicons, Ground},
    icons, markdown,
    shell::Shell,
    text_input::{LineDown, LineUp, TextInput, TextInputEvent},
    theme::{FONT, PAGE_RADIUS, Theme, TypeScale, radius, size, space},
    ui::{self, Button},
};

/// The reading column's width, as in the mockup.
const COLUMN: f32 = 720.;

/// What the page needs from the window around it.
#[derive(Clone)]
pub(crate) struct ThreadContext {
    pub theme: Theme,
    /// Signed-in accounts, for model names and the model menu.
    pub providers: Vec<Instance>,
    /// Open tabs for `@`, in Today's order.
    pub tabs: Vec<OpenTab>,
    pub this_tab: Option<Tab>,
    pub favicons: Favicons,
    /// False while AI is off: the thread is read-only.
    pub can_reply: bool,
    /// Follow-ups waiting for this thread's Claude turn to end.
    pub queued: Option<crate::ai::Queued>,
}

actions!(thread_page, [SendPrompt]);

const CONTEXT: &str = "ThreadPage";

/// Ctrl+Enter sends too, so Ctrl+Enter twice from the composer starts a
/// thread with the typed words.
#[cfg(any(target_os = "windows", feature = "mock"))]
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([gpui::KeyBinding::new(
        "secondary-enter",
        SendPrompt,
        Some(CONTEXT),
    )]);
}

/// A reply's text and its parsed blocks.
type ParsedReply = (String, Rc<Vec<markdown::Block>>);

pub(crate) struct ThreadView {
    shell: WeakEntity<Shell>,
    thread: Thread,
    theme: Theme,
    context: ThreadContext,
    transcript: Transcript,
    prompt: Entity<TextInput>,
    scroll: ScrollHandle,
    /// A sign-in card just arrived; scroll its header into view.
    reveal_sign_in: bool,
    request_error: Option<String>,
    /// A model picked here, for this thread's next turns.
    model: Option<Choice>,
    choosing_model: bool,
    /// Tabs given with `@` for the next follow-up.
    mentions: Vec<Tab>,
    /// The `@` list's query while it is open, and its selected row.
    mention: Option<String>,
    mention_index: usize,
    /// The run whose sent text is open.
    sent_open: Option<String>,
    /// Opened by New thread: the first send starts the thread.
    unstarted: bool,
    expanded_rewind: HashSet<usize>,
    /// Each turn's reply, parsed, with the text it was parsed from. A
    /// running step's spinner redraws the page every frame.
    replies: std::cell::RefCell<std::collections::HashMap<usize, ParsedReply>>,
    _prompt_events: Subscription,
}

impl ThreadView {
    pub fn open(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        thread: Thread,
        context: ThreadContext,
        placement: Placement,
        cx: &mut App,
    ) -> Option<(WindowHandle<Self>, NativeView)> {
        let window = cx
            .open_window(
                crate::command_bar::child_window_options(1000, 700),
                |window, cx| cx.new(|cx| Self::new(shell, thread, context, window, cx)),
            )
            .ok()?;
        let native = window
            .update(cx, |_, window, _| crate::native_view(window))
            .ok()?;
        if engine
            .attach_view(engine_window, native, ViewOptions::opaque(placement))
            .is_err()
        {
            let _ = window.update(cx, |_, window, _| window.remove_window());
            return None;
        }
        Some((window, native))
    }

    pub fn new(
        shell: WeakEntity<Shell>,
        thread: Thread,
        context: ThreadContext,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = context.theme.clone();
        let prompt = cx.new(|cx| {
            TextInput::new(
                "Ask a follow-up, or @ a tab",
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            )
            .multiline(6)
        });
        window.focus(&prompt.focus_handle(cx));
        THINKING_LOGGED.store(0, Ordering::Relaxed);
        let _prompt_events = cx.subscribe(&prompt, |this: &mut Self, _, event, cx| match event {
            TextInputEvent::Submit(text) => this.submit(text.clone(), cx),
            TextInputEvent::Cancel => this.cancel(cx),
            TextInputEvent::Changed(text) => {
                let query = mention::mention_query(text).map(str::to_owned);
                if query != this.mention {
                    this.mention_index = 0;
                }
                this.mention = query;
                cx.notify();
            }
        });
        Self {
            shell,
            thread,
            theme,
            context,
            prompt,
            scroll: ScrollHandle::new(),
            reveal_sign_in: false,
            transcript: Transcript::default(),
            request_error: None,
            model: None,
            choosing_model: false,
            mentions: Vec::new(),
            mention: None,
            mention_index: 0,
            sent_open: None,
            unstarted: false,
            expanded_rewind: HashSet::new(),
            replies: std::cell::RefCell::default(),
            _prompt_events,
        }
    }

    pub fn update(
        &mut self,
        transcript: Transcript,
        context: ThreadContext,
        cx: &mut Context<Self>,
    ) {
        let theme = context.theme.clone();
        let signing_in =
            |transcript: &Transcript| transcript.browser.iter().any(|work| work.sign_in.is_some());
        // A waiting sign-in holds the scroll at its card instead of
        // following new output to the bottom.
        if signing_in(&transcript) {
            self.reveal_sign_in |= !signing_in(&self.transcript);
        } else if self.scroll.max_offset().height + self.scroll.offset().y <= px(32.) {
            self.scroll.scroll_to_bottom();
        }
        if transcript.status != self.transcript.status {
            self.prompt.update(cx, |input, cx| {
                input.set_placeholder(placeholder(&transcript.status, &self.thread), cx)
            });
        }
        self.prompt
            .update(cx, |input, cx| input.set_colors(&theme, cx));
        self.transcript = transcript;
        self.theme = theme;
        self.context = context;
        if !self.replies() {
            self.choosing_model = false;
        }
        if !self.running() && self.context.queued.is_some() {
            self.settle_queue(cx);
        }
        cx.notify();
    }

    /// A thread New thread opened: `draft` waits in the prompt, and the
    /// first send starts the thread.
    pub fn unstarted(&mut self, draft: String, cx: &mut Context<Self>) {
        self.unstarted = true;
        self.prompt.update(cx, |input, cx| {
            input.set_placeholder("Ask anything", cx);
            input.set_text(draft, cx);
        });
        crate::log("ui: new thread page, not started");
        cx.notify();
    }

    pub fn error(&mut self, error: String, cx: &mut Context<Self>) {
        self.request_error = Some(error);
        cx.notify();
    }

    fn request(&mut self, mut request: Value, cx: &mut Context<Self>) {
        request["threadId"] = json!(self.thread.id);
        self.request_error = None;
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.send_ai(request, cx));
        cx.notify();
    }

    fn running(&self) -> bool {
        self.transcript.status == "running"
    }

    /// An outside agent's session takes no follow-ups; it talks over MCP.
    fn outside(&self) -> bool {
        self.thread.provider == "outside"
    }

    /// The user can write to this thread: AI is on and jaal runs it.
    fn replies(&self) -> bool {
        self.context.can_reply && !self.outside()
    }

    fn follow_up(&mut self, text: String, tabs: Vec<Tab>, cx: &mut Context<Self>) {
        if !self.replies() {
            return;
        }
        self.request_error = None;
        THINKING_LOGGED.store(0, Ordering::Relaxed);
        let model = self.model.clone();
        let id = self.thread.id.clone();
        let _ = self.shell.update(cx, |shell, cx| {
            shell.follow_up(&id, text, tabs, model, cx);
        });
    }

    fn submit(&mut self, text: String, cx: &mut Context<Self>) {
        if !self.replies() {
            return;
        }
        // Enter picks from the `@` list while it offers something.
        if self.mention.is_some() {
            if let Some(pick) = self.mention_picks().into_iter().nth(self.mention_index) {
                self.pick_mention(pick, cx);
                return;
            }
            self.mention = None;
        }
        let text = mention::typed_prompt(&text);
        // The AI process takes no prompt without words; tabs alone wait in
        // the box for them.
        if text.is_empty() {
            return;
        }
        self.prompt.update(cx, |input, cx| input.set_text("", cx));
        if self.unstarted {
            self.unstarted = false;
            self.thread.title = text.chars().take(88).collect();
            let (thread, tabs) = (self.thread.clone(), std::mem::take(&mut self.mentions));
            let _ = self
                .shell
                .update(cx, |shell, cx| shell.start_thread(&thread, text, tabs, cx));
            cx.notify();
            return;
        }
        if self.running() {
            // Codex takes the words into the turn it is running; Claude
            // can't, so they wait for its turn to end.
            if self.thread.provider == "claude" {
                let tabs = std::mem::take(&mut self.mentions);
                let (id, model) = (self.thread.id.clone(), self.model.clone());
                let _ = self.shell.update(cx, |shell, cx| {
                    shell.queue_follow_up(&id, text, tabs, model, cx);
                });
                cx.notify();
            } else {
                // A steer carries words only, so `@` tabs go by name and
                // address for the agent to open.
                let tabs = std::mem::take(&mut self.mentions);
                let text = self.with_tab_addresses(text, &tabs);
                self.request(json!({ "method": "steer", "text": text }), cx);
            }
            return;
        }
        let tabs = std::mem::take(&mut self.mentions);
        self.follow_up(text, tabs, cx);
    }

    fn with_tab_addresses(&self, text: String, tabs: &[Tab]) -> String {
        let lines: Vec<String> = tabs
            .iter()
            .filter_map(|tab| self.context.tabs.iter().find(|open| open.tab == *tab))
            .map(|open| format!("- {} ({})", open.title, open.url))
            .collect();
        if lines.is_empty() {
            text
        } else {
            format!(
                "{text}

Tabs:
{}",
                lines.join(
                    "
"
                )
            )
        }
    }

    /// A Claude turn ended with follow-ups still queued: the shell sends
    /// them when it finished; otherwise they go back in the box with their
    /// tabs, for the user to send or drop.
    fn settle_queue(&mut self, cx: &mut Context<Self>) {
        let id = self.thread.id.clone();
        let Ok(Some(queued)) = self.shell.update(cx, |shell, _| shell.take_queued(&id)) else {
            return;
        };
        self.context.queued = None;
        if !self.replies() {
            return;
        }
        if self.transcript.status == "completed" {
            self.follow_up(queued.texts.join("\n\n"), queued.tabs, cx);
            return;
        }
        let typed = self.prompt.read(cx).text().trim().to_owned();
        let text = std::iter::once(queued.texts.join("\n\n"))
            .chain((!typed.is_empty()).then_some(typed))
            .collect::<Vec<_>>()
            .join("\n\n");
        self.prompt.update(cx, |input, cx| input.set_text(text, cx));
        for tab in queued.tabs {
            if !self.mentions.contains(&tab) {
                self.mentions.push(tab);
            }
        }
        self.model = queued.model.or(self.model.take());
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.choosing_model {
            self.choosing_model = false;
        } else if self.mention.is_some() {
            let text = mention::without_mention(self.prompt.read(cx).text());
            self.prompt.update(cx, |input, cx| input.set_text(text, cx));
            self.mention = None;
        } else {
            let _ = self
                .shell
                .update(cx, |shell, cx| shell.hide_thread(true, cx));
        }
        cx.notify();
    }

    fn open_url(&self, url: &str, cx: &mut App) {
        let url = url.to_owned();
        let _ = self.shell.update(cx, |shell, cx| shell.open_tab(&url, cx));
    }

    fn mention_rows(&self) -> Vec<Block> {
        let Some(query) = &self.mention else {
            return Vec::new();
        };
        mention::mention_rows(
            query,
            &self.context.tabs,
            &self.mentions,
            self.context.this_tab,
        )
        .blocks
    }

    fn mention_picks(&self) -> Vec<Pick> {
        self.mention_rows()
            .into_iter()
            .filter_map(|block| match block {
                Block::Row(row) => Some(row.pick),
                _ => None,
            })
            .collect()
    }

    fn pick_mention(&mut self, pick: Pick, cx: &mut Context<Self>) {
        let tabs = match pick {
            Pick::Mention(tab) => vec![tab],
            Pick::MentionAll(tabs) => tabs,
            _ => return,
        };
        for tab in tabs {
            if !self.mentions.contains(&tab) {
                self.mentions.push(tab);
            }
        }
        // The list closes, so the next Enter sends; @ opens it again.
        let text = mention::without_mention(self.prompt.read(cx).text());
        let text = if text.is_empty() {
            text
        } else {
            format!("{text} ")
        };
        self.prompt.update(cx, |input, cx| input.set_text(text, cx));
        self.mention = None;
        self.mention_index = 0;
        cx.notify();
    }

    fn move_mention(&mut self, by: isize) {
        let count = self.mention_picks().len();
        if count > 0 {
            self.mention_index =
                (self.mention_index as isize + by).rem_euclid(count as isize) as usize;
        }
    }

    /// The model the next turn uses: the one picked here, else the one the
    /// thread last used.
    fn current_model(&self) -> Choice {
        self.model.clone().unwrap_or_else(|| Choice {
            provider: self.thread.provider.clone(),
            model: self.thread.model.clone(),
        })
    }

    fn model_name(&self, provider: &str, model: &str) -> String {
        let instance = self.context.providers.iter().find(|i| i.id == provider);
        let models = instance
            .map(|instance| instance.models.as_slice())
            .unwrap_or_default();
        models
            .iter()
            .find(|m| m.id == model)
            .or_else(|| models.iter().find(|m| model.is_empty() && m.default))
            .map(|m| m.name.clone())
            .unwrap_or_else(|| match (provider, model) {
                ("fake", _) => "Recorded Codex".into(),
                (_, "") | (_, "default") => {
                    instance.map_or("the default model".into(), |i| i.name.clone())
                }
                (_, model) => model.into(),
            })
    }

    /// The scroll's children, each one lane of the reading column. They sit
    /// directly in the scroll so a new sign-in card can be scrolled to with
    /// its header in view.
    fn lanes(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme.clone();
        let lane = || {
            div()
                .w_full()
                .max_w(px(COLUMN + 2. * space::S6))
                .flex_none()
                .px(px(space::S6))
                .flex()
                .flex_col()
                .gap(px(space::S8))
        };
        let count = self.transcript.turns.len();
        let turns: Vec<AnyElement> = self
            .transcript
            .turns
            .clone()
            .iter()
            .enumerate()
            .map(|(index, turn)| self.turn(index, turn, index + 1 == count, cx))
            .collect();
        let approvals: Vec<AnyElement> = if self.context.can_reply {
            (0..self.transcript.approvals.len())
                .map(|index| self.approval(index, cx))
                .collect()
        } else {
            Vec::new()
        };
        let has_history = !turns.is_empty() || !approvals.is_empty();
        // The tabs the agent drives, under the latest turn. A4c's live view
        // replaces these rows here.
        let work = crate::thread_browser_view::work_rows(
            &self.transcript.browser,
            &self.thread.id,
            &self.shell,
            &theme,
        );
        // GPUI measures "top of item" against the scroll's bounds from the
        // last frame, which are empty on the thread's first frame; scrolling
        // then would land at the bottom. Wait a frame for real bounds.
        if self.reveal_sign_in && !work.is_empty() {
            if self.scroll.bounds().size.height > px(0.) {
                self.reveal_sign_in = false;
                self.scroll.scroll_to_top_of_item(usize::from(has_history));
            } else {
                window.request_animation_frame();
            }
        }
        let opening = count == 0 && self.request_error.is_none() && !self.unstarted;
        let error = self
            .request_error
            .clone()
            .filter(|_| self.transcript.error.is_none());
        let mut lanes = Vec::new();
        if has_history {
            lanes.push(
                lane()
                    .children(turns)
                    .children(approvals)
                    .into_any_element(),
            );
        }
        if !work.is_empty() {
            lanes.push(lane().gap(px(space::S3)).children(work).into_any_element());
        }
        if opening || error.is_some() {
            lanes.push(
                lane()
                    .when(opening, |lane| {
                        lane.child(self.step_line(
                            "opening".into(),
                            "Thinking",
                            None,
                            "running",
                            cx,
                        ))
                    })
                    .children(error.map(|error| div().text_color(theme.ink_2).child(error)))
                    .into_any_element(),
            );
        }
        lanes
    }

    /// Instead of the follow-up box while AI is off, or under an outside
    /// agent's session, which the user can only stop.
    fn read_only_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let outside = self.context.can_reply && self.outside();
        div()
            .flex_none()
            .w_full()
            .max_w(px(COLUMN + 2. * space::S6))
            .mx_auto()
            .px(px(space::S6))
            .pb(px(space::S6))
            .child(
                div()
                    .min_h(px(space::S12))
                    .px(px(space::S4))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .rounded(px(radius::LARGE))
                    .bg(theme.fill)
                    .body()
                    .text_color(theme.ink_2)
                    .child(div().flex_1().min_w_0().child(if outside {
                        "An outside agent runs this thread"
                    } else {
                        "AI is off"
                    }))
                    .when(outside && self.running(), |footer| {
                        footer.child(
                            Button::secondary("stop-outside", "Stop", theme)
                                .icon(icons::STOP)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.request(json!({ "method": "interrupt" }), cx);
                                })),
                        )
                    }),
            )
            .into_any_element()
    }
}

fn placeholder(status: &str, thread: &Thread) -> &'static str {
    match (status, thread.provider.as_str()) {
        ("running", "claude") => "Add to the queue, or @ a tab",
        ("running", _) => "Steer the agent, or @ a tab",
        _ => "Ask a follow-up, or @ a tab",
    }
}

/// "Sent to Sol: 2 pages", or just "Sent to Sol".
fn sent_label(model: &str, pages: usize) -> String {
    match pages {
        0 => format!("Sent to {model}"),
        1 => format!("Sent to {model}: 1 page"),
        n => format!("Sent to {model}: {n} pages"),
    }
}

/// A detail gives way before the title does (jaal-design: hosts max 40%).
fn relative_width() -> gpui::DefiniteLength {
    gpui::relative(0.4)
}

/// When the "Thinking" log last fired. The line's spinner repaints every
/// frame, so it logs once a second, and again at once for a new page or turn.
static THINKING_LOGGED: AtomicU64 = AtomicU64::new(0);

/// With the fake provider, logs when a "Thinking" line first paints, which
/// the AI latency check measures.
fn thinking_probe() -> Option<AnyElement> {
    (std::env::var("JAAL_AI_PROVIDER").as_deref() == Ok("fake")).then(|| {
        gpui::canvas(
            |_, _, _| (),
            |bounds, (), _, _| {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64;
                if bounds.size.height > px(0.)
                    && now.saturating_sub(THINKING_LOGGED.load(Ordering::Relaxed)) >= 1000
                {
                    THINKING_LOGGED.store(now, Ordering::Relaxed);
                    crate::log(&format!("ui: Thinking painted at {now}"));
                }
            },
        )
        .absolute()
        .inset_0()
        .into_any_element()
    })
}

impl Render for ThreadView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let lanes = self.lanes(window, cx);
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &SendPrompt, _, cx| {
                let text = this.prompt.read(cx).text().to_owned();
                this.submit(text, cx);
            }))
            .size_full()
            .relative()
            .occlude()
            .flex()
            .flex_col()
            .bg(theme.surface)
            .rounded(px(PAGE_RADIUS))
            .font_family(FONT)
            .body()
            .text_color(theme.ink)
            .capture_action(cx.listener(|this, _: &LineUp, _, cx| {
                if this.mention.is_some() {
                    this.move_mention(-1);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .capture_action(cx.listener(|this, _: &LineDown, _, cx| {
                if this.mention.is_some() {
                    this.move_mention(1);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(crate::overlay::body("ai-thread", 0., 0.))
            .child(self.header(window, cx))
            .child(
                div()
                    .id("ai-transcript")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .pt(px(space::S4))
                    .pb(px(space::S8))
                    .gap(px(space::S8))
                    .children(lanes),
            )
            .child(if self.replies() {
                self.composer(cx)
            } else {
                self.read_only_footer(cx)
            })
            .when(self.choosing_model, |page| page.child(self.model_menu(cx)))
    }
}
