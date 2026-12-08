/// Helper to convert a string slice or reference to &str without `#[must_use]` warnings.
#[inline(always)]
pub fn as_str(s: &str) -> &str {
    s
}

pub(crate) fn is_attaching_punctuation(c: char) -> bool {
    matches!(
        c,
        ',' | '.'
            | ';'
            | ':'
            | '!'
            | '?'
            | ')'
            | ']'
            | '}'
            | '%'
            | '\''
            | '”'
            | '’'
            | '»'
            | '›'
            | '…'
    )
}

pub(crate) fn is_opening_punctuation(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '“' | '‘' | '«' | '‹')
}

/// Characters which frame a run of text without being part of it, such as the
/// period in `go home.` or the parentheses in `(optional)`.
///
/// [`split_frame`] uses this to peel the surrounding punctuation off a span's
/// content, so renderers can keep link styling inside the frame. Unlike the
/// punctuation that binds spans together, `%` and dashes stay part of the text.
pub fn is_frame_punctuation(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            ',' | '.'
                | ';'
                | ':'
                | '!'
                | '?'
                | ')'
                | ']'
                | '}'
                | '('
                | '['
                | '{'
                | '\''
                | '"'
                | '”'
                | '’'
                | '“'
                | '‘'
                | '»'
                | '›'
                | '«'
                | '‹'
                | '…'
        )
}

/// Splits `s` into the frame punctuation before and after its core text.
///
/// Returns `(head, core, tail)`, where `head` and `tail` hold only characters
/// matching [`is_frame_punctuation`]. Input made up entirely of framing returns
/// `("", s, "")`.
pub fn split_frame(s: &str) -> (&str, &str, &str) {
    let rest = s.trim_start_matches(is_frame_punctuation);
    let core = rest.trim_end_matches(is_frame_punctuation);
    if core.is_empty() {
        return ("", s, "");
    }

    let start = s.len() - rest.len();
    (&s[..start], core, &rest[core.len()..])
}

/// trim start and end of each line, and empty lines around
pub fn trim_lines(s: &str) -> String {
    let lines: Vec<&str> = s
        .lines()
        .map(str::trim) // trim each line
        .collect();

    let start = lines.iter().position(|line| !line.is_empty()).unwrap_or(0);
    let end = lines.iter().rposition(|line| !line.is_empty()).unwrap_or(0);

    lines[start..=end].join("\n")
}

/// Splits `s` into alternating plain/link parts: even indices are plain text, odd indices
/// are `[link]` targets. `[[` and `]]` are literal bracket escapes.
///
/// An unclosed `[` treats the trailing text as a target; an unclosed `]` before any `[`
/// treats the leading text as a target.
pub fn split_braced(s: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut buf = String::new();
    let mut chars = s.chars().peekable();
    let mut inside = false;

    // Check if there is an unclosed `[` with no matching `]` after it,
    // or an unclosed `]` at the start with no preceding `[`.
    let starts_with_unclosed_close = if let Some(close_idx) = s.find(']') {
        match s.find('[') {
            Some(open_idx) => close_idx < open_idx,
            None => true,
        }
    } else {
        false
    };

    if starts_with_unclosed_close {
        // Treat the opening portion up to `]` as braced. The empty leading part keeps the
        // even/odd outside/inside parity contract expected by consumers.
        result.push(String::new());
        inside = true;
    }

    while let Some(c) = chars.next() {
        if c == '[' {
            if chars.peek() == Some(&'[') {
                chars.next();
                buf.push('[');
            } else if !inside {
                result.push(buf.clone());
                buf.clear();
                inside = true;
            } else {
                buf.push(c);
            }
        } else if c == ']' {
            if chars.peek() == Some(&']') {
                chars.next();
                buf.push(']');
            } else if inside {
                result.push(buf.clone());
                buf.clear();
                inside = false;
            } else {
                buf.push(c);
            }
        } else {
            buf.push(c);
        }
    }

    if !buf.is_empty() {
        result.push(buf);
    }

    result
}

pub fn find_hash_match<I, S>(
    strings: I,
    target: u64,
) -> Option<S>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    strings
        .into_iter()
        .find(|s| const_fnv1a_hash::fnv1a_hash_str_64(s.as_ref()) == target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_split_braced_and_skip_empty() {
        assert_eq!(
            split_braced("Go to [forest] or [inn]"),
            vec!["Go to ", "forest", " or ", "inn"]
        );
        assert_eq!(
            split_braced("Literal [[bracket]] test [link]"),
            vec!["Literal [bracket] test ", "link"]
        );
        assert_eq!(
            split_braced("unclosed [left end"),
            vec!["unclosed ", "left end"]
        );
        // A `]` before any `[` opens a braced section at the start of the string; the empty
        // leading part preserves the even/odd outside/inside parity.
        let parts = split_braced("a] b [c]");
        assert_eq!(parts, vec!["", "a", " b ", "c"]);
        assert_eq!(parts[1], "a");
        assert_eq!(parts[3], "c");
        assert_eq!(
            split_braced("unclosed right end] after"),
            vec!["", "unclosed right end", " after"]
        );
    }
}
