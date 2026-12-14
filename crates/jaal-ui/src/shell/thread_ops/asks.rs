//! The shell's side of an agent's question: the picture of the tab it asks
//! about, and what the user's answer does.

use std::{
    cell::RefCell,
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{Context, RenderImage};
use jaal_engine::{BrowserLease, Tab};
use serde_json::{Value, json};

use super::super::Shell;
use crate::{
    ask::{Answer, Ask, Picture, Waiting},
    favicons, log,
    shell::vault_ops::SignInChoice,
    thread_browser_view::Decision,
};

/// The part of the page a picture shows, in page pixels, and how many
/// device pixels each of the card's is drawn with.
const REGION: (f32, f32) = (630., 370.);
const SHARP: f32 = 2.;
const SHOWN_WIDTH: f32 = 252.;

/// An Approve this soon after another answer is that click's double.
const DOUBLE_CLICK: Duration = Duration::from_millis(600);

/// A picture per held request, None while it is being taken or when the
/// page has none to give.
#[derive(Default)]
pub(in crate::shell) struct Pictures(RefCell<HashMap<String, Option<Picture>>>);

impl Pictures {
    pub fn of(&self, request: &Value) -> Option<Picture> {
        let pictures = self.0.borrow();
        pictures.get(request["id"].as_str()?)?.clone()
    }

    #[cfg(feature = "mock")]
    pub fn put(&self, id: &str, picture: Picture) {
        self.0.borrow_mut().insert(id.to_owned(), Some(picture));
    }
}

impl Shell {
    /// Takes a picture of each tab that started to wait for an approval in
    /// `thread`. It goes to the user's card only, never to the agent.
    pub(in crate::shell) fn take_ask_pictures(&self, thread: &str, cx: &mut Context<Self>) {
        let pictures = &self.drag.thread_groups.pictures.0;
        let held: Vec<(Tab, BrowserLease, Value)> = self
            .thread_browser
            .tabs
            .iter()
            .filter(|(_, owned)| owned.thread == thread && !owned.paused)
            // A hidden page, or one waiting on its file chooser, presents no
            // frame. The capture would run into the engine's 15 s limit,
            // which ends the lease and takes the question off the screen.
            .filter(|(tab, _)| self.agent_tab_in_view(**tab))
            .filter(|(_, owned)| !owned.approvals.iter().any(|held| held["kind"] == "upload"))
            .filter_map(|(&tab, owned)| Some((tab, owned.lease?, owned.approvals.first()?.clone())))
            .collect();
        self.drop_answered_pictures(cx);
        for (tab, lease, request) in held {
            let Some(id) = request["id"].as_str().map(str::to_owned) else {
                continue;
            };
            if pictures.borrow().contains_key(&id) || self.thread_browser.vault.seals.is_sealed(tab)
            {
                continue;
            }
            pictures.borrow_mut().insert(id.clone(), None);
            let (send, receive) = futures::channel::oneshot::channel();
            let taken = self.engine.browser_screenshot(lease, move |png| {
                let _ = send.send(png);
            });
            if let Err(error) = taken {
                log(&format!("ui: no picture for an approval: {error}"));
                continue;
            }
            if let Some(owned) = self.thread_browser.tabs.get(&tab) {
                owned.picturing.set(true);
            }
            let scale = self.info.map_or(1., |info| info.scale);
            cx.spawn(async move |this, cx| {
                let png = receive.await;
                let _ = this.update(cx, |shell, cx| shell.picture_taken(tab, cx));
                let Ok(Ok(png)) = png else {
                    return;
                };
                let picture = cx
                    .background_executor()
                    .spawn(async move { crop(&png, &request["submitter_rect"], scale) })
                    .await;
                let _ = this.update(cx, |shell, cx| {
                    let pictures = &shell.drag.thread_groups.pictures.0;
                    if let Some(slot) = pictures.borrow_mut().get_mut(&id) {
                        *slot = picture;
                    }
                    shell.update_thread(cx);
                });
            })
            .detach();
        }
    }

    /// The user can answer before the picture is in. The agent's next call
    /// then waits for it.
    fn picture_taken(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if let Some(owned) = self.thread_browser.tabs.get_mut(&tab) {
            owned.picturing.set(false);
            owned.mark_waited();
        }
        self.pump_browser_tab(tab, cx);
    }

    fn drop_answered_pictures(&self, cx: &mut Context<Self>) {
        let open: Vec<&str> = self
            .thread_browser
            .tabs
            .values()
            .flat_map(|owned| &owned.approvals)
            .filter_map(|request| request["id"].as_str())
            .collect();
        let mut dropped: Vec<Arc<RenderImage>> = Vec::new();
        self.drag
            .thread_groups
            .pictures
            .0
            .borrow_mut()
            .retain(|id, picture| {
                let keep = open.contains(&id.as_str());
                if !keep {
                    dropped.extend(picture.take().map(|picture| picture.image));
                }
                keep
            });
        if !dropped.is_empty() {
            // After this update's draws, or the last frame loses its image.
            cx.defer(|cx| {
                dropped
                    .into_iter()
                    .for_each(|image| cx.drop_image(image, None))
            });
        }
    }

    /// What the user chose, from the thread page or from a card over a page.
    pub(crate) fn answer_ask(
        &mut self,
        thread: &str,
        waiting: &Waiting,
        answer: Answer,
        cx: &mut Context<Self>,
    ) {
        // The next question takes the answered one's place, with its
        // buttons under the pointer.
        if matches!(answer, Answer::Approve | Answer::Deny | Answer::TakeOver) {
            let again = self
                .ai
                .answered
                .is_some_and(|answered| answered.elapsed() < DOUBLE_CLICK);
            if again && answer == Answer::Approve {
                return;
            }
            self.ai.answered = Some(Instant::now());
        }
        if let Ask::Tool { .. } = waiting.ask {
            let accept = answer == Answer::Approve;
            let answer = json!({
                "method": "answer", "threadId": thread, "requestId": waiting.id, "accept": accept,
            });
            return self.send_ai(answer, cx);
        }
        let Some(tab) = waiting.tab else {
            return;
        };
        match (&waiting.ask, answer) {
            (_, Answer::GoToTab) => self.activate_tab(tab, cx),
            (_, Answer::GiveBack) => self.give_back_browser_tab(thread, tab, cx),
            (Ask::SignIn(_), answer) => {
                let choice = match answer {
                    Answer::Approve => SignInChoice::Approve,
                    Answer::TakeOver => SignInChoice::TakeOver,
                    Answer::Account(index) => SignInChoice::Select(index),
                    Answer::Scope(scope) => SignInChoice::Scope(scope),
                    _ => SignInChoice::Deny,
                };
                self.choose_sign_in(thread, tab, choice, cx);
            }
            (_, answer) => {
                let decision = match answer {
                    Answer::Approve => Decision::Approve,
                    Answer::TakeOver => Decision::TakeOver,
                    Answer::Deny => Decision::Deny,
                    _ => return,
                };
                self.decide_browser_request(thread, tab, &waiting.id, decision, cx);
            }
        }
    }
}

/// The part of a viewport screenshot around the control the agent is about
/// to press, small enough to keep, with the pointer's place in it.
fn crop(png: &str, rect: &Value, scale: f32) -> Option<Picture> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let bytes = STANDARD.decode(png).ok()?;
    let page = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).ok()?;
    let number = |key: &str| rect[key].as_f64().unwrap_or(0.) as f32 * scale;
    let (width, height) = (number("width"), number("height"));
    let target =
        (width > 0. && height > 0.).then(|| (number("x") + width / 2., number("y") + height / 2.));
    let (left, top, wide, tall) =
        region((page.width() as f32, page.height() as f32), target, scale);
    let part = page.crop_imm(left as u32, top as u32, wide as u32, tall as u32);
    let shown = (SHOWN_WIDTH * SHARP) as u32;
    let part = part.resize(shown, shown, image::imageops::FilterType::Triangle);
    Some(Picture {
        image: favicons::render_image(part.into_rgba8()),
        at: target.map(|(x, y)| ((x - left) / wide, (y - top) / tall)),
    })
}

/// Where to crop a page `size` in device pixels: around the target, inside
/// the page, or its top left corner without one.
fn region(size: (f32, f32), target: Option<(f32, f32)>, scale: f32) -> (f32, f32, f32, f32) {
    let wide = (REGION.0 * scale).min(size.0);
    let tall = (REGION.1 * scale).min(size.1);
    // The control sits low in the picture, with what it sends above it.
    let (x, y) = target.unwrap_or((0., 0.));
    (
        (x - wide * 0.5).clamp(0., size.0 - wide),
        (y - tall * 0.66).clamp(0., size.1 - tall),
        wide,
        tall,
    )
}

#[cfg(test)]
mod tests {
    use super::region;

    #[test]
    fn a_picture_shows_the_control_and_stays_on_the_page() {
        let (left, top, wide, tall) = region((1600., 900.), Some((800., 600.)), 1.);
        assert!(left < 800. && 800. < left + wide);
        assert!(top < 600. && 600. < top + tall);
        let corner = region((1600., 900.), Some((1590., 890.)), 1.);
        assert_eq!((corner.0 + corner.2, corner.1 + corner.3), (1600., 900.));
        assert_eq!(region((300., 200.), None, 1.), (0., 0., 300., 200.));
    }
}
