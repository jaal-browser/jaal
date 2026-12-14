//! What an agent needs from the user before it can go on, one question at a
//! time: a held request, a sign-in, a command, or a tab to hand back. It
//! shows in the thread under the step that waits, and floats over the tab it
//! is about (design A in docs/design/2026-12-11/asks.html).

use std::{rc::Rc, sync::Arc};

use gpui::{AnyElement, App, Div, RenderImage, SharedString, Window, div, img, prelude::*, px};
use jaal_engine::Tab;
use serde_json::Value;

use crate::{
    favicons::{self, Ground},
    icons,
    shell::vault_ops::PendingSignIn,
    theme::{Theme, TypeScale, radius, size, space},
    thread_browser_view::{TabWork, fixture_target},
    ui,
    vault::{Scope, site_label},
};

mod facts;
mod parts;

use facts::{Fact, Kind, facts};
pub(crate) use parts::{Pill, pill};

/// A held write's rows before "more".
const FACTS: usize = 4;
const PICTURE: (f32, f32) = (252., 148.);
pub(crate) const RADIUS: f32 = radius::LARGE + 6.;

/// The tab as it was when the agent asked, cropped around what it is about
/// to press.
#[derive(Clone)]
pub(crate) struct Picture {
    pub image: Arc<RenderImage>,
    /// Where the agent's pointer is, as fractions of the picture.
    pub at: Option<(f32, f32)>,
}

pub(crate) enum Ask {
    /// A write the browser holds until the user decides.
    Held {
        request: Value,
        taken_over: bool,
    },
    SignIn(PendingSignIn),
    /// A command or a tool of the agent's own.
    Tool {
        title: String,
        detail: String,
    },
    /// The user took a tab over and the agent waits to get it back.
    HandBack {
        title: String,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// In the thread, with the page's picture beside the words.
    Thread,
    /// In the thread, with room for the words only.
    NarrowThread,
    /// Over the tab itself: the page shows what it would send, and the bar
    /// under it has Take over.
    Tab,
}

pub(crate) struct Waiting {
    /// Stays the same while the user decides, so a second question never
    /// takes the place of the one under the pointer.
    pub id: String,
    pub tab: Option<Tab>,
    pub icon: Option<Arc<RenderImage>>,
    pub picture: Option<Picture>,
    pub ask: Ask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Approve,
    Deny,
    TakeOver,
    GoToTab,
    GiveBack,
    Account(usize),
    Scope(Scope),
}

pub(crate) type Choose = Rc<dyn Fn(Answer, &mut Window, &mut App)>;
/// Opens the rest of a long form.
pub(crate) type More = Rc<dyn Fn(&mut Window, &mut App)>;

/// Everything a thread waits on the user for: sign-ins, held requests, the
/// agent's own requests, then tabs to hand back. `current` stays first.
pub(crate) fn waiting(
    tabs: &[TabWork],
    tools: &[crate::ai::Approval],
    current: Option<&str>,
) -> Vec<Waiting> {
    let mut asks = Vec::new();
    for work in tabs {
        let raw = work.tab.raw();
        let key = format!("{}-{}", raw.slot, raw.generation);
        let mut push = |rank: u8, id: String, picture: Option<Picture>, ask: Ask| {
            asks.push((
                rank,
                Waiting {
                    id,
                    tab: Some(work.tab),
                    icon: work.icon.clone(),
                    picture,
                    ask,
                },
            ));
        };
        if let Some(pending) = &work.sign_in {
            push(
                0,
                format!("sign-in-{key}"),
                None,
                Ask::SignIn(pending.clone()),
            );
        }
        for request in &work.approvals {
            let Some(id) = request["id"].as_str() else {
                continue;
            };
            let held = Ask::Held {
                request: request.clone(),
                taken_over: work.paused,
            };
            push(1, id.to_owned(), work.picture.clone(), held);
        }
        if work.paused && work.approvals.is_empty() && work.sign_in.is_none() {
            let title = work.title.clone();
            push(3, format!("hand-back-{key}"), None, Ask::HandBack { title });
        }
    }
    asks.extend(tools.iter().map(|tool| {
        let ask = Ask::Tool {
            title: tool.title.clone(),
            detail: tool.detail.clone(),
        };
        let waiting = Waiting {
            id: tool.id.clone(),
            tab: None,
            icon: None,
            picture: None,
            ask,
        };
        (2, waiting)
    }));
    asks.sort_by_key(|(rank, ask)| (current != Some(&ask.id), *rank));
    asks.into_iter().map(|(_, ask)| ask).collect()
}

/// What the card's owner puts around the question.
pub(crate) struct Around {
    /// Who asks, as the user knows it: "Sol", "Claude Code".
    pub who: String,
    /// How many questions wait, this one included.
    pub count: usize,
    pub place: Place,
    /// Every field of a held request shows, not just the first few.
    pub all_facts: bool,
    pub on_more: More,
    /// Who asks and in which session, over the title on a floating card.
    pub from: Option<AnyElement>,
    /// The log name of the Sign in button, which a browser check clicks.
    pub sign_in_target: &'static str,
}

impl Waiting {
    /// The trail's last line while this waits.
    pub fn now(&self) -> &'static str {
        match &self.ask {
            Ask::Held { request, .. } => match facts::kind(request) {
                Kind::Upload { multiple: false } => "Needs a file from you",
                Kind::Upload { multiple: true } => "Needs files from you",
                Kind::Write | Kind::Download => "Waiting for your OK",
            },
            Ask::Tool { .. } => "Waiting for your OK",
            Ask::SignIn(_) => "Needs your login",
            Ask::HandBack { .. } => "Waiting for the tab",
        }
    }

