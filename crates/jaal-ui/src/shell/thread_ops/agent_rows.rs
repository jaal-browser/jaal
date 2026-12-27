//! A thread's row in Today and the tabs its agent works in, hung off a rail
//! under it. The group folds to a count and unfolds again
//! (docs/design/2026-12-08/thread.html, states `run` and `collapsed`).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant, SystemTime};

use gpui::{PathBuilder, Rgba, SharedString, canvas, point, svg};

use super::*;
use crate::shell::sidebar_view::ROW;
use crate::theme::{Theme, radius, size, space};
use crate::thread_browser_view::{TabWork, fixture_target};
use crate::{icons, motion, ui};

const CHILD_ROW: f32 = 32.;
const CHILD_GAP: f32 = 2.;
/// The rail sits under the thread's 16 px icon, which starts 9 px in.
const RAIL_INSET: f32 = 16.;
const RAIL_TO_ROW: f32 = 9.;
const RAIL_WIDTH: f32 = 1.5;
pub(super) const THREAD_ROW: &str = "thread-row";
/// One turn of the spinner.
const SPIN_TURN_MS: u128 = 900;
/// How often the spinner steps. Each step draws the whole sidebar, so it
/// steps slower than the display does.
const SPIN_STEP: Duration = Duration::from_millis(33);
const FOLD_STEP: Duration = Duration::from_millis(8);

/// Which threads have their tabs folded under their row, for this session.
#[derive(Default)]
pub(in crate::shell) struct ThreadGroups {
    collapsed: HashSet<String>,
    /// When each thread last folded or unfolded, and how open its group was
    /// then (0 folded, 1 open), so a toggle mid-fold turns back from there.
    toggled: HashMap<String, (Instant, f32)>,
    /// The tab each thread's agent acted in last. Between two calls the agent
    /// is in no tab, and the mark stays where it was instead of blinking.
    here: RefCell<HashMap<String, Tab>>,
    /// What each tab looked like when its agent asked for an approval.
    pub(in crate::shell) pictures: super::asks::Pictures,
    /// A task is redrawing the sidebar for a fold or a spinner.
    ticking: Cell<bool>,
}

/// What a thread's row says at its right end.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::shell) enum Status {
    /// A tab waits for an approval or a sign-in.
    NeedsYou,
    Working,
    Idle,
}

impl Shell {
    pub(in crate::shell) fn thread_tabs_collapsed(&self, thread: &str) -> bool {
        self.drag.thread_groups.collapsed.contains(thread)
    }

    pub(in crate::shell) fn toggle_thread_tabs(&mut self, thread: &str, cx: &mut Context<Self>) {
        let was_collapsed = self.thread_tabs_collapsed(thread);
        let from = self
            .fold_open(thread)
            .unwrap_or(if was_collapsed { 0. } else { 1. });
        let groups = &mut self.drag.thread_groups;
        if was_collapsed {
            groups.collapsed.remove(thread);
        } else {
            groups.collapsed.insert(thread.to_owned());
        }
        groups
            .toggled
            .insert(thread.to_owned(), (Instant::now(), from));
        log(&format!(
            "ui: thread tabs {}",
            if was_collapsed {
                "expanded"
            } else {
                "collapsed"
            }
        ));
        cx.notify();
    }

    /// How open the thread's group is while it folds or unfolds, 0 folded
    /// and 1 open; None once it has settled.
    pub(in crate::shell) fn fold_open(&self, thread: &str) -> Option<f32> {
        let (at, from) = *self.drag.thread_groups.toggled.get(thread)?;
        let collapsed = self.thread_tabs_collapsed(thread);
        let preset = fold_preset(collapsed);
        let t = at.elapsed().as_secs_f32() / motion::duration(preset.duration).as_secs_f32();
        let to = if collapsed { 0. } else { 1. };
        (t < 1.).then(|| motion::mix(from, to, preset.ease(t)).clamp(0., 1.))
    }

