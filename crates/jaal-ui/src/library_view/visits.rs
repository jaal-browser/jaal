//! Which of Chrome's history pages History lists, and under what title.
//!
//! Chrome's history query already leaves out server redirects and frames:
//! it returns only the visit that ends a redirect chain. A page that sends
//! the browser on with script, such as Google's `sgsync` sign-in hop, or a
//! bot check that shows "Verifying…" and then moves to another address,
//! ends its own chain, so Chrome's History page lists it too. These are
//! left out here.

/// The title History shows for a page, or `None` for a page it leaves out.
pub(crate) fn shown_title(url: &str, title: &str) -> Option<String> {
    let title = title.trim();
    let untitled = title.is_empty() || looks_like_address(title);
    if (untitled && passes_on(url)) || is_interstitial(title) {
        return None;
    }
    Some(if untitled {
        host_and_path(url)
    } else {
        title.to_string()
    })
}

/// A title that is an address and nothing else. A search for an address is
/// titled `https://example.com - Google Search`, which is a real title.
fn looks_like_address(title: &str) -> bool {
    (title.starts_with("http://") || title.starts_with("https://"))
        && !title.contains(char::is_whitespace)
}

/// A page whose query names the next address, as `?url=https://…` or
/// `?continue=https%3A%2F%2F…` do.
fn passes_on(url: &str) -> bool {
    let Some((_, query)) = url.split_once('?') else {
        return false;
    };
    query.split('&').any(|pair| {
        let value = pair.split_once('=').map_or("", |(_, value)| value);
        let value = value.to_ascii_lowercase();
        ["http://", "https://", "http%3a%2f%2f", "https%3a%2f%2f"]
            .iter()
            .any(|scheme| value.starts_with(scheme))
    })
}

/// Titles of the pages a site shows while it checks the browser or moves
/// it on, which name no page of their own.
fn is_interstitial(title: &str) -> bool {
    const TITLES: [&str; 8] = [
        "verifying",
        "just a moment",
        "one moment, please",
        "please wait",
        "redirecting",
        "redirect notice",
        "checking your browser",
        "attention required! | cloudflare",
    ];
    let bare = title.trim_end_matches(['.', '…', ' ']).to_lowercase();
    TITLES.contains(&bare.as_str())
}

/// `example.com/docs/page`: the address without its scheme, `www.`,
/// query or fragment.
fn host_and_path(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    rest.strip_suffix('/').unwrap_or(rest).to_string()
}

#[cfg(test)]
mod tests {
    use super::shown_title;

    #[test]
    fn a_sign_in_hop_that_names_the_next_address_is_left_out() {
        let hop = "https://www.google.com/sgsync?url=https%3A%2F%2Fwww.google.com%2F&sig=x";
        assert_eq!(shown_title(hop, hop), None);
        assert_eq!(shown_title(hop, ""), None);
    }

    #[test]
    fn a_bot_check_page_is_left_out() {
        assert_eq!(
            shown_title("https://example.com/cdn-cgi/challenge", "Verifying…"),
            None
        );
        assert_eq!(
            shown_title("https://example.com/", "Just a moment..."),
            None
        );
        assert_eq!(
            shown_title("https://example.com/", "Attention Required! | Cloudflare"),
            None
        );
    }

    #[test]
    fn a_titled_page_keeps_its_title_even_when_its_query_names_an_address() {
        assert_eq!(
            shown_title(
                "https://www.google.com/search?q=https://example.com",
                "example - Google Search"
            ),
            Some("example - Google Search".to_string())
        );
        assert_eq!(
            shown_title(
                "https://www.google.com/search?q=https%3A%2F%2Fexample.com%2Ffoo",
                "https://example.com/foo - Google Search"
            ),
            Some("https://example.com/foo - Google Search".to_string())
        );
    }

    #[test]
    fn a_page_titled_with_its_address_shows_its_host_and_path() {
        let url = "https://www.example.com/docs/page/?ref=home#top";
        assert_eq!(
            shown_title(url, url),
            Some("example.com/docs/page".to_string())
        );
        assert_eq!(
            shown_title(url, "  "),
            Some("example.com/docs/page".to_string())
        );
    }

    #[test]
    fn a_title_that_only_starts_like_a_check_stays() {
        assert_eq!(
            shown_title(
                "https://example.com/",
                "Verifying your identity with passkeys"
            ),
            Some("Verifying your identity with passkeys".to_string())
        );
    }
}
