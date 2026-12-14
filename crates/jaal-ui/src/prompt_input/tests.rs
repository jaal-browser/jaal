use super::draft::{Attachment, Draft, Source, page_label, page_tip};

fn page(title: &str) -> Attachment {
    Attachment {
        source: Source::Page,
        url: format!("https://{}.test/", title.to_lowercase()),
        title: title.into(),
        icon: None,
    }
}

fn typed(text: &str) -> Draft {
    let mut draft = Draft::default();
    draft.set_text(text);
    draft
}

#[test]
fn a_picked_mention_replaces_the_at_word_and_sends_its_title() {
    let mut draft = typed("Compare @wik");
    assert_eq!(draft.mention_query(), Some("wik"));
    draft.insert_chip(page("Wikipedia"));
    assert_eq!(draft.mention_query(), None);
    assert_eq!(draft.plain(0..draft.content.len()), "Compare Wikipedia ");
    let end = draft.content.len();
    draft.replace(end..end, "and more");
    assert_eq!(
        draft.plain(0..draft.content.len()),
        "Compare Wikipedia and more"
    );
}

#[test]
fn chips_alone_are_not_words_to_send() {
    let mut draft = typed("@wik");
    draft.insert_chip(page("Wikipedia"));
    assert!(!draft.has_words(), "a chip is not a question");
    let end = draft.content.len();
    draft.replace(end..end, "summarize");
    assert!(draft.has_words());
    assert!(!typed("   ").has_words());
}

#[test]
fn one_backspace_after_a_chip_takes_the_whole_chip() {
    let mut draft = typed("Use @x");
    draft.insert_chip(page("Rust"));
    // The space after the chip, then the chip itself.
    draft.replace(draft.backspace_range(), "");
    draft.replace(draft.backspace_range(), "");
    assert_eq!(draft.content, "Use ");
    assert!(draft.chips.is_empty());
}

#[test]
fn the_caret_steps_over_a_chip_and_never_lands_inside_it() {
    let mut draft = typed("@");
    draft.insert_chip(page("Docs"));
    let chip = draft.chips[0].range.clone();
    assert_eq!(draft.previous_boundary(chip.end), chip.start);
    assert_eq!(draft.next_boundary(chip.start), chip.end);
    draft.move_to(chip.start + 2, true);
    assert_eq!(draft.cursor(), chip.end);
    draft.move_to(chip.start + 2, false);
    assert_eq!(draft.cursor(), chip.start);
}

#[test]
fn typing_before_a_chip_moves_it_and_an_edit_across_it_removes_it() {
    let mut draft = typed("@");
    draft.insert_chip(page("Docs"));
    let before = draft.chips[0].range.clone();
    draft.replace(0..0, "Read ");
    assert_eq!(draft.chips[0].range, before.start + 5..before.end + 5);
    assert_eq!(draft.plain(0..draft.content.len()), "Read Docs ");
    let chip = draft.chips[0].range.clone();
    draft.replace(chip.start + 1..chip.start + 2, "x");
    assert!(draft.chips.is_empty(), "a chip can't be partly edited");
    assert_eq!(draft.content, "Read x ");
}

#[test]
fn a_chip_after_a_word_gets_a_space_and_a_long_title_is_cut() {
    let mut draft = typed("see");
    draft.insert_chip(page(&"a".repeat(80)));
    assert!(draft.content.starts_with("see "));
    let shown = &draft.content[draft.chips[0].range.clone()];
    assert!(shown.chars().filter(|c| *c == 'a').count() <= 36);
    assert_eq!(
        draft.plain(0..draft.content.len()),
        format!("see {} ", "a".repeat(80)),
        "the model gets the whole title"
    );
}

#[test]
fn esc_in_the_list_drops_only_the_at_word() {
    let mut draft = typed("Summarize @gi");
    draft.drop_mention_query();
    assert_eq!(draft.content, "Summarize ");
    assert_eq!(draft.cursor(), draft.content.len());
}

#[test]
fn untitled_test_pages_have_a_readable_chip_and_keep_their_origin_on_hover() {
    for host in ["127.0.0.1:5173", "localhost:3000", "[::1]:8000"] {
        let url = format!("http://{host}/");
        assert_eq!(page_label(host, &url), "Local page");
        assert_eq!(page_label("Design notes", &url), "Design notes");
        assert_eq!(page_tip(host, &url), format!("Local page · http://{host}"));
    }
    assert_eq!(
        page_tip("", "https://example.org/path?q=test"),
        "Untitled page · https://example.org"
    );
}

#[test]
fn sending_a_chip_keeps_the_visible_label_and_original_source() {
    let mut draft = Draft::default();
    let mut local = page("localhost:1234");
    local.url = "http://localhost:1234/".into();
    draft.insert_chip(local);
    assert_eq!(draft.plain(0..draft.content.len()).trim(), "Local page");
    assert_eq!(draft.chips[0].attachment.url, "http://localhost:1234/");
}
