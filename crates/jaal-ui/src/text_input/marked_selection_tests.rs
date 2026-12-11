use super::marked_selection;

#[test]
fn an_ime_selection_counts_from_the_composed_text() {
    // Replacing "abc" with "n", caret after the "n": byte 1, inside the
    // one-byte field. The old code made this 1..4.
    assert_eq!(marked_selection(0, "n", &(1..1)), 1..1);
    // Composing after "go to ": the caret follows the composed text.
    assert_eq!(marked_selection(6, "ni", &(2..2)), 8..8);
}

#[test]
fn an_ime_selection_converts_utf16_units_to_bytes() {
    // "にほん" is three UTF-16 units and nine bytes. A caret after "に"
    // is unit 1, byte 3; selecting "ほん" is units 1..3, bytes 3..9.
    assert_eq!(marked_selection(0, "にほん", &(1..1)), 3..3);
    assert_eq!(marked_selection(4, "にほん", &(1..3)), 7..13);
    // An emoji is two UTF-16 units and four bytes.
    assert_eq!(marked_selection(0, "😀a", &(2..3)), 4..5);
}
