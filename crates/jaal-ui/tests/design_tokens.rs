//! Colors, font sizes and font weights come from theme.rs, nowhere else.
//!
//! A view that picks its own `text_size(px(13.))`, `FontWeight::BOLD` or
//! `oklch(...)` drifts from every other view; that drift is what made jaal
//! look unpolished. Use the theme's colors (`theme.ink_2`), its type styles
//! (`.body()`, `.caption().strong()`) and the components in ui.rs. The
//! rules are in .agents/skills/jaal-design/SKILL.md.
//!
//! `ALLOWED` lists the files that define colors for a reason of their own.
//! `DEBT` lists files written before the tokens, with how many raw values
//! each still has. The numbers may only go down: lower one when you clean
//! a file up, and never raise one or add a file to make this pass.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Files that may use raw values, and why.
const ALLOWED: &[&str] = &[
    // The tokens themselves.
    "theme.rs",
    // The colors a person picks for a space.
    "look.rs",
    // Space icons are drawn in the space's own colors.
    "space_icon.rs",
    // Setup is a showcase window with its own larger type and palette
    // (onboarding/palette.rs). Everything under the folder.
    "onboarding/",
];

/// Raw values in files from before the tokens. Only ever lower these.
const DEBT: &[(&str, usize)] = &[
    ("close_prompt.rs", 4),
    ("command_bar/render.rs", 25),
    ("crash_view.rs", 7),
    ("find_bar.rs", 2),
    ("shell.rs", 4),
    ("shell/address_view.rs", 2),
    ("shell/cleanup/menu.rs", 3),
    ("shell/cleanup/preview.rs", 9),
    ("shell/downloads_view.rs", 7),
    ("shell/drag_view.rs", 5),
    // The Library's address matches the address field's 12.5 px.
    ("shell/library_button.rs", 1),
    ("shell/media_view.rs", 3),
    ("shell/mock_view.rs", 1),
    ("shell/settings_ops.rs", 1),
    ("shell/sidebar_frame.rs", 2),
    ("shell/sidebar_view.rs", 12),
    ("shell/sidebar_view/favorites.rs", 1),
    ("shell/site_panel.rs", 14),
    ("shell/thread_ops.rs", 1),
    ("space_editor.rs", 18),
    ("thread_view.rs", 6),
];

/// What counts as a raw value: a call that makes a color, or sets a size
/// or weight, outside theme.rs.
const PATTERNS: &[&str] = &[
    "oklch(",
    "rgb(",
    "rgba(",
    "hsla(",
    "white()",
    "black()",
    "text_size(",
    "font_weight(",
];

fn raw_values(source: &str) -> usize {
    let mut count = 0;
    for line in source.lines() {
        let code = line.split("//").next().unwrap_or_default();
        for pattern in PATTERNS {
            let mut rest = code;
            while let Some(at) = rest.find(pattern) {
                // `argb(` isn't `rgb(`, `self.oklch(` is still `oklch(`.
                let before = rest[..at].chars().next_back();
                if !before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    count += 1;
                }
                rest = &rest[at + pattern.len()..];
            }
        }
    }
    count
}

fn visit(dir: &Path, root: &Path, found: &mut BTreeMap<String, usize>) {
    for entry in fs::read_dir(dir).expect("read src") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            visit(&path, root, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let name = path
                .strip_prefix(root)
                .expect("under src")
                .to_string_lossy()
                .replace('\\', "/");
            let source = fs::read_to_string(&path).expect("read file");
            let count = raw_values(&source);
            if count > 0 {
                found.insert(name, count);
            }
        }
    }
}

#[test]
fn colors_sizes_and_weights_come_from_the_theme() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = BTreeMap::new();
    visit(&root, &root, &mut found);
    let debt: BTreeMap<&str, usize> = DEBT.iter().copied().collect();
    let mut problems = Vec::new();
    for (file, count) in &found {
        if ALLOWED
            .iter()
            .any(|allowed| file == allowed || (allowed.ends_with('/') && file.starts_with(allowed)))
        {
            continue;
        }
        match debt.get(file.as_str()) {
            None => problems.push(format!(
                "{file}: {count} raw color, font size or weight. Use theme colors, \
                 `.body()`/`.caption()`/`.title()`/`.strong()` from theme::TypeScale, \
                 and the components in ui.rs."
            )),
            Some(&allowed) if *count > allowed => problems.push(format!(
                "{file}: {count} raw values, up from {allowed}. Use the tokens for new code."
            )),
            Some(&allowed) if *count < allowed => problems.push(format!(
                "{file}: down to {count} raw values from {allowed}. Lower its DEBT entry to {count}."
            )),
            Some(_) => {}
        }
    }
    for (file, allowed) in &debt {
        if !found.contains_key(*file) {
            problems.push(format!(
                "{file}: no raw values left (DEBT says {allowed}). Remove its DEBT entry."
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "raw design values outside theme.rs:\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_counter_skips_comments_and_lookalike_names() {
    assert_eq!(raw_values("let c = theme::argb(x); // oklch(1, 0, 0)"), 0);
    assert_eq!(
        raw_values("div().text_size(px(12.)).bg(oklch(0.5, 0., 0., 1.))"),
        2
    );
    assert_eq!(
        raw_values(".font_weight(FontWeight::BOLD).bg(gpui::white())"),
        2
    );
}
