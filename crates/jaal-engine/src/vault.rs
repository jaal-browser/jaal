//! The vault's calls (ABI 1.24). The engine fills saved secrets into the
//! page itself, so none of those crosses here. The one value that does is the
//! app's own, through [`Engine::vault_fill_value`], and no reply, error or
//! event carries it back.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{BrowserLease, CString, Engine, Error, Tab, Window, browser_service, check};

pub(crate) const ABI_MINOR: u32 = 24;

/// ABI 1.30's `vault_fill_value`, which the checked-in header predates. Once
/// the header has it, read `api.vault_fill_value` and drop this.
type FillValue = Option<
    unsafe extern "C" fn(
        crate::sys::jaal_handle,
        u64,
        *const std::ffi::c_char,
        *const std::ffi::c_char,
        crate::sys::jaal_browser_reply,
        *mut std::ffi::c_void,
    ) -> crate::sys::jaal_status,
>;
pub(crate) const FILL_VALUE_ABI_MINOR: u32 = 30;
pub(crate) const FILL_VALUE_OFFSET: usize = 688;

/// A saved login an agent may ask for on one site.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct VaultAccount {
    pub id: String,
    pub username: String,
    pub label: String,
    #[serde(default)]
    pub source: String,
    /// When the saved password last changed, in seconds since the Unix epoch.
    /// No engine reports it yet, so an agent's access outlives a password
    /// change until one does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_changed: Option<i64>,
}

/// The sign-in field's box in page DIPs, where the account picker opens.
#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize, Serialize)]
pub struct FieldBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// What [`Engine::vault_list_accounts`] finds on a leased tab.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct VaultAccounts {
    pub origin: String,
    pub form: bool,
    #[serde(default)]
    pub field: Option<FieldBox>,
    #[serde(default)]
    pub accounts: Vec<VaultAccount>,
    /// Whether the engine can call 1Password's agent API for this tab. No
    /// engine reports it yet.
    #[serde(default)]
    pub onepassword: bool,
}

/// A saved login as Settings lists it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct VaultLogin {
    pub id: String,
    pub origin: String,
    pub username: String,
    pub label: String,
}

fn status_word(
    reply: impl FnOnce(Result<String, Error>) + 'static,
) -> impl FnOnce(Result<Value, Error>) + 'static {
    move |result| {
        reply(result.and_then(|value| {
            let status = value["status"].as_str().map(str::to_owned);
            status.ok_or(Error::Internal)
        }))
    }
}

