//! Configuration constants for the Leptos frontend.

use crate::transition::plan::PlanDefaults;

/// Whether to automatically generate IDs for spans without explicit IDs,
/// enabling view transitions on all newly revealed inline spans.
pub const AUTO_SPAN_TRANSITIONS: bool = true;

/// Pixel tolerance for treating an element's size or position as unchanged
/// when deciding between `fade` and `reflow` during view transitions.
pub const REFLOW_TOLERANCE_PX: f64 = 2.5;

/// Longest vertical slide, in pixels, a repositioned element may travel before it is
/// treated as content-changed: past this distance the element cross-fades out and in
/// at its new place instead of gliding there. Vertical drift is the normal case when
/// content above it grows or shrinks, so the limit is generous and absolute: a phone
/// and a desktop agree on how far is too far. `None` slides any distance.
pub const MAX_Y_SLIDE_PX: Option<f64> = None;

/// Whether the prose of an option that embeds its own actions still selects that option.
///
/// A line carrying a clickable span cannot be wrapped in a `<button>` (interactive
/// content may not nest), so such an option's wrapper is a plain container and its
/// spans are the only actionable parts.
///
/// On: the container dispatches the choice for clicks on the surrounding prose and the
/// whole line reads as a single link, so what looks clickable is clickable.
/// Off: the prose is inert and only the embedded action spans keep their own link
/// styling from normal span logic.
pub const CHOICE_PROSE_CAPTURES_CLICK: bool = false;

/// Whether secondary fades take `--secondary-reflow-duration` instead of
/// `--default-fade-in`/`--default-fade-out`. Off: a batch's fade tiers keep the
/// stylesheet's fade lengths; on, they collapse onto the length of the slide.
pub const SECONDARY_FADE_USES_REFLOW_DURATION: bool = false;

/// Whether to only add delayed elements to seen once their transitions have begun to run.
/// Deferral applies to an item that has not appeared yet; content rewritten on a visible
/// item is recorded immediately so it updates in place.
pub const ADD_DELAYED_TO_SEEN_ON_TRANSITION_START: bool = true;

/// Timing fallbacks for the transition plan.
///
/// The browser always takes its schedule from the `:root` custom properties in
/// `leptos/public/style.css`; these values stand in only where the stylesheet cannot be
/// read — native builds, the unit tests, and dispatches that run before a plan exists.
impl Default for PlanDefaults {
    fn default() -> Self {
        Self {
            default_fade_in: 1000,              // --default-fade-in
            default_fade_out: 1000,             // --default-fade-out
            secondary_reflow_duration: 650,     // --secondary-reflow-duration
            secondary_offset_for_reflow: -100,  // --secondary-offset-for-reflow
            secondary_offset_for_fade_in: -100, // --secondary-offset-for-fade-in
            primary_reflow_offset: 300,         // --primary-reflow-offset
            primary_in_delay: 700,              // --primary-in-delay
            primary_block_in_delay: 1300,       // --primary-block-in-delay
        }
    }
}

/// Whether a moved block whose tag or classes changed dissolves while it slides: its
/// snapshot does an inverse FLIP in lockstep with the live node and fades out over it,
/// so a style-only change (an underline appearing, a link going plain) dissolves while
/// it travels. Position-only moves never dissolve. Off: every move just slides.
pub const CROSSFADE_REFLOW: bool = true;

/// Whether style-changed elements cross-fade both copies instead of fading the old
/// snapshot out over the opaque live copy. Symmetric fading needs additive compositing,
/// so every fading snapshot adds the page backdrop to its ink and bright text clips to
/// white; the default dissolve composites normally and never brightens.
pub const SYMMETRIC_CROSSFADE: bool = false;
