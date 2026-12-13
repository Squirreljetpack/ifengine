//! Transition plan construction.
//!
//! A plan is built once per rendered view, walking it in render order. For every
//! element the frontend can name, the plan records identity, content hash, authored
//! timing and a geometry kind. `changed` reports new or rewritten content, while
//! `entering` marks first sight only and gates authored entrance pacing. Backends
//! never parse authored transition classes and never trust either flag, they compare
//! the live DOM against their own pre-update snapshot using the plan's hash and
//! pixel tolerance, so an entry that merely moved does not flash.

use std::collections::{HashMap, HashSet};

use ifengine::PageKey;
use ifengine::view::{Line, Object, Span, StampedObject, View};
use serde::Serialize;

use super::scheduler::{read_css_offset_ms, read_css_time_ms};
use super::{
    TransitionManager, choice_item_parent_id, effective_transition_classes,
    parse_transition_classes,
};
use crate::consts::{
    AUTO_SPAN_TRANSITIONS, CROSSFADE_REFLOW, MAX_Y_SLIDE_PX, REFLOW_TOLERANCE_PX,
    SECONDARY_FADE_USES_REFLOW_DURATION, SYMMETRIC_CROSSFADE,
};

/// Hash-based classification for an item, before any geometry upgrade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Fade,
    Reflow,
}

impl Effect {
    pub fn from_changed(changed: bool) -> Self {
        if changed { Self::Fade } else { Self::Reflow }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fade => "fade",
            Self::Reflow => "reflow",
        }
    }
}

/// The geometry family of a named element, used by the clone backend to decide
/// between sliding (block-level images) and fading (inline text, spacers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    /// Inline content (spans).
    Span,
    /// Block-level image wrapper: transform FLIP is safe.
    Image,
    /// Contentless spacer (`<hr>`, empty): never animated.
    Spacer,
    /// Tracked container without a `view-transition-name` (paragraphs, choices, embeds).
    Block,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Span => "span",
            Self::Image => "image",
            Self::Spacer => "spacer",
            Self::Block => "block",
        }
    }
}

/// Authored timing resolved from `in-*` / `out-*` classes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timing {
    pub in_delay: u64,
    pub fade_in: Option<u64>,
    pub out_delay: Option<u64>,
    pub fade_out: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FadeDirection {
    In,
    Out,
}

/// One `::view-transition-{new,old}(.{token})` duration override.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DurationRule {
    pub token: String,
    pub direction: FadeDirection,
    pub duration_ms: u64,
}

/// A single named or tracked element in a rendered view.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemPlan {
    /// Identity key; only used for Rust-side lookup.
    #[serde(skip)]
    pub id: PageKey,
    /// `view-transition-name` value, absent for tracked containers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Content hash; serialized as a string so JS never loses precision.
    #[serde(serialize_with = "serialize_hash")]
    pub hash: u64,
    /// New or rewritten content since the item was last rendered on this page.
    pub changed: bool,
    /// First sight of this item on its page. Authored entrance delays gate on this, so
    /// rewriting the content of a visible item never re-runs its entrance pacing.
    pub entering: bool,
    pub effect: Effect,
    pub kind: ItemKind,
    /// Authored `in-*` / `out-*` tokens (only carried by changed items in VT classes).
    pub tokens: Vec<String>,
    pub timing: Timing,
    /// Effective fade-in duration when the item carries an `in*` token.
    pub fade_in_ms: Option<u64>,
    /// Effective fade-out duration when the item carries an `out*` token.
    pub fade_out_ms: Option<u64>,
    #[serde(default)]
    pub is_new_block: bool,
}

impl ItemPlan {
    /// Whether the author named an `in*` token, which pins the entrance delay.
    pub fn is_authored_in(&self) -> bool {
        self.tokens
            .iter()
            .any(|t| t == "in" || t.starts_with("in-"))
    }

    /// Whether this item fades in on the shared `--primary-in-delay` offset: a named,
    /// changed element that is neither a whole new block waiting out the reflow nor
    /// pinned by an authored `in-*` token. Spacers never animate.
    fn fades_in_at_primary_offset(&self) -> bool {
        self.name.is_some()
            && self.effect == Effect::Fade
            && self.kind != ItemKind::Spacer
            && !self.is_new_block
            && !self.is_authored_in()
    }
}

