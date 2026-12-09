//! Tab and page icons: copying a tab's icon from the engine, and drawing a
//! page's icon wherever the shell lists pages.

use std::sync::Arc;

use gpui::{Context, RenderImage};
use jaal_engine::{ImageId, Tab};

use super::{Shell, TabRow, render_image};
use crate::{favicons, log};

impl Shell {
    pub(super) fn favicon_for(
        &self,
        tab: Tab,
        id: Option<ImageId>,
        current: Option<(ImageId, Arc<RenderImage>)>,
    ) -> Option<(ImageId, Arc<RenderImage>)> {
        let id = id?;
        if current.as_ref().is_some_and(|(known, _)| *known == id) {
            return current;
        }
        let image = match self.engine.copy_tab_favicon(tab, id) {
            Ok(png) => Ok(favicons::decode(&png)),
            Err(jaal_engine::Error::Unsupported) => self.engine.copy_image(id).map(render_image),
            Err(error) => Err(error),
        };
        match image {
            Ok(Some(render)) => Some((id, render)),
            Ok(None) => {
                log(&format!("ui: favicon {} could not be decoded", id.0));
                current
            }
            // The icon changed again before this event arrived; the event
            // with the newer ID is already on its way. Keep what's shown.
            Err(jaal_engine::Error::Gone) => current,
            Err(error) => {
                log(&format!("ui: could not copy favicon {}: {error}", id.0));
                current
            }
        }
    }

    pub(super) fn notify_favicon_views(&self, cx: &mut Context<Self>) {
        if let Some(bar) = &self.command_bar {
            bar.entity.update(cx, |_, cx| cx.notify());
        }
        if let Some(library) = &self.library_view {
            library.entity.update(cx, |_, cx| cx.notify());
        }
        if let Some(settings) = &self.settings_view {
            settings.entity.update(cx, |_, cx| cx.notify());
        }
    }

    pub(super) fn page_favicon(
        &self,
        surface: &'static str,
        url: &str,
        live: Option<&TabRow>,
        size: f32,
    ) -> gpui::AnyElement {
        let url = live.map_or(url, |row| row.url.as_str());
        let image = match live {
            Some(row) => row
                .favicon
                .as_ref()
                .map(|(_, image)| image.clone())
                .or_else(|| self.favicons.cached(url)),
            None => self.favicons.image(url),
        };
        self.favicons.render_page(
            surface,
            url,
            image.as_ref(),
            favicons::Ground::of(&self.theme),
            size,
        )
    }
}