    /// Whether the user can answer in words instead.
    pub fn takes_words(&self) -> bool {
        matches!(self.ask, Ask::Held { .. } | Ask::Tool { .. })
    }

    /// Over a tab the page shows a form's fields; what a page sends without
    /// a button shows nowhere else.
    fn shows_body(&self, place: Place) -> bool {
        match &self.ask {
            Ask::Held { request, .. } => {
                place != Place::Tab
                    || facts::kind(request) != Kind::Write
                    || facts::button(request).is_none()
            }
            _ => true,
        }
    }

    /// How tall the question is over a tab, as `render` draws it.
    pub fn tab_height(&self) -> f32 {
        let body = match &self.ask {
            Ask::SignIn(pending) => {
                space::S3 + (pending.accounts.len().max(1) as f32 * parts::ACCOUNT).min(216.)
            }
            Ask::Held { request, .. } if self.shows_body(Place::Tab) => {
                let rows = facts(request).len();
                let lines = rows.min(FACTS) + usize::from(rows > FACTS);
                if lines == 0 {
                    0.
                } else {
                    7. + lines as f32 * 27.
                }
            }
            _ => 0.,
        };
        // Border, the two lines, what they ask about, and the bar.
        2. + 18. + 26. + 2. + 20. + body + 4. + 12. + 50.
    }

