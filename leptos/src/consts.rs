//! Configuration constants for the Leptos frontend.

use crate::transition::plan::PlanDefaults;

/// Whether to automatically generate IDs for spans without explicit IDs,
/// enabling view transitions on all newly revealed inline spans.
pub const AUTO_SPAN_TRANSITIONS: bool = true;

/// Pixel tolerance for treating an element's size or position as unchanged
/// when deciding between `fade` and `reflow` during view transitions.
pub const REFLOW_TOLERANCE_PX: f64 = 2.5;

/// Whether a secondary batch may stretch past `--secondary-reflow-duration` to
/// cover a longer authored fade. Off: the slide and the cross-fades both run at
/// the reflow duration, so a batch never outlives the length it declares.
pub const STRETCH_SECONDARY_TO_AUTHORED_FADE: bool = false;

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
            fade_in: 1500,                // --default-fade-in
            fade_out: 1500,               // --default-fade-out
            secondary_reflow_ms: 1500,    // --secondary-reflow-duration
            reflow_offset_ms: 400,        // --primary-reflow-offset
            primary_in_delay: 700,        // --primary-in-delay
            primary_block_in_delay: 1100, // --primary-block-in-delay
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