    /// Redraws the sidebar while a group folds or a thread's spinner turns.
    /// The fold and the spinner read the clock when they draw, so the rows
    /// keep their element ids and nothing inside them starts over.
    pub(in crate::shell) fn keep_ticking(&self, cx: &mut Context<Self>) {
        let groups = &self.drag.thread_groups;
        if groups.ticking.get() {
            return;
        }
        let Some(first) = self.next_tick() else {
            return;
        };
        groups.ticking.set(true);
        cx.spawn(async move |this, cx| {
            let mut wait = first;
            loop {
                cx.background_executor().timer(wait).await;
                let next = this.update(cx, |this, cx| {
                    cx.notify();
                    let next = this.next_tick();
                    if next.is_none() {
                        this.drag.thread_groups.ticking.set(false);
                    }
                    next
                });
                match next {
                    Ok(Some(next)) => wait = next,
                    _ => break,
                }
            }
        })
        .detach();
    }

    fn next_tick(&self) -> Option<Duration> {
        let mut threads = self
            .ai
            .threads
            .iter()
            .filter(|thread| !thread.closed && thread.space == self.layout.active_space);
        if threads
            .clone()
            .any(|thread| self.fold_open(&thread.id).is_some())
        {
            return Some(FOLD_STEP);
        }
        let spinning = self.settings.ai.threads_on()
            && !motion::reduced()
            && threads.any(|thread| self.thread_status(&thread.id) == Status::Working);
        spinning.then_some(SPIN_STEP)
    }

    pub(in crate::shell) fn thread_status(&self, thread: &str) -> Status {
        // The provider's own state counts too: a reply streams, or a
        // permission waits, with no browser tab at all.
        let activity = self
            .ai
            .threads
            .iter()
            .find(|known| known.id == thread)
            .map(|known| &known.activity);
        if activity.is_some_and(|activity| activity.waiting > 0) {
            return Status::NeedsYou;
        }
        let replying = activity.is_some_and(crate::ai::Activity::running);
        let mut tabs = self
            .thread_browser
            .tabs
            .values()
            .filter(|owned| owned.thread == thread)
            .peekable();
        // An agent's tabs last as long as its run, so a thread with any is
        // at work.
        if tabs.peek().is_none() {
            return if replying || self.browser_run_going(thread) {
                Status::Working
            } else {
                Status::Idle
            };
        }
        if tabs.any(|owned| owned.sign_in.is_some() || !owned.approvals.is_empty()) {
            Status::NeedsYou
        } else {
            Status::Working
        }
    }

    /// The thread's row, then its tabs on the rail and the tabs the user put
    /// with it. Folded, only the row shows, with a count of the tabs. An
    /// outside agent's session is a plate with its tabs in it and no rail,
    /// since there is no thread page for them to hang off.
    pub(super) fn thread_group(
        &self,
        thread: &Thread,
        owned: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let agents = self.agent_tab_rows(thread, cx);
        let tabs = agents.len() + owned.len();
        let collapsed = self.thread_tabs_collapsed(&thread.id);
        let open = self.fold_open(&thread.id);
        // The Today list's 2 px between rows also sits above the body, inside
        // the folding height, so a group ends a fold flush with its row.
        let full = CHILD_GAP + rail_height(agents.len()) + owned.len() as f32 * ROW;
        // The body is the same element folding or not, so the rows in it keep
        // their ids and their own animations.
        let outside = thread.provider == "outside";
        let body = (tabs > 0 && (!collapsed || open.is_some())).then(|| {
            div()
                .flex()
                .flex_col()
                .pt(px(CHILD_GAP))
                .when_some(open, |body, open| {
                    body.overflow_hidden().h(px(full * open)).opacity(open)
                })
                .when(!agents.is_empty(), |body| {
                    let column = if outside {
                        div().px(px(space::S1)).flex().flex_col().gap(px(CHILD_GAP))
                    } else {
                        rail(&self.theme)
                    };
                    body.child(column.children(agents))
                })
                .when(!owned.is_empty(), |body| {
                    body.child(div().pl(px(12.)).children(owned))
                })
        });
        div()
            .flex()
            .flex_col()
            .pb(px(CHILD_GAP))
            .map(|group| {
                if outside {
                    group
                        .rounded(px(radius::MEDIUM + 2.))
                        .bg(self.theme.fill)
                        .when(tabs > 0 && !collapsed, |group| group.pb(px(space::S1)))
                        .child(self.outside_header(thread, tabs, collapsed, cx))
                } else {
                    group.child(self.thread_row(thread, tabs, collapsed, cx))
                }
            })
            .children(body)
            .into_any_element()
    }