fn serialize_hash<S: serde::Serializer>(
    hash: &u64,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&hash.to_string())
}

/// A complete transition plan for one rendered view.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitionPlan {
    pub items: Vec<ItemPlan>,
    pub tolerance_px: f64,
    /// Vertical distance past which a moved element fades instead of sliding; `null`
    /// lets it travel any distance.
    pub max_y_slide_px: Option<f64>,
    pub secondary_reflow_duration: u64,
    /// Fade lengths for a secondary batch: `--default-fade-in`/`out`, or the reflow
    /// duration when [`SECONDARY_FADE_USES_REFLOW_DURATION`] is on. Authored `-{t}`
    /// durations still win per item; these time the unauthored fades.
    pub secondary_fade_in: u64,
    pub secondary_fade_out: u64,
    pub secondary_offset_for_reflow: i64,
    pub secondary_offset_for_fade_in: i64,
    /// Delay before the reflow phase starts, shortened together with the entrances when
    /// nothing leaves, so every stage keeps its spacing relative to the ones before it.
    pub primary_reflow_offset: u64,
    pub primary_in_delay: u64,
    pub primary_block_in_delay: u64,
    /// Whether the upcoming render replaces or removes anything that is currently on
    /// screen. A rewritten item keeps its identity but still leaves an old snapshot
    /// behind, so it opens an exit phase too; only first-sight items have nothing to
    /// fade out. Without an exit phase the primary phases start one reflow offset
    /// earlier instead of waiting out an exit that is not there.
    pub has_exits: bool,
    pub crossfade_reflow: bool,
    pub symmetric_crossfade: bool,
    #[serde(skip)]
    pub duration_rules: Vec<DurationRule>,
    #[serde(skip)]
    lookup: HashMap<PageKey, usize>,
}

/// Fade length for one secondary direction, from the stylesheet defaults or the
/// slide's own length when [`SECONDARY_FADE_USES_REFLOW_DURATION`] is on.
fn secondary_fade(
    duration: u64,
    reflow: u64,
) -> u64 {
    if SECONDARY_FADE_USES_REFLOW_DURATION {
        reflow
    } else {
        duration
    }
}

impl Default for TransitionPlan {
    fn default() -> Self {
        let defaults = PlanDefaults::default();
        Self {
            items: Vec::new(),
            tolerance_px: REFLOW_TOLERANCE_PX,
            max_y_slide_px: MAX_Y_SLIDE_PX,
            secondary_reflow_duration: defaults.secondary_reflow_duration,
            secondary_fade_in: secondary_fade(
                defaults.default_fade_in,
                defaults.secondary_reflow_duration,
            ),
            secondary_fade_out: secondary_fade(
                defaults.default_fade_out,
                defaults.secondary_reflow_duration,
            ),
            secondary_offset_for_reflow: defaults.secondary_offset_for_reflow,
            secondary_offset_for_fade_in: defaults.secondary_offset_for_fade_in,
            primary_reflow_offset: defaults.primary_reflow_offset,
            primary_in_delay: defaults.primary_in_delay,
            primary_block_in_delay: defaults.primary_block_in_delay,
            has_exits: false,
            crossfade_reflow: CROSSFADE_REFLOW,
            symmetric_crossfade: SYMMETRIC_CROSSFADE,
            duration_rules: Vec::new(),
            lookup: HashMap::new(),
        }
    }
}

impl TransitionPlan {
    /// Returns the plan entry for `id` when its hash matches the caller's.
    pub fn entry(
        &self,
        id: PageKey,
        hash: u64,
    ) -> Option<&ItemPlan> {
        let &index = self.lookup.get(&id)?;
        let entry = &self.items[index];
        (entry.hash == hash).then_some(entry)
    }
}

/// CSS-owned fallback durations, read once per plan build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PlanDefaults {
    pub default_fade_in: u64,
    pub default_fade_out: u64,
    /// How long the secondary slide runs; the fade tiers use `default_fade_*`
    /// unless [`SECONDARY_FADE_USES_REFLOW_DURATION`] swaps them for this.
    pub secondary_reflow_duration: u64,
    /// Negative offsets: each secondary tier starts this many milliseconds before
    /// the previous one ends — the slide before the fade-outs, the fade-ins before
    /// the slide. A collapsed tier drops its offset and hands over immediately.
    pub secondary_offset_for_reflow: i64,
    pub secondary_offset_for_fade_in: i64,
    /// Wait before the reflow phase starts; entrance delays shorten by this much when
    /// nothing leaves, since only the exit phase is being waited out.
    pub primary_reflow_offset: u64,
    pub primary_in_delay: u64,
    pub primary_block_in_delay: u64,
}

