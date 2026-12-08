//! The shell's half of the A4c live view: when the agent bar shows, moving
//! the page down for it, the lease edge, the approval card and change list,
//! and the engine's overlay style. The bar's look is in agent_bar.rs and
//! what it says in live_view.rs.

#[cfg(feature = "mock")]
mod live_mock;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use jaal_engine::{AgentOverlay, BrowserLease, Placement, Tab, ViewOptions};
use serde_json::{Value, json};

use super::{LayoutMode, Shell};
use crate::agent_bar::{AgentBar, BarAction};
use crate::command_bar::child_window_options;
use crate::live_popover::{self, Content, LivePopover};
use crate::live_view::{self, Bar, Change, Phase};
use crate::log;
use crate::overlay::{self, Hosted};
use crate::theme::{self, PAGE_FRAME, PAGE_RADIUS, live};

gpui::actions!(jaal, [GiveBack]);

/// Ctrl+Shift+Enter while a jaal window has focus. While the page has it,
/// the engine's shortcut filter claims the key (shortcuts.rs).
pub(super) fn bind_keys(cx: &mut gpui::App) {
    cx.bind_keys([gpui::KeyBinding::new(
        "secondary-shift-enter",
        GiveBack,
        None,
    )]);
}

#[derive(Default)]
pub(super) struct LiveState {
    pub(super) bar: Option<(Hosted<AgentBar>, Tab)>,
    /// The page rect is moved down for the bar, and what the engine was
    /// last told.
    pub(super) docked: bool,
    pub(super) applied_dock: bool,
    pub(super) popover: Option<(Hosted<LivePopover>, Tab)>,
    /// Finished and failed runs keep their bar until dismissed.
    pub(super) ended: HashMap<Tab, Bar>,
    /// The person's change count since the pause, from the engine.
    pub(super) edits: HashMap<Tab, u32>,
    pub(super) changes: HashMap<Tab, Vec<Change>>,
    /// Approval cards hidden with Esc: the request stays held.
    pub(super) hidden: HashSet<String>,
    /// Threads the person stopped: their bar goes without a result.
    pub(super) stopped: HashSet<String>,
    /// The overlay style each lease was given, so it is sent once per
    /// lease and look.
    pub(super) overlays: HashMap<Tab, (u64, u32, bool)>,
    /// Where the bar's change chip starts, from the bar's left edge.
    pub(super) chip_x: Rc<std::cell::Cell<f32>>,
    #[cfg(feature = "mock")]
    pub(super) mock: Option<live_mock::MockAgent>,
}

impl LiveState {
    pub(super) fn forget_changes(&mut self, tab: Tab) {
        self.changes.remove(&tab);
    }
}

impl Shell {
    /// The page's top edge: under the bar's strip while it shows.
    pub(super) fn page_top(&self) -> i32 {
        match self.layout_mode {
            Some(LayoutMode::PageAlone) => 0,
            _ if self.live.docked => PAGE_FRAME + live::BAR_STRIP,
            _ => PAGE_FRAME,
        }
    }

    fn live_on(&self) -> bool {
        self.settings.ai.threads_on()
    }

    pub(super) fn agent_label(&self, thread: &str) -> String {
        let provider = self
            .ai
            .threads
            .iter()
            .chain(self.selected_thread.as_ref())
            .find(|item| item.id == thread)
            .map(|item| item.provider.clone())
            .unwrap_or_default();
        let model = self.settings.ai.model(&provider);
        let instance = self
            .providers
            .as_ref()
            .and_then(|list| list.instance(&provider));
        let name = instance
            .and_then(|instance| {
                instance
                    .models
                    .iter()
                    .find(|item| item.id == model)
                    .or_else(|| instance.models.iter().find(|item| item.default))
                    .map(|item| item.name.clone())
                    .or_else(|| Some(instance.name.clone()))
            })
            .unwrap_or_else(|| "Agent".into());
        live_view::overlay_label(&name).to_owned()
    }

