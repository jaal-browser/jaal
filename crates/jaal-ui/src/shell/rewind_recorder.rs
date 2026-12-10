use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
    sync::mpsc::{SyncSender, sync_channel},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use futures::channel::oneshot;
use gpui::Context;
use jaal_engine::{Event, RewindPage, Tab, TabState};

use crate::rewind::{DocumentPrivacy, RecordingPolicy, Store, TabEvent, Visit};

use super::Shell;

const CAPTURE_DELAY: Duration = Duration::from_secs(5);
const CAPTURE_WIDTH: u32 = 640;

#[derive(Default)]
struct Samples {
    initial: Option<RewindPage>,
    first: Option<RewindPage>,
}

struct ActiveVisit {
    tab: Tab,
    url: String,
    title: String,
    space: u64,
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
    Pause(i64, bool),
}

#[derive(Default)]
pub(super) struct Recorder {
    active: Option<ActiveVisit>,
    window_active: bool,
    writer: Option<SyncSender<Write>>,
    capture_width: Arc<AtomicU32>,
    opened: HashSet<Tab>,
    policy: Option<Rc<RecordingPolicy>>,
    departure: Option<(Tab, oneshot::Receiver<()>)>,
    /// The Library's Rewind page's state, kept across policy changes.
    pub(super) page: super::library_ops::RewindPage,
}

impl Shell {
    pub(super) fn rewind_event(&mut self, event: &Event, cx: &mut Context<Self>) {
        if self.rewind.policy.is_none() {
            self.run_leftover_rewind_deletes(cx);
        }
        let policy = &self.settings.rewind;
        if self.rewind.policy.as_deref() != Some(policy) {
            let pause_changed = self
                .rewind
                .policy
                .as_ref()
                .map(|old| old.enabled && old.paused)
                != Some(policy.enabled && policy.paused);
            if pause_changed
                && !self.engine.is_mock()
                && let Some(profile) = self
                    .settings_path
                    .as_deref()
                    .and_then(std::path::Path::parent)
                && (policy.enabled && policy.paused
                    || profile.join("jaal-rewind/rewind.sqlite").is_file())
            {
                let width = Arc::clone(&self.rewind.capture_width);
                let ceiling = self.engine.rewind_capture_ceiling();
                let writer = self
                    .rewind
                    .writer
                    .get_or_insert_with(|| start_writer(profile.into(), width, ceiling));
                let paused = policy.enabled && policy.paused;
                let at = if paused {
                    policy.paused_since.unwrap_or_else(now_ms)
                } else {
                    now_ms()
                };
                let _ = writer.try_send(Write::Pause(at, paused));
            }
            self.rewind = Recorder {
                policy: Some(Rc::new(policy.clone())),
                window_active: self.rewind.window_active,
                page: std::mem::take(&mut self.rewind.page),
                ..Recorder::default()
            };
        }
        if let Event::WindowState(state) = event
            && state.window == self.engine_window
        {
            // The Windows browser check keeps its fixture behind the desktop.
            let fixture = std::env::var_os("JAAL_UI_CHECK_REWIND").is_some();
            self.rewind.window_active = state.active || fixture;
            if fixture {
                crate::log(&format!(
                    "rewind fixture: enabled={} paused={} ai={}",
                    policy.enabled, policy.paused, self.settings.ai.enabled
                ));
            }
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
                self.rewind_window(self.rewind.window_active, cx);
            }
            Event::TabMoved { tab, .. } => {
                self.rewind.event(*tab, TabEvent::Move);
            }
            Event::TabRemoved { tab, .. } => {
                self.rewind.event(*tab, TabEvent::Close);
                if self
                    .rewind
                    .active
                    .as_ref()
                    .is_some_and(|visit| visit.tab == *tab)
                {
                    self.finish_rewind_visit(true);
                }
                self.rewind.forget(*tab);
            }
            Event::BrowserLeasePaused(lease) | Event::BrowserLeaseEnded(lease)
                if !self.is_internal_cleanup_lease(*lease) =>
            {
                self.rewind.forget(lease.tab);
            }
            _ => {}
        }
    }

    fn rewind_window(&mut self, active: bool, cx: &mut Context<Self>) {
        self.rewind.window_active = active;
        if !active {
            self.finish_rewind_visit(false);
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
        if self
            .rewind
            .active
            .as_ref()
            .is_some_and(|visit| visit.tab == state.tab && visit.url != state.url && !state.loading)
        {
            self.finish_rewind_visit(true);
            self.rewind.forget(state.tab);
        }
        if !state.active {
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
        self.finish_rewind_visit(false);
        if !state.loading {
            self.start_rewind_visit(state.tab, &state.url, &state.title, cx);
        }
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
                    document.initial = Some(RewindPage {
                        text: String::new(),
                        ..page
                    });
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
            space: self
                .places
                .get(&tab)
                .and_then(|place| self.space_of(*place))
                .unwrap_or(self.layout.active_space),
            at,
            started: Instant::now(),
            sample: Arc::clone(&sample),
            events,
        });
        if !self.settings.rewind.save_capture {
            return;
        }
        let width = self
            .rewind
            .capture_width(self.engine.rewind_capture_ceiling());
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
                let _ = shell
                    .engine
                    .rewind_read_page(tab, &active.url, width, move |page| {
                        if let Ok(page) = page
                            && let Ok(mut sample) = sample.lock()
                            && sample
                                .initial
                                .as_ref()
                                .is_some_and(|initial| initial.document == page.document)
                        {
                            sample.first = Some(page);
                        }
                    });
            });
        })
        .detach();
    }

    fn finish_rewind_visit(&mut self, document_gone: bool) {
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
        let width = self
            .rewind
            .capture_width(self.engine.rewind_capture_ceiling());
        let capture_width = Arc::clone(&self.rewind.capture_width);
        let ceiling = self.engine.rewind_capture_ceiling();
        let writer = self
            .rewind
            .writer
            .get_or_insert_with(|| start_writer(profile.into(), capture_width, ceiling))
            .clone();
        let visible_tabs = self.tabs.iter().map(|row| row.tab).collect();
        let url = active.url.clone();
        let tab = active.tab;
        let expected_url = url.clone();
        let ended = now_ms();
        if document_gone {
            let Ok(mut samples) = active.sample.lock() else {
                return;
            };
            let Some(mut page) = samples.first.take().or_else(|| samples.initial.take()) else {
                return;
            };
            // Chromium already removed the document. Index text only from a
            // fresh departure read, and keep the last verified viewport.
            page.text.clear();
            drop(samples);
            let _ = writer.try_send(Write::Visit(Box::new(FinishedVisit {
                active,
                ended,
                active_ms,
                page,
                policy: (**policy).clone(),
                visible_tabs,
            })));
            return;
        }
        let policy = Rc::downgrade(policy);
        // Cleanup uses a browser lease. Keep it from attaching during the
        // departure read, including a replacement capture after scrolling.
        let (complete, departure) = oneshot::channel();
        self.rewind.departure = Some((tab, departure));
        let _ = engine.rewind_read_page(tab, &expected_url, 0, move |page| {
            let (Some(policy), Ok(mut page)) = (policy.upgrade(), page) else {
                return;
            };
            let Ok(mut sample) = active.sample.lock() else {
                return;
            };
            if sample
                .initial
                .as_ref()
                .is_none_or(|initial| initial.document != page.document)
            {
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
                let _ = engine.rewind_read_page(tab, &url, width, move |replacement| {
                    if let (Some(_), Ok(page)) = (guard.upgrade(), replacement)
                        && page.document == finished.page.document
                    {
                        let _ = writer
                            .try_send(Write::Visit(Box::new(FinishedVisit { page, ..finished })));
                    }
                    drop(complete);
                });
            } else {
                let _ = writer.try_send(Write::Visit(Box::new(finished)));
            }
        });
    }

    pub(super) fn take_rewind_departure(&mut self, tab: Tab) -> Option<oneshot::Receiver<()>> {
        if self
            .rewind
            .departure
            .as_ref()
            .is_some_and(|(leaving, _)| *leaving == tab)
        {
            return self.rewind.departure.take().map(|(_, departure)| departure);
        }
        None
    }

    pub(super) fn rewind_checkpoint(&self) {
        if let Some(writer) = &self.rewind.writer {
            let tabs = self.tabs.iter().map(|row| row.tab).collect();
            let _ = writer.try_send(Write::Checkpoint(now_ms(), tabs));
        }
    }
}

