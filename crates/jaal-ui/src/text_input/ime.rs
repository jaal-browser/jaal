//! An IME's offsets in the field it composes in.
use std::ops::Range;

/// Where the caret or selection goes while an IME composes `new_text` at byte
/// `start` of the field. The IME gives it in UTF-16 units counted from the
/// start of `new_text`, not of the field.
pub(super) fn marked_selection(
    start: usize,
    new_text: &str,
    selection_utf16: &Range<usize>,
) -> Range<usize> {
    let to_bytes = |utf16: usize| {
        let mut bytes = 0;
        let mut units = 0;
        for ch in new_text.chars() {
            if units >= utf16 {
                break;
            }
            units += ch.len_utf16();
            bytes += ch.len_utf8();
        }
        bytes
    };
    start + to_bytes(selection_utf16.start)..start + to_bytes(selection_utf16.end)
}

#[cfg(test)]
mod tests {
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
}
