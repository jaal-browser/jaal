use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What `sign_in` tells the agent. Nothing else about the sign-in reaches it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    /// Filled, submitted, and the sign-in form went away.
    SignedIn,
    /// Filled, and the page gave no sign either way, as after a username step.
    Filled,
    /// The site asks for a one-time code the vault has no seed for.
    NeedsCode,
    /// The user has to act: a passkey, an emailed code, a CAPTCHA, a failed
    /// sign-in, or an approval that timed out.
    NeedsUser,
    /// The user or the login's policy said no.
    Denied,
    NoAccount,
    NoSigninForm,
    /// The tab's site doesn't match the login, or changed under the request.
    WrongSite,
    /// The vault is locked until the user confirms it's them.
    Locked,
}

impl Status {
    pub const ALL: [Self; 9] = [
        Self::SignedIn,
        Self::Filled,
        Self::NeedsCode,
        Self::NeedsUser,
        Self::Denied,
        Self::NoAccount,
        Self::NoSigninForm,
        Self::WrongSite,
        Self::Locked,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::SignedIn => "signed_in",
            Self::Filled => "filled",
            Self::NeedsCode => "needs_code",
            Self::NeedsUser => "needs_user",
            Self::Denied => "denied",
            Self::NoAccount => "no_account",
            Self::NoSigninForm => "no_signin_form",
            Self::WrongSite => "wrong_site",
            Self::Locked => "locked",
        }
    }

    /// The engine's word for a fill's outcome. A word this build doesn't
    /// know hands the tab to the user rather than guessing it worked.
    pub fn from_engine(word: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|status| status.as_str() == word)
            .unwrap_or(Self::NeedsUser)
    }

    /// One fixed sentence for the agent where the status needs one. None of
    /// them invite a workaround.
    pub fn note(self) -> Option<&'static str> {
        Some(match self {
            Self::SignedIn | Self::Filled => return None,
            Self::NeedsCode | Self::NeedsUser => {
                "The user has to finish signing in. Call request_takeover and wait."
            }
            Self::Denied => "The user did not allow this sign-in. Do not try another route.",
            Self::NoAccount => "There is no saved login for this site. Ask the user.",
            Self::NoSigninForm => "This page has no sign-in form. Open the site's sign-in page.",
            Self::WrongSite => {
                "The page is not the site this login belongs to. Do not try another route."
            }
            Self::Locked => "The vault is locked. Ask the user to unlock it.",
        })
    }
}

/// The whole `sign_in` result. The account, when there is one, is only its
/// username and label, which the agent already got from `list_accounts`.
pub(crate) fn result(status: Status, account: Option<(&str, &str)>) -> Value {
    let mut value = json!({ "status": status.as_str() });
    if let Some((username, label)) = account {
        value["account"] = json!({ "username": username, "label": label });
    }
    if let Some(note) = status.note() {
        value["note"] = json!(note);
    }
    value
}
