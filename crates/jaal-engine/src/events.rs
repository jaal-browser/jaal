use super::*;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    PrefChanged {
        window: Window,
        name: String,
    },
    Started,
    /// Every window passed its beforeunload checks; the process is ending.
    WillQuit,
    /// A page's beforeunload cancelled the quit.
    QuitCancelled,
    WindowClosed(Window),
    TabInserted(TabState),
    /// A tab left its window. `window_closing` is true when the window is
    /// closing all its tabs: it closed, or the app is quitting.
    TabRemoved {
        tab: Tab,
        closed_before_commit: bool,
        window_closing: bool,
    },
    TabState(TabState),
    /// A local history lookup completed. Empty bytes mean no icon is stored.
    PageFavicon {
        window: Window,
        url: String,
        png: Vec<u8>,
    },
    /// A key went down while a page had focus. `reserved` keys are the ones
    /// the shortcut filter claimed, which the page never saw; the others are
    /// keys the page left unhandled.
    Key {
        window: Option<Window>,
        key: Key,
        reserved: bool,
    },
    /// The window's size, state or activation changed. Also arrives once
    /// after `create_window`.
    WindowState(WindowInfo),
    /// What [`Engine::extensions`] reports may have changed. Changes close
    /// together arrive as one event.
    ExtensionsChanged,
    /// The restore [`Engine::restore_session`] started for this window is
    /// done. The restored tabs' [`Event::TabInserted`] came first; it also
    /// comes when there was nothing to restore.
    SessionRestored(Window),
    /// A tab moved within its window, to `index`.
    TabMoved {
        tab: Tab,
        index: usize,
    },
    /// New numbers for a search [`Engine::find`] started in `tab`. Several
    /// arrive per search while the page is counted; `last` marks the final
    /// count.
    FindResult {
        tab: Tab,
        matches: u32,
        /// Which match is selected, from 1; 0 while none is.
        active: u32,
        last: bool,
    },
    /// What [`Engine::downloads`] reports may have changed. Changes close
    /// together arrive as one event.
    DownloadsChanged,
    /// A download started in this window's profile, where Chrome would open
    /// its download bubble.
    DownloadStarted(Window),
    /// What [`Engine::suggestions`] reports for the window changed (ABI
    /// 1.11). Changes close together arrive as one event.
    SuggestionsChanged(Window),
    /// Local history, bookmarks and site search engines for the composer.
    ComposerCatalog {
        window: Window,
        json: String,
    },
    ComposerHistoryCleared(Window),
    /// Input received by Chromium before Ctrl+T handed focus to the UI.
    ComposerInput {
        window: Window,
        text: String,
        key: Key,
    },
    /// Closing `window` would cancel `downloads` running downloads (ABI
    /// 1.10). Chrome waits for [`Engine::confirm_close`].
    CloseWithDownloads {
        window: Window,
        downloads: u32,
    },
    /// The scan [`Engine::scan_imports`] started is done (ABI 1.12).
    ImportSourcesReady,
    /// What [`Engine::import_status`] reports changed (ABI 1.12). Changes
    /// close together arrive as one event.
    ImportProgress,
    /// Chromium's tab-modal dialog took or released the active page.
    NativeModal {
        window: Window,
        active: bool,
    },
    /// The user took control of a leased tab (ABI 1.16).
    BrowserLeasePaused(BrowserLease),
    /// A leased tab lost or released its lease (ABI 1.16).
    BrowserLeaseEnded(BrowserLease),
    /// Chromium is holding an effect until the user resolves it (ABI 1.21).
    BrowserApproval {
        lease: BrowserLease,
        json: String,
    },
    /// The vault sealed a tab after a fill, or unsealed it when the tab left
    /// the filled document (ABI 1.24).
    VaultSeal {
        tab: Tab,
        sealed: bool,
    },
    /// A profile's vault locked (ABI 1.24).
    VaultLocked(Window),
    /// An agent action was dispatched or settled (ABI 1.27).
    BrowserAction(BrowserAction),
    /// The paused tab's net change count was updated (ABI 1.27).
    BrowserUserEdit {
        lease: BrowserLease,
        count: u32,
    },
    /// A kind this build doesn't know, from a newer engine.
    Unknown(i32),
}
#[cfg(test)]
pub(super) unsafe fn event_from_raw(event: *const sys::jaal_event) -> Event {
    // SAFETY: the caller guarantees the ABI and event are valid.
    unsafe { event_from_raw_for_abi(event, sys::JAAL_ENGINE_ABI_MINOR) }
}