    fn thread_title(&self, thread: &str) -> String {
        self.ai
            .threads
            .iter()
            .chain(self.selected_thread.as_ref())
            .find(|item| item.id == thread)
            .map_or_else(|| "Agent".into(), |item| item.title.clone())
    }

    /// The bar for a driven tab, or for one whose run just ended.
    pub(super) fn live_bar(&self, tab: Tab) -> Option<Bar> {
        if !self.live_on() {
            return None;
        }
        if let Some(bar) = self.live.ended.get(&tab) {
            return Some(bar.clone());
        }
        let parts = self.live_parts(tab)?;
        let phase = if parts.paused {
            Phase::Driving
        } else if !parts.approvals.is_empty() {
            Phase::Waiting
        } else {
            Phase::Working
        };
        Some(Bar {
            tab,
            title: self.thread_title(&parts.thread),
            agent: self.agent_label(&parts.thread),
            thread: parts.thread,
            phase,
            step: if parts.step.is_empty() {
                "Starting".into()
            } else {
                parts.step
            },
            steps: parts.steps,
            held: parts.held,
            changes: self.live.edits.get(&tab).copied().unwrap_or_default(),
            outcome: String::new(),
        })
    }

    /// The bar's status for a thread, for its sidebar row: the run's
    /// driven tab, the active one first.
    pub(super) fn thread_live_bar(&self, thread: &str) -> Option<Bar> {
        let mut tabs: Vec<Tab> = self
            .driven_tabs()
            .into_iter()
            .chain(self.live.ended.keys().copied())
            .collect();
        tabs.sort_by_key(|tab| Some(*tab) != self.active);
        tabs.into_iter()
            .filter_map(|tab| self.live_bar(tab))
            .find(|bar| bar.thread == thread)
    }

    /// A run ended: keep its result on the bar until dismissed, unless the
    /// person stopped it.
    pub(super) fn end_live_view(&mut self, thread: &str, steps: u32, tabs: &[Tab]) {
        let stopped = self.live.stopped.remove(thread);
        for &tab in tabs {
            self.live.edits.remove(&tab);
            self.live.changes.remove(&tab);
            self.live.overlays.remove(&tab);
            if stopped || !self.live_on() {
                continue;
            }
            let transcript = self.ai.transcript(thread);
            let (phase, outcome) = match transcript.status.as_str() {
                "cancelled" | "interrupted" => continue,
                "failed" => (
                    Phase::Failed,
                    transcript
                        .error
                        .filter(|error| !error.is_empty())
                        .unwrap_or_else(|| "the run failed".into()),
                ),
                _ => (
                    Phase::Finished,
                    self.row_for(tab)
                        .map(|row| row.title.to_string())
                        .unwrap_or_default(),
                ),
            };
            if let Some(mut bar) = self.live_bar(tab) {
                bar.phase = phase;
                bar.steps = steps;
                bar.outcome = outcome;
                bar.held = None;
                self.live.ended.insert(tab, bar);
            }
        }
    }

    /// The page shows the tab itself, not the Library, Settings or a thread.
    fn page_shows_tab(&self) -> bool {
        self.library_view.is_none()
            && self.settings_view.is_none()
            && self.thread_view.is_none()
            && self.crash_view.is_none()
            && self.layout_mode != Some(LayoutMode::PageAlone)
    }

    /// Bring the bar, the page rect, the edge, the popover and the
    /// engine's overlay in line with the driven tabs. Cheap when nothing
    /// changed; call it after anything that can change them.
    pub(super) fn sync_live_view(&mut self, cx: &mut Context<Self>) {
        // A finished bar stays until the person switches tab or the page
        // moves on.
        let active = self.active;
        let ended: Vec<Tab> = self.live.ended.keys().copied().collect();
        for tab in ended {
            let gone = self.row_for(tab).is_none();
            if gone
                || (Some(tab) != active && self.live.bar.as_ref().is_some_and(|(_, t)| *t == tab))
            {
                self.live.ended.remove(&tab);
            }
        }
        if !self.live_on() {
            self.live.ended.clear();
        }
        let bar = active
            .filter(|_| self.page_shows_tab())
            .and_then(|tab| self.live_bar(tab));
        self.style_overlays();
        let docked = bar.is_some();
        if docked != self.live.docked {
            self.live.docked = docked;
            log(&format!(
                "ui: agent bar {}",
                if docked { "shown" } else { "hidden" }
            ));
            self.apply_layout(cx);
        }
        self.apply_window_style();
        match bar {
            Some(bar) => self.show_agent_bar(bar, cx),
            None => {
                if let Some((hosted, _)) = self.live.bar.take() {
                    hosted.close(self.engine, self.engine_window, cx);
                }
                self.close_live_popover_now(cx);
            }
        }
        cx.notify();
    }

