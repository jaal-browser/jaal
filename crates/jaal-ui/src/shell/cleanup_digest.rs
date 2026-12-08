use std::{collections::HashMap, time::Duration};

use futures::{
    channel::oneshot,
    future::{Either, select},
};
use gpui::BackgroundExecutor;
use jaal_engine::{BrowserLease, Engine};
use serde_json::Value;

pub(super) async fn read(
    engine: Engine,
    lease: BrowserLease,
    executor: &BackgroundExecutor,
) -> Option<String> {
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
    let has_main = nodes.iter().any(|node| node["role"] == "main");
    let child_refs: std::collections::HashSet<_> = nodes
        .iter()
        .filter_map(|node| node["children"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut stack: Vec<_> = nodes
        .iter()
        .filter(|node| {
            node["ref"]
                .as_str()
                .is_some_and(|id| !child_refs.contains(id))
        })
        .rev()
        .map(|node| (node, !has_main))
        .collect();
    let mut visited = std::collections::HashSet::new();
    let mut text = String::new();
    let mut headings = Vec::new();
    let mut remaining = 300;
    while let Some((node, in_main)) = stack.pop() {
        let in_main = in_main || node["role"] == "main";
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
        if node["role"] == "heading" && headings.len() < 4 {
            if let Some(name) = node["name"].as_str() {
                headings.push(name.split_whitespace().collect::<Vec<_>>().join(" "));
            }
        } else if in_main && node["role"] == "StaticText" && remaining > 0 {
            for word in node["name"].as_str().unwrap_or("").split_whitespace() {
                if !text.is_empty() {
                    if remaining == 1 {
                        remaining = 0;
                        break;
                    }
                    text.push(' ');
                    remaining -= 1;
                }
                for ch in word.chars().take(remaining) {
                    text.push(ch);
                    remaining -= 1;
                }
                if remaining == 0 {
                    break;
                }
            }
        } else if let Some(children) = node["children"].as_array() {
            stack.extend(
                children
                    .iter()
                    .rev()
                    .filter_map(|id| by_ref.get(id.as_str()?).map(|node| (*node, in_main))),
            );
        }
    }
    finish_digest(headings, text)
}

fn finish_digest(mut headings: Vec<String>, text: String) -> Option<String> {
    headings.retain(|heading| !heading.is_empty());
    if !text.is_empty() {
        headings.push(text);
    }
    let digest = headings.join(" | ");
    // Every byte-pair token consumes at least one UTF-8 byte.
    let end = digest.floor_char_boundary(digest.len().min(120));
    (end != 0).then(|| digest[..end].to_owned())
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

    #[test]
    fn a_page_without_main_keeps_its_heading_and_first_text() {
        let snapshot = json!({"nodes": [
            {"ref": "0", "role": "RootWebArea", "children": ["1", "2"]},
            {"ref": "1", "role": "heading", "name": "Page heading"},
            {"ref": "2", "role": "StaticText", "name": "First paragraph"},
        ]});
        assert_eq!(
            main_text(&snapshot).as_deref(),
            Some("Page heading | First paragraph")
        );
    }
}
