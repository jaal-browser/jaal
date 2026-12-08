use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::mpsc::{SyncSender, sync_channel},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use gpui::Context;
use jaal_engine::{Event, RewindPage, Tab, TabState};

use crate::rewind::{DocumentPrivacy, RecordingPolicy, Store, TabEvent, Visit};

use super::{Shell, TabRow};

const CAPTURE_DELAY: Duration = Duration::from_secs(5);
const CAPTURE_WIDTH: u32 = 640;

#[derive(Default)]
struct Samples {
    document: Option<String>,
    first: Option<RewindPage>,
}

struct ActiveVisit {
    tab: Tab,
    url: String,
    title: String,
    space: String,
    at: i64,
    started: Instant,
    sample: Arc<Mutex<Samples>>,
    events: Vec<(i64, TabEvent)>,
}

struct FinishedVisit {
    active: ActiveVisit,
    ended: i64,
    active_ms: i64,
    page: RewindPage,
    policy: RecordingPolicy,
    visible_tabs: Vec<Tab>,
}

enum Write {
    Visit(Box<FinishedVisit>),
    Event(Tab, i64, TabEvent),
    Forget(Tab),
    Checkpoint(i64, Vec<Tab>),
}

#[derive(Default)]
pub(super) struct Recorder {
    active: Option<ActiveVisit>,
    window_active: bool,
    writer: Option<SyncSender<Write>>,
    opened: HashSet<Tab>,
    policy: Option<Rc<RecordingPolicy>>,
}

impl Shell {
    pub(crate) fn active_row(&self) -> Option<&TabRow> {
        self.tabs.iter().find(|row| Some(row.tab) == self.active)
    }

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    pub(super) fn rewind_event(&mut self, event: &Event, cx: &mut Context<Self>) {
        let policy = &self.settings.rewind;
        if self.rewind.policy.as_deref() != Some(policy) {
            self.rewind = Recorder {
                policy: Some(Rc::new(policy.clone())),
                window_active: self.rewind.window_active,
                ..Recorder::default()
            };
        }
        if let Event::WindowState(state) = event
            && state.window == self.engine_window
        {
            self.rewind.window_active = state.active;
        }
        if !policy.enabled || policy.paused || self.engine.is_mock() {
            return;
        }
        match event {
            Event::TabInserted(state) if state.window == Some(self.engine_window) => {
                self.rewind.opened.insert(state.tab);
                self.rewind_state(state, cx);
            }
            Event::TabState(state) if state.window == Some(self.engine_window) => {
                self.rewind_state(state, cx);
            }
            Event::WindowState(state) if state.window == self.engine_window => {
                self.rewind_window(state.active, cx);
            }
            Event::TabMoved { tab, .. } => {
                self.rewind.event(*tab, TabEvent::Move);
            }
            Event::TabRemoved { tab, .. } => {
                self.rewind.event(*tab, TabEvent::Close);
                self.rewind.forget(*tab);
            }
            Event::BrowserLeasePaused(lease) | Event::BrowserLeaseEnded(lease) => {
                self.rewind.forget(lease.tab);
            }
            _ => {}
        }
    }

    fn rewind_window(&mut self, active: bool, cx: &mut Context<Self>) {
        self.rewind.window_active = active;
        if !active {
            self.finish_rewind_visit();
        } else if let Some(row) = self.active_row() {
            let (tab, url, title, loading) =
                (row.tab, row.url.clone(), row.title.to_string(), row.loading);
            if !loading && self.rewind.active.is_none() {
                self.start_rewind_visit(tab, &url, &title, cx);
            }
        }
    }

    fn rewind_state(&mut self, state: &TabState, cx: &mut Context<Self>) {
        if !self.rewind.window_active {
            return;
        }
        if self.rewind.active.as_ref().is_some_and(|visit| {
            visit.tab == state.tab && (visit.url != state.url || state.loading)
        }) {
            self.rewind.forget(state.tab);
        }
        if !state.active || state.loading {
            return;
        }
        if self
            .rewind
            .active
            .as_ref()
            .is_some_and(|visit| visit.tab == state.tab)
        {
            return;
        }
        self.finish_rewind_visit();
        self.start_rewind_visit(state.tab, &state.url, &state.title, cx);
    }

