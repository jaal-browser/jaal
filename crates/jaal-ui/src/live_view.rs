//! What the A4c live view shows, apart from how it is drawn: the agent
//! bar's state for a driven tab, the sidebar's step line, the approval
//! card's facts and the change list after a takeover. The spec is
//! docs/design/2026-12-08/a4c-live-view.md.

use jaal_engine::Tab;

/// A box in the page's viewport, in DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Working,
    /// A request is held in the engine until the person decides.
    Waiting,
    /// The person took over; the agent is paused.
    Driving,
    Finished,
    Failed,
}

impl Phase {
    /// The lease edge shows while the agent has the tab.
    pub fn shows_edge(self) -> bool {
        matches!(self, Self::Working | Self::Waiting)
    }
}

/// Everything the agent bar shows for one driven tab.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Bar {
    pub tab: Tab,
    pub thread: String,
    pub title: String,
    /// The model's short name, or an outside client's: "Sol".
    pub agent: String,
    pub phase: Phase,
    /// The step title the agent gave its current call.
    pub step: String,
    /// Steps so far, counting the current one.
    pub steps: u32,
    /// The held button's text while waiting.
    pub held: Option<String>,
    /// Changes the person made since the pause.
    pub changes: u32,
    /// What the site said at the end: the page title, or the error.
    pub outcome: String,
}

impl Bar {
    /// The bar's step text, without the step count.
    pub fn step_text(&self) -> String {
        match self.phase {
            Phase::Working => self.step.clone(),
            Phase::Waiting => "Needs you: approve".into(),
            Phase::Driving => format!("{} paused before step {}", self.agent, self.steps + 1),
            Phase::Finished => format!("Done · {}", self.outcome),
            Phase::Failed => format!("Stopped at step {}", self.steps.max(1)),
        }
    }

    /// "Step 4" while running, "7 steps" when done, nothing otherwise.
    pub fn count_text(&self) -> Option<String> {
        match self.phase {
            Phase::Working | Phase::Waiting => Some(format!("Step {}", self.steps.max(1))),
            Phase::Finished => Some(plural(self.steps, "step")),
            Phase::Driving | Phase::Failed => None,
        }
    }

    /// The "2 changes" chip: only while driving and above zero.
    pub fn change_chip(&self) -> Option<String> {
        (self.phase == Phase::Driving && self.changes > 0).then(|| plural(self.changes, "change"))
    }

    /// The line under the thread's row in the sidebar.
    pub fn sidebar_line(&self) -> String {
        match self.phase {
            Phase::Working => format!("{} · step {}", self.step, self.steps.max(1)),
            Phase::Waiting => format!(
                "Waiting for you to approve {}",
                self.held.as_deref().unwrap_or("a request")
            ),
            Phase::Driving if self.changes > 0 => {
                format!("Paused · you changed {}", plural(self.changes, "thing"))
            }
            Phase::Driving => "Paused · you're driving".into(),
            Phase::Finished => self.outcome.clone(),
            Phase::Failed => format!("Stopped · {}", self.outcome),
        }
    }
}

fn plural(count: u32, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// The approval card's contents. Site, the field rows and the request line
/// come from the request the engine holds and are the record; the question
/// is the agent's own words for the step.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Facts {
    pub id: String,
    pub site: String,
    pub held: String,
    pub question: String,
    /// A label and its values. A form sends a multi-select, such as an
    /// issue's labels, as one field per value under the same name.
    pub rows: Vec<(String, Vec<String>)>,
    pub request: String,
    /// The held button, in page viewport DIPs, when a click is held.
    pub anchor: Option<Rect>,
}

