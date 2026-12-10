//! The cleanup a click makes when the rules and the model leave Today as it
//! was. A click always changes Today when it has two or more pages: copies
//! and pages no one looked at for the auto-archive delay go to the Library, pages from one
//! site share a folder, and when that changes nothing the pages go into one
//! folder named for the day.

use std::collections::HashMap;

pub(super) struct TidyTab<'a> {
    /// The full address without its fragment: two tabs with the same one
    /// show the same page.
    pub page: &'a str,
    pub host: &'a str,
    pub title: &'a str,
    pub idle: bool,
    /// The tab in front or one playing sound: never archived.
    pub keep: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Tidy {
    Archive(&'static str),
    Folder(String, &'static str),
}

/// Why a page is archived, read after "Archived,".
pub(super) const DUPLICATE: &str = "a second copy";
pub(super) const IDLE: &str = "not used lately";
const SAME_SITE: &str = "From the same site";
const PUT_AWAY: &str = "Put away from Today";

/// What happens to each tab, by its index in `tabs`. Tabs left out stay.
pub(super) fn plan(tabs: &[TidyTab], day: &str) -> Vec<(usize, Tidy)> {
    let mut actions: Vec<(usize, Tidy)> = Vec::new();
    // The copy that stays: one in front or playing, else one looked at
    // within the auto-archive delay, else the first. A page whose copies are all idle
    // goes entirely, as each copy would alone.
    let rank = |tab: &TidyTab| u8::from(tab.keep) * 2 + u8::from(!tab.idle);
    let mut keeper: HashMap<&str, usize> = HashMap::new();
    for (index, tab) in tabs.iter().enumerate() {
        let best = *keeper.entry(tab.page).or_insert(index);
        if rank(tab) > rank(&tabs[best]) {
            keeper.insert(tab.page, index);
        }
    }
    for (index, tab) in tabs.iter().enumerate() {
        if tab.keep {
            continue;
        }
        if keeper.get(tab.page) != Some(&index) {
            actions.push((index, Tidy::Archive(DUPLICATE)));
        } else if tab.idle {
            actions.push((index, Tidy::Archive(IDLE)));
        }
    }
    let staying: Vec<usize> = (0..tabs.len())
        .filter(|index| !actions.iter().any(|(done, _)| done == index))
        .collect();
    let mut sites: Vec<(&str, Vec<usize>)> = Vec::new();
    for &index in &staying {
        let site = site(tabs[index].host);
        match sites.iter_mut().find(|(name, _)| *name == site) {
            Some((_, members)) => members.push(index),
            None => sites.push((site, vec![index])),
        }
    }
    for (site, members) in sites.iter().filter(|(_, members)| members.len() > 1) {
        let name = folder_name(members.iter().map(|&index| tabs[index].title), site);
        for &index in members {
            actions.push((index, Tidy::Folder(name.clone(), SAME_SITE)));
        }
    }
    if actions.is_empty() && staying.len() > 1 {
        for index in staying {
            actions.push((index, Tidy::Folder(day.to_owned(), PUT_AWAY)));
        }
    }
    actions.sort_by_key(|(index, _)| *index);
    actions
}

/// The registrable part of a host, near enough without the public suffix
/// list: `docs.github.com` and `github.com` are one site, `bbc.co.uk` keeps
/// its three labels, and an address stays whole.
fn site(host: &str) -> &str {
    if host.parse::<std::net::IpAddr>().is_ok() || !host.contains('.') {
        return host;
    }
    // Second levels under a country code ("co.uk"), and hosts that give
    // each customer a subdomain ("alice.github.io").
    const COUNTRY_SECOND: [&str; 9] = ["co", "com", "ac", "gov", "org", "net", "edu", "ne", "or"];
    const SHARED: [&str; 6] = [
        "github.io",
        "vercel.app",
        "netlify.app",
        "pages.dev",
        "web.app",
        "herokuapp.com",
    ];
    let labels: Vec<&str> = host.split('.').collect();
    let count = labels.len();
    let shared = SHARED.iter().any(|suffix| {
        host.strip_suffix(suffix)
            .is_some_and(|prefix| prefix.ends_with('.'))
    });
    let country =
        count >= 3 && labels[count - 1].len() == 2 && COUNTRY_SECOND.contains(&labels[count - 2]);
    let keep = if shared || country { 3 } else { 2 };
    let skip: usize = labels[..count.saturating_sub(keep)]
        .iter()
        .map(|label| label.len() + 1)
        .sum();
    &host[skip..]
}

/// The name sites put at the end of their titles ("Lifetimes - The Rust
/// Book", "flatMap() | MDN") when every tab shares it, else the site's name.
fn folder_name<'a>(titles: impl Iterator<Item = &'a str>, site: &str) -> String {
    const SEPARATORS: [&str; 5] = [" - ", " | ", " · ", " — ", " – "];
    let mut shared: Option<String> = None;
    for title in titles {
        let tail = SEPARATORS
            .iter()
            .filter_map(|separator| title.rfind(separator).map(|at| at + separator.len()))
            .max()
            .map(|at| title[at..].trim());
        match (tail, &shared) {
            (Some(tail), None) if !tail.is_empty() && tail.chars().count() <= 40 => {
                shared = Some(tail.to_owned());
            }
            (Some(tail), Some(name)) if tail.eq_ignore_ascii_case(name) => {}
            _ => {
                shared = None;
                break;
            }
        }
    }
    shared.unwrap_or_else(|| {
        if site.parse::<std::net::IpAddr>().is_ok() {
            return site.to_owned();
        }
        let name = site.split('.').next().unwrap_or(site);
        let mut chars = name.chars();
        chars.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(chars).collect()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab<'a>(page: &'a str, title: &'a str) -> TidyTab<'a> {
        let host = page
            .split("://")
            .nth(1)
            .and_then(|rest| rest.split('/').next())
            .unwrap_or_default();
        TidyTab {
            page,
            host,
            title,
            idle: false,
            keep: false,
        }
    }

    #[test]
    fn copies_and_idle_tabs_go_to_the_library_and_sites_share_folders() {
        let mut tabs = vec![
            tab(
                "https://github.com/a/b/pull/1",
                "Fix login · Pull Request #1 · a/b",
            ),
            tab("https://docs.github.com/actions", "Actions · a/b"),
            tab(
                "https://developer.mozilla.org/flatMap",
                "flatMap() - JavaScript | MDN",
            ),
            tab(
                "https://github.com/a/b/pull/1",
                "Fix login · Pull Request #1 · a/b",
            ),
            tab("https://www.rust-lang.org/learn", "Learn Rust"),
            tab(
                "https://developer.mozilla.org/anchor",
                "Anchor positioning - CSS | MDN",
            ),
            tab("https://vercel.com/deployments", "Deployments"),
        ];
        tabs[3].keep = true;
        tabs[6].idle = true;
        assert_eq!(
            plan(&tabs, "Dec 9"),
            vec![
                (0, Tidy::Archive(DUPLICATE)),
                (1, Tidy::Folder("a/b".into(), SAME_SITE)),
                (2, Tidy::Folder("MDN".into(), SAME_SITE)),
                (3, Tidy::Folder("a/b".into(), SAME_SITE)),
                (5, Tidy::Folder("MDN".into(), SAME_SITE)),
                (6, Tidy::Archive(IDLE)),
            ]
        );
    }

    #[test]
    fn a_page_keeps_one_open_copy_and_never_loses_a_kept_tab() {
        let mut tabs = vec![
            tab("https://example.org/a", "A"),
            tab("https://example.org/a", "A"),
            tab("https://example.org/b", "B"),
            tab("https://example.org/b", "B"),
        ];
        tabs[0].idle = true;
        tabs[2].keep = true;
        tabs[3].keep = true;
        assert_eq!(
            plan(&tabs, "Dec 9"),
            vec![
                (0, Tidy::Archive(DUPLICATE)),
                (1, Tidy::Folder("Example".into(), SAME_SITE)),
                (2, Tidy::Folder("Example".into(), SAME_SITE)),
                (3, Tidy::Folder("Example".into(), SAME_SITE)),
            ]
        );
    }

    #[test]
    fn unrelated_tabs_go_into_a_folder_for_the_day() {
        let tabs = [
            tab("https://github.com/a", "a"),
            tab("https://example.org/", "Example"),
        ];
        assert_eq!(
            plan(&tabs, "Dec 9"),
            vec![
                (0, Tidy::Folder("Dec 9".into(), PUT_AWAY)),
                (1, Tidy::Folder("Dec 9".into(), PUT_AWAY)),
            ]
        );
    }

    #[test]
    fn one_tab_and_a_kept_tab_stay() {
        assert!(plan(&[tab("https://example.org/", "Example")], "Dec 9").is_empty());
        let mut idle = tab("https://example.org/", "Example");
        idle.idle = true;
        idle.keep = true;
        assert!(plan(&[idle], "Dec 9").is_empty());
    }

    #[test]
    fn a_site_without_a_shared_title_end_is_named_for_its_domain() {
        assert_eq!(site("docs.github.com"), "github.com");
        assert_eq!(site("news.bbc.co.uk"), "bbc.co.uk");
        assert_eq!(site("127.0.0.1"), "127.0.0.1");
        assert_eq!(site("docs.x.ai"), "x.ai");
        assert_eq!(site("alice.github.io"), "alice.github.io");
        assert_eq!(
            folder_name(["Issues", "Pulls"].into_iter(), "github.com"),
            "Github"
        );
        assert_eq!(
            folder_name(["One · Notes", "Two · notes"].into_iter(), "127.0.0.1"),
            "Notes"
        );
    }
}
