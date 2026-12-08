//! Inter-span spacing.
//!
//! [`Line::resolve`](crate::view::Line::resolve) walks a line's spans and calls
//! `join` to insert a space between spans that would otherwise run together.

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};

use super::text::{is_attaching_punctuation, is_opening_punctuation};

static DEFAULT_JOIN_WITH_SPACES: AtomicBool = AtomicBool::new(true);

/// Returns the default [`Line::join_with_spaces`](crate::view::Line::join_with_spaces)
/// value used by [`Line::new`](crate::view::Line::new).
pub fn default_enabled() -> bool {
    DEFAULT_JOIN_WITH_SPACES.load(Ordering::Relaxed)
}

/// Sets the default join-with-spaces value used by subsequently created lines.
///
/// The value is process-global and leaves existing lines untouched.
pub fn set_default_enabled(enabled: bool) {
    DEFAULT_JOIN_WITH_SPACES.store(enabled, Ordering::Relaxed);
}

/// Joins `text` onto the span stream described by `previous`, returning the
/// spaced text and the last character the next span should compare against.
///
/// `previous` is the last character of the preceding non-empty span. Empty
/// text leaves it unchanged.
pub(crate) fn join<'a>(
    previous: Option<char>,
    text: Cow<'a, str>,
) -> (Cow<'a, str>, Option<char>) {
    let Some(first) = text.chars().next() else {
        return (text, previous);
    };

    let needs_space = previous.is_some_and(|prev| {
        !prev.is_whitespace()
            && !is_opening_punctuation(prev)
            && !first.is_whitespace()
            && !is_attaching_punctuation(first)
    });

    let text = if needs_space {
        let mut spaced = String::with_capacity(text.len() + 1);
        spaced.push(' ');
        spaced.push_str(&text);
        Cow::Owned(spaced)
    } else {
        text
    };

    let last = text.chars().last();
    (text, last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
        let mut previous = None;
        let mut out = String::new();
        for part in parts {
            let (text, next) = join(previous, Cow::Borrowed(part));
            out.push_str(&text);
            previous = next;
        }
        out
    }

    #[test]
    fn test_join_respects_boundaries_and_punctuation() {
        assert_eq!(
            joined(["Hello", "world", ",", " again"]),
            "Hello world, again"
        );
        assert_eq!(joined(["(", "x", ")", " and", "y"]), "(x) and y");
        assert_eq!(joined(["Hello", "", "world"]), "Hello world");
    }
}
