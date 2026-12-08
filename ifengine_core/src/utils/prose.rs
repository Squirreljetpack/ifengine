//! Prose typesetting hook applied to span text.
//!
//! [`set_prose_fn`] installs a process-global transformation, and [`prose`] runs it
//! on every [`Span`](crate::view::Span) with prose enabled. [`default_prose`] is the
//! installed default.

use std::borrow::Cow;
use std::sync::atomic::{AtomicPtr, Ordering};

/// Signature of the transformation installed by [`set_prose_fn`].
///
/// Returning a borrowed [`Cow`] leaves the input as written, and returning an owned
/// value replaces it.
pub type ProseFn = for<'a> fn(&'a str) -> Cow<'a, str>;

static PROSE_FN: AtomicPtr<()> = AtomicPtr::new(default_prose as ProseFn as *mut ());

/// Sets the global prose transformation function pointer.
///
/// Defaults to [`default_prose`].
pub fn set_prose_fn(f: ProseFn) {
    PROSE_FN.store(f as *mut (), Ordering::Relaxed);
}

/// Resets the global prose transformation function pointer to [`default_prose`].
pub fn reset_prose_fn() {
    set_prose_fn(default_prose);
}

/// Transforms input text using the active global prose function pointer.
///
/// The returned [`Cow`] borrows from `text` only when the active function
/// borrows it; a typesetting pass that rewrites text allocates.
pub fn prose(text: &str) -> Cow<'_, str> {
    let ptr = PROSE_FN.load(Ordering::Relaxed);
    let f: ProseFn = unsafe { std::mem::transmute(ptr) };
    f(text)
}

/// Default prose processor:
/// - Replaces '' with "
/// - Converts straight quotes to curly quotes
/// - Converts -- to em-dash (—)
/// - Converts ... to ellipsis (…)
pub fn default_prose(text: &str) -> Cow<'_, str> {
    if !text.contains('"')
        && !text.contains('\'')
        && !text.contains('\\')
        && !text.contains("--")
        && !text.contains("...")
    {
        return Cow::Borrowed(text);
    }

    let mut result = text.to_string();

    result = result.replace("''", "\"");

    result = result.replace("--", "—");

    result = result.replace("...", "…");

    // Double quotes
    let mut final_text = String::with_capacity(result.len());
    let mut in_double = false;
    let mut escape = false;

    for c in result.chars() {
        if escape {
            match c {
                '"' | '\'' | '\\' => final_text.push(c),
                _ => {
                    final_text.push('\\');
                    final_text.push(c);
                }
            }
            escape = false;
            continue;
        }

        match c {
            '\\' => escape = true,
            '"' => {
                if in_double {
                    final_text.push('”');
                } else {
                    final_text.push('“');
                }
                in_double = !in_double;
            }
            '\'' => final_text.push('’'),
            _ => final_text.push(c),
        }
    }

    if escape {
        final_text.push('\\');
    }

    Cow::Owned(final_text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_prose_typography() {
        assert_eq!(default_prose("Hello... world--test"), "Hello… world—test");
        assert_eq!(default_prose("\"Double quotes\""), "“Double quotes”");
        assert_eq!(default_prose("It's fine"), "It’s fine");
    }

    #[test]
    fn test_default_prose_double_single_quotes() {
        assert_eq!(default_prose("She said, ''Hello!''"), "She said, “Hello!”");
        assert_eq!(
            default_prose("''Don't go,'' she warned."),
            "“Don’t go,” she warned."
        );
    }

    #[test]
    fn test_set_and_reset_prose_fn() {
        assert_eq!(prose("test--value"), "test—value");

        fn custom_hook(text: &str) -> Cow<'_, str> {
            if text == "__custom_hook_probe__" {
                Cow::Borrowed("custom_hook_result")
            } else {
                default_prose(text)
            }
        }

        set_prose_fn(custom_hook);
        assert_eq!(prose("__custom_hook_probe__"), "custom_hook_result");
        assert_eq!(prose("test--value"), "test—value");

        reset_prose_fn();
        assert_eq!(prose("__custom_hook_probe__"), "__custom_hook_probe__");
        assert_eq!(prose("test--value"), "test—value");
    }
}
