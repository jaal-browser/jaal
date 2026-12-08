use std::fmt;

use crate::sys;

/// Why a call failed. The engine never reports an unfinished feature as an
/// empty success; it answers [`Error::Unsupported`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    /// The window or tab is gone.
    Gone,
    Cancelled,
    Unsupported,
    /// This operation requires Chromium.
    NotInMock,
    Denied,
    Internal,
    /// A status this build doesn't know, from a newer engine.
    Unknown(i32),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInMock => f.write_str("not available in the mock engine"),
            _ => fmt::Debug::fmt(self, f),
        }
    }
}

impl std::error::Error for Error {}

pub(crate) fn check(status: sys::jaal_status) -> Result<(), Error> {
    match status {
        sys::jaal_status::JAAL_OK => Ok(()),
        sys::jaal_status::JAAL_ERR_INVALID => Err(Error::Invalid),
        sys::jaal_status::JAAL_ERR_GONE => Err(Error::Gone),
        sys::jaal_status::JAAL_ERR_CANCELLED => Err(Error::Cancelled),
        sys::jaal_status::JAAL_ERR_UNSUPPORTED => Err(Error::Unsupported),
        sys::jaal_status::JAAL_ERR_DENIED => Err(Error::Denied),
        sys::jaal_status::JAAL_ERR_INTERNAL => Err(Error::Internal),
        other => Err(Error::Unknown(other.0)),
    }
}
