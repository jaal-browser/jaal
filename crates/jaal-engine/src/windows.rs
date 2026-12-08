use std::ffi::c_void;

use super::{Engine, Error, Window, check};

impl Engine {
    /// The browser window's HWND. Use it on the engine's UI thread.
    pub fn native_handle(&self, window: Window) -> Result<*mut c_void, Error> {
        let get = self.api()?.window_native_handle.ok_or(Error::Unsupported)?;
        let mut out = std::ptr::null_mut();
        // SAFETY: out is a valid pointer for the call.
        check(unsafe { get(window.0, &mut out) })?;
        Ok(out)
    }
}
