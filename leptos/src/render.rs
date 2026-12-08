//! Helper functions for rendering styles, modifiers, and header metadata.

use ifengine::view::{Modifier, Span, SpanVariant};

/// Converts [`Modifier`] bitflags and custom span inline styles to a CSS style string.
pub fn span_to_css_style(span: &Span) -> String {
    let mut styles = Vec::new();
    let m = span.modifiers;

    if m.contains(Modifier::BOLD) {
        styles.push("font-weight: bold;".to_string());
    }
    if m.contains(Modifier::ITALIC) {
        styles.push("font-style: italic;".to_string());
    }
    if m.contains(Modifier::DIM) || matches!(span.variant, SpanVariant::Muted) {
        styles.push("opacity: 0.65;".to_string());
    }
    if m.contains(Modifier::STRIKETHROUGH) {
        styles.push("text-decoration: line-through;".to_string());
    }
    if m.contains(Modifier::HIDDEN) {
        styles.push("display: none;".to_string());
    }
    if m.contains(Modifier::SUPER_SCRIPT) {
        styles.push("vertical-align: super; font-size: 0.8em;".to_string());
    }
    if m.contains(Modifier::SUBSCRIPT) {
        styles.push("vertical-align: sub; font-size: 0.8em;".to_string());
    }

    if matches!(span.variant, SpanVariant::Secondary) {
        styles.push("color: var(--color-secondary, #adb5bd);".to_string());
    }

    // Custom inline style map
    for (k, v) in &span.style {
        match k.as_str() {
            "color" => styles.push(format!("color: {v};")),
            "background" => styles.push(format!("background-color: {v};")),
            "font-size" => styles.push(format!("font-size: {v};")),
            _ => styles.push(format!("{k}: {v};")),
        }
    }

    styles.join(" ")
}

/// Generates the CSS class string for a span.
pub fn span_classes(
    span: &Span,
    extra_classes: &[&str],
) -> String {
    let mut classes = span.classes.clone();

    match span.variant {
        SpanVariant::Link => classes.push("variant-link".into()),
        SpanVariant::Muted => classes.push("variant-muted".into()),
        SpanVariant::Secondary => classes.push("variant-secondary".into()),
        SpanVariant::None => {}
    }

    if span.active() {
        classes.push("interactive-action".into());
    }

    // Underlines are drawn on the text run inside the span so that the
    // punctuation framing it stays clear.
    if span.modifiers.contains(Modifier::UNDERLINE) {
        classes.push("span-underline".into());
    }

    for &extra in extra_classes {
        classes.push(extra.into());
    }

    classes.join(" ")
}