/// Reads the engine's approval JSON (ABI 1.21, with 1.26's keys when
/// present). None when it has no request ID.
pub(crate) fn facts(approval: &Value, step: Option<&str>) -> Option<Facts> {
    let id = approval["id"].as_str()?.to_owned();
    let url = approval["url"].as_str().unwrap_or_default();
    let origin = approval["origin"].as_str().unwrap_or(url);
    let site = host(origin).unwrap_or(origin).to_owned();
    let held = approval["button"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .map_or_else(|| "this request".to_owned(), |text| text.trim().to_owned());
    let fields: Vec<&Value> = approval["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .collect();
    let mut named: Vec<(&str, String, Vec<String>)> = Vec::new();
    for field in &fields {
        let Some(label) = field["label"].as_str().or(field["name"].as_str()) else {
            continue;
        };
        let name = field["name"].as_str().unwrap_or(label);
        let value = if field["sensitive"].as_bool() == Some(true) {
            "Hidden".to_owned()
        } else {
            summarize(field["value"].as_str().unwrap_or_default())
        };
        match named.iter_mut().find(|(other, ..)| *other == name) {
            Some((.., values)) => values.push(value),
            None => named.push((name, label.to_owned(), vec![value])),
        }
    }
    let rows = named
        .into_iter()
        .map(|(_, label, values)| (label, values))
        .collect();
    let method = approval["method"].as_str().unwrap_or("POST");
    let path = approval["path"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| path_of(url))
        .unwrap_or_else(|| "/".into());
    let request = if fields.is_empty() {
        format!("{method} {path}")
    } else {
        format!("{method} {path} · {}", plural(fields.len() as u32, "field"))
    };
    let question = step
        .map(str::trim)
        .filter(|step| !step.is_empty())
        .map_or_else(|| format!("Send this to {site}?"), str::to_owned);
    let rect = &approval["submitter_rect"];
    let anchor = Some(Rect {
        x: rect["x"].as_f64().unwrap_or_default() as f32,
        y: rect["y"].as_f64().unwrap_or_default() as f32,
        width: rect["width"].as_f64().unwrap_or_default() as f32,
        height: rect["height"].as_f64().unwrap_or_default() as f32,
    })
    .filter(|rect| rect.width > 0. && rect.height > 0.);
    Some(Facts {
        id,
        site,
        held,
        question,
        rows,
        request,
        anchor,
    })
}

/// One line for a field's value: "11 lines · starts "What happens"" for
/// text with line breaks.
fn summarize(value: &str) -> String {
    let lines = value.lines().filter(|line| !line.trim().is_empty()).count();
    if lines > 1 {
        let first: String = value
            .lines()
            .map(|line| line.trim_matches(|c: char| c.is_whitespace() || c == '*'))
            .find(|line| !line.is_empty())
            .unwrap_or_default()
            .chars()
            .take(24)
            .collect();
        format!("{lines} lines · starts \"{first}\"")
    } else {
        value.trim().to_owned()
    }
}

fn host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    Some(&rest[..end]).filter(|host| !host.is_empty())
}

fn path_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let start = rest.find('/')?;
    let path = &rest[start..];
    let end = path.find(['?', '#']).unwrap_or(path.len());
    Some(path[..end].to_owned())
}

/// One row of the change list after a takeover.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Change {
    pub label: String,
    /// "1 line added", after the label, when only lines were added.
    pub note: Option<String>,
    /// The old value, struck through. None when there is nothing to show.
    pub before: Option<String>,
    /// The new value: the part kept, then the part added.
    pub kept: String,
    pub added: String,
}

impl Change {
    /// One line for the agent. Hidden fields say only that they changed.
    pub fn describe(&self) -> String {
        match (&self.note, &self.before) {
            (Some(note), _) if self.kept.is_empty() && self.added.is_empty() => {
                format!("{}: {note}", self.label)
            }
            (Some(note), _) => format!("{}: {note}: {:?}", self.label, self.added),
            (None, Some(before)) => format!(
                "{}: {before:?} → {:?}",
                self.label,
                format!("{}{}", self.kept, self.added)
            ),
            (None, None) => format!("{}: {}{}", self.label, self.kept, self.added),
        }
    }
}

pub(crate) fn things(count: usize) -> String {
    plural(count as u32, "thing")
}

/// The list `browser_lease_changes` replies with. Password and one-time
/// code fields say "changed" and never show values.
pub(crate) fn changes(reply: &Value) -> Vec<Change> {
    let mut rows = Vec::new();
    for field in reply["fields"].as_array().into_iter().flatten() {
        let label = field["label"].as_str().unwrap_or("A field").to_owned();
        if field["sensitive"].as_bool() == Some(true) {
            rows.push(Change {
                label,
                note: Some("changed".into()),
                before: None,
                kept: String::new(),
                added: String::new(),
            });
            continue;
        }
        let before = field["before"].as_str().unwrap_or_default();
        let after = field["after"].as_str().unwrap_or_default();
        let change = match after.strip_prefix(before) {
            Some(added)
                if !before.is_empty() && (added.contains('\n') || before.contains('\n')) =>
            {
                let added = added.trim_matches('\n');
                Change {
                    label,
                    note: Some(format!(
                        "{} added",
                        plural(added.lines().count().max(1) as u32, "line")
                    )),
                    before: None,
                    kept: String::new(),
                    added: added.to_owned(),
                }
            }
            Some(added) if !before.is_empty() => Change {
                label,
                note: None,
                before: Some(before.to_owned()),
                kept: before.to_owned(),
                added: added.to_owned(),
            },
            _ => Change {
                label,
                note: None,
                before: Some(before.to_owned()).filter(|text| !text.is_empty()),
                kept: after.to_owned(),
                added: String::new(),
            },
        };
        rows.push(change);
    }
    for url in reply["navigations"].as_array().into_iter().flatten() {
        if let Some(url) = url.as_str() {
            rows.push(Change {
                label: "Went to".into(),
                note: None,
                before: None,
                kept: url.to_owned(),
                added: String::new(),
            });
        }
    }
    for submit in reply["submits"].as_array().into_iter().flatten() {
        rows.push(Change {
            label: "Sent".into(),
            note: None,
            before: None,
            kept: format!(
                "{} {}",
                submit["method"].as_str().unwrap_or("POST"),
                submit["url"].as_str().unwrap_or_default()
            ),
            added: String::new(),
        });
    }
    rows
}

