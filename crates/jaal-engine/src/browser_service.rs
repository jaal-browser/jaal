use super::{CStr, CString, Engine, Error, Tab, Window, c_char, c_void, check, sys};
use serde_json::Value;

pub(crate) const ABI_MINOR: u32 = 16;
pub(crate) const GUARDED_ABI_MINOR: u32 = 21;

/// A tab and the epoch authorizing browser service calls on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrowserLease {
    pub tab: Tab,
    pub epoch: u64,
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
