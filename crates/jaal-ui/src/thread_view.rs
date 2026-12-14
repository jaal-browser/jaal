//! A thread's page, drawn over the page area like the Library (design 1A).
//! Its one job is the conversation: what the user asked, the steps the
//! agent took as quiet lines, the tabs it drives, the reply in Markdown,
//! and the prompt box, whose Enter is the primary action.

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, FocusHandle, Focusable, Rgba, ScrollHandle,
    SharedString, Subscription, WeakEntity, Window, WindowHandle, div, prelude::*, px,
};

mod ask;
mod controls;
mod conversation;
mod header;
mod mention;
mod prompt_box;
mod reply;
mod rewind;
mod slash;
mod transcript;
use jaal_engine::{Engine, NativeView, Placement, Tab, ViewOptions};
use serde_json::{Value, json};

pub(crate) use crate::ai::picker::ModelPick;
pub(crate) use mention::{MAX_PAGES, MentionTab};
use prompt_box::Menu;
pub(crate) use prompt_box::{Prefill, PromptContext};

use crate::{
    ai::{Queued, Receipt, Thread, Transcript, Turn, providers::Instance},
    favicons::{Favicons, Ground},
    icons, markdown,
    prompt_input::{self, Attachment, PromptEvent, PromptInput, Source},
    shell::Shell,
    theme::{FONT, PAGE_RADIUS, Theme, TypeScale, radius, size, space},
    ui::{self, Button},
};

/// The reading column's width, as in the mockup.
const COLUMN: f32 = 720.;

/// A reply's text and its parsed blocks.
type ParsedReply = (String, Rc<Vec<markdown::Block>>);

/// What the shell hands the page on each refresh.
pub(crate) struct ThreadUpdate {
    pub transcript: Transcript,
    pub theme: Theme,
    pub can_reply: bool,
    pub context: PromptContext,
    pub title: Option<String>,
    /// What the thread's latest run is on. The shell sends queued
    /// follow-ups itself, so the page can't know of every switch.
    pub provider: String,
    pub favicons: Favicons,
    /// Follow-ups waiting for this thread's Claude turn to end.
    pub queued: Option<Queued>,
    /// The agent as the user knows it, such as "Sol".
    pub who: String,
}

/// How a page opens: on a thread that has run, or on a new one.
pub(crate) struct Opening {
    pub thread: Thread,
    pub theme: Theme,
    pub started: bool,
    pub pick: ModelPick,
    pub prefill: Option<Prefill>,
    pub favicons: Favicons,
}

pub(crate) struct ThreadView {
    shell: WeakEntity<Shell>,
    thread: Thread,
    theme: Theme,
    transcript: Transcript,
    prompt: Entity<PromptInput>,
    /// The plus menu and the model picker take the keys while open.
    menu_focus: FocusHandle,
    menu: Option<Menu>,
    mention_library_only: bool,
    pick: ModelPick,
    context: PromptContext,
    /// The accounts the picker offers. A thread can move between them from
    /// one run to the next.
    instances: Vec<Instance>,
    /// The page the thread was opened over, until it is taken or sent.
    offered: Option<Attachment>,
    started: bool,
    scroll: ScrollHandle,
    /// What the agent waits on the user for, in the prompt box's place.
    asking: ask::Asking,
    who: String,
    request_error: Option<String>,
    can_reply: bool,
    expanded_steps: HashSet<String>,
    expanded_rewind: HashSet<usize>,
    favicons: Favicons,
    queued: Option<Queued>,
    /// The run whose sent text is open.
    sent_open: Option<String>,
    /// Each turn's reply, parsed, with the text it was parsed from. A
    /// running step's spinner redraws the page every frame.
    replies: std::cell::RefCell<HashMap<usize, ParsedReply>>,
    _prompt_events: Subscription,
}

