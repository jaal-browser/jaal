//! What setup hands the browser (onboarding/): the first space's look,
//! spaces for other profiles and for Arc's and Zen's spaces, and an import
//! that may still be running. And the command bar's way back into setup.

use gpui::Context;

use super::Shell;
use crate::log;
use crate::onboarding::import::{Sidebar, add_profile_spaces, add_sidebar};
use crate::onboarding::steps::Mode;
use crate::onboarding::{self, ImportJob, Outcome};
use crate::sidebar::Place;

impl Shell {
    /// Opens setup over the browser, from the command bar.
    pub fn open_setup(&mut self, mode: Mode, cx: &mut Context<Self>) {
        log(&format!("ui: open setup {mode:?}"));
        let shell = cx.entity().downgrade();
        let (engine, window) = (self.engine, self.engine_window);
        cx.defer(move |cx| {
            onboarding::open(
                mode,
                onboarding::importer(engine, Some(window)),
                move |outcome, cx| {
                    let _ = shell.update(cx, |shell, cx| shell.apply_setup(outcome, cx));
                },
                None,
                cx,
            );
        });
    }

    /// Applies what setup decided, and finishes its import if it still runs.
    pub fn apply_setup(&mut self, outcome: Outcome, cx: &mut Context<Self>) {
        if let Some(look) = outcome.first_look.clone()
            && let Some(first) = self.layout.spaces.first_mut()
        {
            first.look = look;
        }
        let mut added = add_profile_spaces(&mut self.layout, &outcome.profile_spaces).len();
        if let Some(engine) = outcome.search_engine {
            self.setup_search_engine = Some(engine);
            self.apply_search_engine(engine);
        }
        let toast = outcome.toast();
        let job = outcome.import;
        let applied = match &job {
            Some(job) => {
                let sidebars = job.run.sidebars();
                for (_, sidebar) in &sidebars {
                    added += self.apply_imported_sidebar(sidebar);
                }
                sidebars.len()
            }
            None => 0,
        };
        log(&format!(
            "ui: setup applied: first space hue {:.0}, {added} new spaces, {} spaces in all",
            self.layout.spaces[0].look.hue(),
            self.layout.spaces.len()
        ));
        self.write_layout();
        self.apply_space_theme();
        if !outcome.skipped || outcome.mode == Mode::FirstRun {
            self.show_toast(toast, None, cx);
        }
        if let Some(job) = job.filter(|job| !job.run.is_done()) {
            self.finish_import(job, applied, outcome.search_engine, cx);
        }
        cx.notify();
    }

    fn apply_search_engine(&self, engine: &str) {
        match self.engine.set_default_search(self.engine_window, engine) {
            Ok(()) => log(&format!("ui: setup set default search engine {engine}")),
            Err(error) => log(&format!(
                "ui: setup could not set default search engine {engine}: {error}"
            )),
        }
    }

    /// Keeps polling an import setup left running, and adds the spaces its
    /// sidebars bring when they arrive.
    fn finish_import(
        &mut self,
        mut job: ImportJob,
        mut applied: usize,
        search_engine: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(200))
                    .await;
                job.run.poll(job.importer.as_mut());
                let sidebars = job.run.sidebars();
                let done = job.run.is_done();
                let alive = this.update(cx, |this, cx| {
                    for (_, sidebar) in sidebars.iter().skip(applied) {
                        let added = this.apply_imported_sidebar(sidebar);
                        log(&format!("ui: setup's import added {added} spaces"));
                    }
                    if sidebars.len() > applied {
                        applied = sidebars.len();
                        this.write_layout();
                        cx.notify();
                    }
                    if done {
                        // The user's setup choice takes precedence over a late import.
                        if let Some(engine) = search_engine
                            && this.setup_search_engine == Some(engine)
                            && job.run.search_engine().is_some()
                        {
                            this.apply_search_engine(engine);
                        }
                        log("ui: setup's import finished in the browser");
                        let parts = job.summary(0, 0);
                        if !parts.is_empty() {
                            this.show_toast(
                                format!("Brought over {}", onboarding::and_list(&parts)),
                                None,
                                cx,
                            );
                        }
                    }
                });
                if done || alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn apply_imported_sidebar(&mut self, sidebar: &Sidebar) -> usize {
        let added = add_sidebar(&mut self.layout, sidebar);
        for imported in &sidebar.spaces {
            let Some(space) = self
                .layout
                .spaces
                .iter()
                .find(|space| space.name.eq_ignore_ascii_case(imported.title.trim()))
                .map(|space| space.id)
            else {
                continue;
            };
            let mut existing: std::collections::HashSet<_> = self
                .tabs
                .iter()
                .filter(|row| self.places.get(&row.tab) == Some(&Place::Today(space)))
                .map(|row| row.url.clone())
                .collect();
            for page in &imported.today {
                if !existing.insert(page.url.clone()) {
                    continue;
                }
                match self
                    .engine
                    .open_restored_tab(self.engine_window, &page.url, &page.title)
                {
                    Ok(tab) => {
                        self.places.insert(tab, Place::Today(space));
                    }
                    Err(error) => log(&format!("ui: setup could not restore a tab: {error}")),
                }
            }
        }
        added.len()
    }

    /// Saves the sidebar now, even while the last session is still coming
    /// back (when `save_layout` waits): setup's spaces must not be lost.
    fn write_layout(&mut self) {
        if self.restoring.is_some() {
            if let Some(path) = &self.layout_path
                && let Err(error) = self.layout.save(path)
            {
                log(&format!("ui: could not save the sidebar: {error}"));
            }
        } else {
            self.save_layout();
        }
    }
}
