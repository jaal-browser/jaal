//! What jaal shows above a tab an agent works in: its question and
//! the bar. The browser window shows them on the tab in view; the Agent
//! window, which has no jaal chrome of its own, on the tab it shows.

use std::collections::HashMap;

use gpui::{AnyElement, Context, Window as GpuiWindow, prelude::*};
use jaal_engine::{AgentOverlay, BrowserLease, Event, Placement, Tab, Window};
use serde_json::json;

use super::super::{Shell, vault_ops::SignInChoice};
use crate::{
    agent_bar::{self, AgentBar, Doing},
    ask::{self, Answer, Ask, Waiting},
    log,
    overlay::{self, Hosted},
    tab_ask::{self, TabAsk},
    theme::PAGE_FRAME,
};

#[derive(Default)]
pub(in crate::shell) struct OverTabs {
    open: HashMap<Window, OverTab>,
    /// The tab the Agent window shows, which has no row in the sidebar's
    /// own list of tabs.
    agents: Option<(Window, Tab)>,
    /// What the browser window's page last gave up for the bar.
    pub(in crate::shell) room: i32,
}

struct OverTab {
    tab: Tab,
    bar: Hosted<AgentBar>,
    styled: Option<BrowserLease>,
    card: Option<Card>,
}

struct Card {
    view: Hosted<TabAsk>,
    /// What it asks and how tall that is: anything else opens a new card.
    ask: (String, i32),
    placement: Placement,
}

/// Who works in a tab, as the user knows it.
pub(in crate::shell) struct Asker {
    pub who: String,
    pub provider: String,
    /// The thread's title.
    pub session: String,
    /// Another app's agent. It names itself, so its name never shows
    /// without saying that it comes from outside.
    pub outside: bool,
}

impl Shell {
    /// How much shorter the browser window's page is for the bar.
    pub(in crate::shell) fn agent_bar_room(&self) -> i32 {
        let open = self
            .thread_browser
            .over
            .open
            .contains_key(&self.engine_window);
        if open { agent_bar::HEIGHT } else { 0 }
    }

    pub(in crate::shell) fn over_tab_event(&mut self, event: &Event, cx: &mut Context<Self>) {
        if let Event::TabInserted(state) | Event::TabState(state) = event
            && state.active
            && let Some(window) = state.window.filter(|window| *window != self.engine_window)
        {
            self.thread_browser.over.agents = Some((window, state.tab));
        }
        let moved = matches!(event, Event::TabState(_) | Event::TabRemoved { .. });
        if moved
            && !(self.thread_browser.tabs.is_empty() && self.thread_browser.over.open.is_empty())
        {
            // The shell sets the active tab after this runs.
            cx.spawn(async move |this, cx| {
                let _ = this.update(cx, |shell, cx| shell.sync_over_tabs(cx));
            })
            .detach();
        }
    }

    /// The tabs in view that an agent works in, by window.
    fn agent_tabs_in_view(&self) -> Vec<(Window, Tab)> {
        let page_shown = self.selected_thread.is_none()
            && self.settings_view.is_none()
            && self.library_view.is_none();
        let here = self.active.filter(|_| page_shown);
        here.map(|tab| (self.engine_window, tab))
            .into_iter()
            .chain(self.thread_browser.over.agents)
            .filter(|(_, tab)| self.thread_browser.tabs.contains_key(tab))
            .collect()
    }

    pub(in crate::shell) fn agent_tab_in_view(&self, tab: Tab) -> bool {
        self.agent_tabs_in_view()
            .iter()
            .any(|(_, shown)| *shown == tab)
    }