fn prompt_colors(theme: &Theme) -> prompt_input::Colors {
    prompt_input::Colors {
        ink: theme.ink.into(),
        placeholder: theme.ink_3.into(),
        accent: theme.accent.into(),
        chip: theme.fill.into(),
    }
}

impl ThreadView {
    pub fn open(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        opening: Opening,
        placement: Placement,
        cx: &mut App,
    ) -> Option<(WindowHandle<Self>, NativeView)> {
        let window = cx
            .open_window(
                crate::command_bar::child_window_options(1000, 700),
                |window, cx| cx.new(|cx| Self::new(shell, opening, window, cx)),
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
        opening: Opening,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Opening {
            thread,
            theme,
            started,
            pick,
            prefill,
            favicons,
        } = opening;
        let prompt = cx.new(|cx| {
            PromptInput::new(
                placeholder(started, false, &thread.provider),
                prompt_colors(&theme),
                cx,
            )
        });
        let offered = prefill.as_ref().and_then(|prefill| prefill.offered.clone());
        if let Some(prefill) = prefill {
            prompt.update(cx, |input, cx| {
                input.set_text(&prefill.prompt, cx);
                for page in prefill.pages {
                    input.insert_chip(page, cx);
                }
            });
        }
        window.focus(&prompt.focus_handle(cx));
        let _prompt_events =
            cx.subscribe_in(&prompt, window, |this, _, event, window, cx| match event {
                PromptEvent::Submit => this.submit(window, cx),
                PromptEvent::Cancel if this.menu.is_some() => {
                    if matches!(this.menu, Some(Menu::Mention(_))) {
                        this.prompt
                            .update(cx, |input, cx| input.drop_mention_query(cx));
                    }
                    this.close_menu(window, cx);
                }
                PromptEvent::Cancel => {
                    let _ = this
                        .shell
                        .update(cx, |shell, cx| shell.hide_thread(true, cx));
                }
                PromptEvent::Changed => this.prompt_changed(cx),
            });
        Self {
            shell,
            thread,
            theme,
            prompt,
            menu_focus: cx.focus_handle(),
            menu: None,
            mention_library_only: false,
            pick,
            context: PromptContext::default(),
            instances: Vec::new(),
            offered,
            started,
            scroll: ScrollHandle::new(),
            asking: ask::Asking::default(),
            who: String::new(),
            _prompt_events,
            transcript: Transcript::default(),
            request_error: None,
            can_reply: false,
            expanded_steps: HashSet::new(),
            expanded_rewind: HashSet::new(),
            favicons,
            queued: None,
            sent_open: None,
            replies: std::cell::RefCell::default(),
        }
    }

    pub fn update(&mut self, update: ThreadUpdate, cx: &mut Context<Self>) {
        let ThreadUpdate {
            transcript,
            theme,
            can_reply,
            context,
            title,
            provider,
            favicons,
            queued,
            who,
        } = update;
        if self.scroll.max_offset().height + self.scroll.offset().y <= px(32.) {
            self.scroll.scroll_to_bottom();
        }
        self.started |= !transcript.turns.is_empty() || !transcript.status.is_empty();
        self.transcript = transcript;
        if theme != self.theme {
            self.prompt
                .update(cx, |input, cx| input.set_colors(prompt_colors(&theme), cx));
        }
        self.theme = theme;
        self.can_reply = can_reply;
        if let Some(title) = title {
            self.thread.title = title;
        }
        // A thread not sent yet follows the box's own pick.
        if self.started {
            self.thread.provider = provider;
        }
        self.instances.clone_from(&context.instances);
        self.context = context;
        self.favicons = favicons;
        self.queued = queued;
        self.who = who;
        self.sync_ask();
        // A page opened before the accounts were known may have picked one
        // that isn't signed in.
        if !self.started
            && self.pick.model(&self.instances).is_none()
            && let Some(pick) = self.context.new_pick.clone()
        {
            self.pick = pick;
        }
        let running = self.running();
        if !running && self.queued.is_some() {
            self.settle_queue(cx);
        }
        let words: SharedString = match self.waiting().first() {
            Some(ask) if ask.takes_words() => {
                format!("Or tell {} what to do instead", self.who).into()
            }
            _ => placeholder(self.started, running, &self.thread.provider).into(),
        };
        self.prompt
            .update(cx, |input, cx| input.set_placeholder(words, cx));
        cx.notify();
    }

    pub fn error(&mut self, error: String, cx: &mut Context<Self>) {
        self.request_error = Some(error);
        cx.notify();
    }

    fn running(&self) -> bool {
        self.transcript.status == "running"
    }

    /// Nothing to run a prompt on: the accounts are known and the picked
    /// model's isn't signed in. Picking another lab's model also answers it.
    fn needs_account(&self) -> bool {
        self.context.accounts_known
            && !self
                .instances
                .iter()
                .any(|instance| instance.id == self.pick.choice.provider)
    }

    fn page_bg(&self) -> Rgba {
        self.theme.surface
    }

    fn request(&mut self, mut request: Value, cx: &mut Context<Self>) {
        request["threadId"] = json!(self.thread.id);
        self.request_error = None;
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.send_ai(request, cx));
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.request(json!({ "method": "interrupt" }), cx);
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Menu::Mention(mention)) = &self.menu {
            let selected = mention.selected;
            return self.pick_mention(selected, window, cx);
        }
        if let Some(Menu::Slash(slash)) = &self.menu {
            let selected = slash.selected;
            return self.pick_slash(selected, window, cx);
        }
        // Words that answer a question tell the agent what to do instead.
        let instead = self
            .waiting()
            .first()
            .is_some_and(crate::ask::Waiting::takes_words);
        if self.menu.is_none() && self.submit_to_ask(window, cx) {
            return;
        }
        let input = self.prompt.read(cx);
        if self.menu.is_some() || !self.can_reply || input.is_empty() {
            return;
        }
        let text = input.plain_text().trim().to_owned();
        let attachments: Vec<Attachment> = input.attachments().cloned().collect();
        if self.running() {
            // A steer carries words only; a file would be lost, so it waits
            // in the box for the next turn.
            let file = attachments
                .iter()
                .any(|page| matches!(page.source, prompt_input::Source::File { .. }));
            if file && self.thread.provider != "claude" {
                self.request_error =
                    Some("Files go with the next prompt, after this turn ends.".into());
                cx.notify();
                return;
            }
            self.prompt.update(cx, |input, cx| input.set_text("", cx));
            return self.during_run(text, attachments, instead, cx);
        }
        if self.needs_account() {
            if !self.started {
                self.send_after_connecting(text, attachments, cx);
            }
            return self.connect_account(cx);
        }
        let first = !self.started;
        self.started = true;
        self.offered = None;
        self.request_error = None;
        self.thread.provider = self.pick.choice.provider.clone();
        self.prompt.update(cx, |input, cx| input.set_text("", cx));
        let (thread, pick) = (self.thread.clone(), self.pick.clone());
        let _ = self.shell.update(cx, |shell, cx| {
            shell.send_prompt(thread, text, attachments, pick, first, cx);
        });
        cx.notify();
    }
}

