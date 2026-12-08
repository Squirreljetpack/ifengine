//! Render every page the chant story registers and grammar-check the prose.
//!
//! Rendering goes through the real game: each registered page is started in a
//! fresh state, its view is rendered, and every interaction on that view is
//! followed one step so that revealed and conditional prose is checked too.
//!
//! `Game::simulate` is deliberately not used as the driver: its depth-first
//! walk stops at every tunnel boundary, and since virtually every chant page
//! ends in a channel or a look-around tunnel, the simulator reaches only a
//! handful of the registered pages. Sweeping the page registry covers all of
//! them.

use std::collections::HashSet;

use harper_core::{
    Dialect, Document,
    linting::{LintGroup, LintKind, Linter},
    spell::FstDictionary,
};
use ifengine::{
    core::{PageHandle, RegisteredPage},
    inventory,
};
use ifengine_core::{
    run::Interactable,
    view::{Object, View},
};

/// Collect the player-facing text of a rendered page.
fn collect_text(
    view: &View,
    out: &mut String,
) {
    for stamped in &view.inner {
        match &stamped.object {
            Object::Paragraph(line, _) => {
                out.push_str(&line.text());
                out.push('\n');
            }
            Object::Choice(arms) => {
                for (_, line) in arms {
                    out.push_str(&line.text());
                    out.push('\n');
                }
            }
            Object::Heading(span, _) => {
                out.push_str(&span.text());
                out.push('\n');
            }
            Object::Note(line, _) => {
                out.push_str(&line.text());
                out.push('\n');
            }
            Object::Embed(view, _) => collect_text(view, out),
            _ => {}
        }
    }
}

struct Checker {
    include_all: bool,
    only_page: Option<String>,
    linter: LintGroup,
    seen_text: HashSet<String>,
    seen_lints: HashSet<(String, String, String)>,
    findings: Vec<(String, u8, String, String)>,
    checked_pages: HashSet<String>,
    renders: usize,
}

impl Checker {
    fn new(
        include_all: bool,
        only_page: Option<String>,
    ) -> Self {
        Self {
            include_all,
            only_page,
            linter: LintGroup::new_curated(FstDictionary::curated(), Dialect::British),
            seen_text: HashSet::new(),
            seen_lints: HashSet::new(),
            findings: Vec::new(),
            checked_pages: HashSet::new(),
            renders: 0,
        }
    }

    fn check(
        &mut self,
        page: &str,
        view: &View,
    ) {
        let mut text = String::new();
        collect_text(view, &mut text);
        if text.trim().is_empty() || !self.seen_text.insert(text.clone()) {
            return;
        }

        self.renders += 1;
        self.checked_pages.insert(page.to_string());

        let document = Document::new_plain_english_curated(&text);
        for lint in self.linter.lint(&document) {
            if !self.include_all && lint.lint_kind == LintKind::Spelling {
                continue;
            }
            if !self.include_all && lint.message.contains("sentence is") {
                continue;
            }
            let snippet: String = text
                .chars()
                .skip(lint.span.start)
                .take(lint.span.end - lint.span.start)
                .collect();
            let snippet = snippet.trim().to_string();
            if snippet.is_empty() {
                continue;
            }
            if self
                .seen_lints
                .insert((page.to_string(), lint.message.clone(), snippet.clone()))
            {
                self.findings
                    .push((page.to_string(), lint.priority, lint.message, snippet));
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let include_all = args.iter().any(|arg| arg == "--all");
    let only_page = args
        .iter()
        .position(|arg| arg == "--page")
        .and_then(|index| args.get(index + 1))
        .cloned();

    let mut checker = Checker::new(include_all, only_page);
    let mut unchecked = 0usize;

    for registered in inventory::iter::<RegisteredPage>() {
        let id = registered.id;
        if !id.starts_with("chant::") {
            continue;
        }
        if let Some(filter) = &checker.only_page
            && !id.contains(filter.as_str())
        {
            continue;
        }

        let handle = (registered.factory)(id.into());
        let Some(page) = handle.as_page::<chant::State>() else {
            unchecked += 1;
            continue;
        };

        let mut game = chant::new();
        game.start_at(id, page);
        let Ok(view) = game.view() else {
            unchecked += 1;
            continue;
        };
        checker.check(id, &view);

        // Follow each interaction one step to catch prose that a click reveals.
        for interactable in view.interactables_flat::<false>() {
            let mut probe = game.clone();
            if probe.interact(interactable).is_err() {
                continue;
            }
            if let Ok(view) = probe.view() {
                checker.check(id, &view);
            }
        }
    }

    checker
        .findings
        .sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.3.cmp(&b.3)));

    for (page, priority, message, snippet) in &checker.findings {
        println!("{page} | p{priority} | {message} | {snippet}");
    }

    eprintln!(
        "\n{} page renders across {} pages ({} pages did not render), {} findings",
        checker.renders,
        checker.checked_pages.len(),
        unchecked,
        checker.findings.len()
    );
}