    pub(super) fn status_mark(&self, thread: &str) -> Option<AnyElement> {
        match self.thread_status(thread) {
            Status::NeedsYou => Some(ui::needs_you(&self.theme).into_any_element()),
            Status::Working => Some(spinner(&self.theme)),
            Status::Idle => None,
        }
    }

    fn thread_row(
        &self,
        thread: &Thread,
        tabs: usize,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = &self.theme;
        let id = thread.id.clone();
        let selected = self
            .selected_thread
            .as_ref()
            .is_some_and(|selected| selected.id == id);
        let status = self.status_mark(&id);
        let close = id.clone();
        let hint = if status.is_some() {
            "Stop and close thread"
        } else {
            "Close thread"
        };
        let (raised, shadow, hover) = (theme.raised, theme.raised_shadow.clone(), theme.fill_hover);
        div()
            .id(SharedString::from(format!("ai-thread-row-{id}")))
            .group(THREAD_ROW)
            .relative()
            .h(px(ROW))
            .flex_none()
            .pl(px(space::S2))
            .pr(px(space::S1))
            .flex()
            .items_center()
            .gap(px(space::S1))
            .rounded(px(10.))
            .body()
            .text_color(theme.ink)
            .when(selected, |row| row.bg(raised).shadow(shadow))
            .when(!selected, |row| row.hover(move |row| row.bg(hover)))
            .children(fixture_target("thread"))
            .children(crate::overlay::trace_ai_off_target("sidebar thread"))
            .child(
                div()
                    .mr(px(space::S1))
                    .child(crate::agent_bar::mark(&thread.provider, theme)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .strong()
                    .child(thread.title.clone()),
            )
            .children(status)
            .when(tabs > 0, |row| {
                row.child(self.thread_tabs_toggle(&id, tabs, collapsed, cx))
            })
            .child(
                div()
                    .flex_none()
                    .when(!selected, |slot| {
                        slot.opacity(0.)
                            .group_hover(THREAD_ROW, |slot| slot.opacity(1.))
                    })
                    .child(
                        ui::IconButton::new(
                            SharedString::from(format!("close-thread-{close}")),
                            icons::CLOSE,
                            hint,
                            theme,
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.shelve_thread(&close, cx)),
                        ),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.reopen_thread(&id, cx)))
    }

    /// The chevron that folds the group, or the count of its tabs while it is
    /// folded; hovering the row shows the chevron in the count's place.
    pub(super) fn thread_tabs_toggle(
        &self,
        thread: &str,
        tabs: usize,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let chevron = |path| {
            svg()
                .path(path)
                .size(px(12.))
                .flex_none()
                .text_color(theme.ink_3)
        };
        let label = format!("thread-tabs {tabs}");
        let thread = thread.to_owned();
        div()
            .id(SharedString::from(format!("thread-tabs-toggle-{thread}")))
            .relative()
            .h(px(18.))
            .min_w(px(18.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .map(|slot| {
                if collapsed {
                    slot.child(
                        div()
                            .h(px(18.))
                            .min_w(px(18.))
                            .px(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(9.))
                            .bg(theme.fill)
                            .text_color(theme.ink_2)
                            .badge_text()
                            .debug_selector(move || label)
                            .group_hover(THREAD_ROW, |pill| pill.opacity(0.))
                            .child(tabs.to_string()),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(0.)
                            .group_hover(THREAD_ROW, |over| over.opacity(1.))
                            .child(chevron(icons::CHEVRON)),
                    )
                } else {
                    slot.child(chevron(icons::CHEVRON_DOWN))
                }
            })
            .debug_selector(|| "thread-tabs-toggle".into())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_thread_tabs(&thread, cx);
            }))
            .into_any_element()
    }
}