pub(crate) const CARD_WIDTH: f32 = 388.;
const CARD_GAP: f32 = 14.;
const CARD_MARGIN: f32 = 8.;

/// The card's height before it is laid out, for placing it: its padding,
/// lead, question, one 26 row per fact, request line, buttons and footer.
pub(crate) fn card_height(rows: usize) -> f32 {
    16. + 16. + 10. + 20. + 12. + 26. * rows as f32 - 8. + 12. + 32. + 16. + 28. + 12. + 36.
}

/// Where the card goes in the page: above the held button with right edges
/// aligned, or below when there is no room above, kept 8 inside the page.
/// Returns its origin, whether it opened below, and the tip's x in the card.
pub(crate) fn card_origin(
    anchor: Option<Rect>,
    page: (f32, f32),
    height: f32,
) -> (f32, f32, bool, f32) {
    let (width, page_height) = page;
    let Some(anchor) = anchor else {
        let x = (width - CARD_WIDTH - 16.).max(CARD_MARGIN);
        return (x, 16., true, CARD_WIDTH / 2.);
    };
    let max_x = (width - CARD_WIDTH - CARD_MARGIN).max(CARD_MARGIN);
    let x = (anchor.x + anchor.width - CARD_WIDTH).clamp(CARD_MARGIN, max_x);
    let above = anchor.y - CARD_GAP - height;
    let (y, below) = if above >= CARD_MARGIN {
        (above, false)
    } else {
        let below = anchor.y + anchor.height + CARD_GAP;
        (
            below.min((page_height - height - CARD_MARGIN).max(CARD_MARGIN)),
            true,
        )
    };
    let tip = (anchor.x + anchor.width / 2. - x).clamp(18., CARD_WIDTH - 18.);
    (x, y, below, tip)
}