impl PlanDefaults {
    /// Reads the schedule from the stylesheet, falling back to the `consts` defaults.
    pub(crate) fn from_css() -> Self {
        let fallback = Self::default();
        Self {
            default_fade_in: read_css_time_ms("--default-fade-in", fallback.default_fade_in),
            default_fade_out: read_css_time_ms("--default-fade-out", fallback.default_fade_out),
            secondary_reflow_duration: read_css_time_ms(
                "--secondary-reflow-duration",
                fallback.secondary_reflow_duration,
            ),
            secondary_offset_for_reflow: read_css_offset_ms(
                "--secondary-offset-for-reflow",
                fallback.secondary_offset_for_reflow,
            ),
            secondary_offset_for_fade_in: read_css_offset_ms(
                "--secondary-offset-for-fade-in",
                fallback.secondary_offset_for_fade_in,
            ),
            primary_reflow_offset: read_css_time_ms(
                "--primary-reflow-offset",
                fallback.primary_reflow_offset,
            ),
            primary_in_delay: read_css_time_ms("--primary-in-delay", fallback.primary_in_delay),
            primary_block_in_delay: read_css_time_ms(
                "--primary-block-in-delay",
                fallback.primary_block_in_delay,
            ),
        }
    }
}

/// Builds a plan for `view`, recording content-change state in `manager`.
pub(crate) fn build(
    view: &View,
    manager: &mut TransitionManager,
) -> TransitionPlan {
    build_with(view, manager, PlanDefaults::from_css())
}

/// Builds a plan with caller-supplied defaults (unit-testable without a DOM).
pub(crate) fn build_with(
    view: &View,
    manager: &mut TransitionManager,
    defaults: PlanDefaults,
) -> TransitionPlan {
    let page_seen_before = manager.has_seen_page();
    let mut builder = Builder {
        manager,
        items: Vec::new(),
        lookup: HashMap::new(),
        classes: HashSet::new(),
        defaults,
        page_seen_before,
    };
    builder.view(view);
    let duration_rules = builder.duration_rules();

    // Items recorded for this page that the new view no longer contains are about to
    // leave, so the entrance phase has an exit to wait on. A named item rewritten in
    // place leaves its old snapshot behind just the same: that copy fades out over the
    // whole exit phase, so the replacement must not start fading in before it is gone.
    // Tracked containers carry no view-transition-name and are never snapshotted. With
    // nothing leaving, the whole primary schedule starts one reflow offset earlier: the
    // reflow and the span entrance move together, so the stages keep their spacing
    // relative to one another and only the empty exit phase is dropped. A whole new
    // block then has nothing to hold back for and enters with the spans.
    let has_exits = builder
        .manager
        .has_seen_outside(|id| builder.lookup.contains_key(&id))
        || builder
            .items
            .iter()
            .any(|item| item.changed && !item.entering && item.name.is_some());
    let shift = if has_exits {
        0
    } else {
        defaults.primary_reflow_offset
    };
    // A whole new block holds back so the departing copy of the page it replaced is gone
    // before it appears, and so it lands after the non-block fade-ins it accompanies.
    // With nothing fading out there is no copy to wait for, and with no non-block fade-in
    // there is no entrance to stagger against: either way the block enters on the shared
    // primary in-delay instead of waiting out the reflow.
    let has_fade_ins = builder
        .items
        .iter()
        .any(ItemPlan::fades_in_at_primary_offset);
    let block_in_delay = if has_exits && has_fade_ins {
        defaults.primary_block_in_delay
    } else {
        defaults.primary_in_delay
    };
    let mut items = builder.items;
    for item in &mut items {
        // Authored `in-*` tokens name their own delay and stay untouched.
        if item.is_authored_in() {
            continue;
        }
        let base = if item.is_new_block {
            block_in_delay
        } else {
            item.timing.in_delay
        };
        item.timing.in_delay = base.saturating_sub(shift);
    }

    TransitionPlan {
        items,
        tolerance_px: REFLOW_TOLERANCE_PX,
        max_y_slide_px: MAX_Y_SLIDE_PX,
        secondary_reflow_duration: defaults.secondary_reflow_duration,
        secondary_fade_in: secondary_fade(
            defaults.default_fade_in,
            defaults.secondary_reflow_duration,
        ),
        secondary_fade_out: secondary_fade(
            defaults.default_fade_out,
            defaults.secondary_reflow_duration,
        ),
        secondary_offset_for_reflow: defaults.secondary_offset_for_reflow,
        secondary_offset_for_fade_in: defaults.secondary_offset_for_fade_in,
        primary_reflow_offset: defaults.primary_reflow_offset.saturating_sub(shift),
        primary_in_delay: defaults.primary_in_delay.saturating_sub(shift),
        primary_block_in_delay: block_in_delay.saturating_sub(shift),
        has_exits,
        crossfade_reflow: CROSSFADE_REFLOW,
        symmetric_crossfade: SYMMETRIC_CROSSFADE,
        duration_rules,
        lookup: builder.lookup,
    }
}

