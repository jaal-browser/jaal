//! A thread's page, drawn over the page area like the Library (design 1A).
//! Its one job is the conversation: what the user asked, the steps the
//! agent took as quiet lines, a live card for each tab it drives, the
//! reply in Markdown, and the follow-up box, whose Enter is the primary
//! action.

mod reply;

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, Focusable, ScrollHandle, SharedString,
    Subscription, WeakEntity, Window, WindowHandle, div, prelude::*, px,
};
use jaal_engine::{Engine, NativeView, Placement, Tab, ViewOptions};
use serde_json::{Value, json};

use crate::{
    ai::{
        Thread, Transcript, Turn, WorkingTab, model_menu,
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
}

pub(crate) struct ThreadView {
    shell: WeakEntity<Shell>,
    thread: Thread,
    theme: Theme,
    context: ThreadContext,
    transcript: Transcript,
    prompt: Entity<TextInput>,
    scroll: ScrollHandle,
    request_error: Option<String>,
    /// A model picked here, for this thread's next turns.
    model: Option<Choice>,
    choosing_model: bool,
    /// Tabs given with `@` for the next follow-up.
    mentions: Vec<Tab>,
    /// The `@` list's query while it is open, and its selected row.
    mention: Option<String>,
    mention_index: usize,
    /// Follow-ups typed while Claude works. Claude has no steering, so
    /// they send together when its turn ends.
    queued: Vec<String>,
    /// The run whose sent text is open.
    sent_open: Option<String>,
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
            transcript: Transcript::default(),
            request_error: None,
            model: None,
            choosing_model: false,
            mentions: Vec::new(),
            mention: None,
            mention_index: 0,
            queued: Vec::new(),
            sent_open: None,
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
        // Follow the reply while the reader is at the bottom.
        if self.scroll.max_offset().height + self.scroll.offset().y <= px(32.) {
            self.scroll.scroll_to_bottom();
        }
        let ended = self.transcript.status == "running" && transcript.status != "running";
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
        if ended && !self.queued.is_empty() {
            let text = std::mem::take(&mut self.queued).join("\n\n");
            self.follow_up(text, Vec::new(), cx);
        }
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

    fn follow_up(&mut self, text: String, tabs: Vec<Tab>, cx: &mut Context<Self>) {
        self.request_error = None;
        let model = self.model.clone();
        let id = self.thread.id.clone();
        let _ = self.shell.update(cx, |shell, cx| {
            shell.follow_up(&id, text, tabs, model, cx);
        });
    }

    fn submit(&mut self, text: String, cx: &mut Context<Self>) {
        // Enter picks from the `@` list while it offers something.
        if self.mention.is_some()
            && let Some(pick) = self.mention_picks().into_iter().nth(self.mention_index)
        {
            self.pick_mention(pick, cx);
            return;
        }
        let text = text.trim().to_owned();
        if text.is_empty() && self.mentions.is_empty() {
            return;
        }
        self.prompt.update(cx, |input, cx| input.set_text("", cx));
        if self.running() {
            // Codex takes the words into the turn it is running; Claude
            // can't, so they wait for its turn to end.
            if self.thread.provider == "claude" {
                self.queued.push(text);
                cx.notify();
            } else {
                self.request(json!({ "method": "steer", "text": text }), cx);
            }
            return;
        }
        let tabs = std::mem::take(&mut self.mentions);
        self.follow_up(text, tabs, cx);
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
        // The `@` stays, so the list stays open for another pick.
        let text = mention::without_mention(self.prompt.read(cx).text());
        let text = if text.is_empty() {
            "@".to_owned()
        } else {
            format!("{text} @")
        };
        self.prompt.update(cx, |input, cx| input.set_text(text, cx));
        self.mention = Some(String::new());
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

impl ThreadView {
    fn favicon(&self, url: &str, size: f32) -> AnyElement {
        let favicons = &self.context.favicons;
        favicons.render_page(
            "thread",
            url,
            favicons.image(url).as_ref(),
            Ground::of(&self.theme),
            size,
        )
    }

    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let hover = theme.fill_hover;
        let current = self.current_model();
        let usable = self
            .context
            .providers
            .iter()
            .any(|instance| instance.id == self.thread.provider && instance.models.len() > 1);
        div()
            .flex_none()
            .h(px(space::S12 + space::S2))
            .px(px(space::S6))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(ui::icon(icons::THREAD, theme.ink_3))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .title()
                    .child(self.thread.title.clone()),
            )
            .when(usable, |header| {
                header.child(
                    div()
                        .id("thread-model")
                        .h(px(size::CONTROL))
                        .px(px(space::S2))
                        .flex()
                        .items_center()
                        .gap(px(space::S1))
                        .rounded(px(radius::MEDIUM))
                        .cursor_pointer()
                        .body()
                        .text_color(theme.ink_2)
                        .when(self.choosing_model, |chip| chip.bg(theme.fill))
                        .hover(move |style| style.bg(hover))
                        .child(model_menu::logo(&current.provider, theme.dark, 14.))
                        .child(self.model_name(&current.provider, &current.model))
                        .child(ui::icon(icons::CHEVRON_DOWN, theme.ink_3))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.choosing_model = !this.choosing_model;
                            cx.notify();
                        })),
                )
            })
            .child(
                Button::ghost("close-ai-thread", "Close thread", theme)
                    .icon(icons::CLOSE)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let id = this.thread.id.clone();
                        let _ = this
                            .shell
                            .update(cx, |shell, cx| shell.shelve_thread(&id, cx));
                    })),
            )
            .into_any_element()
    }

    fn model_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let usable: Vec<&Instance> = self
            .context
            .providers
            .iter()
            .filter(|instance| instance.id == self.thread.provider)
            .collect();
        let current = self.current_model();
        let view = cx.entity().downgrade();
        let rows = model_menu::Menu {
            theme: &self.theme,
            usable: &usable,
            current: Some(&current),
            small: false,
            follow_default: false,
            prefix: "thread-model",
            trace: |_| None,
        }
        .rows(Rc::new(
            move |pick: Option<Choice>, _: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |this, cx| {
                    this.model = pick;
                    this.choosing_model = false;
                    cx.notify();
                });
            },
        ));
        div()
            .absolute()
            .top(px(space::S12))
            .right(px(space::S6))
            .w(px(240.))
            .occlude()
            .child(ui::menu(&self.theme).children(rows))
            .into_any_element()
    }

    fn prompt_bubble(&self, id: &str, text: &str, pages: &[(String, String)]) -> AnyElement {
        let theme = &self.theme;
        div()
            .flex()
            .justify_end()
            .child(
                div()
                    .max_w(px(COLUMN * 0.75))
                    .px(px(space::S4))
                    .py(px(space::S3))
                    .flex()
                    .flex_col()
                    .gap(px(space::S2))
                    .rounded(px(radius::LARGE))
                    .bg(theme.fill)
                    .body()
                    .child(div().whitespace_normal().child(text.to_owned()))
                    .when(!pages.is_empty(), |bubble| {
                        bubble.child(div().flex().flex_wrap().gap(px(space::S1)).children(
                            pages.iter().enumerate().map(|(index, (title, url))| {
                                div()
                                    .id(SharedString::from(format!("{id}-page-{index}")))
                                    .h(px(size::CHIP + space::S1))
                                    .px(px(space::S2))
                                    .flex()
                                    .items_center()
                                    .gap(px(space::S1))
                                    .rounded(px(radius::SMALL))
                                    .bg(theme.surface)
                                    .caption()
                                    .text_color(theme.ink_2)
                                    .child(self.favicon(url, 12.))
                                    .child(div().max_w(px(220.)).truncate().child(title.clone()))
                            }),
                        ))
                    }),
            )
            .into_any_element()
    }

    fn step_line(
        &self,
        id: String,
        title: &str,
        url: Option<&str>,
        status: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let hover = theme.fill_hover;
        let running = status == "running";
        let mark = match status {
            "running" => ui::spinner(SharedString::from(format!("{id}-spin")), theme.ink_2),
            "failed" => ui::icon(icons::CLOSE, theme.ink_3).into_any_element(),
            _ => ui::icon(icons::CHECK, theme.ink_3).into_any_element(),
        };
        let lead = match url {
            Some(url) => self.favicon(url, size::ICON),
            None => ui::icon(icons::SEARCH, theme.ink_3).into_any_element(),
        };
        let link = url.map(str::to_owned);
        div()
            .id(SharedString::from(id))
            .h(px(ui::MENU_ITEM))
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(radius::MEDIUM))
            .body()
            .text_color(if running { theme.ink } else { theme.ink_2 })
            .child(mark)
            .child(lead)
            .child(div().min_w_0().truncate().child(title.to_owned()))
            .when_some(link, |line, url| {
                line.cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_url(&url, cx)))
            })
            .into_any_element()
    }

    /// A tab the agent drives: its latest picture, the action, and the two
    /// ways in. The picture is a placeholder until browser use (A4c) sends
    /// one after each action.
    fn live_card(&self, index: usize, tab: &WorkingTab, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let url = tab.url.clone();
        let take_over = tab.url.clone();
        div()
            .w(px(COLUMN * 0.62))
            .ml(px(space::S8))
            .flex()
            .flex_col()
            .rounded(px(radius::LARGE))
            .border_1()
            .border_color(theme.line)
            .bg(theme.surface)
            .overflow_hidden()
            .child(
                div()
                    .h(px(240.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(space::S2))
                    .bg(theme.surface_2)
                    .caption()
                    .text_color(theme.ink_3)
                    .child(self.favicon(&tab.url, size::ICON_LARGE))
                    .child(tab.step.clone()),
            )
            .child(
                div()
                    .h(px(space::S12))
                    .px(px(space::S3))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .body()
                    .child(self.favicon(&tab.url, size::ICON))
                    .child(div().flex_1().min_w_0().truncate().child(tab.title.clone()))
                    .child(div().caption().text_color(theme.ink_3).child("Live"))
                    .child(
                        Button::secondary(
                            SharedString::from(format!("watch-{index}")),
                            "Watch",
                            theme,
                        )
                        .icon(icons::EYE)
                        .on_click(cx.listener(move |this, _, _, cx| this.open_url(&url, cx))),
                    )
                    .child(
                        Button::ghost(
                            SharedString::from(format!("take-over-{index}")),
                            "Take over",
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.open_url(&take_over, cx))),
                    ),
            )
            .into_any_element()
    }

    fn sent_line(&self, turn: &Turn, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sent = turn.sent.as_ref()?;
        let theme = &self.theme;
        let ink_2 = theme.ink_2;
        let model = self.model_name(&self.thread.provider, &sent.model);
        let open = self.sent_open.as_ref() == Some(&turn.run);
        let run = turn.run.clone();
        let text: SharedString = sent.text.clone().into();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .child(
                    div()
                        .id(SharedString::from(format!("sent-{}", turn.run)))
                        .flex()
                        .items_center()
                        .gap(px(space::S1))
                        .cursor_pointer()
                        .caption()
                        .text_color(theme.ink_3)
                        .hover(move |style| style.text_color(ink_2))
                        .child(sent_label(&model, sent.pages.len()))
                        .child(ui::icon(
                            if open {
                                icons::CHEVRON_DOWN
                            } else {
                                icons::CHEVRON
                            },
                            theme.ink_3,
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sent_open = if this.sent_open.as_ref() == Some(&run) {
                                None
                            } else {
                                Some(run.clone())
                            };
                            cx.notify();
                        })),
                )
                .when(open, |line| {
                    line.child(
                        div()
                            .flex()
                            .flex_col()
                            .rounded(px(radius::MEDIUM))
                            .bg(theme.surface_2)
                            .child(
                                div()
                                    .h(px(space::S8))
                                    .pl(px(space::S3))
                                    .pr(px(space::S1))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .caption()
                                    .text_color(theme.ink_3)
                                    .child("Exactly what left this device")
                                    .child(
                                        Button::ghost(
                                            SharedString::from(format!("copy-sent-{}", turn.run)),
                                            "Copy",
                                            theme,
                                        )
                                        .on_click(
                                            move |_, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    text.to_string(),
                                                ))
                                            },
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("sent-text-{}", turn.run)))
                                    .max_h(px(240.))
                                    .overflow_y_scroll()
                                    .px(px(space::S3))
                                    .pb(px(space::S3))
                                    .font_family(crate::theme::MONO)
                                    .caption()
                                    .text_color(theme.ink_2)
                                    .whitespace_normal()
                                    .child(sent.text.clone()),
                            ),
                    )
                })
                .into_any_element(),
        )
    }

    fn turn(&self, index: usize, turn: &Turn, last: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let id = format!("turn-{index}");
        let pages: Vec<(String, String)> = turn
            .sent
            .iter()
            .flat_map(|sent| &sent.pages)
            .map(|page| (page.title.clone(), page.url.clone()))
            .collect();
        let running = turn.status == "running";
        let thinking = running
            && turn.reply.is_empty()
            && !turn.steps.iter().any(|step| step.status == "running");
        let on_link: reply::OnLink = {
            let view = cx.entity().downgrade();
            Rc::new(move |url: &str, _: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |this, cx| this.open_url(url, cx));
            })
        };
        let retry = turn.prompt.clone();
        let mut column = div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(self.prompt_bubble(&id, &turn.prompt, &pages))
            .children(turn.steers.iter().enumerate().map(|(steer, text)| {
                self.prompt_bubble(&format!("{id}-steer-{steer}"), text, &[])
            }));
        if !turn.steps.is_empty() || thinking {
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .children(turn.steps.iter().enumerate().map(|(step, line)| {
                        self.step_line(
                            format!("{id}-step-{step}"),
                            &line.title,
                            line.url.as_deref(),
                            &line.status,
                            cx,
                        )
                    }))
                    .when(thinking, |steps| {
                        steps.child(self.step_line(
                            format!("{id}-thinking"),
                            "Thinking",
                            None,
                            "running",
                            cx,
                        ))
                    }),
            );
        }
        if last {
            column = column.children(
                self.transcript
                    .working
                    .iter()
                    .enumerate()
                    .map(|(card, tab)| self.live_card(card, tab, cx)),
            );
        }
        if !turn.reply.is_empty() {
            column = column.child(reply::render(
                &format!("{id}-reply"),
                &markdown::parse(&turn.reply),
                theme,
                &on_link,
            ));
        }
        let failed = matches!(turn.status.as_str(), "failed" | "interrupted" | "cancelled");
        if failed {
            let words = match (turn.status.as_str(), &turn.error) {
                ("failed", Some(error)) => error.clone(),
                ("failed", None) => "The reply failed.".into(),
                _ => "Stopped.".into(),
            };
            column = column.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .body()
                    .text_color(theme.ink_2)
                    .child(div().min_w_0().child(words))
                    .when(last, |line| {
                        line.child(
                            Button::ghost(
                                SharedString::from(format!("{id}-retry")),
                                "Retry",
                                theme,
                            )
                            .icon(icons::RELOAD)
                            .on_click(cx.listener(
                                move |this, _, _, cx| this.follow_up(retry.clone(), Vec::new(), cx),
                            )),
                        )
                    }),
            );
        }
        if !running {
            column = column.children(self.sent_line(turn, cx));
        }
        column.into_any_element()
    }

    fn approval(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let request = &self.transcript.approvals[index];
        let (accept, deny) = (request.id.clone(), request.id.clone());
        div()
            .flex()
            .flex_col()
            .gap(px(space::S3))
            .p(px(space::S4))
            .rounded(px(radius::LARGE))
            .border_1()
            .border_color(theme.line_strong)
            .bg(theme.surface)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .size(px(space::S2))
                            .rounded_full()
                            .bg(theme.folder(crate::sidebar::FolderColor::Amber)),
                    )
                    .child(div().body().strong().child(request.title.clone())),
            )
            .when(!request.detail.is_empty(), |card| {
                card.child(
                    div()
                        .body()
                        .text_color(theme.ink_2)
                        .whitespace_normal()
                        .child(request.detail.clone()),
                )
            })
            .child(
                div()
                    .flex()
                    .gap(px(space::S2))
                    .child(
                        Button::primary(
                            SharedString::from(format!("allow-ai-{index}")),
                            "Approve once",
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let answer =
                                json!({ "method": "answer", "requestId": accept, "accept": true });
                            this.request(answer, cx);
                        })),
                    )
                    .child(
                        Button::secondary(
                            SharedString::from(format!("deny-ai-{index}")),
                            "Deny",
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let answer =
                                json!({ "method": "answer", "requestId": deny, "accept": false });
                            this.request(answer, cx);
                        })),
                    ),
            )
            .into_any_element()
    }

    fn mention_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let hover = theme.fill_hover;
        let mut pick_index = 0;
        let rows = self.mention_rows().into_iter().map(|block| match block {
            Block::Section(title) => ui::section_header(title, theme)
                .pt(px(space::S2))
                .into_any_element(),
            Block::Row(row) => {
                let index = pick_index;
                pick_index += 1;
                let selected = index == self.mention_index;
                let lead = match &row.lead {
                    Lead::Glyph(glyph) => ui::icon(glyph, theme.ink_3).into_any_element(),
                    Lead::Page { url, .. } => self.favicon(url, size::ICON),
                };
                let pick = row.pick.clone();
                div()
                    .id(SharedString::from(format!("thread-mention-{index}")))
                    .h(px(size::CONTROL))
                    .px(px(space::S2))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .rounded(px(radius::MEDIUM))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(theme.selected))
                    .hover(move |style| style.bg(hover))
                    .child(lead)
                    .child(div().flex_1().min_w_0().truncate().child(row.title.clone()))
                    .child(
                        div()
                            .max_w(relative_width())
                            .truncate()
                            .caption()
                            .text_color(theme.ink_3)
                            .child(row.detail.clone()),
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.pick_mention(pick.clone(), cx)),
                    )
                    .into_any_element()
            }
            Block::Note(note) => div()
                .px(px(space::S2))
                .py(px(space::S2))
                .caption()
                .text_color(theme.ink_3)
                .child(note)
                .into_any_element(),
            _ => div().into_any_element(),
        });
        ui::menu(theme)
            .max_h(px(320.))
            .children(rows.collect::<Vec<_>>())
            .into_any_element()
    }

    fn composer(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let ink = theme.ink;
        let running = self.running();
        let given: Vec<&OpenTab> = self
            .mentions
            .iter()
            .filter_map(|tab| self.context.tabs.iter().find(|open| open.tab == *tab))
            .collect();
        div()
            .flex_none()
            .w_full()
            .max_w(px(COLUMN + 2. * space::S6))
            .mx_auto()
            .px(px(space::S6))
            .pb(px(space::S6))
            .flex()
            .flex_col()
            .gap(px(space::S2))
            .when(self.mention.is_some(), |box_| {
                box_.child(self.mention_list(cx))
            })
            .children(self.queued.iter().map(|text| {
                div()
                    .px(px(space::S4))
                    .caption()
                    .text_color(theme.ink_3)
                    .truncate()
                    .child(format!("Queued: {text}"))
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S2))
                    .px(px(space::S4))
                    .py(px(space::S3))
                    .rounded(px(radius::LARGE))
                    .border_1()
                    .border_color(theme.line_strong)
                    .bg(theme.surface)
                    .when(!given.is_empty(), |field| {
                        field.child(div().flex().flex_wrap().gap(px(space::S1)).children(
                            given.into_iter().map(|open| {
                                let tab = open.tab;
                                div()
                                    .id(SharedString::from(format!("thread-chip-{}", open.url)))
                                    .h(px(size::CHIP + space::S1))
                                    .pl(px(space::S2))
                                    .pr(px(space::S1))
                                    .flex()
                                    .items_center()
                                    .gap(px(space::S1))
                                    .rounded(px(radius::SMALL))
                                    .bg(theme.fill)
                                    .caption()
                                    .child(self.favicon(&open.url, 12.))
                                    .child(
                                        div().max_w(px(200.)).truncate().child(open.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "thread-chip-x-{}",
                                                open.url
                                            )))
                                            .cursor_pointer()
                                            .text_color(theme.ink_3)
                                            .hover(move |style| style.text_color(ink))
                                            .child(ui::icon(icons::CLOSE, theme.ink_3))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.mentions.retain(|given| *given != tab);
                                                cx.notify();
                                            })),
                                    )
                            }),
                        ))
                    })
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(space::S2))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .py(px(space::S1 + 2.))
                                    .body()
                                    .child(self.prompt.clone()),
                            )
                            .child(
                                Button::ghost("thread-at", "", theme)
                                    .icon(icons::AT)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let text = this.prompt.read(cx).text().to_owned();
                                        let text = if text.is_empty()
                                            || text.ends_with(char::is_whitespace)
                                        {
                                            format!("{text}@")
                                        } else {
                                            format!("{text} @")
                                        };
                                        this.prompt
                                            .update(cx, |input, cx| input.set_text(text, cx));
                                        this.mention = Some(String::new());
                                        window.focus(&this.prompt.focus_handle(cx));
                                        cx.notify();
                                    })),
                            )
                            .when(running, |row| {
                                row.child(
                                    Button::secondary("stop-ai", "Stop", theme)
                                        .icon(icons::STOP)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.request(json!({ "method": "interrupt" }), cx);
                                        })),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
}