impl Shell {
    pub(in crate::shell) fn browser_thread_tabs(&self, thread: &str) -> Vec<TabWork> {
        let mut tabs: Vec<_> = self
            .thread_browser
            .tabs
            .iter()
            .filter_map(|(&tab, owned)| {
                if owned.thread != thread {
                    return None;
                }
                let row = self.tabs().iter().find(|row| row.tab == tab);
                let page = row
                    .map(|row| (row.url.as_str(), row.title.as_ref()))
                    .or_else(|| {
                        owned
                            .page
                            .as_ref()
                            .filter(|(url, _)| url != "about:blank")
                            .map(|(url, title)| (url.as_str(), title.as_str()))
                    });
                // A page without a title shows its site, not a cut-off URL.
                let title = page.map_or_else(
                    || "Opening page".into(),
                    |(url, title)| match title {
                        "" => crate::shell::split_url(url).0,
                        title if title == url => crate::shell::split_url(url).0,
                        title => title.to_owned(),
                    },
                );
                Some(TabWork {
                    tab,
                    title,
                    icon: row
                        .and_then(|row| row.favicon.as_ref().map(|(_, image)| image.clone()))
                        .or_else(|| page.and_then(|(url, _)| self.favicons.image(url))),
                    acting: owned.active.is_some(),
                    paused: owned.paused,
                    picture: owned
                        .approvals
                        .first()
                        .and_then(|request| self.drag.thread_groups.pictures.of(request)),
                    approvals: owned.approvals.clone(),
                    sign_in: owned.sign_in.clone(),
                })
            })
            .collect();
        // Keep the thread page, the sidebar and the approval queue in lockstep.
        tabs.sort_by_key(|work| {
            let place = self.strip.iter().position(|tab| *tab == work.tab);
            (place.unwrap_or(usize::MAX), tab_element_id(work.tab))
        });
        tabs
    }

    /// The sites open in a thread's tabs, which decide the skills limited to
    /// a site that it gets.
    pub(super) fn thread_hosts(&self, id: &str) -> Vec<String> {
        let related = self
            .ai
            .threads
            .iter()
            .find(|thread| thread.id == id)
            .map(|thread| self.owned_thread_tabs(thread))
            .unwrap_or_default();
        let mut hosts: Vec<String> = self
            .tabs()
            .iter()
            .filter(|row| {
                related.contains(&row.tab)
                    || self
                        .thread_browser
                        .tabs
                        .get(&row.tab)
                        .is_some_and(|owned| owned.thread == id)
            })
            .map(|row| crate::shell::split_url(&row.url).0)
            .collect();
        hosts.sort();
        hosts.dedup();
        hosts
    }

    fn agent_tab_rows(&self, thread: &Thread, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tabs = self.browser_thread_tabs(&thread.id);
        let here = self.agent_here(&thread.id, &tabs);
        let railed = thread.provider != "outside";
        let who: SharedString = self.model_short_name(thread).into();
        tabs.into_iter()
            .map(|work| {
                // An outside session's plate already says whose tabs they are.
                let who = (railed && (work.acting || here == Some(work.tab))).then(|| who.clone());
                self.agent_tab_row(&thread.id, work, who, railed, cx)
            })
            .collect()
    }

    /// The tab the agent is acting in: the one with a call under way, or the
    /// last one that had one while the agent thinks.
    fn agent_here(&self, thread: &str, tabs: &[TabWork]) -> Option<Tab> {
        let acting = tabs
            .iter()
            .find(|work| work.acting && !work.paused)
            .map(|work| work.tab);
        let mut here = self.drag.thread_groups.here.borrow_mut();
        if let Some(tab) = acting {
            here.insert(thread.to_owned(), tab);
            return Some(tab);
        }
        here.get(thread)
            .copied()
            .filter(|tab| tabs.iter().any(|work| work.tab == *tab && !work.paused))
    }

