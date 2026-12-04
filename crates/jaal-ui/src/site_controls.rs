//! How a page is connected, and what an extension says about itself: what
//! the site panel (shell/site_panel.rs) and the address show.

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

/// The line under an extension's name.
pub fn extension_note(info: &jaal_engine::Extension) -> String {
    // Extensions often put their state in the title, such as an ad blocker's
    // count. A title that only repeats the name says nothing.
    if !info.title.trim().is_empty() && info.title != info.name {
        return info.title.clone();
    }
    if info.enabled {
        "Click to open".into()
    } else {
        "Not available on this page".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extension(title: &str, enabled: bool) -> jaal_engine::Extension {
        jaal_engine::Extension {
            id: "cjpalhdlnbpafiamejdnhcphjbkeiagm".into(),
            name: "uBlock Origin".into(),
            title: title.into(),
            badge: String::new(),
            badge_color: "#000000".into(),
            pinned: false,
            enabled,
            icon: None,
        }
    }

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

    #[test]
    fn an_extension_says_its_title_or_whether_it_works_here() {
        assert_eq!(
            extension_note(&extension("uBlock Origin: 12 blocked", true)),
            "uBlock Origin: 12 blocked"
        );
        assert_eq!(
            extension_note(&extension("uBlock Origin", true)),
            "Click to open"
        );
        assert_eq!(
            extension_note(&extension("", false)),
            "Not available on this page"
        );
    }
}
