use ifengine::View;
use ifengine::view::{Object, SpanVariant};
use ifengine_core::run::Interactable;
use serde_json::json;

pub fn render_view_to_text(
    story: &str,
    status: &[String],
    view: &View,
    verbose: bool,
) -> String {
    let mut out = String::new();

    out.push_str(
        "================================================================================\n",
    );
    out.push_str(&format!("STORY: {story} | PAGE: {}\n", view.pageid.0));
    if !status.is_empty() {
        out.push_str(&status.join(" | "));
        out.push('\n');
    }
    out.push_str(
        "================================================================================\n\n",
    );

    let shown = modal_view(view).unwrap_or(view);
    render_objects_to_text(&shown.inner, &mut out, verbose);

    let interactables = shown.interactables_flat::<false>();
    out.push_str(
        "\n--------------------------------------------------------------------------------\n",
    );
    if interactables.is_empty() {
        out.push_str("NO AVAILABLE INTERACTION: Dead end in game :(\n");
    } else {
        for (i, item) in interactables.iter().enumerate() {
            let kind = match item {
                Interactable::Choice(_, _, _) => " (Choice)",
                Interactable::Span(_, span) => {
                    if verbose {
                        if matches!(span.variant, SpanVariant::Link) {
                            " (Link)"
                        } else {
                            " (Action)"
                        }
                    } else {
                        ""
                    }
                }
            };
            out.push_str(&format!("  [{i}]{kind} {}\n", item.content().trim()));
        }
    }
    out.push_str(
        "================================================================================\n",
    );

    out
}

fn render_objects_to_text(
    objects: &[ifengine::view::StampedObject],
    out: &mut String,
    verbose: bool,
) {
    for stamped in objects {
        match &stamped.object {
            Object::Heading(span, level) => {
                let hashes = "#".repeat((*level).clamp(1, 6) as usize);
                out.push_str(&format!("\n{hashes} {}\n\n", span.text()));
            }
            Object::Paragraph(line, render_data) => {
                let content = line.text();
                if content.trim().is_empty() {
                    continue;
                }
                if let Some(speaker) = render_data.strip_prefix(':') {
                    out.push_str(&format!("[{speaker}] {content}\n\n"));
                } else if *render_data == "modal" || *render_data == "popup" {
                    out.push_str(&format!("[MODAL] {content}\n\n"));
                } else {
                    out.push_str(&format!("{content}\n\n"));
                }
            }
            Object::Choice(choices) => {
                for (_, line) in choices {
                    out.push_str(&format!("• {}\n", line.text()));
                }
                out.push('\n');
            }
            Object::Break => {
                out.push_str("---\n\n");
            }
            Object::Empty(n) => {
                for _ in 0..*n {
                    out.push('\n');
                }
            }
            Object::Note(line, _) => {
                out.push_str(&format!("[Note: {}]\n\n", line.text()));
            }
            Object::Embed(sub_view, render_data) => {
                if verbose {
                    out.push_str(&format!(
                        "[SUB-PAGE: {} (data: '{render_data}')]\n",
                        sub_view.pageid.0
                    ));
                }
                render_objects_to_text(&sub_view.inner, out, verbose);
                if verbose {
                    out.push_str("[END SUB-PAGE]\n");
                }
            }
            Object::Image(img) => {
                out.push_str(&format!("[Image: {}]\n\n", img.alt));
            }
        }
    }
}

/// The sub-view contributed by an open modal embed, if the page has one.
///
/// Modals are nested inside embedding pages (page -> pre-embed -> modal), so the search descends
/// through embedded views.
pub fn modal_view(view: &View) -> Option<&View> {
    view.inner.iter().find_map(|stamped| match &stamped.object {
        Object::Embed(sub_view, data) => {
            if matches!(*data, "modal" | "popup") {
                Some(sub_view)
            } else {
                modal_view(sub_view)
            }
        }
        _ => None,
    })
}

pub fn render_view_to_json(
    story: &str,
    status: &[String],
    view: &View,
) -> serde_json::Value {
    let modal = modal_view(view);
    let shown = modal.unwrap_or(view);
    let mut prose_lines = Vec::new();
    extract_prose(&shown.inner, &mut prose_lines);

    let interactables = shown.interactables_flat::<false>();
    let items: Vec<serde_json::Value> = interactables
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let kind = match item {
                Interactable::Choice(_, _, _) => "choice",
                Interactable::Span(_, span) => {
                    if matches!(span.variant, SpanVariant::Link) {
                        "link"
                    } else {
                        "action"
                    }
                }
            };
            json!({
                "id": i,
                "kind": kind,
                "content": item.content().to_string(),
            })
        })
        .collect();

    json!({
        "story": story,
        "page_id": view.pageid.0.as_ref(),
        "modal": modal.is_some(),
        "status": status,
        "prose": prose_lines,
        "interactables": items,
    })
}

fn extract_prose(
    objects: &[ifengine::view::StampedObject],
    out: &mut Vec<String>,
) {
    for stamped in objects {
        match &stamped.object {
            Object::Heading(span, _) => {
                out.push(span.text().to_string());
            }
            Object::Paragraph(line, render_data) => {
                let content = line.text();
                if let Some(speaker) = render_data.strip_prefix(':') {
                    out.push(format!("[{speaker}] {content}"));
                } else {
                    out.push(content);
                }
            }
            Object::Embed(sub_view, _) => {
                extract_prose(&sub_view.inner, out);
            }
            _ => {}
        }
    }
}