    /// Opens, updates and closes the bar and the question for the tabs in
    /// view.
    pub(in crate::shell) fn sync_over_tabs(&mut self, cx: &mut Context<Self>) {
        let wanted = self.agent_tabs_in_view();
        let stale: Vec<Window> = self
            .thread_browser
            .over
            .open
            .iter()
            .filter(|(window, over)| !wanted.contains(&(**window, over.tab)))
            .map(|(window, _)| *window)
            .collect();
        for window in stale {
            if let Some(over) = self.thread_browser.over.open.remove(&window) {
                over.bar.close(self.engine, window, cx);
                if let Some(card) = over.card {
                    card.view.close(self.engine, window, cx);
                }
            }
            if window != self.engine_window {
                let _ = self
                    .engine
                    .set_page_placement(window, Placement::inset(0, 0, 0, 0));
            }
            cx.notify();
        }
        self.take_ask_pictures(cx);
        for (window, tab) in wanted {
            self.sync_bar(window, tab, cx);
            self.sync_card(window, tab, cx);
        }
        if self.thread_browser.over.room != self.agent_bar_room() {
            self.apply_layout(cx);
        }
    }

    fn sync_bar(&mut self, window: Window, tab: Tab, cx: &mut Context<Self>) {
        let Some(owned) = self.thread_browser.tabs.get(&tab) else {
            return;
        };
        let thread = owned.thread.clone();
        let doing = owned.bar_status();
        let lease = owned.lease;
        let theme = self.theme.clone();
        let asker = self.asker(&thread);
        let name = if asker.session.is_empty() {
            &asker.who
        } else {
            &asker.session
        };
        let session = if asker.outside {
            format!("Outside · {name}")
        } else {
            name.clone()
        };
        let page = self
            .browser_thread_tabs(&thread)
            .into_iter()
            .find(|work| work.tab == tab)
            .map(|work| work.title)
            .unwrap_or_default();
        if let Some(over) = self.thread_browser.over.open.get_mut(&window) {
            if over.styled != lease || over.bar.entity.read(cx).theme != theme {
                over.styled = lease;
                style_overlay(self.engine, lease, &theme);
            }
            over.bar.entity.update(cx, |bar, cx| {
                if bar.doing != doing
                    || bar.theme != theme
                    || bar.session != session
                    || bar.page != page
                    || bar.provider != asker.provider
                    || bar.outside != asker.outside
                {
                    bar.session = session;
                    bar.page = page;
                    bar.provider = asker.provider;
                    bar.outside = asker.outside;
                    bar.doing = doing;
                    bar.theme = theme;
                    cx.notify();
                }
            });
            return;
        }
        style_overlay(self.engine, lease, &theme);
        let bare = window != self.engine_window;
        let shared = !bare && (self.shared_overlay || self.engine.is_mock());
        let bar = AgentBar {
            shell: cx.entity().downgrade(),
            thread,
            tab,
            session,
            page,
            outside: asker.outside,
            provider: asker.provider,
            doing,
            theme,
            bare,
            shared,
        };
        let bar = if shared {
            Some(Hosted::inline(cx.new(|_| bar)))
        } else if bare && self.engine.is_mock() {
            None
        } else {
            let options = agent_bar::view_options(bare, self.page_sides(window));
            tab_ask::open_popup(bar, self.engine, window, options, cx)
                .and_then(|(popup, view)| Hosted::attached(popup, view, cx))
        };
        let Some(bar) = bar else {
            return;
        };
        if bare {
            let page = Placement::inset(0, agent_bar::HEIGHT, 0, 0);
            let _ = self.engine.set_page_placement(window, page);
        }
        let over = OverTab {
            tab,
            bar,
            styled: lease,
            card: None,
        };
        self.thread_browser.over.open.insert(window, over);
        log("ui: agent bar opened");
        cx.notify();
    }

