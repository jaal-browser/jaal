use std::cell::RefCell;
use std::collections::{HashMap, hash_map::Entry};
use std::rc::Rc;
use std::sync::Arc;

use gpui::RenderImage;
use jaal_engine::{Engine, Window};
use url::Url;

use crate::log;

enum Icon {
    Pending,
    Missing,
    Ready(Arc<RenderImage>),
}

/// Shared by one window's sidebar, Library and command bar. Exact pages
/// get their own entry even when they share an origin.
///
/// A page with no icon of its own borrows one from its site, so a Library
/// row for github.com/pulls shows GitHub's logo when any github.com page
/// has one: the origin's home page, any page on the same host this window
/// has seen, then the same for the registrable domain (en.wikipedia.org
/// borrows from wikipedia.org). Only then does it fall back to the globe.
#[derive(Clone)]
pub(crate) struct Favicons {
    engine: Engine,
    window: Window,
    icons: Rc<RefCell<HashMap<String, Icon>>>,
    /// The latest icon seen for each host and each registrable domain.
    by_site: Rc<RefCell<HashMap<String, Arc<RenderImage>>>>,
}

impl Favicons {
    pub(crate) fn new(engine: Engine, window: Window) -> Self {
        Self {
            engine,
            window,
            icons: Rc::default(),
            by_site: Rc::default(),
        }
    }

    pub(crate) fn cached(&self, url: &str) -> Option<Arc<RenderImage>> {
        let page = page_url(url)?;
        match self.icons.borrow().get(page.as_str()) {
            Some(Icon::Ready(image)) => Some(image.clone()),
            _ => None,
        }
    }

    pub(crate) fn image(&self, url: &str) -> Option<Arc<RenderImage>> {
        let mut page = page_url(url)?;
        let mut icons = self.icons.borrow_mut();
        if let Icon::Ready(image) = self.lookup(&mut icons, page.as_str()) {
            return Some(image.clone());
        }
        if !matches!(page.scheme(), "http" | "https") {
            return None;
        }
        // The origin's own home page. The same host on another scheme or
        // port can be a different site, so this keeps both.
        page.set_path("/");
        page.set_query(None);
        page.set_fragment(None);
        if let Icon::Ready(image) = self.lookup(&mut icons, page.as_str()) {
            return Some(image.clone());
        }
        let host = page.host_str()?.to_owned();
        if let Some(image) = self.by_site.borrow().get(&host) {
            return Some(image.clone());
        }
        let domain = site(&host)?;
        if domain != host {
            let _ = page.set_host(Some(&domain));
            if let Icon::Ready(image) = self.lookup(&mut icons, page.as_str()) {
                return Some(image.clone());
            }
        }
        self.by_site.borrow().get(&domain).cloned()
    }

    /// Lets other pages on `url`'s host and domain borrow its icon.
    fn share(&self, url: &str, image: &Arc<RenderImage>) {
        let Some(host) = Url::parse(url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
        else {
            return;
        };
        let mut by_site = self.by_site.borrow_mut();
        if let Some(domain) = site(&host) {
            by_site.insert(domain, image.clone());
        }
        by_site.insert(host, image.clone());
    }

    fn lookup<'a>(&self, icons: &'a mut HashMap<String, Icon>, url: &str) -> &'a Icon {
        match icons.entry(url.to_owned()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let icon = if (url.starts_with("http://") || url.starts_with("https://"))
                    && self.engine.request_page_favicon(self.window, url).is_ok()
                {
                    Icon::Pending
                } else {
                    Icon::Missing
                };
                entry.insert(icon)
            }
        }
    }

    pub(crate) fn remember_tab(&self, url: &str, image: Arc<RenderImage>) {
        self.share(url, &image);
        if let Some(page) = page_url(url) {
            self.icons
                .borrow_mut()
                .insert(page.into(), Icon::Ready(image));
        }
    }

    pub(crate) fn forget_tab_icon(&self, url: &str, image: &Arc<RenderImage>) -> bool {
        let Some(page) = page_url(url) else {
            return false;
        };
        let mut icons = self.icons.borrow_mut();
        if matches!(icons.get(page.as_str()), Some(Icon::Ready(known)) if Arc::ptr_eq(known, image))
        {
            // Keep a prior history reply from restoring the superseded icon.
            icons.insert(page.into(), Icon::Missing);
            self.by_site
                .borrow_mut()
                .retain(|_, known| !Arc::ptr_eq(known, image));
            return true;
        }
        false
    }

    pub(crate) fn remember_history(&self, url: String, png: &[u8]) -> bool {
        let mut icons = self.icons.borrow_mut();
        if !matches!(icons.get(&url), Some(Icon::Pending)) {
            return false;
        }
        // A live tab can fill the entry while the history request is pending.
        // Only decode the reply if it is still needed.
        let icon = match decode(png) {
            Some(image) => {
                log(&format!("ui: favicon history {url}"));
                self.share(&url, &image);
                Icon::Ready(image)
            }
            None => Icon::Missing,
        };
        icons.insert(url, icon);
        true
    }
}

/// The registrable domain of `host`, near enough for borrowing an icon:
/// the last two labels, or three under a country's second level such as
/// co.uk or com.au. None for an IP address or a single label.
fn site(host: &str) -> Option<String> {
    if host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') {
        return None;
    }
    let labels: Vec<&str> = host.trim_end_matches('.').split('.').collect();
    if labels.len() < 2 {
        return None;
    }
    let last = labels[labels.len() - 1];
    let second = labels[labels.len() - 2];
    let country_level = last.len() == 2
        && matches!(
            second,
            "co" | "com" | "org" | "net" | "gov" | "edu" | "ac" | "ne" | "or" | "go"
        );
    let keep = if country_level && labels.len() >= 3 { 3 } else { 2 };
    Some(labels[labels.len() - keep..].join("."))
}

fn page_url(url: &str) -> Option<Url> {
    let mut page = Url::parse(url).ok()?;
    // Chromium drops credentials when writing the favicon database key.
    let _ = page.set_username("");
    let _ = page.set_password(None);
    Some(page)
}

pub(crate) fn decode(png: &[u8]) -> Option<Arc<RenderImage>> {
    let mut pixels = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    // GPUI's RenderImage stores straight-alpha BGRA.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

#[cfg(test)]
mod tests {
    use super::site;

    #[test]
    fn a_host_borrows_from_its_registrable_domain() {
        assert_eq!(site("en.wikipedia.org").as_deref(), Some("wikipedia.org"));
        assert_eq!(site("github.com").as_deref(), Some("github.com"));
        assert_eq!(
            site("chromium.googlesource.com").as_deref(),
            Some("googlesource.com")
        );
        assert_eq!(site("www.bbc.co.uk").as_deref(), Some("bbc.co.uk"));
        assert_eq!(site("127.0.0.1"), None);
        assert_eq!(site("localhost"), None);
    }
}
