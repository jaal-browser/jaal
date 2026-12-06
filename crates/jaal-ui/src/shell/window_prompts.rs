use gpui::{AppContext, Context};
use jaal_engine::{Crash, NavAction, Tab};

use super::{Shell, split_url};
use crate::close_prompt::{self, ClosePrompt};
use crate::{crash_view::CrashView, log, overlay::Hosted};

impl Shell {
    pub(super) fn sync_crash_view(&mut self, cx: &mut Context<Self>) {
        let crashed = self
            .active_row()
            .filter(|row| row.crash != Crash::None)
            .map(|row| (row.tab, row.crash, split_url(&row.url).0));
        match (crashed, &self.crash_view) {
            (None, None) => {}
            (None, Some(_)) => self.close_crash_view(cx),
            // Another crashed tab became active, or this one crashed again.
            (Some((tab, crash, host)), Some(page)) => {
                page.entity
                    .update(cx, |page, cx| page.show(tab, crash, host, cx));
            }
            (Some((tab, crash, host)), None) => {
                if self.shared_overlay || self.engine.is_mock() {
                    self.later_in_window(cx, move |this, window, cx| {
                        let shell = cx.entity().downgrade();
                        let active = this.info.is_some_and(|info| info.active);
                        let page = cx.new(|cx| {
                            CrashView::new(
                                shell,
                                tab,
                                crash,
                                host,
                                this.theme.clone(),
                                active,
                                window,
                                cx,
                            )
                        });
                        this.crash_view = Some(Hosted::inline(page));
                        log("ui: crash page shown");
                        cx.notify();
                    });
                    return;
                }
                let page = CrashView::open(
                    cx.entity().downgrade(),
                    self.engine,
                    self.engine_window,
                    tab,
                    crash,
                    host,
                    self.theme.clone(),
                    self.page_placement,
                    self.info.is_some_and(|info| info.active),
                    cx,
                )
                .and_then(|(child, view)| Hosted::attached(child, view, cx));
                match page {
                    Some(opened) => {
                        log("ui: crash page shown");
                        self.crash_view = Some(opened);
                    }
                    None => log("ui: could not show the crash page"),
                }
            }
        }
    }

    pub(super) fn close_crash_view(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.crash_view.take() else {
            return;
        };
        log("ui: crash page gone");
        page.close(self.engine, self.engine_window, cx);
        cx.notify();
    }

    pub fn reload_crashed(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let _ = self.engine.navigate(tab, NavAction::Reload);
        let _ = self.engine.focus_page(self.engine_window);
        cx.notify();
    }

    pub(super) fn open_close_prompt(&mut self, downloads: u32, cx: &mut Context<Self>) {
        // A second question replaces the first; the engine already counted
        // the first as "keep downloading".
        self.close_close_prompt(cx);
        self.close_command_bar(false, cx);
        if self.shared_overlay || self.engine.is_mock() {
            self.later_in_window(cx, move |this, window, cx| {
                let shell = cx.entity().downgrade();
                let prompt =
                    cx.new(|cx| ClosePrompt::new(shell, downloads, this.theme.clone(), window, cx));
                crate::activate(window);
                this.close_prompt = Some(Hosted::inline(prompt));
                log(&format!("ui: close prompt for {downloads} downloads"));
                cx.notify();
            });
            return;
        }
        let prompt = ClosePrompt::open(
            cx.entity().downgrade(),
            self.engine,
            self.engine_window,
            downloads,
            self.theme.clone(),
            self.page_left(),
            self.page_right(),
            cx,
        )
        .and_then(|(child, view)| Hosted::attached(child, view, cx));
        match prompt {
            Some(opened) => {
                log(&format!("ui: close prompt for {downloads} downloads"));
                self.close_prompt = Some(opened);
            }
            None => {
                // With no way to ask, keep the downloads: closing would lose
                // them without the user knowing.
                log("ui: could not ask about the downloads; keeping them");
                let _ = self.engine.confirm_close(self.engine_window, false);
            }
        }
    }

    pub(super) fn close_close_prompt(&mut self, cx: &mut Context<Self>) {
        let Some(prompt) = self.close_prompt.take() else {
            return;
        };
        prompt.close(self.engine, self.engine_window, cx);
        cx.notify();
    }

    pub fn answer_close_prompt(&mut self, answer: close_prompt::Answer, cx: &mut Context<Self>) {
        use close_prompt::Answer;
        self.close_close_prompt(cx);
        let close = answer == Answer::CloseNow;
        self.quit_when_downloads_done = answer == Answer::QuitWhenDone;
        if let Err(error) = self.engine.confirm_close(self.engine_window, close) {
            log(&format!("ui: could not answer the close prompt: {error}"));
        }
        if !close {
            let _ = self.engine.focus_page(self.engine_window);
        }
        cx.notify();
    }

    pub(super) fn quit_if_downloads_done(&mut self) {
        if !self.quit_when_downloads_done {
            return;
        }
        let running = self
            .downloads
            .iter()
            .any(|download| download.state == jaal_engine::DownloadState::InProgress);
        if !running {
            log("ui: downloads done, quitting");
            self.quit_when_downloads_done = false;
            let _ = self.engine.quit();
        }
    }
}