// The caller supplies the producer's ABI minor and a valid event for it.
#[expect(clippy::too_many_lines, reason = "one arm per event kind")]
pub(super) unsafe fn event_from_raw_for_abi(
    event: *const sys::jaal_event,
    abi_minor: u32,
) -> Event {
    macro_rules! field {
        ($name:ident) => {
            // SAFETY: base fields are always present. Reads of later fields
            // are guarded below, so we never borrow a full, newer struct.
            unsafe { (&raw const (*event).$name).read() }
        };
    }
    let text = |ptr: *const c_char| -> String {
        if ptr.is_null() {
            String::new()
        } else {
            // SAFETY: non-null strings are NUL-terminated per the header.
            unsafe { CStr::from_ptr(ptr) }
                .to_string_lossy()
                .into_owned()
        }
    };
    // Check the extent of optional fields. The 1.9 audio flags also need
    // the producer's version: they occupy padding in the 1.8 layout.
    let size = field!(struct_size) as usize;
    let has_1_1_fields = size >= std::mem::offset_of!(sys::jaal_event, favicon);
    let has_1_2_fields = size >= std::mem::offset_of!(sys::jaal_event, index);
    let has_1_5_fields = size >= std::mem::offset_of!(sys::jaal_event, find_matches);
    let has_1_6_fields = size >= std::mem::offset_of!(sys::jaal_event, audible);
    // The header pads the 1.9 struct out to its full size, so 1.10's fields
    // start past an older engine's struct and its padding.
    let has_1_9_fields =
        abi_minor >= 9 && size >= std::mem::offset_of!(sys::jaal_event, reserved_1_10);
    let before_lease_epoch = std::mem::offset_of!(sys::jaal_event, lease_epoch);
    let has_1_10_fields = abi_minor >= 10 && size >= before_lease_epoch;
    let has_lease_epoch = abi_minor >= browser_service::ABI_MINOR
        && size >= before_lease_epoch + std::mem::size_of::<u64>();
    let has_favicon_data = abi_minor >= FAVICON_ABI_MINOR
        && size
            >= std::mem::offset_of!(sys::jaal_event, favicon_png_size) + std::mem::size_of::<u32>();
    let has_live_view = abi_minor >= browser_service::LIVE_VIEW_ABI_MINOR
        && size > std::mem::offset_of!(sys::jaal_event, action_ok);
    // Only these two kinds carry an index; the field is 0 on the others.
    let carries_index = matches!(
        field!(kind),
        sys::jaal_event_kind::JAAL_EVENT_TAB_INSERTED | sys::jaal_event_kind::JAAL_EVENT_TAB_MOVED
    );
    let index = (has_1_5_fields && carries_index)
        .then(|| usize::try_from(field!(index)).ok())
        .flatten();
    let state = || TabState {
        window: handle_or_none(field!(window)).map(Window),
        tab: Tab(field!(tab)),
        url: text(field!(url)),
        title: text(field!(title)),
        loading: field!(loading) != 0,
        active: field!(active) != 0,
        can_go_back: has_1_1_fields && field!(can_go_back) != 0,
        can_go_forward: has_1_1_fields && field!(can_go_forward) != 0,
        favicon: (has_1_2_fields && field!(favicon) != 0).then(|| ImageId(field!(favicon))),
        index,
        audible: has_1_9_fields && field!(audible) != 0,
        muted: has_1_9_fields && field!(muted) != 0,
        zoom_percent: if has_1_10_fields && field!(zoom_percent) > 0 {
            field!(zoom_percent) as u32
        } else {
            100
        },
        crash: if has_1_10_fields {
            Crash::from_raw(field!(crash_status))
        } else {
            Crash::None
        },
        opener_lease: (has_lease_epoch
            && abi_minor >= browser_service::OPENER_ABI_MINOR
            && field!(kind) == sys::jaal_event_kind::JAAL_EVENT_TAB_INSERTED
            && field!(lease_epoch) != 0)
            .then(|| field!(lease_epoch)),
    };
    match field!(kind) {
        sys::jaal_event_kind::JAAL_EVENT_STARTED => Event::Started,
        sys::jaal_event_kind::JAAL_EVENT_PREF_CHANGED if abi_minor >= PREF_ABI_MINOR => {
            Event::PrefChanged {
                window: Window(field!(window)),
                name: text(field!(title)),
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_WILL_QUIT => Event::WillQuit,
        sys::jaal_event_kind::JAAL_EVENT_QUIT_CANCELLED => Event::QuitCancelled,
        sys::jaal_event_kind::JAAL_EVENT_WINDOW_CLOSED => {
            Event::WindowClosed(Window(field!(window)))
        }
        sys::jaal_event_kind::JAAL_EVENT_TAB_INSERTED => Event::TabInserted(state()),
        sys::jaal_event_kind::JAAL_EVENT_TAB_REMOVED => Event::TabRemoved {
            tab: Tab(field!(tab)),
            window_closing: has_1_5_fields && field!(window_closing) != 0,
            closed_before_commit: !field!(url).is_null() && text(field!(url)).is_empty(),
        },
        sys::jaal_event_kind::JAAL_EVENT_TAB_STATE => Event::TabState(state()),
        // The fields these two read were added in 1.1; an event from an
        // older engine is too short to hold them.
        sys::jaal_event_kind::JAAL_EVENT_KEY if has_1_1_fields => Event::Key {
            window: handle_or_none(field!(window)).map(Window),
            key: Key::from_raw(field!(key_code), field!(modifiers)),
            reserved: field!(key_reserved) != 0,
        },
        sys::jaal_event_kind::JAAL_EVENT_EXTENSIONS_CHANGED => Event::ExtensionsChanged,
        sys::jaal_event_kind::JAAL_EVENT_DOWNLOADS_CHANGED => Event::DownloadsChanged,
        sys::jaal_event_kind::JAAL_EVENT_DOWNLOAD_STARTED => {
            Event::DownloadStarted(Window(field!(window)))
        }
        sys::jaal_event_kind::JAAL_EVENT_CLOSE_WITH_DOWNLOADS if has_1_10_fields => {
            Event::CloseWithDownloads {
                window: Window(field!(window)),
                downloads: field!(download_count).max(0) as u32,
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_IMPORT_SOURCES => Event::ImportSourcesReady,
        sys::jaal_event_kind::JAAL_EVENT_IMPORT_PROGRESS => Event::ImportProgress,
        sys::jaal_event_kind::JAAL_EVENT_NATIVE_MODAL if abi_minor >= OVERLAY_ABI_MINOR => {
            Event::NativeModal {
                window: Window(field!(window)),
                active: field!(active) != 0,
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_PAGE_FAVICON if has_favicon_data => {
            let data = field!(favicon_png);
            let len = field!(favicon_png_size) as usize;
            let png = if data.is_null() || len == 0 {
                Vec::new()
            } else {
                // SAFETY: the engine lends these bytes for the event callback.
                unsafe { std::slice::from_raw_parts(data, len) }.to_vec()
            };
            Event::PageFavicon {
                window: Window(field!(window)),
                url: text(field!(url)),
                png,
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_BROWSER_LEASE_PAUSED if has_lease_epoch => {
            Event::BrowserLeasePaused(BrowserLease {
                tab: Tab(field!(tab)),
                epoch: field!(lease_epoch),
            })
        }
        sys::jaal_event_kind::JAAL_EVENT_BROWSER_LEASE_ENDED if has_lease_epoch => {
            Event::BrowserLeaseEnded(BrowserLease {
                tab: Tab(field!(tab)),
                epoch: field!(lease_epoch),
            })
        }
        sys::jaal_event_kind::JAAL_EVENT_BROWSER_APPROVAL
            if has_lease_epoch && abi_minor >= browser_service::GUARDED_ABI_MINOR =>
        {
            Event::BrowserApproval {
                lease: BrowserLease {
                    tab: Tab(field!(tab)),
                    epoch: field!(lease_epoch),
                },
                json: text(field!(url)),
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_VAULT_SEAL if abi_minor >= vault::ABI_MINOR => {
            Event::VaultSeal {
                tab: Tab(field!(tab)),
                sealed: field!(active) != 0,
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_VAULT_LOCKED if abi_minor >= vault::ABI_MINOR => {
            Event::VaultLocked(Window(field!(window)))
        }
        sys::jaal_event_kind::JAAL_EVENT_BROWSER_ACTION if has_live_view => {
            use sys::jaal_browser_action_kind as Kind;
            use sys::jaal_browser_action_phase as Phase;
            let kind = match field!(action_kind) {
                Kind::JAAL_BROWSER_ACTION_CLICK => BrowserActionKind::Click,
                Kind::JAAL_BROWSER_ACTION_FILL => BrowserActionKind::Fill,
                Kind::JAAL_BROWSER_ACTION_SELECT => BrowserActionKind::Select,
                Kind::JAAL_BROWSER_ACTION_PRESS => BrowserActionKind::Press,
                Kind::JAAL_BROWSER_ACTION_SCROLL => BrowserActionKind::Scroll,
                Kind::JAAL_BROWSER_ACTION_NAVIGATE => BrowserActionKind::Navigate,
                other => BrowserActionKind::Unknown(other.0),
            };
            let phase = match field!(action_phase) {
                Phase::JAAL_BROWSER_ACTION_DISPATCHED => BrowserActionPhase::Dispatched,
                Phase::JAAL_BROWSER_ACTION_SETTLED => BrowserActionPhase::Settled,
                other => BrowserActionPhase::Unknown(other.0),
            };
            let rect = field!(action_rect);
            Event::BrowserAction(BrowserAction {
                lease: BrowserLease {
                    tab: Tab(field!(tab)),
                    epoch: field!(lease_epoch),
                },
                kind,
                phase,
                rect: Rect {
                    x: rect.x,
                    y: rect.y,
                    width: rect.width,
                    height: rect.height,
                },
                ok: field!(action_ok) != 0,
            })
        }
        sys::jaal_event_kind::JAAL_EVENT_BROWSER_USER_EDIT if has_live_view => {
            Event::BrowserUserEdit {
                lease: BrowserLease {
                    tab: Tab(field!(tab)),
                    epoch: field!(lease_epoch),
                },
                count: field!(edit_count),
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_SUGGESTIONS => {
            Event::SuggestionsChanged(Window(field!(window)))
        }
        sys::jaal_event_kind::JAAL_EVENT_COMPOSER_CATALOG if abi_minor >= 19 => {
            Event::ComposerCatalog {
                window: Window(field!(window)),
                json: text(field!(url)),
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_COMPOSER_HISTORY_CLEARED if abi_minor >= 19 => {
            Event::ComposerHistoryCleared(Window(field!(window)))
        }
        sys::jaal_event_kind::JAAL_EVENT_COMPOSER_INPUT if abi_minor >= 19 && has_1_1_fields => {
            Event::ComposerInput {
                window: Window(field!(window)),
                text: text(field!(url)),
                key: Key::from_raw(field!(key_code), field!(modifiers)),
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_TAB_MOVED if index.is_some() => Event::TabMoved {
            tab: Tab(field!(tab)),
            index: index.unwrap_or_default(),
        },
        sys::jaal_event_kind::JAAL_EVENT_FIND_RESULT if has_1_6_fields => Event::FindResult {
            tab: Tab(field!(tab)),
            matches: field!(find_matches).max(0) as u32,
            active: field!(find_active).max(0) as u32,
            last: field!(find_final) != 0,
        },
        sys::jaal_event_kind::JAAL_EVENT_SESSION_RESTORED => {
            Event::SessionRestored(Window(field!(window)))
        }
        sys::jaal_event_kind::JAAL_EVENT_WINDOW_STATE if has_1_1_fields => {
            Event::WindowState(WindowInfo {
                window: Window(field!(window)),
                state: WindowState::from_raw(field!(window_state)),
                active: field!(window_active) != 0,
                client_width: field!(client_width),
                client_height: field!(client_height),
                scale: field!(scale),
            })
        }
        other => Event::Unknown(other.0),
    }
}