    fn start_rewind_visit(&mut self, tab: Tab, url: &str, title: &str, cx: &mut Context<Self>) {
        if !self.settings.rewind.permits_url(url) {
            return;
        }
        let at = now_ms();
        let sample = Arc::new(Mutex::new(Samples::default()));
        let document = Arc::clone(&sample);
        if self
            .engine
            .rewind_read_page(tab, url, 0, move |page| {
                if let Ok(page) = page
                    && let Ok(mut document) = document.lock()
                {
                    document.document = Some(page.document);
                }
            })
            .is_err()
        {
            return;
        }
        let mut events = Vec::with_capacity(4);
        if self.rewind.opened.remove(&tab) {
            events.push((at, TabEvent::Open));
        }
        events.push((at, TabEvent::Activate));
        self.rewind.active = Some(ActiveVisit {
            tab,
            url: url.into(),
            title: title.into(),
            space: self.layout.active().name.clone(),
            at,
            started: Instant::now(),
            sample: Arc::clone(&sample),
            events,
        });
        if !self.settings.rewind.save_capture {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CAPTURE_DELAY).await;
            let _ = this.update(cx, |shell, _| {
                let Some(active) = shell.rewind.active.as_ref().filter(|active| {
                    Arc::ptr_eq(&active.sample, &sample)
                        && shell.settings.rewind.permits_url(&active.url)
                        && shell.settings.rewind.save_capture
                }) else {
                    return;
                };
                let _ =
                    shell
                        .engine
                        .rewind_read_page(tab, &active.url, CAPTURE_WIDTH, move |page| {
                            if let Ok(page) = page
                                && let Ok(mut sample) = sample.lock()
                                && sample.document.as_ref() == Some(&page.document)
                            {
                                sample.first = Some(page);
                            }
                        });
            });
        })
        .detach();
    }

    fn finish_rewind_visit(&mut self) {
        let Some(active) = self.rewind.active.take() else {
            return;
        };
        let Some(policy) = self.rewind.policy.as_ref() else {
            return;
        };
        let Some(profile) = self
            .settings_path
            .as_deref()
            .and_then(std::path::Path::parent)
        else {
            return;
        };
        let active_ms = active.started.elapsed().as_millis().min(i64::MAX as u128) as i64;
        let engine = self.engine;
        let writer = self
            .rewind
            .writer
            .get_or_insert_with(|| start_writer(profile.into()))
            .clone();
        let visible_tabs = self.tabs.iter().map(|row| row.tab).collect();
        let url = active.url.clone();
        let tab = active.tab;
        let policy = Rc::downgrade(policy);
        let ended = now_ms();
        let _ = engine.rewind_read_page(tab, &url.clone(), 0, move |page| {
            let (Some(policy), Ok(mut page)) = (policy.upgrade(), page) else {
                return;
            };
            let Ok(mut sample) = active.sample.lock() else {
                return;
            };
            if sample.document.as_ref() != Some(&page.document) {
                return;
            }
            let first = sample.first.take();
            drop(sample);
            let mut replace_capture = false;
            if let Some(first) = first {
                if (first.x, first.y) == (page.x, page.y) {
                    page.webp = first.webp;
                } else {
                    replace_capture = true;
                }
            }
            let finished = FinishedVisit {
                active,
                ended,
                active_ms,
                page,
                policy: (*policy).clone(),
                visible_tabs,
            };
            if replace_capture {
                let guard = Rc::downgrade(&policy);
                let _ = engine.rewind_read_page(tab, &url, CAPTURE_WIDTH, move |replacement| {
                    if let (Some(_), Ok(page)) = (guard.upgrade(), replacement)
                        && page.document == finished.page.document
                    {
                        let _ = writer
                            .try_send(Write::Visit(Box::new(FinishedVisit { page, ..finished })));
                    }
                });
            } else {
                let _ = writer.try_send(Write::Visit(Box::new(finished)));
            }
        });
    }

    pub(super) fn rewind_checkpoint(&self) {
        if let Some(writer) = &self.rewind.writer {
            let tabs = self.tabs.iter().map(|row| row.tab).collect();
            let _ = writer.try_send(Write::Checkpoint(now_ms(), tabs));
        }
    }
}

