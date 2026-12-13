// View Transitions strategy for ifengine_leptos.
//
// Receives the resolved plan from Rust, snapshots pre-update geometry and hashes from
// live `[data-vt-name]` elements, normalizes each old element to the class its
// counterpart will use, runs the state update inside `document.startViewTransition`,
// then classifies each named element after the update:
//   no old counterpart / hash change / size delta / x-shift -> fade
//   otherwise                                               -> reflow
// The plan's `changed` flag is deliberately not consulted: it reports first sight, which
// also covers elements that are already on screen and only need to move. Durations still
// come from the plan (class names are never parsed here).
// A secondary batch runs three tiers — fade-outs, the slide, fade-ins — and publishes
// the tier starts the stylesheet animates with;
// `--secondary-exit-duration` is the fade-out tier's end.
export function run_view_transition(planJson, isSecondary, updateFn, onFinished) {
    let plan;
    try {
        plan = JSON.parse(planJson);
    } catch (err) {
        // Degrade to a plain update rather than leaving the batch half-applied.
        console.warn('ifengine: unreadable transition plan', err);
        updateFn();
        onFinished();
        return;
    }
    if (!isSecondary) {
        if (plan.primaryReflowOffset != null) {
            document.documentElement.style.setProperty('--primary-reflow-offset', plan.primaryReflowOffset + 'ms');
        }
        if (plan.primaryInDelay != null) {
            document.documentElement.style.setProperty('--primary-in-delay', plan.primaryInDelay + 'ms');
        }
        if (plan.primaryBlockInDelay != null) {
            document.documentElement.style.setProperty('--primary-block-in-delay', plan.primaryBlockInDelay + 'ms');
        }
    }

    const byName = new Map();
    for (const item of plan.items || []) {
        if (item.name) byName.set(item.name, item);
    }

    const oldMap = new Map();
    for (const el of document.querySelectorAll('[data-vt-name]')) {
        if (isHidden(el)) continue;
        const name = el.dataset.vtName;
        const hash = el.dataset.vtHash || '';
        oldMap.set(name, {
            rect: el.getBoundingClientRect(),
            hash
        });

        // The old snapshot is captured with the class currently on the element, so
        // normalize it against the plan: leaving or rewritten items fade, stable items
        // only slide.
        const next = byName.get(name);
        if (next && next.hash && hash && next.hash === hash) patchToReflow(el);
        else patchToFade(el);
    }

    const vt = document.startViewTransition(() => {
        updateFn();
        return new Promise(resolve => {
            setTimeout(() => {
                const fades = classifyAndTag(plan, byName, oldMap, isSecondary);
                if (isSecondary) applySecondarySchedule(plan, fades);
                resolve();
            }, 0);
        });
    });

    function cleanup() {
        document.documentElement.style.removeProperty('--primary-in-delay');
        document.documentElement.style.removeProperty('--primary-block-in-delay');
        document.documentElement.style.removeProperty('--primary-reflow-offset');
        for (const name of SECONDARY_VARS) {
            document.documentElement.style.removeProperty(name);
        }
        onFinished();
    }

    if (vt && vt.finished && vt.finished.then) {
        vt.finished.then(cleanup, cleanup);
    } else {
        cleanup();
    }
}

function isHidden(el) {
    return !el.dataset.vtName
        || el.closest('.delayed-hidden')
        || el.classList.contains('delayed-hidden')
        || el.classList.contains('fade-out-removed')
        || el.classList.contains('transition-removed');
}

function patchToFade(el, isBlockIn) {
    const vtClass = el.style.viewTransitionClass || '';
    const cleaned = vtClass.replace(/\breflow\b/g, '').trim();
    let nextClass = cleaned.includes('fade') ? cleaned : (cleaned ? cleaned + ' fade' : 'fade');
    if (isBlockIn && !nextClass.includes('block-in')) {
        nextClass += ' block-in';
    }
    el.style.setProperty('view-transition-class', nextClass);
}

function patchToReflow(el) {
    const vtClass = el.style.viewTransitionClass || '';
    const cleaned = vtClass.replace(/\bfade\b/g, '').replace(/\bblock-in\b/g, '').trim();
    el.style.setProperty(
        'view-transition-class',
        cleaned.includes('reflow') ? cleaned : (cleaned ? cleaned + ' reflow' : 'reflow')
    );
}