    pub fn render(&self, around: Around, theme: &Theme, choose: &Choose) -> Div {
        let Around {
            who,
            count,
            place,
            all_facts,
            on_more,
            from,
            sign_in_target,
        } = around;
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .children(from)
            .child(self.heading(count, theme))
            .child(
                div()
                    .mt(px(space::S1 / 2.))
                    .text_color(theme.ink_3)
                    .when(place == Place::Tab, |why| why.truncate())
                    .child(self.why(&who)),
            )
            .children(
                self.shows_body(place)
                    .then(|| self.body(all_facts, on_more, theme, choose))
                    .flatten(),
            );
        let picture = self
            .picture
            .as_ref()
            .filter(|_| place == Place::Thread && matches!(self.ask, Ask::Held { .. }))
            .map(|picture| parts::picture(picture, PICTURE, &who, theme));
        // In a short window the question scrolls and its answers stay.
        div()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("ask-question")
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(space::S5))
                    .pt(px(space::S4 + 2.))
                    .pb(px(space::S1))
                    .flex()
                    .gap(px(space::S6))
                    .child(words)
                    .children(picture),
            )
            .child(div().flex_none().h(px(space::S3)))
            .child(self.bar(place, sign_in_target, theme, choose))
    }

    fn heading(&self, count: usize, theme: &Theme) -> Div {
        let line = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(space::S2 - 1.))
            .title()
            .line_height(px(26.))
            .text_color(theme.ink);
        let icon = || favicons::render(self.icon.as_ref(), Ground::of(theme), size::ICON);
        let line = match &self.ask {
            Ask::Held { request, .. } => {
                let host = facts::host(request);
                match (facts::kind(request), facts::button(request)) {
                    (Kind::Download, _) => {
                        let (name, from) = facts::file(request);
                        line.child(icon())
                            .child(format!("Save {name} from {from}?"))
                    }
                    (Kind::Upload { multiple }, _) => {
                        let what = if multiple { "files" } else { "a file" };
                        line.child(icon())
                            .child(format!("Choose {what} for {host}?"))
                    }
                    (Kind::Write, Some(button)) => line
                        .child("Press")
                        .child(parts::site_button(button, self.icon.as_deref(), theme))
                        .child(format!("on {host}?")),
                    (Kind::Write, None) if request["worker"].is_string() => line
                        .child(icon())
                        .child(format!("Let {host} send this in the background?")),
                    (Kind::Write, None) => {
                        line.child(icon()).child(format!("Send this to {host}?"))
                    }
                }
            }
            Ask::SignIn(pending) => line
                .child(icon())
                .child(format!("Sign in to {}?", site_label(&pending.origin))),
            Ask::Tool { title, .. } => line.child(title.clone()),
            Ask::HandBack { title } => line.child(icon()).child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(format!("You took over {title}")),
            ),
        };
        div()
            .flex()
            .items_start()
            .gap(px(space::S3))
            .child(line.flex_1().min_w_0())
            .when(count > 1, |row| {
                row.child(
                    div()
                        .pt(px(space::S1 + 1.))
                        .flex_none()
                        .caption()
                        .text_color(theme.ink_3)
                        .child(format!("1 of {count}")),
                )
            })
    }

    fn why(&self, who: &str) -> String {
        match &self.ask {
            Ask::Held { request, .. } => match facts::kind(request) {
                Kind::Download => "Nothing has been saved yet. It goes to your Downloads.".into(),
                Kind::Upload { .. } => match request["problem"].as_str() {
                    Some("missing") => {
                        "That file isn\u{2019}t there any more. Choose another.".into()
                    }
                    Some("too_many") => "That\u{2019}s more than 100 files. Choose fewer.".into(),
                    _ => format!(
                        "The site gets only what you choose. {who} can\u{2019}t pick for you."
                    ),
                },
                Kind::Write => match facts::path(request) {
                    Some(path) => format!("Nothing has been sent yet. It goes to {path}"),
                    None => "Nothing has been sent yet.".into(),
                },
            },
            Ask::SignIn(_) => {
                format!("jaal types the password. {who} only hears that you\u{2019}re signed in.")
            }
            Ask::Tool { .. } => format!("{who} waits for your answer."),
            Ask::HandBack { .. } => format!("{who} waits until you give the tab back."),
        }
    }

    fn body(&self, all: bool, on_more: More, theme: &Theme, choose: &Choose) -> Option<AnyElement> {
        match &self.ask {
            Ask::Held { request, .. } => {
                let rows = facts(request);
                (!rows.is_empty()).then(|| self.facts(rows, all, on_more, theme))
            }
            Ask::SignIn(pending) => Some(parts::accounts(pending, theme, choose)),
            Ask::Tool { detail, .. } => {
                (!detail.is_empty()).then(|| parts::command(&self.id, detail, theme))
            }
            Ask::HandBack { .. } => None,
        }
    }

    fn facts(&self, rows: Vec<Fact>, all: bool, on_more: More, theme: &Theme) -> AnyElement {
        let hidden = if all {
            0
        } else {
            rows.len().saturating_sub(FACTS)
        };
        let shown = rows.len() - hidden;
        let column = || div().flex().flex_col().gap(px(space::S2 - 1.));
        let (names, values): (Vec<_>, Vec<_>) = rows
            .into_iter()
            .take(shown)
            .map(|fact| {
                (
                    div()
                        .h(px(space::S5))
                        .max_w(px(160.))
                        .truncate()
                        .child(fact.name),
                    div()
                        .h(px(space::S5))
                        .truncate()
                        .when(fact.hidden, |value| value.text_color(theme.ink_3))
                        .child(fact.value),
                )
            })
            .unzip();
        div()
            .id(SharedString::from(format!("{}-facts", self.id)))
            .mt(px(space::S3 + 2.))
            .max_h(px(240.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(space::S2 - 1.))
            .child(
                div()
                    .flex()
                    .gap(px(space::S5 - 2.))
                    .child(column().flex_none().text_color(theme.ink_3).children(names))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .text_color(theme.ink)
                            .children(values),
                    ),
            )
            .when(hidden > 0, |facts| {
                let hover = theme.ink;
                facts.child(
                    div()
                        .id(SharedString::from(format!("{}-more", self.id)))
                        .text_color(theme.ink_2)
                        .cursor_pointer()
                        .hover(move |more| more.text_color(hover))
                        .child(format!("{hidden} more"))
                        .on_click(move |_, window, cx| on_more(window, cx)),
                )
            })
            .into_any_element()
    }

    fn bar(
        &self,
        place: Place,
        sign_in_target: &'static str,
        theme: &Theme,
        choose: &Choose,
    ) -> Div {
        let button = |label: &'static str, answer: Answer, kind: Pill| {
            let choose = choose.clone();
            pill(format!("ask-{label}"), label, kind, theme)
                .on_click(move |_, window, cx| choose(answer, window, cx))
        };
        let quiet = |label, answer| button(label, answer, Pill::Quiet);
        let take_over = || quiet("Take over", Answer::TakeOver);
        let on_tab = place == Place::Tab;
        let mut actions: Vec<AnyElement> = Vec::new();
        match &self.ask {
            Ask::Held {
                request,
                taken_over,
            } => {
                let approve = match facts::kind(request) {
                    Kind::Write => "Approve",
                    Kind::Download => "Save",
                    Kind::Upload { .. } if request["choosing"] == true => "Choosing\u{2026}",
                    Kind::Upload { multiple: false } => "Choose file\u{2026}",
                    Kind::Upload { multiple: true } => "Choose files\u{2026}",
                };
                if !on_tab {
                    actions.push(if *taken_over {
                        quiet("Go to the tab", Answer::GoToTab).into_any_element()
                    } else {
                        take_over().into_any_element()
                    });
                }
                actions.push(
                    quiet("Deny", Answer::Deny)
                        .children(fixture_target("deny"))
                        .into_any_element(),
                );
                actions.push(
                    button(approve, Answer::Approve, Pill::Main)
                        // The page has the keyboard over a tab.
                        .when(!on_tab, |approve| {
                            approve.child(parts::key("Ctrl Enter", theme))
                        })
                        .children(fixture_target("approve"))
                        .into_any_element(),
                );
            }
            Ask::SignIn(pending) => {
                let label = if pending.confirming {
                    "Confirming\u{2026}"
                } else {
                    "Sign in"
                };
                if !on_tab {
                    actions.push(take_over().into_any_element());
                }
                actions.push(quiet("Deny", Answer::Deny).into_any_element());
                actions.push(
                    button(label, Answer::Approve, Pill::Main)
                        .children(fixture_target(sign_in_target))
                        .into_any_element(),
                );
            }
            Ask::Tool { .. } => {
                actions.push(quiet("Deny", Answer::Deny).into_any_element());
                actions.push(
                    button("Allow once", Answer::Approve, Pill::Main)
                        .child(parts::key("Ctrl Enter", theme))
                        .into_any_element(),
                );
            }
            Ask::HandBack { .. } => {
                actions.push(quiet("Go to the tab", Answer::GoToTab).into_any_element());
                actions
                    .push(button("Give it back", Answer::GiveBack, Pill::Main).into_any_element());
            }
        }
        div()
            .flex_none()
            .pl(px(space::S3))
            .pr(px(space::S2 + 2.))
            .pt(px(space::S1 + 2.))
            .pb(px(space::S2 + 2.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(space::S1))
            .children(self.lead(theme, choose))
            .child(div().flex_1())
            .children(actions)
    }

    /// What sits left of the buttons: how far a sign-in's yes goes, or when
    /// a held step asks again.
    fn lead(&self, theme: &Theme, choose: &Choose) -> Option<AnyElement> {
        match &self.ask {
            Ask::SignIn(pending) => Some(
                parts::scopes(pending.scope, pending.scopes(), theme, choose).into_any_element(),
            ),
            Ask::Held { request, .. } => Some(
                assurance(
                    match facts::kind(request) {
                        Kind::Write => "Asks again if anything changes",
                        Kind::Download | Kind::Upload { .. } => "Asks every time",
                    },
                    theme,
                )
                .into_any_element(),
            ),
            Ask::Tool { .. } | Ask::HandBack { .. } => None,
        }
    }
}

/// The question's own card.
pub(crate) fn panel(theme: &Theme) -> Div {
    div()
        .min_h_0()
        .flex()
        .flex_col()
        .rounded(px(RADIUS))
        .bg(if theme.dark {
            theme.surface_2
        } else {
            theme.surface
        })
        .border_1()
        .border_color(theme.line)
        .shadow(theme.pop_shadow.clone())
        .body()
        .text_color(theme.ink)
}

/// The lock and a line of caption, at the bar's left.
fn assurance(words: &'static str, theme: &Theme) -> AnyElement {
    div()
        .pl(px(space::S2))
        .flex()
        .items_center()
        .gap(px(space::S1 + 2.))
        .caption()
        .text_color(theme.ink_3)
        .child(ui::icon(icons::LOCK, theme.ink_3).size(px(size::ICON - 3.)))
        .child(words)
        .into_any_element()
}
