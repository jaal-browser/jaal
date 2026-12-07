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
#[derive(Clone)]
pub(crate) struct Favicons {
    engine: Engine,
    window: Window,
    icons: Rc<RefCell<HashMap<String, Icon>>>,
}

impl Favicons {
    pub(crate) fn new(engine: Engine, window: Window) -> Self {
        Self {
            engine,
            window,
            icons: Rc::default(),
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
        match self.lookup(&mut icons, page.as_str()) {
            Icon::Ready(image) => return Some(image.clone()),
            Icon::Pending => return None,
            Icon::Missing if !matches!(page.scheme(), "http" | "https") => return None,
            Icon::Missing => {}
        }
        // If the exact page has no mapping, try the origin's own home page.
        // The same host on another scheme or port can be a different site.
        page.set_path("/");
        page.set_query(None);
        page.set_fragment(None);
        match self.lookup(&mut icons, page.as_str()) {
            Icon::Ready(image) => Some(image.clone()),
            _ => None,
        }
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
                Icon::Ready(image)
            }
            None => Icon::Missing,
        };
        icons.insert(url, icon);
        true
    }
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