    /// The thread's model as its lab names it for short: "Sol" for
    /// GPT-6.2-Sol. Without the provider list, the lab's name. A thread
    /// that has run names its own model; before that, its space's or
    /// Settings' pick for the provider.
    pub(in crate::shell) fn model_short_name(&self, thread: &Thread) -> String {
        let provider = thread.provider.as_str();
        let chosen = if thread.model.is_empty() {
            self.settings
                .space_models
                .get(&thread.space)
                .filter(|space| space.provider == provider)
                .map_or_else(
                    || self.settings.ai.model(provider),
                    |space| space.model.as_str(),
                )
        } else {
            thread.model.as_str()
        };
        self.providers
            .as_ref()
            .and_then(|list| list.instance(provider))
            .and_then(|instance| {
                let models = &instance.models;
                models
                    .iter()
                    .find(|model| model.id == chosen)
                    .or_else(|| models.iter().find(|model| model.default))
            })
            .and_then(|model| short_name(&model.name))
            .unwrap_or_else(|| lab_name(provider).into())
    }

    fn agent_tab_row(
        &self,
        thread: &str,
        work: TabWork,
        who: Option<SharedString>,
        railed: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let tab = work.tab;
        let thread = thread.to_owned();
        // A tab waiting on an approval or a sign-in wears the thread row's
        // needs-you mark, and one the user took over has Give back: more
        // words would leave the title a few letters.
        let waits = work.sign_in.is_some() || !work.approvals.is_empty();
        let who_shows = !work.paused && !waits;
        let hover = theme.fill_hover;
        let on = self.agent_tab_in_view(tab);
        let (raised, shadow) = (theme.raised, theme.raised_shadow.clone());
        div()
            .id(SharedString::from(format!(
                "agent-tab-{}",
                tab_element_id(tab)
            )))
            .debug_selector(move || format!("agent-tab {}", tab_element_id(tab)))
            .relative()
            .h(px(CHILD_ROW))
            .flex_none()
            .pl(px(RAIL_TO_ROW))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(radius::MEDIUM))
            .cursor_pointer()
            .caption()
            .text_color(if who.is_some() {
                theme.ink
            } else {
                theme.ink_2
            })
            .when(on, |row| {
                row.bg(raised).shadow(shadow).text_color(theme.ink)
            })
            .when(!on, |row| row.hover(move |row| row.bg(hover)))
            .when(railed, |row| row.child(elbow(theme)))
            .child(self.agent_favicon(&work, who.is_some()))
            .child(div().flex_1().min_w_0().truncate().child(work.title))
            .when(waits, |row| row.child(ui::needs_you(theme)))
            .children(who.filter(|_| who_shows).map(|who| {
                div()
                    .flex_none()
                    .badge_text()
                    .text_color(theme.accent_ink)
                    .child(who)
            }))
            .children(fixture_target("agent-tab"))
            .when(work.paused && work.approvals.is_empty(), |row| {
                row.child(
                    div()
                        .id(SharedString::from(format!(
                            "agent-tab-give-back-{}",
                            tab_element_id(tab)
                        )))
                        .relative()
                        .flex_none()
                        .px(px(4.))
                        .underline()
                        .child("Give back")
                        .children(fixture_target("give-back"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.give_back_browser_tab(&thread, tab, cx);
                        })),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| this.activate_tab(tab, cx)))
            .into_any_element()
    }

    /// The page's icon, with an accent dot on the tab the agent is in.
    fn agent_favicon(&self, work: &TabWork, here: bool) -> impl IntoElement {
        let theme = &self.theme;
        div()
            .relative()
            .size(px(size::ICON))
            .flex_none()
            .child(crate::favicons::render(
                work.icon.as_ref(),
                crate::favicons::Ground::of(theme),
                size::ICON,
            ))
            .when(here, |icon| {
                // The ring is the chrome's color, so the dot sits on the
                // sidebar rather than on the icon.
                icon.child(
                    div()
                        .absolute()
                        .right(px(-4.5))
                        .bottom(px(-4.5))
                        .size(px(11.))
                        .rounded_full()
                        .bg(theme.chrome_top)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(div().size(px(8.)).rounded_full().bg(theme.accent)),
                )
            })
    }
}

