use super::{CStr, CString, Engine, Error, Rect, Tab, Window, c_char, c_void, check, sys};
use serde_json::Value;

pub(crate) const ABI_MINOR: u32 = 16;
pub(crate) const GUARDED_ABI_MINOR: u32 = 21;
pub(crate) const LIVE_VIEW_ABI_MINOR: u32 = 27;
pub(crate) const OPENER_ABI_MINOR: u32 = 30;
const UPLOAD_ABI_MINOR: u32 = 31;

/// Colors are ARGB. The engine copies the UTF-8 label before returning.
#[derive(Debug, Clone, Copy)]
pub struct AgentOverlay<'a> {
    pub accent: u32,
    pub on_accent: u32,
    pub wait: u32,
    pub wait_fill: u32,
    pub label: &'a str,
    pub dark: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserActionKind {
    Click,
    Fill,
    Select,
    Press,
    Scroll,
    Navigate,
    Unknown(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserActionPhase {
    Dispatched,
    Settled,
    Unknown(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrowserAction {
    pub lease: BrowserLease,
    pub kind: BrowserActionKind,
    pub phase: BrowserActionPhase,
    /// Page viewport coordinates in DIPs.
    pub rect: Rect,
    pub ok: bool,
}

/// A tab and the epoch authorizing browser service calls on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrowserLease {
    pub tab: Tab,
    pub epoch: u64,
}

/// What became of the files given to a held upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadOutcome {
    Supplied,
    /// One isn't there or is a folder. The upload is still held.
    MissingFile,
}

type Reply = Box<dyn FnOnce(Result<Value, Error>)>;

impl Engine {
    fn browser_api(&self) -> Result<&'static sys::jaal_engine_api, Error> {
        let api = self.api()?;
        if api.abi_minor < ABI_MINOR {
            return Err(Error::Unsupported);
        }
        Ok(api)
    }

    /// Grant the browser service the tab's current HTTP(S) origin.
    pub fn browser_lease_start(&self, tab: Tab) -> Result<BrowserLease, Error> {
        let start = self
            .browser_api()?
            .browser_lease_start
            .ok_or(Error::Unsupported)?;
        let mut epoch = 0;
        // SAFETY: `epoch` is writable for this UI-thread call.
        check(unsafe { start(tab.raw(), &mut epoch) })?;
        Ok(BrowserLease { tab, epoch })
    }

    /// Lease a tab with browser-owned request approvals.
    pub fn browser_lease_start_guarded(&self, tab: Tab) -> Result<BrowserLease, Error> {
        let api = self.browser_api()?;
        if api.abi_minor < GUARDED_ABI_MINOR {
            return Err(Error::Unsupported);
        }
        let start = api.browser_lease_start_guarded.ok_or(Error::Unsupported)?;
        let mut epoch = 0;
        // SAFETY: the engine receives writable epoch storage and checks the tab.
        check(unsafe { start(tab.raw(), &mut epoch) })?;
        Ok(BrowserLease { tab, epoch })
    }

    /// Open a background tab with approval interception armed before its first page loads.
    pub fn browser_open_leased(&self, window: Window, url: &str) -> Result<BrowserLease, Error> {
        let api = self.browser_api()?;
        if api.abi_minor < GUARDED_ABI_MINOR {
            return Err(Error::Unsupported);
        }
        let open = api.browser_open_leased.ok_or(Error::Unsupported)?;
        let mut tab = sys::jaal_handle::default();
        let mut epoch = 0;
        let url = CString::new(url).map_err(|_| Error::Invalid)?;
        // SAFETY: the URL and output pointers are valid until this call returns.
        check(unsafe { open(window.0, url.as_ptr(), &mut tab, &mut epoch) })?;
        Ok(BrowserLease {
            tab: Tab::from_raw(tab),
            epoch,
        })
    }

    /// Resolve a held request using its browser-issued ID.
    pub fn browser_approval_resolve(
        &self,
        lease: BrowserLease,
        request_id: &str,
        approve: bool,
    ) -> Result<(), Error> {
        let api = self.browser_api()?;
        if api.abi_minor < GUARDED_ABI_MINOR {
            return Err(Error::Unsupported);
        }
        let resolve = api.browser_approval_resolve.ok_or(Error::Unsupported)?;
        let request_id = CString::new(request_id).map_err(|_| Error::Invalid)?;
        // SAFETY: the request ID is borrowed only for this UI-thread call.
        check(unsafe {
            resolve(
                lease.tab.raw(),
                lease.epoch,
                request_id.as_ptr(),
                u8::from(approve),
            )
        })
    }

    /// Give a held upload the files the user chose for it, as absolute paths.
    /// An agent must never name one. Cancel an upload instead with
    /// [`Engine::browser_approval_resolve`] and `false`.
    pub fn browser_upload_supply(
        &self,
        lease: BrowserLease,
        request_id: &str,
        files: &[String],
        reply: impl FnOnce(Result<UploadOutcome, Error>) + 'static,
    ) -> Result<(), Error> {
        let api = self.browser_api()?;
        if api.abi_minor < UPLOAD_ABI_MINOR {
            return Err(Error::Unsupported);
        }
        let supply = api.browser_upload_supply.ok_or(Error::Unsupported)?;
        let request_id = CString::new(request_id).map_err(|_| Error::Invalid)?;
        let files = CString::new(Value::from(files).to_string()).map_err(|_| Error::Invalid)?;
        send(
            move |result| {
                reply(result.and_then(|value| match value["status"].as_str() {
                    Some("supplied") => Ok(UploadOutcome::Supplied),
                    Some("missing_file") => Ok(UploadOutcome::MissingFile),
                    _ => Err(Error::Internal),
                }));
            },
            |user_data| {
                // SAFETY: both strings live through the call, and `send` keeps
                // the reply until the engine answers.
                unsafe {
                    supply(
                        lease.tab.raw(),
                        lease.epoch,
                        request_id.as_ptr(),
                        files.as_ptr(),
                        Some(on_reply),
                        user_data,
                    )
                }
            },
        )
    }

    /// Release an active or paused lease.
    pub fn browser_lease_end(&self, lease: BrowserLease) -> Result<(), Error> {
        let end = self
            .browser_api()?
            .browser_lease_end
            .ok_or(Error::Unsupported)?;
        // SAFETY: the engine checks the tab and epoch on the UI thread.
        check(unsafe { end(lease.tab.raw(), lease.epoch) })
    }

    /// Yield input to the user while leaving held approvals available.
    pub fn browser_lease_pause(&self, lease: BrowserLease) -> Result<(), Error> {
        let api = self.browser_api()?;
        if api.abi_minor < GUARDED_ABI_MINOR {
            return Err(Error::Unsupported);
        }
        let pause = api.browser_lease_pause.ok_or(Error::Unsupported)?;
        // SAFETY: the engine checks the tab and epoch on the UI thread.
        check(unsafe { pause(lease.tab.raw(), lease.epoch) })
    }
    fn live_view_api(&self) -> Result<&'static sys::jaal_engine_api, Error> {
        let api = self.browser_api()?;
        if api.abi_minor < LIVE_VIEW_ABI_MINOR {
            return Err(Error::Unsupported);
        }
        Ok(api)
    }

    /// Style the engine's click-through overlay. Passing None hides it.
    pub fn browser_lease_set_overlay(
        &self,
        lease: BrowserLease,
        overlay: Option<AgentOverlay<'_>>,
    ) -> Result<(), Error> {
        let set = self
            .live_view_api()?
            .browser_lease_set_overlay
            .ok_or(Error::Unsupported)?;
        let label = overlay
            .map(|style| {
                if style.label.len() > 24 {
                    return Err(Error::Invalid);
                }
                CString::new(style.label).map_err(|_| Error::Invalid)
            })
            .transpose()?;
        let raw = overlay
            .zip(label.as_ref())
            .map(|(style, label)| sys::jaal_agent_overlay {
                struct_size: std::mem::size_of::<sys::jaal_agent_overlay>() as u32,
                accent: style.accent,
                on_accent: style.on_accent,
                wait: style.wait,
                wait_fill: style.wait_fill,
                label: label.as_ptr(),
                dark: u8::from(style.dark),
            });
        let raw = raw.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
        // SAFETY: the optional style and its label live through the UI-thread call.
        check(unsafe { set(lease.tab.raw(), lease.epoch, raw) })
    }

    /// Read the field, navigation and submit changes during the pause.
    pub fn browser_lease_changes(
        &self,
        lease: BrowserLease,
        reply: impl FnOnce(Result<Value, Error>) + 'static,
    ) -> Result<(), Error> {
        let changes = self
            .live_view_api()?
            .browser_lease_changes
            .ok_or(Error::Unsupported)?;
        send(reply, |user_data| {
            // SAFETY: send retains the callback context until the engine replies.
            unsafe { changes(lease.tab.raw(), lease.epoch, Some(on_reply), user_data) }
        })
    }

    /// Give back a paused tab. The previous lease is stale after success.
    pub fn browser_lease_resume(&self, lease: BrowserLease) -> Result<BrowserLease, Error> {
        let resume = self
            .live_view_api()?
            .browser_lease_resume
            .ok_or(Error::Unsupported)?;
        let mut epoch = 0;
        // SAFETY: epoch is writable and borrowed only for the UI-thread call.
        check(unsafe { resume(lease.tab.raw(), lease.epoch, &mut epoch) })?;
        Ok(BrowserLease {
            tab: lease.tab,
            epoch,
        })
    }

    /// Read the primary document's accessibility tree. The engine calls
    /// `reply` on its UI loop after accepting the request.
    pub fn browser_snapshot(
        &self,
        lease: BrowserLease,
        reply: impl FnOnce(Result<Value, Error>) + 'static,
    ) -> Result<(), Error> {
        let snapshot = self
            .browser_api()?
            .browser_snapshot
            .ok_or(Error::Unsupported)?;
        send(reply, |user_data| {
            // SAFETY: `send` keeps the callback context until the engine replies.
            unsafe { snapshot(lease.tab.raw(), lease.epoch, Some(on_reply), user_data) }
        })
    }

    /// Capture the leased tab viewport as a base64-encoded PNG.
    pub fn browser_screenshot(
        &self,
        lease: BrowserLease,
        reply: impl FnOnce(Result<String, Error>) + 'static,
    ) -> Result<(), Error> {
        let api = self.browser_api()?;
        if api.abi_minor < GUARDED_ABI_MINOR {
            return Err(Error::Unsupported);
        }
        let screenshot = api.browser_screenshot.ok_or(Error::Unsupported)?;
        send(
            move |result| {
                reply(result.and_then(|mut value| match value["png"].take() {
                    Value::String(png) => Ok(png),
                    _ => Err(Error::Internal),
                }));
            },
            |user_data| {
                // SAFETY: `send` retains the context until the engine replies.
                unsafe { screenshot(lease.tab.raw(), lease.epoch, Some(on_reply), user_data) }
            },
        )
    }

    /// Run a JSON batch of actions. The reply contains a diff per completed
    /// action and a `stopped` reason if the browser stopped the batch.
    pub fn browser_act(
        &self,
        lease: BrowserLease,
        request: &Value,
        reply: impl FnOnce(Result<Value, Error>) + 'static,
    ) -> Result<(), Error> {
        let act = self.browser_api()?.browser_act.ok_or(Error::Unsupported)?;
        let request = CString::new(request.to_string()).map_err(|_| Error::Invalid)?;
        send(reply, |user_data| {
            // SAFETY: `request` lives through the call. `send` keeps the reply alive.
            unsafe {
                act(
                    lease.tab.raw(),
                    lease.epoch,
                    request.as_ptr(),
                    Some(on_reply),
                    user_data,
                )
            }
        })
    }
}

pub(crate) fn send(
    reply: impl FnOnce(Result<Value, Error>) + 'static,
    call: impl FnOnce(*mut c_void) -> sys::jaal_status,
) -> Result<(), Error> {
    let reply: Reply = Box::new(reply);
    let user_data = Box::into_raw(Box::new(reply));
    let accepted = check(call(user_data.cast()));
    if accepted.is_err() {
        // SAFETY: a request refused inline never calls the reply.
        unsafe { drop(Box::from_raw(user_data)) };
    }
    accepted
}

pub(crate) unsafe extern "C" fn on_reply(
    user_data: *mut c_void,
    status: sys::jaal_status,
    json: *const c_char,
) {
    // SAFETY: the engine returns the original context exactly once.
    let reply = unsafe { Box::from_raw(user_data.cast::<Reply>()) };
    let result = check(status).and_then(|()| {
        if json.is_null() {
            return Err(Error::Internal);
        }
        // SAFETY: the engine lends a NUL-terminated JSON string for this call.
        let bytes = unsafe { CStr::from_ptr(json) }.to_bytes();
        serde_json::from_slice(bytes).map_err(|_| Error::Internal)
    });
    reply(result);
}