    fn bar_placement(&self) -> Placement {
        Placement {
            left: Some(self.page_left()),
            right: Some(self.page_right()),
            top: Some(PAGE_FRAME),
            height: Some(live::BAR_HEIGHT as i32),
            ..Placement::default()
        }
    }

    fn show_agent_bar(&mut self, bar: Bar, cx: &mut Context<Self>) {
        let tab = bar.tab;
        let changes_open = self.live.popover.as_ref().is_some_and(|(popover, _)| {
            matches!(popover.entity.read(cx).content(), Content::Changes { .. })
        });
        let theme = self.theme.clone();
        if let Some((hosted, shown)) = &mut self.live.bar {
            *shown = tab;
            let entity = hosted.entity.clone();
            let next = bar.clone();
            cx.defer(move |cx| {
                entity.update(cx, |view, cx| view.set(next, theme, changes_open, cx));
            });
            if let Some((_, view)) = hosted.child {
                let _ = self.engine.update_view(
                    self.engine_window,
                    view,
                    ViewOptions::opaque(self.bar_placement()),
                );
            }
        } else {
            let shell = cx.entity().downgrade();
            let hosted = if self.shared_overlay || self.engine.is_mock() {
                let chip = self.live.chip_x.clone();
                Some(Hosted::inline(
                    cx.new(|_| AgentBar::new(shell, bar.clone(), theme, chip)),
                ))
            } else {
                let width = self.info.map_or(800, |info| {
                    info.client_width - self.page_left() - self.page_right()
                });
                let next = bar.clone();
                let chip = self.live.chip_x.clone();
                cx.open_window(
                    child_window_options(width, live::BAR_HEIGHT as i32),
                    |_, cx| cx.new(|_| AgentBar::new(shell, next, theme, chip)),
                )
                .ok()
                .and_then(|handle| {
                    let view = handle
                        .update(cx, |_, window, _| crate::native_view(window))
                        .ok()?;
                    self.engine
                        .attach_view(
                            self.engine_window,
                            view,
                            ViewOptions::opaque(self.bar_placement()),
                        )
                        .ok()?;
                    Hosted::attached(handle, view, cx)
                })
            };
            match hosted {
                Some(hosted) => self.live.bar = Some((hosted, tab)),
                None => log("ui: could not open the agent bar"),
            }
        }
        self.sync_live_popover(&bar, cx);
    }

    /// The engine draws the cursor and highlight. It is given the space's
    /// colors and the agent's name once per lease and look; GPUI never
    /// calls it with AI off, so the engine never makes the layer.
    fn style_overlays(&mut self) {
        if !self.live_on() {
            return;
        }
        let theme = &self.theme;
        let accent = theme::argb(theme.accent);
        for tab in self.driven_tabs() {
            let Some(parts) = self.live_parts(tab) else {
                continue;
            };
            let Some(lease @ BrowserLease { epoch, .. }) = parts.lease else {
                continue;
            };
            let key = (epoch, accent, theme.dark);
            if self.live.overlays.get(&tab) == Some(&key) {
                continue;
            }
            let label = self.agent_label(&parts.thread);
            let style = AgentOverlay {
                accent,
                on_accent: theme::argb(theme.on_accent),
                wait: theme::argb(theme.wait),
                wait_fill: theme::argb(theme.wait_fill),
                label: &label,
                dark: theme.dark,
            };
            match self.engine.browser_lease_set_overlay(lease, Some(style)) {
                Ok(()) => {
                    log(&format!("ui: agent overlay styled for epoch {epoch}"));
                    self.live.overlays.insert(tab, key);
                }
                // An engine before ABI 1.27 has no overlay; ask once.
                Err(jaal_engine::Error::Unsupported) => {
                    self.live.overlays.insert(tab, key);
                }
                Err(error) => log(&format!("ui: agent overlay: {error}")),
            }
        }
    }

