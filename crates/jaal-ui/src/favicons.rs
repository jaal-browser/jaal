use std::cell::RefCell;
use std::collections::{HashMap, hash_map::Entry};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyElement, IntoElement, ParentElement, RenderImage, Rgba, Styled, div, img, px, svg};
use jaal_engine::{Engine, Window};
use url::Url;

use crate::theme::Theme;
use crate::{icons, log};

enum Icon {
    Pending,
    Missing,
    Ready(Arc<RenderImage>),
}

type RenderTrace = Rc<RefCell<HashMap<(&'static str, String), bool>>>;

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
    trace: Option<RenderTrace>,
}

impl Favicons {
    pub(crate) fn new(engine: Engine, window: Window) -> Self {
        Self {
            engine,
            window,
            icons: Rc::default(),
            by_site: Rc::default(),
            trace: std::env::var_os("JAAL_UI_TRACE_FAVICONS").map(|_| Rc::default()),
        }
    }

    pub(crate) fn render_page(
        &self,
        surface: &'static str,
        url: &str,
        image: Option<&Arc<RenderImage>>,
        ground: Ground,
        size: f32,
    ) -> AnyElement {
        if let Some(trace) = &self.trace {
            let real = image.is_some();
            if trace.borrow_mut().insert((surface, url.to_owned()), real) != Some(real) {
                let kind = if real { "image" } else { "globe" };
                log(&format!("ui: favicon rendered {surface} {kind} {url}"));
            }
        }
        render(image, ground, size)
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
        let host = host_key(&page)?;
        if let Some(image) = self.by_site.borrow().get(&host) {
            return Some(image.clone());
        }
        // A port names its own app (localhost:3000 is not localhost:8080),
        // so a page with one borrows from nothing wider than its origin.
        if page.port().is_some() {
            return None;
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
        let Some(url) = Url::parse(url).ok() else {
            return;
        };
        let Some(host) = host_key(&url) else {
            return;
        };
        let mut by_site = self.by_site.borrow_mut();
        if let Some(domain) = site(&host).filter(|_| url.port().is_none()) {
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

/// The host a page's icon is shared under, with its port when it has one.
fn host_key(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

/// Domains whose subdomains belong to different people, from the public
/// suffix list's hosting section: alice.github.io is not bob.github.io.
const SHARED_HOSTING: &[&str] = &[
    "github.io",
    "gitlab.io",
    "vercel.app",
    "netlify.app",
    "pages.dev",
    "workers.dev",
    "web.app",
    "firebaseapp.com",
    "herokuapp.com",
    "blogspot.com",
    "appspot.com",
    "azurewebsites.net",
    "cloudfront.net",
    "glitch.me",
    "neocities.org",
    "substack.com",
    "wordpress.com",
    "tumblr.com",
];

/// The registrable domain of `host`, near enough for borrowing an icon:
/// the last two labels, or three under a country's second level such as
/// co.uk or com.au. None for an IP address, a single label, or a host on a
/// shared hosting domain.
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
    let keep = if country_level && labels.len() >= 3 {
        3
    } else {
        2
    };
    let domain = labels[labels.len() - keep..].join(".");
    (!SHARED_HOSTING.contains(&domain.as_str())).then_some(domain)
}

/// What an icon is drawn on: the globe's ink, the row's surface, and the
/// plate behind a mark that would vanish on it.
#[derive(Clone, Copy)]
pub(crate) struct Ground {
    pub ink: Rgba,
    pub surface: Rgba,
    pub plate: Rgba,
}

impl Ground {
    pub(crate) fn of(theme: &Theme) -> Self {
        Self {
            ink: theme.ink_3,
            surface: theme.surface,
            plate: theme.icon_plate,
        }
    }
}

/// The one way to draw a page's icon: the site's own favicon, or a neutral
/// globe in the same slot before it arrives and for pages with none. Never
/// a letter tile or a made-up color.
///
/// Some sites ship one-color icons that follow the system theme, and the
/// engine stores one variant: GitHub's white mark is invisible on a light
/// row. An icon that would barely show on `ground` sits on a small
/// contrasting plate, as Arc and Chrome do.
pub(crate) fn render(image: Option<&Arc<RenderImage>>, ground: Ground, size: f32) -> AnyElement {
    match image {
        Some(image) if plated(image, ground.surface) => div()
            .size(px(size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(size / 4.))
            .bg(ground.plate)
            .child(img(image.clone()).size(px((size - 4.).max(10.))))
            .into_any_element(),
        Some(image) => img(image.clone())
            .size(px(size))
            .flex_none()
            .rounded(px(size / 4.))
            .into_any_element(),
        None => svg()
            .path(icons::space_icon("globe"))
            .size(px(size))
            .flex_none()
            .text_color(ground.ink)
            .into_any_element(),
    }
}

/// [`needs_plate`] for a decoded icon on `surface`, worked out once per
/// image and surface.
fn plated(image: &Arc<RenderImage>, surface: Rgba) -> bool {
    thread_local! {
        static DECIDED: RefCell<HashMap<(gpui::ImageId, [u32; 3]), bool>> = RefCell::default();
    }
    let key = (
        image.id,
        [
            surface.r.to_bits(),
            surface.g.to_bits(),
            surface.b.to_bits(),
        ],
    );
    if let Some(known) = DECIDED.with(|decided| decided.borrow().get(&key).copied()) {
        return known;
    }
    // GPUI keeps images as straight-alpha BGRA.
    let plate = image.as_bytes(0).is_some_and(|bytes| {
        let pixels: Vec<[u8; 4]> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[b, g, r, a]| [r, g, b, a])
            .collect();
        needs_plate(&pixels, [surface.r, surface.g, surface.b])
    });
    DECIDED.with(|decided| decided.borrow_mut().insert(key, plate));
    plate
}

/// Whether an icon (straight-alpha RGBA pixels) would barely show on
/// `background` (sRGB, 0 to 1): fewer than one in ten of its solid pixels
/// stand out from it by a contrast ratio of 1.8 or more. A white mark on
/// white fails; a black W on a white tile, or an orange square, passes.
pub(crate) fn needs_plate(pixels: &[[u8; 4]], background: [f32; 3]) -> bool {
    let linear = |c: f32| {
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance =
        |rgb: [f32; 3]| 0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2]);
    let behind = luminance(background);
    let (mut solid, mut standing_out) = (0usize, 0usize);
    for &[r, g, b, a] in pixels {
        let alpha = a as f32 / 255.;
        if alpha < 0.5 {
            continue;
        }
        solid += 1;
        let over = |c: u8, back: f32| c as f32 / 255. * alpha + back * (1. - alpha);
        let shown = luminance([
            over(r, background[0]),
            over(g, background[1]),
            over(b, background[2]),
        ]);
        let (light, dark) = if shown > behind {
            (shown, behind)
        } else {
            (behind, shown)
        };
        if (light + 0.05) / (dark + 0.05) >= 1.8 {
            standing_out += 1;
        }
    }
    solid > 0 && standing_out * 10 < solid
}

fn page_url(url: &str) -> Option<Url> {
    let mut page = Url::parse(url).ok()?;
    // Chromium drops credentials when writing the favicon database key.
    let _ = page.set_username("");
    let _ = page.set_password(None);
    Some(page)
}

pub(crate) fn decode(png: &[u8]) -> Option<Arc<RenderImage>> {
    let pixels = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    Some(render_image(pixels))
}

pub(crate) fn render_image(mut pixels: image::RgbaImage) -> Arc<RenderImage> {
    // GPUI's RenderImage stores straight-alpha BGRA.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
}

#[cfg(test)]
mod tests {
    use super::{Url, host_key, needs_plate, site};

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

    #[test]
    fn sites_on_shared_hosting_and_other_ports_keep_their_own_icons() {
        assert_eq!(site("alice.github.io"), None);
        assert_eq!(site("my-app.vercel.app"), None);
        let key = |url: &str| Url::parse(url).ok().and_then(|url| host_key(&url));
        assert_eq!(
            key("http://localhost:3000/a").as_deref(),
            Some("localhost:3000")
        );
        assert_ne!(key("http://localhost:3000/"), key("http://localhost:8080/"));
        assert_eq!(key("https://github.com/x").as_deref(), Some("github.com"));
    }

    const WHITE: [f32; 3] = [1., 1., 1.];
    const DARK: [f32; 3] = [0.08, 0.08, 0.09];

    /// A 16 by 16 icon: `mark` on the pixels `inside` picks, `tile` elsewhere.
    fn icon(mark: [u8; 4], tile: [u8; 4], inside: impl Fn(usize, usize) -> bool) -> Vec<[u8; 4]> {
        (0..256)
            .map(|i| if inside(i % 16, i / 16) { mark } else { tile })
            .collect()
    }

    fn round_mark(x: usize, y: usize) -> bool {
        let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
        dx * dx + dy * dy < 49.
    }

    #[test]
    fn a_white_mark_gets_a_plate_on_light_rows_only() {
        let github_dark_variant = icon([255, 255, 255, 255], [0, 0, 0, 0], round_mark);
        assert!(needs_plate(&github_dark_variant, WHITE));
        assert!(!needs_plate(&github_dark_variant, DARK));
    }

    #[test]
    fn a_black_mark_gets_a_plate_on_dark_rows_only() {
        let github_light_variant = icon([24, 23, 23, 255], [0, 0, 0, 0], round_mark);
        assert!(needs_plate(&github_light_variant, DARK));
        assert!(!needs_plate(&github_light_variant, WHITE));
    }

    #[test]
    fn colored_icons_and_dark_letters_on_white_tiles_stand_on_their_own() {
        let orange_square = icon([255, 102, 0, 255], [255, 102, 0, 255], |_, _| true);
        assert!(!needs_plate(&orange_square, WHITE));
        assert!(!needs_plate(&orange_square, DARK));
        // Wikipedia: a black W on a white tile. A quarter of it is the W.
        let wikipedia = icon([0, 0, 0, 255], [255, 255, 255, 255], |x, _| x % 4 == 0);
        assert!(!needs_plate(&wikipedia, WHITE));
        assert!(!needs_plate(&wikipedia, DARK));
    }

    #[test]
    fn an_empty_icon_needs_nothing() {
        assert!(!needs_plate(&[[0, 0, 0, 0]; 4], WHITE));
    }
}
