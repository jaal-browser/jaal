//! Address parsing and helpers for jaal's browser benchmarks.

pub mod bench;
pub mod bench_modes;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub title: String,
    pub url: String,
}

/// The scroll benchmark uses the same sidebar rows at every launch.
pub fn fake_rows(n: usize) -> Vec<Row> {
    const SITES: [&str; 8] = [
        "github.com",
        "news.ycombinator.com",
        "docs.rs",
        "en.wikipedia.org",
        "developer.apple.com",
        "learn.microsoft.com",
        "youtube.com",
        "figma.com",
    ];
    (0..n)
        .map(|i| {
            let site = SITES[i % SITES.len()];
            Row {
                title: format!("{site} page {i}"),
                url: format!("https://{site}/page/{i}"),
            }
        })
        .collect()
}

/// Recognizes URLs and bare hosts entered in the address bar.
pub fn address_url(text: &str) -> Option<String> {
    let text = text.trim();
    if text.contains("://") || text.starts_with("about:") || text.starts_with("data:") {
        return Some(text.to_string());
    }
    if !text.contains(' ') && (text.contains('.') || text.starts_with("localhost")) {
        return Some(format!("https://{text}"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_rows_are_the_same_every_time() {
        let rows = fake_rows(5000);
        assert_eq!(rows.len(), 5000);
        assert_eq!(
            rows[9],
            Row {
                title: "news.ycombinator.com page 9".into(),
                url: "https://news.ycombinator.com/page/9".into(),
            }
        );
        assert_eq!(rows, fake_rows(5000));
    }

    #[test]
    fn full_urls_load_as_typed() {
        assert_eq!(
            address_url(" file:///tmp/a.html "),
            Some("file:///tmp/a.html".into())
        );
        assert_eq!(address_url("about:blank"), Some("about:blank".into()));
    }

    #[test]
    fn bare_hosts_get_https() {
        assert_eq!(
            address_url("docs.rs/gpui"),
            Some("https://docs.rs/gpui".into())
        );
    }
}
