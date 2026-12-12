//! 1Password as a source of logins for agents, beside jaal's own vault.
//!
//! 1Password's extension has an API for agents behind its own flags. Until
//! 1Password turns it on for jaal and an engine can call it, this source
//! answers `unavailable`. jaal never works around that: it doesn't type the
//! account password, drive the unlock screen or read 1Password's database.

use jaal_engine::VaultAccounts;

/// Whether 1Password can offer a login for a tab.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OnePassword {
    Unavailable,
    /// The engine can reach the API. The user finishes the sign-in, because
    /// 1Password asks for approval in its own app.
    Available,
}

impl OnePassword {
    /// What the engine reported with the tab's logins.
    pub fn of(found: &VaultAccounts) -> Self {
        if found.onepassword {
            Self::Available
        } else {
            Self::Unavailable
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unavailable => "unavailable",
            Self::Available => "available",
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn it_is_unavailable_until_the_engine_says_otherwise() {
        let found = |value| serde_json::from_value::<VaultAccounts>(value).unwrap();
        let today = found(json!({"origin": "https://github.com", "form": true}));
        assert_eq!(OnePassword::of(&today).as_str(), "unavailable");
        let later = found(json!({
            "origin": "https://github.com", "form": true, "onepassword": true,
        }));
        assert_eq!(OnePassword::of(&later), OnePassword::Available);
    }
}