    /// The edge in the default overlay mode: the engine's page outline and
    /// shadow in the accent. The shared overlay draws the spec's ring.
    pub(super) fn live_edge_style(&self) -> Option<(u32, u32, f32)> {
        if self.shared_overlay || self.engine.is_mock() {
            return None;
        }
        let bar = self.live.bar.as_ref()?;
        let phase = self.live_bar(bar.1)?.phase;
        phase.shows_edge().then(|| {
            (
                theme::argb(self.theme.accent),
                theme::argb(self.theme.accent_fill),
                6.,
            )
        })
    }

    fn sync_live_popover(&mut self, bar: &Bar, cx: &mut Context<Self>) {
        let wanted = match bar.phase {
            Phase::Waiting => self.live_parts(bar.tab).and_then(|parts| {
                let approval = parts.approvals.into_iter().find(|approval| {
                    approval["id"]
                        .as_str()
                        .is_some_and(|id| !self.live.hidden.contains(id))
                })?;
                let facts = live_view::facts(&approval, Some(parts.step.as_str()))?;
                Some(self.approval_content(bar, facts))
            }),
            Phase::Driving => self.live.popover.as_ref().and_then(|(popover, _)| {
                matches!(popover.entity.read(cx).content(), Content::Changes { .. }).then(|| {
                    Content::Changes {
                        agent: bar.agent.clone(),
                        rows: self.live.changes.get(&bar.tab).cloned().unwrap_or_default(),
                    }
                })
            }),
            _ => None,
        };
        match wanted {
            Some(content) => self.show_live_popover(bar.tab, content, cx),
            None => self.close_live_popover_now(cx),
        }
    }

    fn page_size(&self) -> (f32, f32) {
        let info = self.info;
        let width =
            info.map_or(1100, |info| info.client_width) - self.page_left() - self.page_right();
        let height = info.map_or(700, |info| info.client_height) - self.page_top() - PAGE_FRAME;
        (width as f32, height as f32)
    }

    fn approval_content(&self, bar: &Bar, facts: live_view::Facts) -> Content {
        let height = live_view::card_height(facts.rows.len() + 1);
        let (_, _, below, tip) = live_view::card_origin(facts.anchor, self.page_size(), height);
        Content::Approval {
            thread: bar.thread.clone(),
            agent: bar.agent.clone(),
            facts,
            tip,
            below,
        }
    }

    fn popover_placement(&self, content: &Content) -> Placement {
        let margin = live_popover::MARGIN;
        let (x, y, width, height) = match content {
            Content::Approval { facts, .. } => {
                let height = live_view::card_height(facts.rows.len() + 1);
                let (x, y, _, _) = live_view::card_origin(facts.anchor, self.page_size(), height);
                (
                    self.page_left() as f32 + x,
                    self.page_top() as f32 + y,
                    live_view::CARD_WIDTH,
                    height + 8.,
                )
            }
            Content::Changes { rows, .. } => (
                self.page_left() as f32 + self.live.chip_x.get() - 12.,
                (PAGE_FRAME as f32) + live::BAR_HEIGHT / 2. + 11. + 8.,
                live_popover::CHANGES_WIDTH,
                28. + 62. * rows.len().max(1) as f32 + 48.,
            ),
        };
        Placement {
            left: Some((x - margin).round() as i32),
            top: Some((y - margin).round() as i32),
            width: Some((width + 2. * margin).round() as i32),
            height: Some((height + 2. * margin).round() as i32),
            ..Placement::default()
        }
    }