impl Engine {
    fn vault_api(&self) -> Result<&'static crate::sys::jaal_engine_api, Error> {
        let api = self.api()?;
        if api.abi_minor < ABI_MINOR {
            return Err(Error::Unsupported);
        }
        Ok(api)
    }

    /// The logins that may fill the leased tab: its origin or an affiliated
    /// one, never a lookalike.
    pub fn vault_list_accounts(&self, lease: BrowserLease) -> Result<VaultAccounts, Error> {
        mock_call!(self, vault_list_accounts(lease.tab));
        let list = self
            .vault_api()?
            .vault_list_accounts
            .ok_or(Error::Unsupported)?;
        super::read_json(|json, size, out| {
            // SAFETY: `read_json` passes a buffer of `size` bytes or null.
            unsafe { list(lease.tab.raw(), lease.epoch, json, size, out) }
        })
    }

    /// Every saved login in the window's profile, for Settings.
    pub fn vault_list_logins(&self, window: Window) -> Result<Vec<VaultLogin>, Error> {
        mock_call!(self, vault_list_logins(window));
        let list = self
            .vault_api()?
            .vault_list_logins
            .ok_or(Error::Unsupported)?;
        super::read_json(|json, size, out| {
            // SAFETY: `read_json` passes a buffer of `size` bytes or null.
            unsafe { list(window.0, json, size, out) }
        })
    }

    /// Fills one login into the leased tab and submits it when `submit`.
    /// The reply is the engine's status word, such as `signed_in`.
    pub fn vault_fill(
        &self,
        lease: BrowserLease,
        account: &str,
        submit: bool,
        reply: impl FnOnce(Result<String, Error>) + 'static,
    ) -> Result<(), Error> {
        let reply = status_word(reply);
        #[cfg(feature = "mock")]
        if let super::Backend::Mock(id) = self.backend {
            let status =
                super::mock::with_state(id, |state| state.vault_fill(lease.tab, account, submit));
            reply(status.map(|status| serde_json::json!({ "status": status })));
            return Ok(());
        }
        let fill = self.vault_api()?.vault_fill.ok_or(Error::Unsupported)?;
        let account = CString::new(account).map_err(|_| Error::Invalid)?;
        browser_service::send(reply, |user_data| {
            // SAFETY: `account` lives through the call; `send` keeps the reply.
            unsafe {
                fill(
                    lease.tab.raw(),
                    lease.epoch,
                    account.as_ptr(),
                    u8::from(submit),
                    Some(browser_service::on_reply),
                    user_data,
                )
            }
        })
    }

    /// The call itself, or None from an engine older than ABI 1.30.
    fn fill_value_call(&self) -> Result<FillValue, Error> {
        let api = self.vault_api()?;
        let end = FILL_VALUE_OFFSET + size_of::<FillValue>();
        if api.abi_minor < FILL_VALUE_ABI_MINOR || (api.struct_size as usize) < end {
            return Ok(None);
        }
        let table = std::ptr::from_ref(api).cast::<u8>();
        // SAFETY: the engine's own table says it holds this field. A shorter
        // table, the only kind `from_get_api` copies, stopped above.
        Ok(unsafe { table.add(FILL_VALUE_OFFSET).cast::<FillValue>().read() })
    }

    /// Fills `value` into the text field `reference`, password fields
    /// included, without submitting, and seals the tab. The reply is the
    /// engine's status word, such as `filled` or `stale_ref`.
    pub fn vault_fill_value(
        &self,
        lease: BrowserLease,
        reference: &str,
        value: &str,
        reply: impl FnOnce(Result<String, Error>) + 'static,
    ) -> Result<(), Error> {
        #[cfg(feature = "mock")]
        if let super::Backend::Mock(id) = self.backend {
            let status = super::mock::with_state(id, |state| state.vault_fill_value(lease.tab));
            reply(status.map(str::to_owned));
            return Ok(());
        }
        let fill = self.fill_value_call()?.ok_or(Error::Unsupported)?;
        let reference = CString::new(reference).map_err(|_| Error::Invalid)?;
        // The error CString::new returns would keep the value.
        if value.contains('\0') {
            return Err(Error::Invalid);
        }
        let value = CString::new(value).map_err(|_| Error::Invalid)?;
        let sent = browser_service::send(status_word(reply), |user_data| {
            // SAFETY: both strings live through the call; `send` keeps the reply.
            unsafe {
                fill(
                    lease.tab.raw(),
                    lease.epoch,
                    reference.as_ptr(),
                    value.as_ptr(),
                    Some(browser_service::on_reply),
                    user_data,
                )
            }
        });
        let mut bytes = value.into_bytes();
        bytes.fill(0);
        // Keeps the write above from being dropped as dead.
        std::hint::black_box(&bytes[..]);
        sent
    }

    /// Empties the fields the vault filled, after a failed sign-in.
    pub fn vault_clear(&self, lease: BrowserLease) -> Result<(), Error> {
        mock_call!(self, vault_clear(lease.tab));
        let clear = self.vault_api()?.vault_clear.ok_or(Error::Unsupported)?;
        // SAFETY: the engine checks the tab and epoch on the UI thread.
        check(unsafe { clear(lease.tab.raw(), lease.epoch) })
    }

    /// Whether the tab is sealed after a fill.
    pub fn vault_sealed(&self, tab: Tab) -> Result<bool, Error> {
        mock_call!(self, vault_sealed(tab));
        let state = self
            .vault_api()?
            .vault_seal_state
            .ok_or(Error::Unsupported)?;
        let mut sealed = 0u8;
        // SAFETY: `sealed` is writable for this call.
        check(unsafe { state(tab.raw(), &mut sealed) })?;
        Ok(sealed != 0)
    }

    /// Asks the system to confirm the user (Windows Hello).
    pub fn vault_authenticate(
        &self,
        window: Window,
        reason: &str,
        reply: impl FnOnce(Result<bool, Error>) + 'static,
    ) -> Result<(), Error> {
        let reply = move |result: Result<Value, Error>| {
            reply(result.map(|value| value["ok"].as_bool() == Some(true)))
        };
        #[cfg(feature = "mock")]
        if let super::Backend::Mock(id) = self.backend {
            let ok = super::mock::with_state(id, |state| state.vault_authenticate(window));
            reply(ok.map(|ok| serde_json::json!({ "ok": ok })));
            return Ok(());
        }
        let authenticate = self
            .vault_api()?
            .vault_authenticate
            .ok_or(Error::Unsupported)?;
        let reason = CString::new(reason).map_err(|_| Error::Invalid)?;
        browser_service::send(reply, |user_data| {
            // SAFETY: `reason` lives through the call; `send` keeps the reply.
            unsafe {
                authenticate(
                    window.0,
                    reason.as_ptr(),
                    Some(browser_service::on_reply),
                    user_data,
                )
            }
        })
    }

    /// Locks the profile's vault until the user confirms again.
    pub fn vault_lock(&self, window: Window) -> Result<(), Error> {
        mock_call!(self, vault_lock(window));
        let lock = self.vault_api()?.vault_lock.ok_or(Error::Unsupported)?;
        // SAFETY: the engine checks the window on the UI thread.
        check(unsafe { lock(window.0) })
    }
}
