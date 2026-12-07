use super::{CStr, CString, Engine, Error, Tab, c_char, c_void, check, sys};
use serde_json::Value;

pub(crate) const ABI_MINOR: u32 = 16;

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

    /// Release an active or paused lease.
    pub fn browser_lease_end(&self, lease: BrowserLease) -> Result<(), Error> {
        let end = self
            .browser_api()?
            .browser_lease_end
            .ok_or(Error::Unsupported)?;
        // SAFETY: the engine checks the tab and epoch on the UI thread.
        check(unsafe { end(lease.tab.raw(), lease.epoch) })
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

fn send(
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

unsafe extern "C" fn on_reply(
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