    fn show_live_popover(&mut self, tab: Tab, content: Content, cx: &mut Context<Self>) {
        let placement = self.popover_placement(&content);
        let theme = self.theme.clone();
        if let Some((hosted, shown)) = &mut self.live.popover
            && *shown == tab
            && std::mem::discriminant(hosted.entity.read(cx).content())
                == std::mem::discriminant(&content)
        {
            let entity = hosted.entity.clone();
            let child = hosted.child;
            cx.defer(move |cx| entity.update(cx, |view, cx| view.set(content, theme, cx)));
            if let Some((_, view)) = child {
                let _ = self.engine.update_view(
                    self.engine_window,
                    view,
                    ViewOptions::opaque(placement),
                );
            }
            return;
        }
        self.close_live_popover_now(cx);
        let shell = cx.entity().downgrade();
        log(&format!(
            "ui: live popover {}",
            match content {
                Content::Approval { .. } => "approval",
                Content::Changes { .. } => "changes",
            }
        ));
        if self.shared_overlay || self.engine.is_mock() {
            let entity = cx.new(|cx| LivePopover::new(shell, tab, content, theme, cx));
            self.live.popover = Some((Hosted::inline(entity.clone()), tab));
            self.later_in_window(cx, move |_, window, cx| {
                entity.update(cx, |view, _| view.focus_card(window));
            });
            return;
        }
        let (width, height) = (
            placement.width.unwrap_or_default(),
            placement.height.unwrap_or_default(),
        );
        let opened = cx
            .open_window(child_window_options(width, height), |_, cx| {
                cx.new(|cx| LivePopover::new(shell, tab, content, theme, cx))
            })
            .ok()
            .and_then(|handle| {
                let view = handle
                    .update(cx, |view, window, _| {
                        crate::activate(window);
                        view.focus_card(window);
                        crate::native_view(window)
                    })
                    .ok()?;
                self.engine
                    .attach_view(self.engine_window, view, ViewOptions::opaque(placement))
                    .ok()?;
                Hosted::attached(handle, view, cx)
            });
        match opened {
            Some(hosted) => self.live.popover = Some((hosted, tab)),
            None => log("ui: could not open the live popover"),
        }
    }

    fn close_live_popover_now(&mut self, cx: &mut Context<Self>) {
        if let Some((hosted, _)) = self.live.popover.take() {
            hosted.close(self.engine, self.engine_window, cx);
        }
    }

    /// Esc or a click away: an approval card hides and its request stays
    /// held; the change list closes.
    pub(crate) fn close_live_popover(&mut self, tab: Tab, hide: bool, cx: &mut Context<Self>) {
        let Some((hosted, shown)) = &self.live.popover else {
            return;
        };
        if *shown != tab {
            return;
        }
        if hide && let Content::Approval { facts, .. } = hosted.entity.read(cx).content() {
            self.live.hidden.insert(facts.id.clone());
        }
        self.close_live_popover_now(cx);
        self.refocus_page(cx);
        self.sync_live_view(cx);
    }

    pub(crate) fn agent_bar_action(&mut self, tab: Tab, action: BarAction, cx: &mut Context<Self>) {
        log(&format!("ui: agent bar {action:?}"));
        #[cfg(feature = "mock")]
        if self.live.mock.is_some() {
            self.mock_agent_action(tab, action, cx);
            return;
        }
        let thread = self.live_bar(tab).map(|bar| bar.thread);
        match action {
            BarAction::TakeOver => self.take_over_browser_tab(tab, cx),
            BarAction::GiveBack => {
                if let Some(thread) = thread {
                    self.close_live_popover_now(cx);
                    self.give_back_browser_tab(&thread, tab, cx);
                }
            }
            BarAction::Stop => {
                if let Some(thread) = thread {
                    self.live.stopped.insert(thread.clone());
                    self.send_ai(json!({ "method": "interrupt", "threadId": thread }), cx);
                }
            }
            BarAction::Step => {
                let bar = self.live_bar(tab);
                if bar.as_ref().is_some_and(|bar| bar.phase == Phase::Waiting) {
                    self.live.hidden.clear();
                    self.sync_live_view(cx);
                } else if let Some(thread) = thread {
                    self.reopen_thread(&thread, cx);
                }
            }
            BarAction::Changes => self.toggle_change_list(tab, cx),
            BarAction::Receipt | BarAction::OpenThread => {
                if let Some(thread) = thread {
                    self.reopen_thread(&thread, cx);
                }
            }
            BarAction::Dismiss => {
                self.live.ended.remove(&tab);
                self.sync_live_view(cx);
            }
        }
    }

