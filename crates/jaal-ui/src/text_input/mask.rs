//! A secret field draws a bullet for each character. An `Authorization`
//! scheme before the token stays readable: "Bearer ••••". The caret, the
//! selection and a click count in what is drawn, the text in what is typed.
const BULLET: &str = "•";
const SCHEMES: [&str; 2] = ["Bearer ", "Basic "];

fn readable(text: &str) -> usize {
    SCHEMES
        .iter()
        .find(|scheme| text.starts_with(*scheme))
        .map_or(0, |scheme| scheme.len())
}

pub(super) fn shown(text: &str) -> String {
    let (plain, secret) = text.split_at(readable(text));
    plain.to_owned() + &BULLET.repeat(secret.chars().count())
}

/// A byte of the text as a byte of what is drawn.
pub(super) fn to_shown(text: &str, index: usize) -> usize {
    let plain = readable(text);
    if index <= plain {
        index
    } else {
        plain + text[plain..index].chars().count() * BULLET.len()
    }
}

/// A byte of what is drawn as a byte of the text.
pub(super) fn to_text(text: &str, index: usize) -> usize {
    let plain = readable(text);
    if index <= plain {
        return index;
    }
    text[plain..]
        .char_indices()
        .nth((index - plain) / BULLET.len())
        .map_or(text.len(), |(at, _)| plain + at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_bullets_after_its_scheme() {
        assert_eq!(shown("Bearer abc"), "Bearer •••");
        assert_eq!(shown("sk-é"), "••••");
    }

    #[test]
    fn the_caret_lands_on_the_same_character_in_both() {
        for text in ["Bearer aéb", "sk-é😀x"] {
            for (index, _) in text.char_indices().chain([(text.len(), ' ')]) {
                let drawn = to_shown(text, index);
                assert!(shown(text).is_char_boundary(drawn));
                assert_eq!(to_text(text, drawn), index, "{text} at {index}");
            }
        }
    }
}
