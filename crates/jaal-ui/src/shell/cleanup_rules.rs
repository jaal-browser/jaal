use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::sidebar::{Id, Layout};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub(super) enum Schedule {
    #[default]
    Off,
    Threshold,
    Evening,
}

impl Schedule {
    pub(super) const OPTIONS: [(Self, &'static str); 3] = [
        (Self::Off, "Off"),
        (Self::Threshold, "When Today passes 15 tabs"),
        (Self::Evening, "Every evening"),
    ];
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Rule {
    pub words: String,
    pub space: Id,
    #[serde(default)]
    pub folder: Option<Id>,
    #[serde(default)]
    pub ask_first: bool,
    #[serde(default)]
    pub instruction: bool,
    pub domain: Option<String>,
    pub keyword: Option<String>,
}

impl Rule {
    pub(super) fn parse(text: &str, layout: &Layout) -> Option<Self> {
        Self::parse_for(text, layout, None)
    }

    pub(super) fn parse_for(
        text: &str,
        layout: &Layout,
        target: Option<(Id, Option<Id>)>,
    ) -> Option<Self> {
        let words = text.trim();
        let lower = words.to_lowercase();
        let statement = lower
            .strip_prefix("keep ")
            .or_else(|| lower.strip_prefix("move "))
            .unwrap_or(&lower);
        let (matcher, space, folder) = if let Some((space, folder)) = target {
            (statement, space, folder)
        } else {
            let (matcher, name) = statement
                .rsplit_once(" in ")
                .or_else(|| statement.rsplit_once(" to "))?;
            let space = layout
                .spaces
                .iter()
                .find(|space| space.name.to_lowercase() == name.trim())?;
            (matcher, space.id, None)
        };
        let matcher = matcher.trim().trim_matches('"');
        if matcher.is_empty() {
            return None;
        }
        let domain = match matcher {
            "github" => Some("github.com"),
            "youtube" => Some("youtube.com"),
            _ if matcher.contains('.') && !matcher.contains(char::is_whitespace) => Some(matcher),
            _ => None,
        };
        Some(Self {
            words: words.into(),
            space,
            folder,
            ask_first: false,
            instruction: target.is_some(),
            domain: domain.map(str::to_owned),
            keyword: domain.is_none().then(|| matcher.to_owned()),
        })
    }

    pub(super) fn matches_domain(&self, host: &str) -> bool {
        self.domain.as_ref().is_some_and(|domain| {
            host == domain
                || host
                    .strip_suffix(domain)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        })
    }

    pub(super) fn matches(&self, title: &str, host: &str) -> bool {
        self.matches_domain(host)
            || self
                .keyword
                .as_ref()
                .is_some_and(|keyword| title.to_lowercase().contains(keyword))
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub rules: Vec<Rule>,
    pub schedule: Schedule,
    pub explained: bool,
    pub show_first: bool,
    pub instructions: std::collections::BTreeMap<Id, String>,
    pub last_evening: Option<(i16, i8, i8)>,
}

pub(super) fn load(profile: Option<&Path>) -> (Preferences, Option<PathBuf>) {
    let path = profile.map(|profile| profile.join("tab-cleanup.json"));
    let prefs = path
        .as_ref()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    (prefs, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_resolve_spaces_and_match_domains_at_label_boundaries() {
        let mut layout = Layout::default();
        let dev = layout.add_space();
        layout.space_mut(dev).unwrap().name = "Dev Work".into();
        let rule = Rule::parse("Keep GitHub in DEV WORK", &layout).unwrap();
        assert_eq!(rule.space, dev);
        assert!(rule.matches("", "docs.github.com"));
        assert!(!rule.matches("GitHub", "fakegithub.com"));
        assert!(!rule.matches("GitHub", "github.com.example.org"));
        assert!(Rule::parse("keep GitHub in missing", &layout).is_none());
        let rule = Rule::parse("move release notes in Dev Work", &layout).unwrap();
        assert!(rule.matches("Release Notes: March", "example.org"));
    }
}