impl Recorder {
    fn event(&mut self, tab: Tab, event: TabEvent) {
        let at = now_ms();
        if let Some(active) = self.active.as_mut().filter(|active| active.tab == tab) {
            active.events.push((at, event));
        }
        if let Some(writer) = &self.writer {
            let _ = writer.try_send(Write::Event(tab, at, event));
        }
    }

    fn forget(&mut self, tab: Tab) {
        if self.active.as_ref().is_some_and(|visit| visit.tab == tab) {
            self.active = None;
        }
        self.opened.remove(&tab);
        if let Some(writer) = &self.writer {
            let _ = writer.try_send(Write::Forget(tab));
        }
    }
}

fn start_writer(profile: PathBuf) -> SyncSender<Write> {
    let (sender, receiver) = sync_channel(32);
    std::thread::spawn(move || {
        let mut store = None;
        let mut cleared_tabs = HashMap::new();
        while let Ok(write) = receiver.recv() {
            if store.is_none() {
                if !matches!(&write, Write::Visit(_)) {
                    continue;
                }
                match Store::open(&profile) {
                    Ok(opened) => store = Some(opened),
                    Err(error) => {
                        crate::log(&format!(
                            "rewind: could not open the activity store: {error}"
                        ));
                        continue;
                    }
                }
            }
            if let Some(store) = &mut store
                && let Err(error) = write_record(store, &mut cleared_tabs, write)
            {
                crate::log(&format!("rewind: could not save activity: {error}"));
            }
        }
    });
    sender
}

fn write_record(
    store: &mut Store,
    cleared_tabs: &mut HashMap<Tab, i64>,
    write: Write,
) -> rusqlite::Result<()> {
    match write {
        Write::Visit(finished) => {
            let active = finished.active;
            let page = finished.page;
            let visit = Visit {
                url: &active.url,
                title: &active.title,
                started_at: active.at,
                ended_at: finished.ended,
                active_ms: finished.active_ms,
                scroll: (page.x, page.y),
                space: Some(&active.space),
                opener: None,
            };
            if let Some(id) = store.record_visit(
                &finished.policy,
                DocumentPrivacy::Cleared,
                &visit,
                Some(&page.text),
                Some(&page.webp),
            )? {
                cleared_tabs.insert(active.tab, id);
                let big_change = active
                    .events
                    .iter()
                    .any(|(_, event)| matches!(event, TabEvent::Open));
                for (at, event) in active.events {
                    store.record_event(id, at, event)?;
                }
                checkpoint(
                    store,
                    cleared_tabs,
                    finished.ended,
                    big_change,
                    &finished.visible_tabs,
                )?;
            }
        }
        Write::Event(tab, at, event) => {
            if let Some(id) = cleared_tabs.get(&tab) {
                store.record_event(*id, at, event)?;
            }
        }
        Write::Forget(tab) => {
            cleared_tabs.remove(&tab);
        }
        Write::Checkpoint(at, tabs) => {
            checkpoint(store, cleared_tabs, at, false, &tabs)?;
        }
    }
    Ok(())
}

fn checkpoint(
    store: &mut Store,
    cleared_tabs: &HashMap<Tab, i64>,
    at: i64,
    big_change: bool,
    tabs: &[Tab],
) -> rusqlite::Result<()> {
    let visits: Vec<_> = tabs
        .iter()
        .filter_map(|tab| cleared_tabs.get(tab).copied())
        .collect();
    if !visits.is_empty() {
        store.checkpoint(at, big_change, &visits)?;
    }
    Ok(())
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}
