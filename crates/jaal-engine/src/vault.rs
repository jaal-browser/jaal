//! The vault's calls (ABI 1.24). The engine fills secrets into the page
//! itself, so nothing here carries a password, a one-time code, a passkey
//! or a cookie.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{BrowserLease, CString, Engine, Error, Tab, Window, browser_service, check};

pub(crate) const ABI_MINOR: u32 = 24;

/// A saved login an agent may ask for on one site.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct VaultAccount {
    pub id: String,
    pub username: String,
    pub label: String,
    #[serde(default)]
    pub source: String,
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
}

/// A saved login as Settings lists it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct VaultLogin {
    pub id: String,
    pub origin: String,
    pub username: String,
    pub label: String,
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
        let reply = move |result: Result<Value, Error>| {
            reply(result.and_then(|value| {
                value["status"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or(Error::Internal)
            }))
        };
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
