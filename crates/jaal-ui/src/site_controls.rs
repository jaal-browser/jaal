//! How a page is connected, for the site panel (shell/site_panel.rs) and the
//! address.

/// How the page reached the browser, for the popover's first line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Secure,
    NotSecure,
    /// The browser's own pages, local files, blank pages: nothing crossed a
    /// network.
    Local,
}

pub fn connection_for(url: &str) -> Connection {
    let scheme = url
        .split_once(':')
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    match scheme.as_deref() {
        Some("https" | "wss") => Connection::Secure,
        Some("http" | "ws" | "ftp") => Connection::NotSecure,
        _ => Connection::Local,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_connection_comes_from_the_scheme() {
        assert_eq!(connection_for("https://example.com/"), Connection::Secure);
        assert_eq!(connection_for("HTTPS://example.com/"), Connection::Secure);
        assert_eq!(
            connection_for("http://neverssl.com/"),
            Connection::NotSecure
        );
        assert_eq!(connection_for("chrome://extensions/"), Connection::Local);
        assert_eq!(connection_for("file:///C:/notes.html"), Connection::Local);
        assert_eq!(connection_for(""), Connection::Local);
    }
}