    fn toggle_change_list(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let open = self.live.popover.as_ref().is_some_and(|(popover, _)| {
            matches!(popover.entity.read(cx).content(), Content::Changes { .. })
        });
        if open {
            self.close_live_popover_now(cx);
            self.sync_live_view(cx);
            return;
        }
        let Some(lease) = self.live_parts(tab).and_then(|parts| parts.lease) else {
            return;
        };
        let (send, receive) = futures::channel::oneshot::channel();
        if self
            .engine
            .browser_lease_changes(lease, move |reply| {
                let _ = send.send(reply);
            })
            .is_err()
        {
            return;
        }
        cx.spawn(async move |this, cx| {
            let reply = receive
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or(Value::Null);
            let _ = this.update(cx, |shell, cx| shell.open_change_list(tab, &reply, cx));
        })
        .detach();
    }

    pub(super) fn open_change_list(&mut self, tab: Tab, reply: &Value, cx: &mut Context<Self>) {
        let Some(bar) = self.live_bar(tab).filter(|bar| bar.phase == Phase::Driving) else {
            return;
        };
        let rows = live_view::changes(reply);
        self.live.changes.insert(tab, rows.clone());
        self.show_live_popover(
            tab,
            Content::Changes {
                agent: bar.agent,
                rows,
            },
            cx,
        );
        self.sync_live_view(cx);
    }

    /// Ctrl+Shift+Enter: give the active tab back while its agent is paused.
    pub(super) fn give_back_active_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(bar) = self.active.and_then(|tab| self.live_bar(tab))
            && bar.phase == Phase::Driving
        {
            self.give_back_browser_tab(&bar.thread, bar.tab, cx);
        }
    }

    /// What the shared overlay and the mock draw in the shell's own
    /// window: the bar, the lease edge and the popover.
    pub(super) fn render_live_view(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut layers = Vec::new();
        let Some((bar, tab)) = &self.live.bar else {
            return layers;
        };
        if let Some(phase) = self.live_bar(*tab).map(|bar| bar.phase)
            && phase.shows_edge()
        {
            // 2 accent ring plus a 3 halo, outside the page rect, in the
            // 8 frame around it.
            let top = self.page_top() as f32;
            let edge = |grow: f32, color, width: f32| {
                let mut ring = div();
                let width: gpui::AbsoluteLength = px(width).into();
                ring.style().border_widths = gpui::EdgesRefinement {
                    top: Some(width),
                    right: Some(width),
                    bottom: Some(width),
                    left: Some(width),
                };
                ring.absolute()
                    .left(px(self.page_left() as f32 - grow))
                    .right(px(self.page_right() as f32 - grow))
                    .top(px(top - grow))
                    .bottom(px(PAGE_FRAME as f32 - grow))
                    .rounded(px(PAGE_RADIUS + grow))
                    .border_color(color)
            };
            layers.push(
                div()
                    .absolute()
                    .inset_0()
                    .child(edge(5., self.theme.accent_fill, 3.))
                    .child(edge(2., self.theme.accent, 2.))
                    .into_any_element(),
            );
        }
        if bar.child.is_none() {
            layers.push(
                overlay::place(window, self.bar_placement())
                    .child(bar.entity.clone())
                    .into_any_element(),
            );
        }
        if let Some((popover, _)) = &self.live.popover
            && popover.child.is_none()
        {
            let placement = self.popover_placement(popover.entity.read(cx).content());
            layers.push(
                gpui::deferred(overlay::place(window, placement).child(popover.entity.clone()))
                    .with_priority(3)
                    .into_any_element(),
            );
        }
        layers
    }
}