/// A detail gives way before the title does (jaal-design: hosts max 40%).
fn relative_width() -> gpui::DefiniteLength {
    gpui::relative(0.4)
}

impl Render for ThreadView {
    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let count = self.transcript.turns.len();
        let turns: Vec<AnyElement> = self
            .transcript
            .turns
            .clone()
            .iter()
            .enumerate()
            .map(|(index, turn)| self.turn(index, turn, index + 1 == count, cx))
            .collect();
        let approvals: Vec<_> = (0..self.transcript.approvals.len())
            .map(|index| self.approval(index, cx))
            .collect();
        let opening = count == 0 && self.request_error.is_none();
        let error = self
            .request_error
            .clone()
            .filter(|_| self.transcript.error.is_none());
        div()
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
            .child(self.header(cx))
            .child(
                div()
                    .id("ai-transcript")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        div()
                            .w_full()
                            .max_w(px(COLUMN + 2. * space::S6))
                            .mx_auto()
                            .px(px(space::S6))
                            .pt(px(space::S4))
                            .pb(px(space::S8))
                            .flex()
                            .flex_col()
                            .gap(px(space::S8))
                            .children(turns)
                            .children(approvals)
                            .when(opening, |column| {
                                column.child(self.step_line(
                                    "opening".into(),
                                    "Starting",
                                    None,
                                    "running",
                                    cx,
                                ))
                            })
                            .children(
                                error.map(|error| div().text_color(theme.ink_2).child(error)),
                            ),
                    ),
            )
            .child(self.composer(cx))
            .when(self.choosing_model, |page| page.child(self.model_menu(cx)))
    }
}