struct Builder<'a> {
    manager: &'a mut TransitionManager,
    items: Vec<ItemPlan>,
    lookup: HashMap<PageKey, usize>,
    classes: HashSet<String>,
    defaults: PlanDefaults,
    page_seen_before: bool,
}

impl Builder<'_> {
    fn view(
        &mut self,
        view: &View,
    ) {
        for stamped in &view.inner {
            self.object(stamped);
        }
    }

    fn object(
        &mut self,
        stamped: &StampedObject,
    ) {
        let is_block_delayed = match &stamped.object {
            Object::Paragraph(line, _) | Object::Note(line, _) => super::is_line_delayed(line),
            Object::Choice(choices) => {
                !choices.is_empty() && choices.iter().all(|(_, l)| super::is_line_delayed(l))
            }
            Object::Heading(span, _) => {
                parse_transition_classes(&span.classes)
                    .in_delay
                    .unwrap_or(0)
                    > 0
            }
            _ => false,
        };
        // First sight decides whether authored entrance pacing runs at all; only a new
        // delayed item defers being marked seen, because its gate keeps it out of the
        // DOM until the delay elapses. Rewritten content on a visible item is immediate.
        let entering = stamped
            .id
            .is_some_and(|id| !self.manager.was_seen(Some(id)));
        let changed = self.manager.is_content_changed_delayed(
            stamped.id,
            stamped.content_hash(),
            entering && is_block_delayed,
        );

        match &stamped.object {
            Object::Paragraph(line, _) => {
                self.track(stamped.id, stamped.content_hash(), changed, entering);
                self.line(line, stamped.id, entering, is_block_delayed);
            }
            Object::Choice(choices) => {
                let key = stamped.id.unwrap_or(0);
                self.track(stamped.id, 0, changed, entering);
                for (index, line) in choices {
                    self.line(
                        line,
                        Some(choice_item_parent_id(key, *index)),
                        entering,
                        is_block_delayed,
                    );
                }
            }
            Object::Image(_) => {
                self.named(
                    stamped.id,
                    stamped.content_hash(),
                    changed,
                    entering,
                    ItemKind::Image,
                    vec![],
                );
            }
            Object::Heading(span, _) => {
                self.track(stamped.id, stamped.content_hash(), changed, entering);
                self.span(span, &[], entering, is_block_delayed);
            }
            Object::Break | Object::Empty(_) => {
                self.named(
                    stamped.id,
                    stamped.content_hash(),
                    changed,
                    entering,
                    ItemKind::Spacer,
                    vec![],
                );
            }
            Object::Note(line, _) => {
                self.track(stamped.id, stamped.content_hash(), changed, entering);
                self.line(line, stamped.id, entering, is_block_delayed);
            }
            Object::Embed(view, _) => {
                self.track(stamped.id, stamped.content_hash(), changed, entering);
                self.view(view);
            }
        }
    }

    fn line(
        &mut self,
        line: &Line,
        parent_id: Option<PageKey>,
        block_entering: bool,
        is_block_delayed: bool,
    ) {
        self.collect_classes(&line.classes);
        let parent = parent_id.unwrap_or(0);
        let mut spans = line.spans.clone();
        if AUTO_SPAN_TRANSITIONS {
            crate::components::line::assign_auto_keys(&mut spans, parent);
        }
        for span in spans {
            if span.content.is_empty() && !span.active() {
                continue;
            }
            self.span(&span, &line.classes, block_entering, is_block_delayed);
        }
    }

    fn span(
        &mut self,
        span: &Span,
        line_classes: &[String],
        block_entering: bool,
        is_block_delayed: bool,
    ) {
        self.collect_classes(&span.classes);
        let Some(id) = span.id else { return };
        let hash = span.content_hash();
        // Inherited line tokens pace the line's entrance only. On a rewrite of visible
        // content the span keeps its own tokens, and the change classification drives it.
        let inherited: &[String] = if block_entering { line_classes } else { &[] };
        let tokens = effective_transition_classes(&span.classes, inherited);
        let config = parse_transition_classes(&tokens);
        // Only an element that hides itself behind a delay may defer being marked seen:
        // a delayed block (gated in `ObjectView`/`ChoiceView`) or a span entering with
        // its own `in-*` token. Otherwise the new hash is recorded on this render.
        let own_delay = parse_transition_classes(&span.classes)
            .in_delay
            .unwrap_or(0)
            > 0;
        let entering = !self.manager.was_seen(Some(id));
        let defer_seen = (is_block_delayed && block_entering) || (own_delay && entering);
        let changed = self
            .manager
            .is_content_changed_delayed(Some(id), hash, defer_seen);

        let is_new_block = self.page_seen_before && block_entering;
        let in_delay = match config.in_delay {
            Some(d) => d,
            None if is_new_block => self.defaults.primary_block_in_delay,
            None => 0,
        };

        let timing = Timing {
            in_delay,
            fade_in: config.fade_in,
            out_delay: config.out_delay,
            fade_out: config.fade_out,
        };
        let (fade_in_ms, fade_out_ms) = resolve_fades(&config, self.defaults);
        self.push(ItemPlan {
            id,
            name: Some(format!("item-{id}")),
            hash,
            changed,
            entering,
            effect: Effect::from_changed(changed),
            kind: ItemKind::Span,
            tokens,
            timing,
            fade_in_ms,
            fade_out_ms,
            is_new_block,
        });
    }

    fn named(
        &mut self,
        id: Option<PageKey>,
        hash: u64,
        changed: bool,
        entering: bool,
        kind: ItemKind,
        tokens: Vec<String>,
    ) {
        let Some(id) = id else { return };
        self.push(ItemPlan {
            id,
            name: Some(format!("item-{id}")),
            hash,
            changed,
            entering,
            effect: Effect::from_changed(changed),
            kind,
            tokens,
            timing: Timing::default(),
            fade_in_ms: None,
            fade_out_ms: None,
            is_new_block: false,
        });
    }

    fn track(
        &mut self,
        id: Option<PageKey>,
        hash: u64,
        changed: bool,
        entering: bool,
    ) {
        let Some(id) = id else { return };
        self.push(ItemPlan {
            id,
            name: None,
            hash,
            changed,
            entering,
            effect: Effect::from_changed(changed),
            kind: ItemKind::Block,
            tokens: vec![],
            timing: Timing::default(),
            fade_in_ms: None,
            fade_out_ms: None,
            is_new_block: false,
        });
    }

    fn push(
        &mut self,
        item: ItemPlan,
    ) {
        if let Some(&index) = self.lookup.get(&item.id) {
            self.items[index] = item;
        } else {
            self.lookup.insert(item.id, self.items.len());
            self.items.push(item);
        }
    }

    fn collect_classes(
        &mut self,
        classes: &[String],
    ) {
        for class in classes {
            if super::is_transition_token(class) {
                self.classes.insert(class.trim().to_string());
            }
        }
    }

    fn duration_rules(&self) -> Vec<DurationRule> {
        let mut rules = Vec::new();
        for token in &self.classes {
            let config = parse_transition_classes(std::slice::from_ref(token));
            if let Some(duration_ms) = config.fade_in {
                rules.push(DurationRule {
                    token: token.clone(),
                    direction: FadeDirection::In,
                    duration_ms,
                });
            }
            if let Some(duration_ms) = config.fade_out {
                rules.push(DurationRule {
                    token: token.clone(),
                    direction: FadeDirection::Out,
                    duration_ms,
                });
            }
        }
        rules
    }
}

