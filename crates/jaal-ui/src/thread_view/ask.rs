//! The question the agent waits on, in the conversation under the step that
//! stopped (design A in docs/design/2026-12-11/asks.html). The prompt box
//! stays a prompt box: words typed there mean no, and tell the agent what to
//! do instead.

use std::time::{Duration, Instant};

use gpui::AnimationExt;

use super::*;
use crate::ask::{self, Answer, Around, Ask, Choose, Place, Waiting};

/// Ctrl+Enter right after a question appears was meant for the prompt.
const SETTLE: Duration = Duration::from_millis(600);

/// The question in the thread, kept there until it is answered.
#[derive(Default)]
pub(super) struct Asking {
    current: Option<(String, Instant)>,
    /// The held request that shows all of its fields.
    opened: Option<String>,
}

/// The narrowest page whose card has room for a picture beside the words.
const PICTURE_PAGE: f32 = 680.;

impl ThreadView {
    /// From the transcript's last frame; a page's first frame counts as wide.
    fn narrow(&self) -> bool {
        let width = self.scroll.bounds().size.width;
        width > px(0.) && width < px(PICTURE_PAGE)
    }

    pub(super) fn waiting(&self) -> Vec<Waiting> {
        if !self.can_reply {
            return Vec::new();
        }
        let current = self.asking.current.as_ref().map(|(id, _)| id.as_str());
        ask::waiting(
            &self.transcript.browser,
            &self.transcript.approvals,
            current,
        )
    }

    pub(super) fn sync_ask(&mut self) {
        let next = self.waiting().into_iter().next().map(|ask| ask.id);
        let current = self.asking.current.as_ref().map(|(id, _)| id);
        if next.as_ref() != current {
            // Nothing goes on without an answer, so the question shows even
            // when the user has scrolled up.
            if next.is_some() {
                self.scroll.scroll_to_bottom();
            }
            self.asking = Asking {
                current: next.map(|id| (id, Instant::now())),
                opened: None,
            };
        }
    }

    /// Answers the question `id`, unless another took its place.
    fn answer(&mut self, id: &str, answer: Answer, cx: &mut Context<Self>) {
        let Some(waiting) = self.waiting().into_iter().next().filter(|ask| ask.id == id) else {
            return;
        };
        self.request_error = None;
        let thread = self.thread.id.clone();
        let _ = self.shell.update(cx, |shell, cx| {
            shell.answer_ask(&thread, &waiting, answer, cx);
        });
        cx.notify();
    }

    /// Enter while a question waits. Words mean no, and go to the agent;
    /// Ctrl+Enter on an empty field means yes. Returns whether that was all.
    pub(super) fn submit_to_ask(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(waiting) = self.waiting().into_iter().next() else {
            return false;
        };
        let decides = matches!(waiting.ask, Ask::Held { .. } | Ask::Tool { .. });
        if !self.prompt.read(cx).is_empty() {
            if decides {
                self.answer(&waiting.id, Answer::Deny, cx);
            }
            return false;
        }
        let settled = self
            .asking
            .current
            .as_ref()
            .is_some_and(|(_, since)| since.elapsed() >= SETTLE);
        if decides && settled && window.modifiers().secondary() {
            self.answer(&waiting.id, Answer::Approve, cx);
        }
        true
    }

    /// The card under the trail's last line, in line with its words.
    pub(super) fn render_ask(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let waiting = self.waiting();
        let count = waiting.len();
        let first = waiting.into_iter().next()?;
        let view = cx.entity().downgrade();
        let choose: Choose = {
            let (view, id) = (view.clone(), first.id.clone());
            Rc::new(move |answer, _, cx| {
                let _ = view.update(cx, |this, cx| this.answer(&id, answer, cx));
            })
        };
        let opened = first.id.clone();
        let around = Around {
            who: self.who.clone(),
            count,
            place: if self.narrow() {
                Place::NarrowThread
            } else {
                Place::Thread
            },
            all_facts: self.asking.opened.as_ref() == Some(&first.id),
            on_more: Rc::new(move |_, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.asking.opened = Some(opened.clone());
                    cx.notify();
                });
            }),
            from: None,
            sign_in_target: "vault-card-sign-in",
        };
        let arriving = crate::motion::SWITCH;
        Some(
            ask::panel(&self.theme)
                .mt(px(space::S2 + 2.))
                .ml(px(super::transcript::TRAIL_WORDS))
                .child(first.render(around, &self.theme, &choose))
                .with_animation(
                    SharedString::from(format!("ask-in-{}", first.id)),
                    arriving.animation(),
                    move |ask, t| ask.opacity(arriving.ease(t)),
                )
                .into_any_element(),
        )
    }
}
