//! What a profile keeps about sites: autoplay exceptions and history.

#[cfg(feature = "mock")]
use super::{Backend, mock};
use super::{CString, Engine, Error, Window, check, sys};

const AUTOPLAY_ABI_MINOR: u32 = 20;
const HISTORY_ABI_MINOR: u32 = 26;

impl Engine {
    fn autoplay_api(&self) -> Result<&'static sys::jaal_engine_api, Error> {
        let api = self.api()?;
        if api.abi_minor < AUTOPLAY_ABI_MINOR {
            return Err(Error::Unsupported);
        }
        Ok(api)
    }

    /// Reads the explicit autoplay exception for an HTTP(S) origin (ABI 1.20).
    pub fn site_autoplay(&self, window: Window, url: &str) -> Result<bool, Error> {
        let get = self
            .autoplay_api()?
            .get_site_autoplay
            .ok_or(Error::Unsupported)?;
        let url = CString::new(url).map_err(|_| Error::Invalid)?;
        let mut allowed = 0;
        // SAFETY: url and allowed are valid for the duration of the call.
        check(unsafe { get(window.0, url.as_ptr(), &mut allowed) })?;
        Ok(allowed != 0)
    }

    /// Sets or removes the autoplay exception for an HTTP(S) origin (ABI 1.20).
    pub fn set_site_autoplay(&self, window: Window, url: &str, allowed: bool) -> Result<(), Error> {
        let set = self
            .autoplay_api()?
            .set_site_autoplay
            .ok_or(Error::Unsupported)?;
        let url = CString::new(url).map_err(|_| Error::Invalid)?;
        // SAFETY: url is NUL-terminated and borrowed for the call.
        check(unsafe { set(window.0, url.as_ptr(), allowed.into()) })
    }

    /// Deletes every visit to `url` from the window profile's history (ABI
    /// 1.25). A fresh composer catalog follows.
    pub fn delete_history_url(&self, window: Window, url: &str) -> Result<(), Error> {
        mock_call!(self, delete_history_url(window, url));
        let api = self.api()?;
        if api.abi_minor < HISTORY_ABI_MINOR {
            return Err(Error::Unsupported);
        }
        let delete = api.history_delete_url.ok_or(Error::Unsupported)?;
        let url = CString::new(url).map_err(|_| Error::Invalid)?;
        // SAFETY: url is NUL-terminated and borrowed for the call.
        check(unsafe { delete(window.0, url.as_ptr()) })
    }
}