fn resolve_fades(
    config: &super::TransitionConfig,
    defaults: PlanDefaults,
) -> (Option<u64>, Option<u64>) {
    (
        config
            .has_in
            .then(|| config.fade_in.unwrap_or(defaults.default_fade_in)),
        config
            .has_out
            .then(|| config.fade_out.unwrap_or(defaults.default_fade_out)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ifengine::core::PageId;
    use ifengine::view::{Line, Object, Span, StampedObject, View};

    fn line_with(
        spans: Vec<Span>,
        classes: &[&str],
    ) -> Line {
        Line {
            spans,
            classes: classes.iter().map(|c| c.to_string()).collect(),
            ..Default::default()
        }
    }

    fn view_of(objects: Vec<StampedObject>) -> View {
        let mut view = View::new(PageId("page".into()));
        view.inner = objects;
        view
    }

    fn manager() -> TransitionManager {
        TransitionManager::new(PageId("page".into()))
    }

    fn plan_of(
        view: &View,
        manager: &mut TransitionManager,
    ) -> TransitionPlan {
        build_with(view, manager, PlanDefaults::default())
    }

    #[test]
    fn heading_spans_and_spacers_are_planned() {
        let view = view_of(vec![
            StampedObject::new(Object::Heading(Span::new("title").with_id(9), 1)).with_id(99),
            StampedObject::new(Object::Break).with_id(1),
            StampedObject::new(Object::Empty(2)).with_id(2),
        ]);
        let plan = plan_of(&view, &mut manager());

        assert!(plan.entry(9, Span::new("title").content_hash()).is_some());
        assert_eq!(
            plan.entry(9, 0).map(|e| e.kind),
            None,
            "hash mismatch must not resolve"
        );
        assert!(plan.entry(1, 1).is_some_and(|e| e.kind == ItemKind::Spacer));
        assert!(plan.entry(2, 4).is_some_and(|e| e.kind == ItemKind::Spacer));
        // Wrapped-line spans were never touched, so they are absent.
        assert!(plan.entry(11, 0).is_none());
        assert!(plan.entry(12, 0).is_none());
    }

    #[test]
    fn first_sight_is_fade_and_second_sight_is_reflow() {
        let make_view = || {
            view_of(vec![StampedObject::new(Object::Paragraph(
                line_with(vec![Span::new("alpha").with_id(7)], &[]),
                "",
            ))])
        };
        let mut manager = manager();

        let plan = plan_of(&make_view(), &mut manager);
        assert!(
            plan.entry(7, Span::new("alpha").content_hash())
                .unwrap()
                .changed
        );
        assert_eq!(
            plan.entry(7, Span::new("alpha").content_hash())
                .unwrap()
                .effect,
            Effect::Fade
        );

        let plan = plan_of(&make_view(), &mut manager);
        let entry = plan.entry(7, Span::new("alpha").content_hash()).unwrap();
        assert!(!entry.changed);
        assert_eq!(entry.effect, Effect::Reflow);
    }

    #[test]
    fn changed_hash_is_fade_even_with_same_geometry() {
        let mut manager = manager();
        let first = view_of(vec![StampedObject::new(Object::Paragraph(
            line_with(vec![Span::new("alpha").with_id(7)], &[]),
            "",
        ))]);
        let second = view_of(vec![StampedObject::new(Object::Paragraph(
            line_with(vec![Span::new("beta").with_id(7)], &[]),
            "",
        ))]);

        plan_of(&first, &mut manager);
        let plan = plan_of(&second, &mut manager);

        let entry = plan.entry(7, Span::new("beta").content_hash()).unwrap();
        assert!(entry.changed);
        assert_eq!(entry.effect, Effect::Fade);
        assert!(entry.fade_in_ms.is_none(), "no authored in-* token");
    }

    #[test]
    fn rewriting_a_visible_delayed_block_does_not_re_enter() {
        let mut manager = manager();
        // Spans without an explicit id hash by content, so the block hash tracks a
        // rewritten line (the auto-key path every `p!` line takes).
        let block = |text: &str| {
            view_of(vec![
                StampedObject::new(Object::Paragraph(
                    line_with(vec![Span::new(text)], &["in-1500"]),
                    "",
                ))
                .with_id(5),
            ])
        };

        // First sight: the block enters behind its authored delay and is not yet seen.
        let first = block("alpha");
        let plan = plan_of(&first, &mut manager);
        let entry = plan.entry(5, first.inner[0].content_hash()).unwrap();
        assert!(entry.entering && entry.changed);
        assert!(!manager.was_seen(Some(5)));

        // Once the gate fired the block is on screen; rewriting its content refreshes it
        // in place instead of re-running the entrance delay.
        manager.mark_seen(Some(5), entry.hash);
        let second = block("beta");
        let plan = plan_of(&second, &mut manager);
        let entry = plan.entry(5, second.inner[0].content_hash()).unwrap();
        assert!(!entry.entering, "rewritten content must not re-enter");
        assert!(
            entry.changed,
            "the new content still classifies as a change"
        );
        assert!(
            manager.was_seen(Some(5)),
            "the new hash is recorded immediately"
        );
    }

    #[test]
    fn choice_arm_parent_ids_match_choice_view() {
        let key: PageKey = 0x0000_0000_0000_0040;
        let view = view_of(vec![
            StampedObject::new(Object::Choice(vec![(
                3,
                line_with(vec![Span::new("arm").with_id(21)], &[]),
            )]))
            .with_id(key),
        ]);
        let plan = plan_of(&view, &mut manager());

        // The container is tracked without a name; the arm span keeps its explicit id.
        let container = plan.entry(key, 0).unwrap();
        assert!(container.name.is_none());
        assert!(plan.entry(21, Span::new("arm").content_hash()).is_some());
    }

    #[test]
    fn authored_tokens_carry_timing() {
        let view = view_of(vec![StampedObject::new(Object::Paragraph(
            line_with(
                vec![Span::new("x").with_id(5).cls("in-500-300")],
                &["in-200"],
            ),
            "",
        ))]);
        let plan = plan_of(&view, &mut manager());
        let entry = plan.entry(5, Span::new("x").content_hash()).unwrap();
        assert_eq!(entry.tokens, vec!["in-500-300".to_string()]);
        assert_eq!(entry.timing.in_delay, 500);
        assert_eq!(entry.timing.fade_in, Some(300));
        assert_eq!(entry.fade_in_ms, Some(300));
    }

    #[test]
    fn line_tokens_inherit_when_span_has_none() {
        let view = view_of(vec![
            StampedObject::new(Object::Paragraph(
                line_with(vec![Span::new("x").with_id(5)], &["in-200-100"]),
                "",
            ))
            .with_id(1),
        ]);
        let plan = plan_of(&view, &mut manager());
        let entry = plan.entry(5, Span::new("x").content_hash()).unwrap();
        assert_eq!(entry.tokens, vec!["in-200-100".to_string()]);
        assert_eq!(entry.fade_in_ms, Some(100));
        assert!(
            plan.duration_rules
                .iter()
                .any(|r| r.token == "in-200-100" && r.duration_ms == 100)
        );
    }

    #[test]
    fn whole_blocks_transitioning_in_delayed_on_same_page_not_fresh_page() {
        let mut manager = manager();

        // 1. Fresh page navigation: whole block does NOT receive transition-in delay
        let fresh_view = view_of(vec![
            StampedObject::new(Object::Paragraph(
                line_with(vec![Span::new("initial").with_id(10)], &[]),
                "",
            ))
            .with_id(100),
        ]);
        let fresh_plan = plan_of(&fresh_view, &mut manager);
        let fresh_entry = fresh_plan
            .entry(10, Span::new("initial").content_hash())
            .unwrap();
        assert_eq!(
            fresh_entry.timing.in_delay, 0,
            "fresh page must not add in-delay"
        );
        assert!(fresh_entry.tokens.is_empty());

        // 2. Same-page interaction (e.g. click reveals new paragraphs)
        manager.on_view_change(&PageId("page".into()));

        let same_page_view = view_of(vec![
            StampedObject::new(Object::Paragraph(
                line_with(
                    vec![
                        Span::new("initial").with_id(10),
                        Span::new("span inside existing block").with_id(15),
                    ],
                    &[],
                ),
                "",
            ))
            .with_id(100),
            // Newly introduced block on same page:
            StampedObject::new(Object::Paragraph(
                line_with(vec![Span::new("new block paragraph").with_id(20)], &[]),
                "",
            ))
            .with_id(200),
            // Newly introduced block with authored timing:
            StampedObject::new(Object::Paragraph(
                line_with(
                    vec![Span::new("authored paragraph").with_id(30)],
                    &["in-600"],
                ),
                "",
            ))
            .with_id(300),
        ]);

        let same_page_plan = plan_of(&same_page_view, &mut manager);

        // Initial unchanged block keeps no in-delay:
        let initial_entry = same_page_plan
            .entry(10, Span::new("initial").content_hash())
            .unwrap();
        assert_eq!(initial_entry.timing.in_delay, 0);

        // Span inside existing block does not receive block-in delay:
        let existing_block_new_span = same_page_plan
            .entry(15, Span::new("span inside existing block").content_hash())
            .unwrap();
        assert_eq!(existing_block_new_span.timing.in_delay, 0);

        // Whole block that transitioned in stays on the primary transition without gaining in- class:
        let new_block_entry = same_page_plan
            .entry(20, Span::new("new block paragraph").content_hash())
            .unwrap();
        // Nothing leaves, so the wait shortens by the reflow offset instead of waiting out
        // an exit phase that is not there.
        assert!(!same_page_plan.has_exits);
        assert!(
            new_block_entry.tokens.is_empty(),
            "must not gain in- class token"
        );
        assert_eq!(
            new_block_entry.timing.in_delay,
            same_page_plan.primary_in_delay
        );
        assert_eq!(same_page_plan.primary_reflow_offset, 0);
        assert_eq!(
            same_page_plan.primary_block_in_delay,
            same_page_plan.primary_in_delay
        );

        // Authored block timing is preserved:
        let authored_entry = same_page_plan
            .entry(30, Span::new("authored paragraph").content_hash())
            .unwrap();
        assert_eq!(authored_entry.timing.in_delay, 600);
        assert_eq!(authored_entry.tokens, vec!["in-600".to_string()]);

        // 3. A block leaving re-instates the reflow wait, but no non-block element fades in
        // alongside it, so the block still enters on the shared in-delay.
        let with_exit_view = view_of(vec![
            StampedObject::new(Object::Paragraph(
                line_with(vec![Span::new("replacement block").with_id(40)], &[]),
                "",
            ))
            .with_id(400),
        ]);
        let with_exit_plan = plan_of(&with_exit_view, &mut manager);
        assert!(with_exit_plan.has_exits);
        let replacement = with_exit_plan
            .entry(40, Span::new("replacement block").content_hash())
            .unwrap();
        assert_eq!(
            replacement.timing.in_delay,
            with_exit_plan.primary_block_in_delay
        );
        assert_eq!(
            with_exit_plan.primary_block_in_delay,
            with_exit_plan.primary_in_delay
        );
        assert_ne!(
            with_exit_plan.primary_reflow_offset, same_page_plan.primary_reflow_offset,
            "an exit reinstates the reflow wait"
        );
    }

    #[test]
    fn rewriting_a_visible_item_keeps_the_exit_wait() {
        let mut manager = manager();
        let before = view_of(vec![
            StampedObject::new(Object::Paragraph(
                line_with(vec![Span::new("before")], &[]),
                "",
            ))
            .with_id(10),
        ]);
        let first = plan_of(&before, &mut manager);
        assert!(!first.has_exits);
        assert_eq!(first.primary_reflow_offset, 0);

        let after = view_of(vec![
            StampedObject::new(Object::Paragraph(
                line_with(vec![Span::new("after")], &[]),
                "",
            ))
            .with_id(10),
        ]);
        let rewrite = plan_of(&after, &mut manager);
        assert!(
            rewrite.has_exits,
            "the rewritten item's old rendering still fades out"
        );
        assert!(rewrite.primary_reflow_offset > first.primary_reflow_offset);
        assert!(
            rewrite.primary_block_in_delay > rewrite.primary_in_delay,
            "a block waits out the exit before the spans it fades in with"
        );
    }
}