/// A click target for the browser checks: "ui: thread target <name>" with
/// its bounds in device pixels.
fn trace(target: String) -> Option<AnyElement> {
    std::env::var_os("JAAL_UI_LOG")?;
    Some(
        gpui::canvas(
            move |bounds, window, _| {
                let pixel = |px| (f32::from(px) * window.scale_factor()).round() as i32;
                crate::log(&format!(
                    "ui: thread target {target} {} {} {} {}",
                    pixel(bounds.left()),
                    pixel(bounds.top()),
                    pixel(bounds.right()),
                    pixel(bounds.bottom()),
                ));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element(),
    )
}

fn placeholder(started: bool, running: bool, provider: &str) -> &'static str {
    match (started, running, provider) {
        (false, _, _) => "Ask anything. @ tabs and pages, / commands",
        (true, true, "claude") => "Add a follow-up to the queue",
        (true, true, _) => "Steer the agent, or ask a follow-up",
        (true, false, _) => "Ask a follow-up",
    }
}

impl ThreadView {
    fn render_close(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let label = if !self.started {
            "Close"
        } else if self.can_reply {
            "Close thread"
        } else {
            "Close"
        };
        div()
            .absolute()
            .top(px(space::S2 + 2.))
            .right(px(space::S3))
            .child(
                ui::IconButton::new("close-ai-thread", icons::CLOSE, label, &self.theme).on_click(
                    cx.listener(|this, _, _, cx| {
                        let (id, started) = (this.thread.id.clone(), this.started);
                        let _ = this.shell.update(cx, |shell, cx| {
                            if started {
                                shell.shelve_thread(&id, cx);
                            } else {
                                shell.hide_thread(true, cx);
                            }
                        });
                    }),
                ),
            )
    }

    fn thread_mark(&self, side: f32) -> gpui::Div {
        div()
            .size(px(side))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::LARGE))
            .bg(self.theme.accent_fill)
            .child(ui::icon(icons::SPOOL, self.theme.accent_ink).size(px(size::FAVORITE_ICON)))
    }

    fn thread_sources(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        div()
            .mt(px(space::S4))
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(space::S2))
            .children(
                [
                    ("thread-tabs", "Add tabs", icons::AT, false),
                    ("thread-library", "Library", icons::LIBRARY, true),
                ]
                .into_iter()
                .map(|(id, label, icon, library)| {
                    Button::secondary(id, label, theme)
                        .icon(icon)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.close_menu(window, cx);
                            this.start_mention(library, cx);
                        }))
                }),
            )
            .child(
                Button::secondary("thread-files", "Attach files", theme)
                    .icon(icons::FILE)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_menu(window, cx);
                        this.add_files(cx);
                    })),
            )
    }

    fn render_hero(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        div()
            .flex_1()
            .min_h_0()
            .px(px(space::S6))
            .pb(px(space::S8))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(self.thread_mark(space::S8 + space::S2).mb(px(space::S4)))
            .child(
                div()
                    .text_center()
                    .heading()
                    .text_color(theme.ink)
                    .child("What would you like to do?"),
            )
            .child(
                div()
                    .mt(px(space::S2))
                    .mb(px(space::S6))
                    .text_center()
                    .body()
                    .text_color(theme.ink_2)
                    .child("Choose a tab, a saved page or a file to work with."),
            )
            .child(if self.can_reply {
                self.render_prompt_box(true, cx)
            } else {
                div()
                    .text_color(theme.ink_3)
                    .child("AI is off")
                    .into_any_element()
            })
            .when(self.can_reply, |hero| hero.child(self.thread_sources(cx)))
            .children(
                self.request_error
                    .clone()
                    .map(|error| div().mt(px(space::S3)).text_color(theme.ink_2).child(error)),
            )
            .into_any_element()
    }
}

impl Render for ThreadView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div()
            .size_full()
            .relative()
            .occlude()
            .flex()
            .flex_col()
            .bg(self.page_bg())
            .rounded(px(PAGE_RADIUS))
            .font_family(FONT)
            .body()
            .text_color(self.theme.ink)
            .on_action(
                cx.listener(|this, _: &prompt_input::Up, _, cx| this.move_mention(false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &prompt_input::Down, _, cx| this.move_mention(true, cx)),
            )
            .on_key_down(cx.listener(Self::page_key))
            .child(crate::overlay::body("ai-thread", 0., 0.));
        let page = if self.started {
            page.child(self.render_conversation(cx))
        } else {
            page.child(self.render_hero(cx))
        };
        page.child(self.render_close(cx))
    }
}