const SECONDARY_VARS = [
    '--secondary-exit-duration',
    '--secondary-fade-out',
    '--secondary-fade-in',
    '--secondary-reflow-delay',
    '--secondary-fade-in-delay',
];

function classifyAndTag(plan, byName, oldMap, isSecondary) {
    const tolerancePx = plan.tolerancePx || 2.5;
    const maxYSlidePx = plan.maxYSlidePx ?? Infinity;
    const live = new Set();
    const fades = { authoredIn: 0, authoredOut: 0, hasExit: false, hasReflow: false };

    for (const el of document.querySelectorAll('[data-vt-name]')) {
        if (isHidden(el)) continue;
        const name = el.dataset.vtName;
        live.add(name);
        const entry = byName.get(name);
        const old = oldMap.get(name);
        const hash = el.dataset.vtHash || '';
        const hashChanged = !!(old && old.hash && hash && old.hash !== hash);

        if (!old || hashChanged || geometryChanged(old, el, tolerancePx, maxYSlidePx)) {
            fades.authoredIn = Math.max(fades.authoredIn, (entry && entry.fadeInMs) || 0);
            if (old) {
                fades.hasExit = true;
                fades.authoredOut = Math.max(fades.authoredOut, (entry && entry.fadeOutMs) || 0);
            }
            // The fade-in tier already waits out the slide, so an authored in-delay
            // and the block-in promotion only pace primary runs.
            const isBlockIn = !isSecondary && !!(entry && entry.timing && entry.timing.inDelay
                && (!entry.tokens || entry.tokens.length === 0));
            patchToFade(el, isBlockIn);
        } else {
            fades.hasReflow = true;
            patchToReflow(el);
        }
    }

    // Departures exist only in the old snapshot: they fade out in the first tier.
    for (const name of oldMap.keys()) {
        if (live.has(name)) continue;
        fades.hasExit = true;
        const entry = byName.get(name);
        fades.authoredOut = Math.max(fades.authoredOut, (entry && entry.fadeOutMs) || 0);
    }

    return fades;
}

// Publishes the three tier starts for the stylesheet. A collapsed tier drops its
// offset: the next tier starts where the skipped one would have.
function applySecondarySchedule(plan, fades) {
    const reflow = plan.secondaryReflowDuration || 650;
    const out = fadeTier(plan.secondaryFadeOut || 1000, fades.authoredOut);
    const enter = fadeTier(plan.secondaryFadeIn || 1000, fades.authoredIn);
    const reflowDelay = fades.hasExit
        ? Math.max(0, out.length + (plan.secondaryOffsetForReflow ?? -100))
        : 0;
    const fadeInDelay = fades.hasReflow
        ? Math.max(reflowDelay, reflowDelay + reflow + (plan.secondaryOffsetForFadeIn ?? -100))
        : reflowDelay;

    const style = document.documentElement.style;
    style.setProperty('--secondary-exit-duration', (fades.hasExit ? out.length : 0) + 'ms');
    style.setProperty('--secondary-fade-out', out.unauthored + 'ms');
    style.setProperty('--secondary-fade-in', enter.unauthored + 'ms');
    style.setProperty('--secondary-reflow-delay', reflowDelay + 'ms');
    style.setProperty('--secondary-fade-in-delay', fadeInDelay + 'ms');
}

// Authored durations tighten the tier: unauthored fades run the shorter of the
// stylesheet default and the longest authored fade in the same direction, so a
// batch ends on its longest fade instead of the default.
function fadeTier(defaultMs, authoredMs) {
    if (!authoredMs) return { length: defaultMs, unauthored: defaultMs };
    return { length: authoredMs, unauthored: Math.min(defaultMs, authoredMs) };
}

// Size and horizontal shifts mean the element no longer occupies its old box; pure
// vertical movement is the normal case when content above it grows or shrinks, so it
// only counts once it exceeds the plan's max y slide distance.
function geometryChanged(old, el, tolerancePx, maxYSlidePx) {
    const newRect = el.getBoundingClientRect();
    const dw = Math.abs(old.rect.width - newRect.width);
    const dh = Math.abs(old.rect.height - newRect.height);
    const dx = Math.abs(old.rect.left - newRect.left);
    const dy = Math.abs(old.rect.top - newRect.top);
    return dw > tolerancePx || dh > tolerancePx || dx > tolerancePx || dy > maxYSlidePx;
}