    fn sync_card(&mut self, window: Window, tab: Tab, cx: &mut Context<Self>) {
        let (waiting, thread) = match self.tab_ask(tab) {
            Some((waiting, thread)) => (Some(waiting), thread),
            None => (None, String::new()),
        };
        let ask = waiting
            .as_ref()
            .map(|waiting| (waiting.id.clone(), tab_ask::card_height(waiting)));
        let Some(over) = self.thread_browser.over.open.get_mut(&window) else {
            return;
        };
        if over.card.as_ref().map(|card| &card.ask) == ask.as_ref() {
            if let (Some(card), Some(waiting)) = (&over.card, waiting) {
                let theme = self.theme.clone();
                card.view.entity.update(cx, |card, cx| {
                    card.waiting = waiting;
                    card.theme = theme;
                    cx.notify();
                });
            }
            return;
        }
        if let Some(card) = over.card.take() {
            card.view.close(self.engine, window, cx);
            cx.notify();
        }
        let (Some(waiting), Some(ask)) = (waiting, ask) else {
            return;
        };
        let placement = self.card_placement(window, &waiting, ask.1);
        let asker = self.asker(&thread);
        let shared = window == self.engine_window && (self.shared_overlay || self.engine.is_mock());
        let card = TabAsk {
            shell: cx.entity().downgrade(),
            tab,
            waiting,
            who: asker.who,
            provider: asker.provider,
            session: match (asker.outside, asker.session) {
                (false, session) => session,
                (true, session) if session.is_empty() => "Outside agent".into(),
                (true, session) => format!("Outside agent \u{b7} {session}"),
            },
            theme: self.theme.clone(),
            shared,
        };
        let view = if shared {
            Some(Hosted::inline(cx.new(|_| card)))
        } else {
            card.open(self.engine, window, placement, cx)
                .and_then(|(popup, view)| Hosted::attached(popup, view, cx))
        };
        if let (Some(view), Some(over)) = (view, self.thread_browser.over.open.get_mut(&window)) {
            over.card = Some(Card {
                view,
                ask,
                placement,
            });
            log("ui: agent question opened over its tab");
        }
        cx.notify();
    }

    /// Moves the browser window's bar and card with its page.
    pub(in crate::shell) fn place_over_tab(&mut self, cx: &mut Context<Self>) {
        let window = self.engine_window;
        let Some(over) = self.thread_browser.over.open.get(&window) else {
            return;
        };
        if let Some((_, view)) = over.bar.child {
            let options = agent_bar::view_options(false, self.page_sides(window));
            let _ = self.engine.update_view(window, view, options);
        }
        let Some(card) = &over.card else {
            return;
        };
        let waiting = &card.view.entity.read(cx).waiting;
        let placement = self.card_placement(window, waiting, card.ask.1);
        if let Some((_, view)) = card.view.child {
            let options = tab_ask::view_options(placement);
            let _ = self.engine.update_view(window, view, options);
        }
        if let Some(over) = self.thread_browser.over.open.get_mut(&window)
            && let Some(card) = &mut over.card
        {
            card.placement = placement;
        }
    }

    fn page_sides(&self, window: Window) -> (i32, i32) {
        if window == self.engine_window {
            (self.page_left(), self.page_right())
        } else {
            (0, 0)
        }
    }

    fn card_placement(&self, window: Window, waiting: &Waiting, tall: i32) -> Placement {
        let sides = self.page_sides(window);
        // Only the browser window's size is known, for a card at a field.
        if window == self.engine_window
            && let Ask::SignIn(pending) = &waiting.ask
            && let (Some(field), Some(info)) = (pending.field, self.info)
        {
            let client = (info.client_width, info.client_height);
            return tab_ask::field_placement(field, tall, sides.0, client);
        }
        let frame = if window == self.engine_window {
            PAGE_FRAME
        } else {
            0
        };
        tab_ask::low_placement(tall, sides, frame)
    }

    /// The question waiting on `tab`, and the thread that asks it. A tab the
    /// user drives has the bar to give it back, and needs no card.
    fn tab_ask(&self, tab: Tab) -> Option<(Waiting, String)> {
        let thread = self.thread_browser.tabs.get(&tab)?.thread.clone();
        let mut work = self.browser_thread_tabs(&thread);
        work.retain(|work| work.tab == tab);
        let waiting = ask::waiting(&work, &[], None)
            .into_iter()
            .find(|waiting| !matches!(waiting.ask, Ask::HandBack { .. }))?;
        Some((waiting, thread))
    }

    /// The user answered the card over `tab`. An answer to a question that
    /// is gone does nothing.
    pub(crate) fn answer_tab_ask(
        &mut self,
        tab: Tab,
        id: &str,
        answer: Answer,
        cx: &mut Context<Self>,
    ) {
        if let Some((waiting, thread)) = self.tab_ask(tab)
            && waiting.id == id
        {
            self.answer_ask(&thread, &waiting, answer, cx);
            self.sync_over_tabs(cx);
        }
    }