fn fold_preset(collapsed: bool) -> motion::Preset {
    if collapsed {
        motion::CLOSE
    } else {
        motion::OPEN
    }
}

fn rail_height(rows: usize) -> f32 {
    match rows {
        0 => 0.,
        rows => rows as f32 * CHILD_ROW + (rows - 1) as f32 * CHILD_GAP,
    }
}

/// The column the agent's tabs hang in, with the rail down its left edge.
fn rail(theme: &Theme) -> gpui::Div {
    div()
        .relative()
        .ml(px(RAIL_INSET))
        .pl(px(RAIL_TO_ROW))
        .flex()
        .flex_col()
        .gap(px(CHILD_GAP))
        .child(
            div()
                .absolute()
                .left_0()
                .top(px(2.))
                .bottom(px(14.))
                .w(px(RAIL_WIDTH))
                .rounded(px(1.))
                .bg(theme.line_strong),
        )
}

/// The tick from the rail to a row, level with its icon's middle.
fn elbow(theme: &Theme) -> impl IntoElement {
    div()
        .absolute()
        .left(px(-RAIL_TO_ROW))
        .top(px(CHILD_ROW / 2. - 1.))
        .w(px(RAIL_TO_ROW - 1.))
        .h(px(RAIL_WIDTH))
        .bg(theme.line_strong)
}

/// A ring with a turning arc, turned by the clock as `keep_ticking` redraws.
/// It holds still when the system reduces motion.
fn spinner(theme: &Theme) -> AnyElement {
    let turn = if motion::reduced() {
        0.
    } else {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis());
        (now % SPIN_TURN_MS) as f32 / SPIN_TURN_MS as f32
    };
    ring(theme.line, theme.ink_2, turn).into_any_element()
}

fn ring(track: Rgba, arc: Rgba, turn: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let (x, y) = (f32::from(bounds.center().x), f32::from(bounds.center().y));
            let radius = 7. - 1.75 / 2.;
            let path = |from: f32, sweep: f32| {
                let mut builder = PathBuilder::stroke(px(1.75));
                let steps = 24;
                for step in 0..=steps {
                    let angle = from + sweep * step as f32 / steps as f32;
                    let at = point(px(x + radius * angle.cos()), px(y + radius * angle.sin()));
                    if step == 0 {
                        builder.move_to(at);
                    } else {
                        builder.line_to(at);
                    }
                }
                builder.build().ok()
            };
            let tau = std::f32::consts::TAU;
            if let Some(path) = path(0., tau) {
                window.paint_path(path, track);
            }
            if let Some(path) = path(turn * tau - tau * 0.375, tau / 4.) {
                window.paint_path(path, arc);
            }
        },
    )
    .size(px(14.))
    .flex_none()
}

fn lab_name(provider: &str) -> &'static str {
    match provider {
        "claude" => "Claude",
        "codex" => "Codex",
        _ => "Agent",
    }
}

/// A model's name for short: its last word with a letter in it, so
/// "GPT-6.2-Sol" is "Sol" and "Claude Opus 4.5" is "Opus". A name that says
/// only "Default" has none.
fn short_name(name: &str) -> Option<String> {
    name.split([' ', '-'])
        .rev()
        .find(|word| word.chars().any(char::is_alphabetic) && !word.eq_ignore_ascii_case("default"))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_keep_the_word_that_names_the_model() {
        assert_eq!(short_name("GPT-6.2-Sol").as_deref(), Some("Sol"));
        assert_eq!(short_name("Claude Opus 4.5").as_deref(), Some("Opus"));
        assert_eq!(short_name("Haiku").as_deref(), Some("Haiku"));
        assert_eq!(short_name("Default"), None);
    }
}
