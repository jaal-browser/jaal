use std::{collections::HashMap, time::Duration};

use futures::{
    channel::oneshot,
    future::{Either, select},
};
use gpui::BackgroundExecutor;
use jaal_engine::{Engine, Tab};
use serde_json::Value;

pub(super) async fn read(
    engine: Engine,
    tab: Tab,
    executor: &BackgroundExecutor,
) -> Option<String> {
    // The engine refuses leases for unloaded, discarded or already leased tabs.
    // A snapshot lease never navigates, activates a tab or sends page input.
    let lease = engine.browser_lease_start(tab).ok()?;
    let (send, receive) = oneshot::channel();
    let snapshot = if engine
        .browser_snapshot(lease, move |snapshot| {
            let _ = send.send(snapshot.ok());
        })
        .is_ok()
    {
        match select(receive, executor.timer(Duration::from_millis(350))).await {
            Either::Left((reply, _)) => reply.ok().flatten(),
            Either::Right(_) => None,
        }
    } else {
        None
    };
    let _ = engine.browser_lease_end(lease);
    snapshot.as_ref().and_then(main_text)
}

fn main_text(snapshot: &Value) -> Option<String> {
    let nodes = snapshot["nodes"].as_array()?;
    let by_ref: HashMap<_, _> = nodes
        .iter()
        .filter_map(|node| Some((node["ref"].as_str()?, node)))
        .collect();
    let mut stack: Vec<_> = nodes
        .iter()
        .filter(|node| node["role"] == "main")
        .rev()
        .collect();
    let mut visited = std::collections::HashSet::new();
    let mut text = String::new();
    let mut remaining = 500;
    while let Some(node) = stack.pop() {
        if !visited.insert(node["ref"].as_str()?)
            || node.get("value").is_some()
            || matches!(
                node["role"].as_str(),
                Some(
                    "form"
                        | "textbox"
                        | "textField"
                        | "searchbox"
                        | "combobox"
                        | "spinbutton"
                        | "listbox"
                        | "option"
                        | "slider"
                        | "textarea"
                        | "passwordField"
                )
            )
        {
            continue;
        }
        if node["role"] == "StaticText" {
            for word in node["name"].as_str().unwrap_or("").split_whitespace() {
                if !text.is_empty() {
                    if remaining == 1 {
                        return Some(text);
                    }
                    text.push(' ');
                    remaining -= 1;
                }
                for ch in word.chars().take(remaining) {
                    text.push(ch);
                    remaining -= 1;
                }
                if remaining == 0 {
                    return Some(text);
                }
            }
        } else if let Some(children) = node["children"].as_array() {
            stack.extend(
                children
                    .iter()
                    .rev()
                    .filter_map(|id| by_ref.get(id.as_str()?).copied()),
            );
        }
    }
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_main_text_leaves_the_snapshot_and_forms_are_skipped() {
        let snapshot = json!({"nodes": [
            {"ref": "0", "role": "RootWebArea", "children": ["1", "2"]},
            {"ref": "1", "role": "StaticText", "name": "navigation"},
            {"ref": "2", "role": "main", "children": ["3", "4", "6"]},
            {"ref": "3", "role": "StaticText", "name": "Article text"},
            {"ref": "4", "role": "form", "children": ["5"]},
            {"ref": "5", "role": "StaticText", "name": "secret"},
            {"ref": "6", "role": "StaticText", "name": "More text"},
        ]});
        assert_eq!(
            main_text(&snapshot).as_deref(),
            Some("Article text More text")
        );
    }
}