    pub(crate) fn take_over_tab(&mut self, thread: &str, tab: Tab, cx: &mut Context<Self>) {
        let Some(owned) = self
            .thread_browser
            .tabs
            .get_mut(&tab)
            .filter(|owned| owned.thread == thread)
        else {
            return;
        };
        if owned.sign_in.is_some() {
            return self.choose_sign_in(thread, tab, SignInChoice::TakeOver, cx);
        }
        let paused = owned
            .lease
            .is_none_or(|lease| self.engine.browser_lease_pause(lease).is_ok());
        if paused {
            owned.paused = true;
            self.update_thread(cx);
            self.sync_over_tabs(cx);
            cx.notify();
        }
    }

    pub(crate) fn stop_agent(&mut self, thread: &str, _: Tab, cx: &mut Context<Self>) {
        self.send_ai(json!({ "method": "interrupt", "threadId": thread }), cx);
    }

    pub(in crate::shell) fn asker(&self, thread: &str) -> Asker {
        let known = self
            .ai
            .threads
            .iter()
            .chain(self.selected_thread.as_ref())
            .find(|known| known.id == thread);
        let Some(thread) = known else {
            return Asker {
                who: "Agent".into(),
                provider: String::new(),
                session: String::new(),
                outside: false,
            };
        };
        if thread.provider != "outside" {
            return Asker {
                who: self.model_short_name(thread),
                provider: thread.provider.clone(),
                session: thread.title.clone(),
                outside: false,
            };
        }
        // A session with no title of its own is named after its agent.
        let (who, session) = match thread.title.strip_suffix(" session") {
            Some(agent) => (agent.to_owned(), String::new()),
            None => ("Another app".into(), thread.title.clone()),
        };
        Asker {
            provider: brand(&who).into(),
            who,
            session,
            outside: true,
        }
    }

    /// The bar and the card drawn inside the browser window's own surface,
    /// in the mock and in shared mode.
    pub(in crate::shell) fn inline_over_tab(&self, window: &GpuiWindow) -> Vec<AnyElement> {
        let Some(over) = self.thread_browser.over.open.get(&self.engine_window) else {
            return Vec::new();
        };
        let mut parts = Vec::new();
        if over.bar.child.is_none() {
            let sides = self.page_sides(self.engine_window);
            let placement = agent_bar::view_options(false, sides).placement;
            let bar = overlay::place(window, placement).child(over.bar.entity.clone());
            parts.push(gpui::deferred(bar).with_priority(2).into_any_element());
        }
        if let Some(card) = over.card.as_ref().filter(|card| card.view.child.is_none()) {
            let card = overlay::place(window, card.placement).child(card.view.entity.clone());
            parts.push(gpui::deferred(card).with_priority(3).into_any_element());
        }
        parts
    }
}

impl super::AgentTab {
    fn bar_status(&self) -> Doing {
        let asks = self.sign_in.is_some() || !self.approvals.is_empty();
        if self.paused {
            Doing::Yours {
                can_give_back: !asks,
            }
        } else if asks {
            Doing::Waiting
        } else {
            // A run can be typing in one tab while another loads.
            let step = self
                .active
                .as_ref()
                .and_then(|frame| frame["call"]["title"].as_str());
            Doing::Working(step.map(str::to_owned))
        }
    }
}

fn style_overlay(
    engine: jaal_engine::Engine,
    lease: Option<BrowserLease>,
    theme: &crate::theme::Theme,
) {
    use crate::theme::argb;
    if let Some(lease) = lease {
        let _ = engine.browser_lease_set_overlay(
            lease,
            Some(AgentOverlay {
                accent: argb(theme.accent),
                on_accent: argb(theme.on_accent),
                wait: argb(theme.accent),
                wait_fill: argb(theme.accent_fill),
                label: "Agent",
                dark: theme.dark,
            }),
        );
    }
}

/// The lab behind an agent that names itself, for its logo.
fn brand(agent: &str) -> &'static str {
    let agent = agent.to_lowercase();
    ["claude", "codex"]
        .into_iter()
        .find(|lab| agent.contains(lab))
        .unwrap_or_default()
}