impl Recorder {
    fn capture_width(&self, ceiling: u32) -> u32 {
        match self.capture_width.load(Ordering::Relaxed) {
            480 => 480,
            960 => 960.min(ceiling),
            _ => CAPTURE_WIDTH,
        }
    }

    fn event(&mut self, tab: Tab, event: TabEvent) {
        let at = now_ms();
        if let Some(active) = self.active.as_mut().filter(|active| active.tab == tab) {
            active.events.push((at, event));
            return;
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

fn start_writer(
    profile: PathBuf,
    capture_width: Arc<AtomicU32>,
    ceiling: u32,
) -> SyncSender<Write> {
    let (sender, receiver) = sync_channel(32);
    std::thread::spawn(move || {
        let mut store = None;
        let mut cleared_tabs = HashMap::new();
        let mut previous_day = None;
        while let Ok(write) = receiver.recv() {
            if store.is_none() {
                if !matches!(&write, Write::Visit(_) | Write::Pause(..)) {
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
            if let Some(store) = &mut store {
                let now = now_ms();
                let day = now.div_euclid(86_400_000);
                if previous_day != Some(day)
                    && let Ok(width) = store.capture_width_for(now, ceiling)
                {
                    previous_day = Some(day);
                    capture_width.store(width, Ordering::Relaxed);
                    if let Ok(usage) = store.usage() {
                        crate::log(&format!(
                            "rewind: {} px capture tier, {} bytes on disk",
                            width, usage.total
                        ));
                    }
                }
                if let Err(error) = write_record(store, &mut cleared_tabs, write) {
                    crate::log(&format!("rewind: could not save activity: {error}"));
                }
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
            let opener = page.opener.and_then(|[slot, generation]| {
                let tab = Tab::from_raw(jaal_engine::sys::jaal_handle { slot, generation });
                cleared_tabs.get(&tab).copied()
            });
            let tab = tab_key(active.tab);
            let visit = Visit {
                url: &active.url,
                title: &active.title,
                started_at: active.at,
                ended_at: finished.ended,
                active_ms: finished.active_ms,
                scroll: (page.x, page.y),
                space: Some(active.space),
                tab: Some(&tab),
                opener,
            };
            if let Some(id) = store.record_visit(
                &finished.policy,
                DocumentPrivacy::Cleared,
                &visit,
                Some(&page.text),
                Some(&page.webp),
                &active.events,
            )? {
                cleared_tabs.insert(active.tab, id);
                let big_change = active
                    .events
                    .iter()
                    .any(|(_, event)| matches!(event, TabEvent::Open));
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
        Write::Pause(at, paused) => store.record_pause(at, paused)?,
    }
    Ok(())
}

fn tab_key(tab: Tab) -> String {
    static SESSION: OnceLock<String> = OnceLock::new();
    let session = SESSION.get_or_init(crate::ai::id);
    let handle = tab.raw();
    format!("{session}:{}:{}", handle.slot, handle.generation)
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
