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
//!
//! Findings that have been reviewed and accepted are listed in
//! `story/chant/grammar-baseline.txt` and are not printed. Pass `--update` to
//! add the current findings to that file.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use harper_core::{
    Dialect, Document,
    linting::{LintGroup, LintKind, Linter},
    spell::FstDictionary,
};
use ifengine::{core::RegisteredPage, inventory};
use ifengine_core::view::{Object, View};
use serde::{Deserialize, Serialize};

/// A finding is keyed by the page that rendered it, the lint message and the
/// matched text. The priority is stored for reference but is not part of the
/// identity.
type Key = (String, String, String);
type Finding = (String, u8, String, String);

#[derive(Serialize, Deserialize)]
struct BaselineEntry {
    page: String,
    #[serde(default)]
    priority: u8,
    message: String,
    snippet: String,
}

fn baseline_file() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the cli crate lives inside the workspace")
        .join("story/chant/grammar-baseline.txt")
}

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

fn load_baseline(path: &Path) -> HashMap<Key, u8> {
    let Ok(text) = fs::read_to_string(path) else {
        return HashMap::new();
    };

    let mut entries = HashMap::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let entry: BaselineEntry = match serde_json::from_str(line) {
            Ok(entry) => entry,
            Err(err) => {
                eprintln!("warning: {}:{}: {err}", path.display(), index + 1);
                continue;
            }
        };
        entries.insert((entry.page, entry.message, entry.snippet), entry.priority);
    }
    entries
}

fn write_baseline(
    path: &Path,
    entries: &HashMap<Key, u8>,
) -> std::io::Result<()> {
    let mut lines: Vec<_> = entries.iter().collect();
    lines.sort_by(|a, b| a.0.cmp(b.0));

    let mut out = String::from("# Accepted grammar findings. One JSON object per line.\n");
    for ((page, message, snippet), priority) in lines {
        let entry = BaselineEntry {
            page: page.clone(),
            priority: *priority,
            message: message.clone(),
            snippet: snippet.clone(),
        };
        let line = serde_json::to_string(&entry).map_err(std::io::Error::other)?;
        out.push_str(&line);
        out.push('\n');
    }
    fs::write(path, out)
}

struct Checker {
    include_all: bool,
    linter: LintGroup,
    seen_text: HashSet<String>,
    seen_lints: HashSet<Key>,
    findings: Vec<Finding>,
    checked_pages: HashSet<String>,
    renders: usize,
    baseline: HashMap<Key, u8>,
    ignored: usize,
}

impl Checker {
    fn new(
        include_all: bool,
        baseline: HashMap<Key, u8>,
    ) -> Self {
        Self {
            include_all,
            linter: LintGroup::new_curated(FstDictionary::curated(), Dialect::British),
            seen_text: HashSet::new(),
            seen_lints: HashSet::new(),
            findings: Vec::new(),
            checked_pages: HashSet::new(),
            renders: 0,
            baseline,
            ignored: 0,
        }
    }

    fn check(
        &mut self,
        view: &View,
    ) {
        let mut text = String::new();
        collect_text(view, &mut text);
        if text.trim().is_empty() || !self.seen_text.insert(text.clone()) {
            return;
        }

        self.renders += 1;
        let page = view.name().to_string();
        self.checked_pages.insert(page.clone());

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
            let key = (page.clone(), lint.message.clone(), snippet.clone());
            if !self.seen_lints.insert(key.clone()) {
                continue;
            }
            if self.baseline.contains_key(&key) {
                self.ignored += 1;
                continue;
            }
            self.findings
                .push((page.clone(), lint.priority, lint.message, snippet));
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let include_all = args.iter().any(|arg| arg == "--all");
    let update = args.iter().any(|arg| arg == "--update");
    let only_page = args
        .iter()
        .position(|arg| arg == "--page")
        .and_then(|index| args.get(index + 1))
        .cloned();

    let baseline_path = baseline_file();
    let baseline = load_baseline(&baseline_path);
    let mut checker = Checker::new(include_all, baseline);
    let mut unchecked = 0usize;

    for registered in inventory::iter::<RegisteredPage>() {
        let id = registered.id;
        if !id.starts_with("chant::") {
            continue;
        }
        if let Some(filter) = &only_page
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
        checker.check(&view);

        // Follow each interaction one step to catch prose that a click reveals.
        for interactable in view.interactables_flat::<false>() {
            let mut probe = game.clone();
            if probe.interact(interactable).is_err() {
                continue;
            }
            if let Ok(view) = probe.view() {
                checker.check(&view);
            }
        }
    }

    checker
        .findings
        .sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.3.cmp(&b.3)));

    for (page, priority, message, snippet) in &checker.findings {
        println!("{page} | p{priority} | {message} | {snippet}");
    }

    if update {
        let mut entries = checker.baseline.clone();
        for (page, priority, message, snippet) in &checker.findings {
            entries.insert((page.clone(), message.clone(), snippet.clone()), *priority);
        }
        match write_baseline(&baseline_path, &entries) {
            Ok(()) => eprintln!(
                "baseline: {} entries written to {}",
                entries.len(),
                baseline_path.display()
            ),
            Err(err) => {
                eprintln!("error: could not write {}: {err}", baseline_path.display());
                std::process::exit(1);
            }
        }
    }

    eprintln!(
        "\n{} page renders across {} pages ({} pages did not render), {} findings ({} ignored)",
        checker.renders,
        checker.checked_pages.len(),
        unchecked,
        checker.findings.len(),
        checker.ignored,
    );
}