/// The engine copies at most 24 bytes of the overlay's label.
pub(crate) fn overlay_label(name: &str) -> &str {
    let mut end = name.len().min(24);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bar(phase: Phase) -> Bar {
        Bar {
            tab: Tab::from_raw(jaal_engine::sys::jaal_handle {
                slot: 1,
                generation: 1,
            }),
            thread: "t".into(),
            title: "File the favicon bug".into(),
            agent: "Sol".into(),
            phase,
            step: "Filling in the title".into(),
            steps: 4,
            held: Some("Submit new issue".into()),
            changes: 2,
            outcome: "GitHub created issue #131".into(),
        }
    }

    #[test]
    fn each_phase_says_what_the_spec_says() {
        assert_eq!(bar(Phase::Working).step_text(), "Filling in the title");
        assert_eq!(bar(Phase::Working).count_text().as_deref(), Some("Step 4"));
        assert_eq!(
            bar(Phase::Working).sidebar_line(),
            "Filling in the title · step 4"
        );
        assert_eq!(
            bar(Phase::Waiting).sidebar_line(),
            "Waiting for you to approve Submit new issue"
        );
        assert_eq!(bar(Phase::Driving).step_text(), "Sol paused before step 5");
        assert_eq!(
            bar(Phase::Driving).change_chip().as_deref(),
            Some("2 changes")
        );
        assert_eq!(
            bar(Phase::Driving).sidebar_line(),
            "Paused · you changed 2 things"
        );
        assert_eq!(bar(Phase::Working).change_chip(), None);
        assert_eq!(
            bar(Phase::Finished).step_text(),
            "Done · GitHub created issue #131"
        );
        assert_eq!(
            bar(Phase::Finished).count_text().as_deref(),
            Some("4 steps")
        );
        assert_eq!(bar(Phase::Failed).step_text(), "Stopped at step 4");
        assert_eq!(bar(Phase::Failed).count_text(), None);
        let mut one = bar(Phase::Driving);
        one.changes = 1;
        assert_eq!(one.change_chip().as_deref(), Some("1 change"));
        one.changes = 0;
        assert_eq!(one.change_chip(), None);
        assert_eq!(one.sidebar_line(), "Paused · you're driving");
        assert!(Phase::Waiting.shows_edge() && !Phase::Driving.shows_edge());
    }

    #[test]
    fn facts_come_from_the_held_request() {
        let approval = json!({
            "id": "r1", "method": "POST",
            "url": "https://github.com/jaal-browser/jaal/issues?x=1",
            "origin": "https://github.com", "path": "/jaal-browser/jaal/issues",
            "button": "Submit new issue",
            "submitter_rect": {"x": 600, "y": 400, "width": 140, "height": 32},
            "fields": [
                {"name": "issue[title]", "label": "Title", "value": "Favicons go blank", "sensitive": false},
                {"name": "issue[body]", "label": "Description", "value": "**What happens**\nA\n\nB", "sensitive": false},
                {"name": "issue[labels][]", "label": "Labels", "value": "bug", "sensitive": false},
                {"name": "issue[labels][]", "label": "Labels", "value": "windows", "sensitive": false},
                {"name": "token", "label": "token", "value": "[redacted]", "sensitive": true},
            ],
        });
        let facts = facts(
            &approval,
            Some("Create a public issue in jaal-browser/jaal?"),
        )
        .unwrap();
        assert_eq!(facts.site, "github.com");
        assert_eq!(facts.held, "Submit new issue");
        assert_eq!(
            facts.question,
            "Create a public issue in jaal-browser/jaal?"
        );
        assert_eq!(facts.request, "POST /jaal-browser/jaal/issues · 5 fields");
        assert_eq!(
            facts.rows,
            vec![
                ("Title".into(), vec!["Favicons go blank".into()]),
                (
                    "Description".into(),
                    vec!["3 lines · starts \"What happens\"".into()]
                ),
                ("Labels".into(), vec!["bug".into(), "windows".into()]),
                ("token".into(), vec!["Hidden".into()]),
            ]
        );
        assert_eq!(facts.anchor.map(|rect| rect.x), Some(600.));
    }

    #[test]
    fn an_abi_1_21_request_still_reads() {
        let facts = facts(
            &json!({"id": "r", "method": "GET", "url": "https://a.example/s?q=1",
                    "fields": [{"name": "q", "value": "1"}]}),
            None,
        )
        .unwrap();
        assert_eq!(facts.site, "a.example");
        assert_eq!(facts.request, "GET /s · 1 field");
        assert_eq!(facts.rows, vec![("q".into(), vec!["1".into()])]);
        assert_eq!(facts.question, "Send this to a.example?");
        assert_eq!(facts.anchor, None);
        assert!(super::facts(&json!({"url": "https://a.example/"}), None).is_none());
    }

    #[test]
    fn the_change_list_marks_what_was_added_and_hides_secrets() {
        let rows = changes(&json!({
            "fields": [
                {"label": "Title", "before": "Favicons", "after": "Favicons (Windows 11)", "sensitive": false},
                {"label": "Description", "before": "Line one\n", "after": "Line one\n\nSeen on 0.3.2.", "sensitive": false},
                {"label": "Password", "sensitive": true},
                {"label": "Name", "before": "Ann", "after": "Bo", "sensitive": false},
            ],
            "navigations": ["https://a.example/next"],
            "submits": [{"method": "POST", "url": "https://a.example/s"}],
        }));
        assert_eq!(rows[0].before.as_deref(), Some("Favicons"));
        assert_eq!(
            (rows[0].kept.as_str(), rows[0].added.as_str()),
            ("Favicons", " (Windows 11)")
        );
        assert_eq!(rows[1].note.as_deref(), Some("1 line added"));
        assert_eq!(rows[1].added, "Seen on 0.3.2.");
        assert_eq!(rows[2].note.as_deref(), Some("changed"));
        assert!(rows[2].before.is_none() && rows[2].kept.is_empty());
        assert_eq!(
            (rows[3].before.as_deref(), rows[3].kept.as_str()),
            (Some("Ann"), "Bo")
        );
        assert_eq!(rows[4].kept, "https://a.example/next");
        assert_eq!(rows[5].kept, "POST https://a.example/s");
    }

    #[test]
    fn the_card_opens_above_the_button_or_below_it_inside_the_page() {
        let button = Rect {
            x: 600.,
            y: 580.,
            width: 140.,
            height: 32.,
        };
        let (x, y, below, tip) = card_origin(Some(button), (1100., 700.), 300.);
        assert_eq!((x, y, below), (740. - CARD_WIDTH, 580. - 14. - 300., false));
        assert_eq!(tip, 670. - x);
        let high = Rect { y: 40., ..button };
        let (_, y, below, _) = card_origin(Some(high), (1100., 700.), 300.);
        assert_eq!((y, below), (40. + 32. + 14., true));
        let left = Rect { x: 0., ..button };
        assert_eq!(card_origin(Some(left), (1100., 700.), 300.).0, 8.);
        assert_eq!(overlay_label("Sol"), "Sol");
        assert_eq!(overlay_label("ééééééééééééééééé").len(), 24);
    }
}
