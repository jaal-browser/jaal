use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU32, Ordering};

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

use crate::{
    Backend, Crash, Engine, Error, Event, FieldBox, NavAction, Suggestion, Suggestions, Tab,
    TabCommand, TabState, VaultAccount, VaultAccounts, VaultLogin, Window,
};

pub const START_PAGES: &[&str] = &[
    "https://www.rust-lang.org/",
    "https://gpui.rs/",
    "https://developer.mozilla.org/",
];

const SAMPLE_HISTORY: &[(&str, &str)] = &[
    ("https://www.rust-lang.org/", "Rust"),
    ("https://gpui.rs/", "GPUI"),
    ("https://developer.mozilla.org/", "MDN Web Docs"),
    (
        "https://doc.rust-lang.org/book/",
        "The Rust Programming Language",
    ),
    ("https://example.org/", "Example Domain"),
];

/// Saved logins in the mock's vault: id, origin, username. The mock keeps
/// no passwords at all; a fill only seals the tab.
const SAMPLE_LOGINS: &[(&str, &str, &str)] = &[
    ("login-gh-1", "https://github.com", "ada@example.com"),
    ("login-gh-2", "https://github.com", "ada-work"),
    ("login-lin", "https://linear.app", "ada@example.com"),
    ("login-fig", "https://www.figma.com", "ada@example.com"),
    ("login-ex", "https://example.org", "ada"),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Id(u32);

thread_local! {
    static ENGINES: RefCell<HashMap<Id, State>> = RefCell::default();
}

static NEXT_ENGINE: AtomicU32 = AtomicU32::new(1);

/// Owns an in-memory engine and its event sender on the UI thread.
/// Dropping it invalidates its copied engine handle and closes the stream.
pub struct MockEngine(Engine);

impl MockEngine {
    pub fn new() -> (Self, UnboundedReceiver<Event>) {
        let (events, receiver) = unbounded();
        let id = Id(NEXT_ENGINE.fetch_add(1, Ordering::Relaxed));
        let state = State {
            id,
            next_slot: 0,
            windows: HashMap::new(),
            tabs: HashMap::new(),
            history: SAMPLE_HISTORY
                .iter()
                .map(|(url, title)| Page::new(url, title))
                .collect(),
            events,
            sealed: Default::default(),
            vault_locked: false,
        };
        state.emit(Event::Started);
        ENGINES.with_borrow_mut(|engines| engines.insert(id, state));
        let engine = Engine {
            backend: Backend::Mock(id),
            ui_thread_only: std::marker::PhantomData,
        };
        (Self(engine), receiver)
    }

    pub fn engine(&self) -> Engine {
        self.0
    }
}

impl Drop for MockEngine {
    fn drop(&mut self) {
        if let Backend::Mock(id) = self.0.backend {
            let _ = ENGINES.try_with(|engines| engines.borrow_mut().remove(&id));
        }
    }
}

pub(super) fn with_state<T>(
    id: Id,
    f: impl FnOnce(&mut State) -> Result<T, Error>,
) -> Result<T, Error> {
    ENGINES.with_borrow_mut(|engines| f(engines.get_mut(&id).ok_or(Error::Gone)?))
}

#[derive(Clone)]
struct Page {
    url: String,
    title: String,
}

impl Page {
    fn new(url: &str, title: &str) -> Self {
        Self {
            url: url.to_owned(),
            title: title.to_owned(),
        }
    }
}

#[derive(Default)]
struct MockWindow {
    tabs: Vec<Tab>,
    active: Option<Tab>,
    closed: Vec<(usize, MockTab)>,
    suggestions: Suggestions,
}

struct MockTab {
    window: Window,
    history: Vec<Page>,
    index: usize,
    loading: bool,
    find: Option<(String, bool, u32)>,
}

impl MockTab {
    fn page(&self) -> &Page {
        &self.history[self.index]
    }
}

pub(super) struct State {
    id: Id,
    next_slot: u32,
    windows: HashMap<Window, MockWindow>,
    tabs: HashMap<Tab, MockTab>,
    history: VecDeque<Page>,
    events: UnboundedSender<Event>,
    sealed: std::collections::HashSet<Tab>,
    vault_locked: bool,
}

impl State {
    fn emit(&self, event: Event) {
        // A GPUI task reads the stream after the engine call has returned.
        let _ = self.events.unbounded_send(event);
    }

    fn handle(&mut self) -> Result<crate::sys::jaal_handle, Error> {
        self.next_slot = self.next_slot.checked_add(1).ok_or(Error::Internal)?;
        Ok(crate::sys::jaal_handle {
            slot: self.next_slot,
            generation: self.id.0,
        })
    }

    fn window(&mut self, window: Window) -> Result<&mut MockWindow, Error> {
        self.windows.get_mut(&window).ok_or(Error::Gone)
    }

    fn tab(&mut self, tab: Tab) -> Result<&mut MockTab, Error> {
        self.tabs.get_mut(&tab).ok_or(Error::Gone)
    }

    pub(super) fn create_window(&mut self) -> Result<Window, Error> {
        let window = Window(self.handle()?);
        self.windows.insert(window, MockWindow::default());
        Ok(window)
    }

    pub(super) fn close_window(&mut self, window: Window) -> Result<(), Error> {
        let state = self.windows.remove(&window).ok_or(Error::Gone)?;
        for tab in state.tabs {
            self.tabs.remove(&tab);
            self.emit(Event::TabRemoved {
                tab,
                window_closing: true,
                closed_before_commit: false,
            });
        }
        self.emit(Event::WindowClosed(window));
        Ok(())
    }

    pub(super) fn quit(&mut self) -> Result<(), Error> {
        let windows: Vec<_> = self.windows.keys().copied().collect();
        for window in windows {
            self.close_window(window)?;
        }
        self.emit(Event::WillQuit);
        Ok(())
    }

    fn page(&mut self, url: &str) -> Result<Page, Error> {
        if url.trim().is_empty() || url.contains('\0') {
            return Err(Error::Invalid);
        }
        let page = self
            .history
            .iter()
            .find(|page| page.url == url)
            .cloned()
            .unwrap_or_else(|| Page::new(url, if url == "about:blank" { "New Tab" } else { url }));
        self.history.retain(|entry| entry.url != url);
        self.history.push_front(page.clone());
        Ok(page)
    }

    fn tab_state(&self, tab: Tab, index: Option<usize>) -> TabState {
        let state = &self.tabs[&tab];
        TabState {
            window: Some(state.window),
            tab,
            url: state.page().url.clone(),
            title: state.page().title.clone(),
            loading: state.loading,
            active: self.windows[&state.window].active == Some(tab),
            can_go_back: state.index > 0,
            can_go_forward: state.index + 1 < state.history.len(),
            favicon: None,
            index,
            audible: false,
            muted: false,
            zoom_percent: 100,
            crash: Crash::None,
            opener_lease: None,
        }
    }

    fn insert_tab(&mut self, state: MockTab, index: usize, foreground: bool) -> Result<Tab, Error> {
        let tab = Tab(self.handle()?);
        let window = self.window(state.window)?;
        let index = index.min(window.tabs.len());
        window.tabs.insert(index, tab);
        let old_active = if foreground || window.active.is_none() {
            window.active.replace(tab)
        } else {
            None
        };
        self.tabs.insert(tab, state);
        self.emit(Event::TabInserted(self.tab_state(tab, Some(index))));
        if let Some(old_active) = old_active {
            self.emit(Event::TabState(self.tab_state(old_active, None)));
        }
        self.emit(Event::TabState(self.tab_state(tab, None)));
        Ok(tab)
    }

    pub(super) fn open_tab(
        &mut self,
        window: Window,
        url: &str,
        foreground: bool,
    ) -> Result<Tab, Error> {
        let index = self.window(window)?.tabs.len();
        let page = self.page(url)?;
        self.insert_tab(
            MockTab {
                window,
                history: vec![page],
                index: 0,
                loading: true,
                find: None,
            },
            index,
            foreground,
        )
    }

    pub(super) fn activate_tab(&mut self, tab: Tab) -> Result<(), Error> {
        let owner = self.tab(tab)?.window;
        let window = self.window(owner)?;
        if window.active != Some(tab) {
            if let Some(old) = window.active.replace(tab) {
                self.emit(Event::TabState(self.tab_state(old, None)));
            }
            self.emit(Event::TabState(self.tab_state(tab, None)));
        }
        Ok(())
    }

    pub(super) fn close_tab(&mut self, tab: Tab) -> Result<(), Error> {
        self.remove_tab(tab, true)
    }

    pub(super) fn close_tab_without_history(&mut self, tab: Tab) -> Result<(), Error> {
        self.remove_tab(tab, false)
    }

    fn remove_tab(&mut self, tab: Tab, keep_history: bool) -> Result<(), Error> {
        let state = self.tabs.remove(&tab).ok_or(Error::Gone)?;
        self.sealed.remove(&tab);
        let state = MockTab {
            find: None,
            ..state
        };
        let window = self.window(state.window)?;
        let index = window
            .tabs
            .iter()
            .position(|&item| item == tab)
            .ok_or(Error::Internal)?;
        window.tabs.remove(index);
        if keep_history {
            window.closed.push((index, state));
        }
        let activated = if window.active == Some(tab) {
            window.active = window
                .tabs
                .get(index)
                .or_else(|| window.tabs.last())
                .copied();
            window.active
        } else {
            None
        };
        self.emit(Event::TabRemoved {
            tab,
            window_closing: false,
            closed_before_commit: false,
        });
        if let Some(active) = activated {
            self.emit(Event::TabState(self.tab_state(active, None)));
        }
        Ok(())
    }

    pub(super) fn restore_closed_tab(&mut self, window: Window) -> Result<(), Error> {
        let (index, mut tab) = self.window(window)?.closed.pop().ok_or(Error::Cancelled)?;
        tab.loading = true;
        self.insert_tab(tab, index, true)?;
        Ok(())
    }

    pub(super) fn restore_session(&mut self, window: Window) -> Result<(), Error> {
        self.window(window)?;
        self.emit(Event::SessionRestored(window));
        Ok(())
    }

    pub(super) fn move_tab(&mut self, tab: Tab, index: usize) -> Result<(), Error> {
        let owner = self.tab(tab)?.window;
        let tabs = &mut self.window(owner)?.tabs;
        let old = tabs
            .iter()
            .position(|&item| item == tab)
            .ok_or(Error::Internal)?;
        tabs.remove(old);
        let index = index.min(tabs.len());
        tabs.insert(index, tab);
        if old != index {
            self.emit(Event::TabMoved { tab, index });
        }
        Ok(())
    }

    pub(super) fn load(&mut self, tab: Tab, url: &str) -> Result<(), Error> {
        self.tab(tab)?;
        let page = self.page(url)?;
        let state = self.tab(tab)?;
        state.history.truncate(state.index + 1);
        state.history.push(page);
        state.index += 1;
        self.navigate(tab, NavAction::Reload)
    }

    pub(super) fn navigate(&mut self, tab: Tab, action: NavAction) -> Result<(), Error> {
        if action != NavAction::Stop && self.sealed.remove(&tab) {
            self.emit(Event::VaultSeal { tab, sealed: false });
        }
        let state = self.tab(tab)?;
        match action {
            NavAction::Back if state.index > 0 => state.index -= 1,
            NavAction::Forward if state.index + 1 < state.history.len() => state.index += 1,
            NavAction::Back | NavAction::Forward => return Err(Error::Cancelled),
            NavAction::Reload | NavAction::Stop => {}
        }
        state.loading = action != NavAction::Stop;
        if state.loading {
            state.find = None;
        }
        self.emit(Event::TabState(self.tab_state(tab, None)));
        Ok(())
    }

    pub(super) fn tab_command(&mut self, tab: Tab, command: TabCommand) -> Result<(), Error> {
        match command {
            TabCommand::ReloadHard => self.navigate(tab, NavAction::Reload),
            _ => Err(Error::NotInMock),
        }
    }

    /// The mock page displays its title and URL as text.
    pub(super) fn find(
        &mut self,
        tab: Tab,
        text: &str,
        forward: bool,
        match_case: bool,
    ) -> Result<(), Error> {
        if text.contains('\0') {
            return Err(Error::Invalid);
        }
        let state = self.tab(tab)?;
        let normalize = |text: &str| {
            if match_case {
                text.to_owned()
            } else {
                text.to_lowercase()
            }
        };
        let query = normalize(text);
        let page = state.page();
        let matches = if query.is_empty() {
            0
        } else {
            [&page.title, &page.url]
                .into_iter()
                .map(|line| normalize(line).matches(&query).count() as u32)
                .sum()
        };
        let previous = state
            .find
            .take()
            .filter(|(last, case, _)| last == &query && *case == match_case)
            .map(|(_, _, active)| active);
        let active = match (matches, forward, previous) {
            (0, _, _) => 0,
            (_, true, Some(previous)) if previous < matches => previous + 1,
            (_, false, Some(previous)) if previous > 1 => previous - 1,
            (_, true, _) => 1,
            (_, false, _) => matches,
        };
        if matches > 0 {
            state.find = Some((query, match_case, active));
        }
        self.emit(Event::FindResult {
            tab,
            matches,
            active,
            last: true,
        });
        Ok(())
    }

    pub(super) fn stop_finding(&mut self, tab: Tab) -> Result<(), Error> {
        self.tab(tab)?.find = None;
        Ok(())
    }

    pub(super) fn finish_loads(&mut self) -> Result<(), Error> {
        let loading: Vec<_> = self
            .tabs
            .iter_mut()
            .filter_map(|(&tab, state)| std::mem::take(&mut state.loading).then_some(tab))
            .collect();
        for tab in loading {
            self.emit(Event::TabState(self.tab_state(tab, None)));
        }
        Ok(())
    }

    pub(super) fn delete_history_url(&mut self, window: Window, url: &str) -> Result<(), Error> {
        self.history.retain(|page| page.url != url);
        self.refresh_composer(window)
    }

    pub(super) fn refresh_composer(&mut self, window: Window) -> Result<(), Error> {
        self.window(window)?;
        // Visits spread back from now, two hours apart, so the Library's
        // History has days to group.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs() as i64);
        let pages: Vec<_> = self
            .history
            .iter()
            .enumerate()
            .map(|(index, page)| {
                serde_json::json!({
                    "url": page.url, "title": page.title, "kind": "history", "visits": 1,
                    "last_visit": now - index as i64 * 2 * 3600,
                })
            })
            .collect();
        self.emit(Event::ComposerCatalog {
            window,
            json: serde_json::json!({"pages": pages, "engines": []}).to_string(),
        });
        Ok(())
    }

    pub(super) fn suggest(
        &mut self,
        window: Window,
        text: &str,
        cursor: usize,
        prevent_inline: bool,
    ) -> Result<(), Error> {
        self.window(window)?;
        if !text.is_char_boundary(cursor) || text.contains('\0') {
            return Err(Error::Invalid);
        }
        let query = text.trim().to_lowercase();
        let matches = self
            .history
            .iter()
            .filter(|page| {
                !query.is_empty()
                    && (page.url.to_lowercase().contains(&query)
                        || page.title.to_lowercase().contains(&query))
            })
            .take(6)
            .enumerate()
            .map(|(index, page)| {
                let fill = page
                    .url
                    .split_once("://")
                    .map_or(page.url.as_str(), |(_, url)| url);
                let inline = if !prevent_inline && cursor == text.len() {
                    fill.strip_prefix(text).unwrap_or_default()
                } else {
                    ""
                };
                Suggestion {
                    kind: "history".into(),
                    match_type: "history-url".into(),
                    contents: fill.to_owned(),
                    description: page.title.clone(),
                    url: page.url.clone(),
                    fill: fill.to_owned(),
                    inline: inline.to_owned(),
                    default: index == 0,
                    relevance: 1000 - index as i32,
                    open_tab: false,
                }
            })
            .collect();
        self.window(window)?.suggestions = Suggestions {
            text: text.to_owned(),
            done: true,
            matches,
        };
        self.emit(Event::SuggestionsChanged(window));
        Ok(())
    }

    pub(super) fn stop_suggesting(&mut self, window: Window) -> Result<(), Error> {
        self.window(window)?.suggestions = Suggestions::default();
        self.emit(Event::SuggestionsChanged(window));
        Ok(())
    }

    fn origin_of(&mut self, tab: Tab) -> Result<String, Error> {
        let url = self.tab(tab)?.page().url.clone();
        let rest = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
            .ok_or(Error::Denied)?;
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        Ok(format!("{}{host}", &url[..url.len() - rest.len()]))
    }

    pub(super) fn vault_list_accounts(&mut self, tab: Tab) -> Result<VaultAccounts, Error> {
        let origin = self.origin_of(tab)?;
        let url = self.tab(tab)?.page().url.to_ascii_lowercase();
        let form = ["login", "signin", "sign-in", "session"]
            .iter()
            .any(|word| url.contains(word));
        let accounts = SAMPLE_LOGINS
            .iter()
            .filter(|(_, site, _)| *site == origin)
            .map(|(id, site, username)| VaultAccount {
                id: (*id).into(),
                username: (*username).into(),
                label: label(site),
                source: "jaal".into(),
                password_changed: None,
            })
            .collect();
        Ok(VaultAccounts {
            origin,
            form,
            field: form.then_some(FieldBox {
                x: 420.,
                y: 236.,
                width: 320.,
                height: 36.,
            }),
            accounts,
            onepassword: false,
        })
    }

    pub(super) fn vault_list_logins(&mut self, window: Window) -> Result<Vec<VaultLogin>, Error> {
        self.window(window)?;
        Ok(SAMPLE_LOGINS
            .iter()
            .map(|(id, origin, username)| VaultLogin {
                id: (*id).into(),
                origin: (*origin).into(),
                username: (*username).into(),
                label: label(origin),
            })
            .collect())
    }

    /// A fake fill: the same checks as the engine's, then a seal.
    pub(super) fn vault_fill(
        &mut self,
        tab: Tab,
        account: &str,
        _submit: bool,
    ) -> Result<&'static str, Error> {
        if self.vault_locked {
            return Ok("locked");
        }
        let found = self.vault_list_accounts(tab)?;
        if !found.form {
            return Ok("no_signin_form");
        }
        if !found.accounts.iter().any(|item| item.id == account) {
            return Ok(if SAMPLE_LOGINS.iter().any(|(id, _, _)| *id == account) {
                "wrong_site"
            } else {
                "no_account"
            });
        }
        if self.sealed.insert(tab) {
            self.emit(Event::VaultSeal { tab, sealed: true });
        }
        Ok("signed_in")
    }

    /// A fake fill of the app's own value, which the mock doesn't take: the
    /// same site and lock checks as the engine's, then a seal.
    pub(super) fn vault_fill_value(&mut self, tab: Tab) -> Result<&'static str, Error> {
        if self.vault_locked {
            return Ok("locked");
        }
        if !self.origin_of(tab)?.starts_with("https://") {
            return Ok("wrong_site");
        }
        if self.sealed.insert(tab) {
            self.emit(Event::VaultSeal { tab, sealed: true });
        }
        Ok("filled")
    }

    pub(super) fn vault_clear(&mut self, tab: Tab) -> Result<(), Error> {
        self.tab(tab).map(|_| ())
    }

    pub(super) fn vault_sealed(&mut self, tab: Tab) -> Result<bool, Error> {
        self.tab(tab)?;
        Ok(self.sealed.contains(&tab))
    }

    pub(super) fn vault_authenticate(&mut self, window: Window) -> Result<bool, Error> {
        self.window(window)?;
        self.vault_locked = false;
        Ok(true)
    }

    pub(super) fn vault_lock(&mut self, window: Window) -> Result<(), Error> {
        self.window(window)?;
        self.vault_locked = true;
        self.emit(Event::VaultLocked(window));
        Ok(())
    }

    pub(super) fn suggestions(&mut self, window: Window) -> Result<Suggestions, Error> {
        Ok(self.window(window)?.suggestions.clone())
    }
}

#[cfg(test)]
mod tests;

fn label(origin: &str) -> String {
    let host = origin.split("://").nth(1).unwrap_or(origin);
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}
