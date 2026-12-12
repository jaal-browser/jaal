//! The sub-profile steps of engine/scripts/check-browser-service.ts. The
//! fixture's `/jar` page answers with the cookies it was sent and sets one
//! named after `who`, so the server sees which windows share a jar.

use crate::log;
use jaal_engine::{Engine, Error, Event, Window};

pub(crate) struct SubProfileCheck {
    engine: Engine,
    base: String,
    main: Window,
    open: Window,
    step: Step,
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    First,
    Again,
    User,
    Closing,
    After,
    Done,
}

impl Step {
    fn who(self) -> &'static str {
        match self {
            Step::First => "first",
            Step::Again => "again",
            Step::User => "user",
            Step::Closing | Step::After | Step::Done => "after",
        }
    }
}

impl SubProfileCheck {
    pub(crate) fn start(engine: Engine, base: &str, main: Window) -> Result<Self, Error> {
        let open = engine.open_sub_profile(main)?;
        let check = Self {
            engine,
            base: base.to_owned(),
            main,
            open,
            step: Step::First,
        };
        check.visit(open)?;
        Ok(check)
    }

    fn visit(&self, window: Window) -> Result<(), Error> {
        let url = format!("{}/jar?who={}", self.base, self.step.who());
        // The script clicks the user's front tab later, so it stays in front.
        let front = window != self.main;
        self.engine.open_tab(window, &url, front).map(|_| ())
    }

    pub(crate) fn on_event(&mut self, event: &Event) -> Result<(), Error> {
        match event {
            Event::TabState(state)
                if !state.loading && state.title == format!("Jar {}", self.step.who()) =>
            {
                self.next(state.tab)
            }
            Event::WindowClosed(window) if *window == self.open && self.step == Step::Closing => {
                self.step = Step::After;
                self.open = self.engine.open_sub_profile(self.main)?;
                self.visit(self.open)
            }
            Event::WindowClosed(window) if *window == self.open && self.step == Step::Done => {
                log("browser-service: sub-profile done true");
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn next(&mut self, tab: jaal_engine::Tab) -> Result<(), Error> {
        match self.step {
            Step::First => {
                let lease = self.engine.browser_lease_start(tab)?;
                log("browser-service: sub-profile leased true");
                self.engine.browser_lease_end(lease)?;
                self.step = Step::Again;
                self.visit(self.open)
            }
            Step::Again => {
                self.step = Step::User;
                self.visit(self.main)
            }
            Step::User => {
                self.step = Step::Closing;
                self.engine.close_sub_profile(self.open)
            }
            Step::Closing | Step::Done => Ok(()),
            Step::After => {
                let refused = self.engine.close_sub_profile(self.main);
                log(&format!(
                    "browser-service: sub-profile close of a regular window {refused:?}"
                ));
                self.step = Step::Done;
                self.engine.close_sub_profile(self.open)
            }
        }
    }
}
