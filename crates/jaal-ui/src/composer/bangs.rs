use std::sync::{Arc, LazyLock};

use crate::search_bangs::{BuiltinBang, builtin_bangs};

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct KeywordEngine {
    pub keyword: String,
    pub name: String,
    pub home: String,
    pub template: String,
}

#[derive(Clone, Copy)]
pub(super) struct Engine<'a> {
    pub name: &'a str,
    pub home: &'a str,
    template: &'a str,
}

pub(super) struct SiteQuery<'a> {
    pub engine: Engine<'a>,
    pub bang: Option<&'a str>,
    pub query: String,
}

impl SiteQuery<'_> {
    pub fn url(&self) -> String {
        if self.query.is_empty() {
            return self.engine.home.to_owned();
        }
        let encoded: String = url::form_urlencoded::byte_serialize(self.query.as_bytes()).collect();
        let template = self.engine.template;
        let Some((before_query, query)) = template.split_once('?') else {
            return template.replace("{searchTerms}", &encoded.replace('+', "%20"));
        };
        let path = if before_query.contains("{searchTerms}") {
            before_query.replace("{searchTerms}", &encoded.replace('+', "%20"))
        } else {
            before_query.to_owned()
        };
        format!("{path}?{}", query.replace("{searchTerms}", &encoded))
    }
}

static BUILTINS: LazyLock<Vec<BuiltinBang>> = LazyLock::new(|| builtin_bangs().collect());

pub(crate) fn builtin_icon(home: &str) -> Option<Arc<gpui::RenderImage>> {
    // Each 32 px cell is the site's public favicon in catalog order, sourced
    // from the Google favicon cache and the DuckDuckGo cache. Bundling them
    // lets a new profile show bangs without visiting or contacting the site.
    const SIZE: u32 = 32;
    const COLUMNS: u32 = 8;
    static ICONS: LazyLock<image::RgbaImage> = LazyLock::new(|| {
        image::load_from_memory_with_format(
            include_bytes!("bangs-icons.png"),
            image::ImageFormat::Png,
        )
        .expect("bundled bang icons are PNG pixels")
        .into_rgba8()
    });
    let n = BUILTINS.iter().position(|entry| entry.home == home)? as u32;
    let pixels =
        image::imageops::crop_imm(&*ICONS, n % COLUMNS * SIZE, n / COLUMNS * SIZE, SIZE, SIZE)
            .to_image();
    Some(crate::favicons::render_image(pixels))
}

fn custom<'a>(name: &str, engines: &'a [KeywordEngine]) -> Option<Engine<'a>> {
    engines.iter().find_map(|engine| {
        (engine
            .keyword
            .trim_start_matches('!')
            .eq_ignore_ascii_case(name)
            && engine.template.contains("{searchTerms}"))
        .then_some(Engine {
            name: &engine.name,
            home: &engine.home,
            template: &engine.template,
        })
    })
}

pub(super) fn target<'a>(name: &str, engines: &'a [KeywordEngine]) -> Option<Engine<'a>> {
    custom(name, engines).or_else(|| {
        BUILTINS.iter().find_map(|engine| {
            engine
                .aliases
                .split_ascii_whitespace()
                .any(|alias| alias.eq_ignore_ascii_case(name))
                .then_some(Engine {
                    name: engine.name,
                    home: engine.home,
                    template: engine.template,
                })
        })
    })
}

pub(super) fn site_query<'a>(text: &'a str, engines: &'a [KeywordEngine]) -> Option<SiteQuery<'a>> {
    let mut start = 0;
    for word in text.split_whitespace() {
        let at = start + text[start..].find(word)?;
        start = at + word.len();
        if let Some(engine) = word
            .strip_prefix('!')
            .and_then(|name| target(name, engines))
        {
            let before = text[..at].trim_end();
            let after = text[start..].trim_start();
            let query = match (before.is_empty(), after.is_empty()) {
                (true, _) => after.to_owned(),
                (_, true) => before.to_owned(),
                _ => format!("{before} {after}"),
            };
            return Some(SiteQuery {
                engine,
                bang: Some(word),
                query,
            });
        }
    }
    let (word, query) = text.split_once(char::is_whitespace)?;
    // Plain aliases use configured engines and the common site shortcuts.
    // Short web bangs like "a" and "r" would steal ordinary searches.
    let engine = custom(word, engines).or_else(|| {
        ["yt", "youtube", "gh", "github", "reddit", "wikipedia"]
            .iter()
            .any(|alias| alias.eq_ignore_ascii_case(word))
            .then(|| target(word, engines))
            .flatten()
    })?;
    Some(SiteQuery {
        engine,
        bang: None,
        query: query.trim().to_owned(),
    })
}
