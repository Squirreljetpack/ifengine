// CSS clone backend for ifengine_leptos.
//
// The update is applied immediately; old rendering comes from a DOM clone snapshot
// placed in a fixed overlay, not from prediction. Per item:
//   removed                        -> clone copy fades out at old geometry
//   changed / new                  -> clone copy (if any) fades out; live copy fades in
//   styling changed in place       -> snapshot fades out over the opaque live copy
//   moved block (tag/style differ) -> hidden snapshot travels with the live block; it
//                                     fades out over the opaque live copy
//   moved block (position only)    -> live node transform-FLIPs; snapshot follows invisibly
//                                     so nested departing copies keep the block's geometry
//   unchanged + unmoved            -> nothing (clone content is hidden by default)
//   spacers                        -> never animated
// Inline spans fade rather than slide: `transform` is inert on `display: inline`.
// With CROSSFADE_REFLOW a moved block whose tag or styling changed is layered instead:
// its snapshot travels with the live node (inverse FLIP) and fades out over it. Pure
// position moves slide without a snapshot fade.
// With SYMMETRIC_CROSSFADE the live copy fades in too and the overlay blends additively,
// so the pair sums to 1.0; off by default because additive ink over the painted page
// brightens every fading pixel.
// A secondary batch runs three tiers, each starting its negative offset before the
// previous tier ends: every fade-out, then the slide, then every fade-in.
const DEFAULT_TOLERANCE_PX = 2.5;
const OVERLAY_PAD = 240; // travel room around the snapshot, so a layer is not clipped
const CONTAINER_SELECTOR = '.passage-paragraph, .choice-item, .passage-image-wrapper, .passage-heading, .passage-break, .passage-empty, .passage-note';

let generation = 0;
let overlay = null;
let cleanupEls = [];
let timers = [];

const SECONDARY_VARS = [
    '--secondary-exit-duration',
    '--secondary-fade-out',
    '--secondary-fade-in',
    '--secondary-reflow-delay',
    '--secondary-fade-in-delay',
];

export function run_css_transition(planJson, isSecondary, updateFn, onFinished) {
    let plan;
    try {
        plan = JSON.parse(planJson);
    } catch (err) {
        console.warn('ifengine: unreadable transition plan', err);
        updateFn();
        onFinished();
        return;
    }
    const byName = new Map();
    for (const item of plan.items || []) {
        if (item.name) byName.set(item.name, item);
    }

    cleanupEffects();
    const gen = ++generation;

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

    const oldMap = snapshotNamed();
    overlay = buildOverlay();
    const cloneByName = new Map();
    if (overlay) {
        for (const el of overlay.querySelectorAll('[data-vt-name]')) {
            cloneByName.set(el.dataset.vtName, el);
        }
    }

    // Swap immediately: focus, selection, typing and click latency behave exactly as
    // with no transition. The authored sequence is preserved by delaying the fade-in.
    updateFn();

    // Tag after DOM reconciliation via microtasks so the effects are applied
    // before the browser paints the next frame.
    const runTagging = () => {
        if (gen !== generation) return;
        const actions = planActions(plan, byName, oldMap, cloneByName, isSecondary);
        const schedule = isSecondary ? applySecondarySchedule(plan, actions) : null;
        if (actions.anyAnimating) {
            applyActions(actions, isSecondary);
        }

        if (!actions.anyAnimating) {
            cleanupEffects();
            onFinished();
            return;
        }

        const primaryInDelay = plan.primaryInDelay != null ? plan.primaryInDelay : cssMs('--css-fade-in-delay', 500);
        const enterDelay = actions.hasBlockIn
            ? (plan.primaryBlockInDelay != null ? plan.primaryBlockInDelay : cssMs('--primary-block-in-delay', 1300))
            : primaryInDelay;
        const crossfadeMs = actions.hasCrossfades
            ? cssMs('--css-crossfade-delay', 200) + cssMs('--css-crossfade-duration', 500)
            : 0;
        const totalMs = isSecondary
            ? Math.max(schedule.exitEnd, schedule.reflowEnd, schedule.enterEnd)
            : Math.max(
                actions.hasEnters ? enterDelay + cssMs('--css-fade-in', 600) : 0,
                actions.hasLeaves ? cssMs('--css-fade-out', 300) : 0,
                actions.hasSlides || actions.hasLayers ? (cssMs('--css-reflow-delay', 200) + cssMs('--css-reflow', 500)) : 0,
                crossfadeMs,
                actions.maxAuthored,
            );

        timers.push(setTimeout(() => {
            if (gen !== generation) return;
            cleanupEffects();
            onFinished();
        }, totalMs + 30));
    };

    queueMicrotask(() => {
        queueMicrotask(runTagging);
    });
}

/// Phase 1: Pure reads and action classification (no DOM mutations).
function planActions(plan, byName, oldMap, cloneByName, isSecondary) {
    const tolerancePx = plan.tolerancePx || DEFAULT_TOLERANCE_PX;
    const maxYSlidePx = plan.maxYSlidePx ?? Infinity;
    const crossfadeReflow = !isSecondary && !!plan.crossfadeReflow;
    const symmetric = !isSecondary && !!plan.symmetricCrossfade;
    const slides = new Map(); // targetElement -> { dx, dy, duration }
    const layers = new Map(); // targetElement -> { dx, dy, oldLayer, duration, fade }
    const enters = [];
    const crossfades = [];
    const leaves = [];
    let maxAuthored = 0;
    let authoredIn = 0;
    let authoredOut = 0;
    let hasExit = false;

    const liveElements = liveNamed().filter(el => !isHidden(el));
    const liveNames = new Set(liveElements.map(el => el.dataset.vtName));

    for (const el of liveElements) {
        const name = el.dataset.vtName;
        const entry = byName.get(name);
        const kind = el.dataset.vtKind || (entry && entry.kind) || 'span';
        if (kind === 'spacer') continue;

        const old = oldMap.get(name);
        const hash = el.dataset.vtHash || '';
        const hashChanged = !!(old && old.hash && hash && old.hash !== hash);
        const isFade = !old || hashChanged || geometryChanged(old, el, tolerancePx, maxYSlidePx);

        if (isFade) {
            // Case 1: Brand-new entering or content-changed element (Fade-In)
            const cloneEl = cloneByName.get(name) || null;
            const fadeInMs = entry?.fadeInMs || 0;
            const fadeOutMs = entry?.fadeOutMs || 0;
            let inDelay = null;
            let isBlockIn = false;

            // A secondary batch's fade-in delay is its tier start, so authored in-*
            // delays and the block-in promotion only pace primary runs.
            if (!isSecondary) {
                if (entry?.tokens && entry.tokens.some(t => t.startsWith('in'))) {
                    inDelay = entry.timing?.inDelay ?? null;
                    const enterMs = (inDelay || 0) + (fadeInMs || cssMs('--css-fade-in', 600));
                    maxAuthored = Math.max(maxAuthored, enterMs);
                } else if (entry?.isNewBlock) {
                    isBlockIn = true;
                }
            }
            if (fadeInMs) maxAuthored = Math.max(maxAuthored, fadeInMs);
            if (fadeOutMs) maxAuthored = Math.max(maxAuthored, fadeOutMs);
            if (fadeInMs) authoredIn = Math.max(authoredIn, fadeInMs);
            if (cloneEl) {
                hasExit = true;
                if (fadeOutMs) authoredOut = Math.max(authoredOut, fadeOutMs);
            }

            enters.push({
                el,
                cloneEl,
                fadeInMs,
                fadeOutMs,
                inDelay,
                isBlockIn,
            });
            continue;
        }

        // Case 2: Already-seen element (Reflow)
        if (old) {
            const dy = old.rect.top - el.getBoundingClientRect().top;
            const dx = old.rect.left - el.getBoundingClientRect().left;
            const moved = Math.abs(dy) > tolerancePx || Math.abs(dx) > tolerancePx;

            const styleChanged = el.tagName !== old.tag || cleanClasses(el.className) !== cleanClasses(old.cls);

            if (moved) {
                // Case 2A: Moved reflow -> FLIP Slide the block container
                const target = el.closest(CONTAINER_SELECTOR) || el;
                const fadeInMs = entry?.fadeInMs || 0;
                const oldLayer = crossfadeReflow ? layerRoot(cloneByName.get(name)) : null;
                if (oldLayer) {
                    // The hidden snapshot follows the live block so nested departing copies
                    // keep the block's geometry; it dissolves only when the block's own tag
                    // or styling changed.
                    upsertReflow(layers, target, () => {
                        const targetRect = target.getBoundingClientRect();
                        const layerRect = oldLayer.getBoundingClientRect();
                        return {
                            dx: layerRect.left - targetRect.left,
                            dy: layerRect.top - targetRect.top,
                            oldLayer,
                            duration: fadeInMs,
                            fade: false,
                        };
                    }, fadeInMs);
                    layers.get(target).fade ||= styleChanged;
                } else {
                    upsertReflow(slides, target, () => ({ dx, dy, duration: fadeInMs }), fadeInMs);
                }
                if (fadeInMs) maxAuthored = Math.max(maxAuthored, cssMs('--css-reflow-delay', 200) + fadeInMs);
            } else if (!isSecondary) {
                // Case 2B: Stationary reflow -> Cross-fade in place if tag or semantic styling changed
                if (styleChanged) {
                    const cloneEl = cloneByName.get(name) || null;
                    const fadeInMs = entry?.fadeInMs || 0;
                    const fadeOutMs = entry?.fadeOutMs || 0;
                    const crossfadeDelay = cssMs('--css-crossfade-delay', 200);
                    if (fadeInMs) maxAuthored = Math.max(maxAuthored, crossfadeDelay + fadeInMs);
                    if (fadeOutMs) maxAuthored = Math.max(maxAuthored, crossfadeDelay + fadeOutMs);

                    crossfades.push({
                        el,
                        cloneEl,
                        fadeInMs,
                        fadeOutMs,
                    });
                }
            }
        }
    }

    // Case 3: Old counterparts without a live match fade out (Phase 1 / Exit)
    for (const cloneEl of cloneByName.values()) {
        const name = cloneEl.dataset.vtName;
        if (liveNames.has(name)) continue;
        const kind = cloneEl.dataset.vtKind || 'span';
        if (kind === 'spacer') continue;
        const entry = byName.get(name);
        const fadeOutMs = entry?.fadeOutMs || 0;
        if (fadeOutMs) maxAuthored = Math.max(maxAuthored, fadeOutMs);
        hasExit = true;
        if (fadeOutMs) authoredOut = Math.max(authoredOut, fadeOutMs);

        leaves.push({
            cloneEl,
            fadeOutMs,
        });
    }

    // One layer per subtree: a nested layer root would fade the same pixels twice; a
    // style-changing descendant promotes its carrier ancestors so the change still dissolves.
    const nested = new Set();
    for (const [target, layer] of layers) {
        for (const other of layers.keys()) {
            if (other === target || !other.contains(target)) continue;
            nested.add(target);
            if (layer.fade) layers.get(other).fade = true;
        }
    }
    for (const target of nested) layers.delete(target);

    return {
        slides,
        layers,
        enters,
        crossfades,
        leaves,
        symmetric,
        maxAuthored,
        authoredIn,
        authoredOut,
        hasExit,
        hasEnters: enters.length > 0,
        hasLeaves: leaves.length > 0,
        hasSlides: slides.size > 0,
        hasLayers: layers.size > 0,
        hasCrossfades: crossfades.length > 0,
        hasBlockIn: enters.some(e => e.isBlockIn),
        anyAnimating: enters.length > 0 || leaves.length > 0 || slides.size > 0 || crossfades.length > 0 || layers.size > 0,
    };
}

/// Phase 2: Pure writes (batch DOM mutations and animations).
function applyActions(actions, isSecondary) {
    const flips = [];
    const symmetric = actions.symmetric;
    if (symmetric) document.documentElement.classList.add('vt-symmetric');

    // 1. Reflow layers: the live block slides while its hidden snapshot does the inverse
    //    FLIP; the snapshot fades out only for a style-changing move
    for (const [target, l] of actions.layers) {
        if (l.duration) {
            target.style.setProperty('--vt-reflow-duration', l.duration + 'ms');
            l.oldLayer.style.setProperty('--vt-reflow-duration', l.duration + 'ms');
        }
        queueFlip(flips, target, l.dx, l.dy, 0, 0);
        track(target);
        if (l.fade) {
            l.oldLayer.classList.add('vt-layer-out');
            track(l.oldLayer);
            if (symmetric) {
                target.classList.add('vt-layer-in');
                track(target);
            }
        }
        queueFlip(flips, l.oldLayer, 0, 0, -l.dx, -l.dy);
    }

    // 2. FLIP Slide block containers
    for (const [target, s] of actions.slides) {
        queueFlip(flips, target, s.dx, s.dy, 0, 0);
        if (s.duration) {
            target.style.setProperty('--vt-reflow-duration', s.duration + 'ms');
        }
    }

    commitFlips(flips);

    // 3. Entering elements
    for (const item of actions.enters) {
        item.el.classList.add('vt-enter');
        track(item.el);
        if (item.cloneEl) {
            item.cloneEl.classList.add('vt-leave');
            track(item.cloneEl);
            if (item.fadeOutMs) {
                item.cloneEl.style.setProperty('--vt-fade-out', item.fadeOutMs + 'ms');
            }
        }
        if (item.fadeInMs) {
            item.el.style.setProperty('--vt-fade-in', item.fadeInMs + 'ms');
        }
        if (item.inDelay != null) {
            item.el.style.setProperty('--vt-in-delay', item.inDelay + 'ms');
        }
        if (item.isBlockIn) {
            item.el.classList.add('block-in');
        }
    }

    // 4. Stationary style changes: only the snapshot fades out; symmetric mode fades the live copy in too
    for (const item of actions.crossfades) {
        if (symmetric) {
            item.el.classList.add('vt-crossfade-in');
            track(item.el);
            if (item.fadeInMs) {
                item.el.style.setProperty('--vt-reflow-duration', item.fadeInMs + 'ms');
            }
        }
        if (item.cloneEl) {
            item.cloneEl.classList.add('vt-crossfade-out');
            track(item.cloneEl);
            if (item.fadeOutMs) {
                item.cloneEl.style.setProperty('--vt-reflow-duration', item.fadeOutMs + 'ms');
            }
        }
    }

    // 5. Leaving elements
    for (const item of actions.leaves) {
        item.cloneEl.classList.add('vt-leave');
        track(item.cloneEl);
        if (item.fadeOutMs) {
            item.cloneEl.style.setProperty('--vt-fade-out', item.fadeOutMs + 'ms');
        }
    }
}

// Publishes the three tier starts for the stylesheet and returns the tier ends for
// the batch timer. A collapsed tier drops its offset: the next tier starts where
// the skipped one would have.
function applySecondarySchedule(plan, actions) {
    const reflow = plan.secondaryReflowDuration || 650;
    const hasSlide = actions.hasSlides || actions.hasLayers;
    const out = fadeTier(plan.secondaryFadeOut || 1000, actions.authoredOut);
    const enter = fadeTier(plan.secondaryFadeIn || 1000, actions.authoredIn);
    const reflowDelay = actions.hasExit
        ? Math.max(0, out.length + (plan.secondaryOffsetForReflow ?? -100))
        : 0;
    const fadeInDelay = hasSlide
        ? Math.max(reflowDelay, reflowDelay + reflow + (plan.secondaryOffsetForFadeIn ?? -100))
        : reflowDelay;

    const style = document.documentElement.style;
    style.setProperty('--secondary-exit-duration', (actions.hasExit ? out.length : 0) + 'ms');
    style.setProperty('--secondary-fade-out', out.unauthored + 'ms');
    style.setProperty('--secondary-fade-in', enter.unauthored + 'ms');
    style.setProperty('--secondary-reflow-delay', reflowDelay + 'ms');
    style.setProperty('--secondary-fade-in-delay', fadeInDelay + 'ms');

    return {
        exitEnd: actions.hasExit ? out.length : 0,
        reflowEnd: hasSlide ? reflowDelay + reflow : 0,
        enterEnd: actions.hasEnters ? fadeInDelay + enter.length : 0,
    };
}

// Authored durations tighten the tier: unauthored fades run the shorter of the
// stylesheet default and the longest authored fade in the same direction, so a
// batch ends on its longest fade instead of the default.
function fadeTier(defaultMs, authoredMs) {
    if (!authoredMs) return { length: defaultMs, unauthored: defaultMs };
    return { length: authoredMs, unauthored: Math.min(defaultMs, authoredMs) };
}

export function reset_css_transition() {
    generation++;
    cleanupEffects();
}

function liveNamed() {
    return Array.from(document.querySelectorAll('[data-vt-name]'))
        .filter(el => !el.closest('.vt-clone'));
}

function liveNamedByName() {
    const names = new Set();
    for (const el of liveNamed()) {
        names.add(el.dataset.vtName);
    }
    return names;
}

function snapshotNamed() {
    const map = new Map();
    for (const el of liveNamed()) {
        if (isHidden(el)) continue;
        const name = el.dataset.vtName;
        map.set(name, {
            hash: el.dataset.vtHash || '',
            rect: el.getBoundingClientRect(),
            tag: el.tagName,
            cls: el.className,
        });
    }
    return map;
}

function cleanClasses(cls) {
    if (!cls) return '';
    return cls
        .split(/\s+/)
        .filter(c => c && !c.startsWith('vt-') && !c.startsWith('transition-') && c !== 'delayed-hidden' && c !== 'fade-out-removed' && c !== 'block-in')
        .sort()
        .join(' ');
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

function isHidden(el) {
    return !el.dataset.vtName
        || el.closest('.delayed-hidden')
        || el.classList.contains('delayed-hidden')
        || el.classList.contains('fade-out-removed')
        || el.classList.contains('transition-removed');
}

function buildOverlay() {
    const root = document.getElementById('backdrop');
    if (!root) return null;
    const rect = root.getBoundingClientRect();
    const next = document.createElement('div');
    next.className = 'vt-clone-overlay';
    next.setAttribute('aria-hidden', 'true');

    const clone = root.cloneNode(true);
    clone.classList.add('vt-clone');
    clone.setAttribute('inert', '');
    clone.setAttribute('aria-hidden', 'true');
    clone.style.left = OVERLAY_PAD + 'px';
    clone.style.top = OVERLAY_PAD + 'px';
    clone.style.width = rect.width + 'px';
    next.appendChild(clone);

    next.style.left = (rect.left - OVERLAY_PAD) + 'px';
    next.style.top = (rect.top - OVERLAY_PAD) + 'px';
    next.style.width = (rect.width + OVERLAY_PAD * 2) + 'px';
    next.style.height = (rect.height + OVERLAY_PAD * 2) + 'px';
    document.body.appendChild(next);
    return next;
}

/// The clone copy of a moved block: the container the live node flips relative to, or
/// null when the snapshot only offers an inline fragment (transform is inert there).
function layerRoot(cloneEl) {
    return cloneEl ? cloneEl.closest(CONTAINER_SELECTOR) : null;
}

function upsertReflow(map, target, createEntry, duration) {
    const existing = map.get(target);
    if (!existing) {
        map.set(target, createEntry());
    } else if (!existing.duration && duration) {
        existing.duration = duration;
    }
}

function queueFlip(flips, el, fromX, fromY, toX, toY) {
    const dx = Math.abs(fromX - toX);
    const dy = Math.abs(fromY - toY);
    if (dx < 1 && dy < 1) return;
    if (el.classList.contains('vt-slide') || flips.some(f => f.el === el)) return;

    el.style.transition = 'none';
    el.style.transform = `translate(${fromX}px, ${fromY}px)`;
    flips.push({ el, toX, toY });
}

function commitFlips(flips) {
    if (flips.length === 0) return;
    void flips[0].el.offsetWidth; // commit all initial transforms in one layout flush
    for (const { el, toX, toY } of flips) {
        el.classList.add('vt-slide');
        el.style.transition = '';
        el.style.transform = `translate(${toX}px, ${toY}px)`;
        track(el);
    }
}

/// Remembers an element for effect cleanup; also used for the clone copies.
function track(el) {
    if (!cleanupEls.includes(el)) cleanupEls.push(el);
}

function cleanupEffects() {
    for (const timer of timers) clearTimeout(timer);
    timers = [];

    for (const el of cleanupEls) {
        el.classList.remove('vt-enter', 'vt-slide', 'vt-leave', 'vt-crossfade-in', 'vt-crossfade-out', 'vt-layer-in', 'vt-layer-out', 'block-in');
        el.style.removeProperty('--vt-fade-in');
        el.style.removeProperty('--vt-in-delay');
        el.style.removeProperty('--vt-fade-out');
        el.style.removeProperty('--vt-reflow-duration');
        el.style.removeProperty('--vt-reflow-delay');
        el.style.removeProperty('transform');
        el.style.removeProperty('transition');
    }
    cleanupEls = [];

    if (overlay) {
        overlay.remove();
        overlay = null;
    }
    document.documentElement.classList.remove('vt-symmetric');
    for (const name of SECONDARY_VARS) {
        document.documentElement.style.removeProperty(name);
    }
    document.documentElement.style.removeProperty('--primary-in-delay');
    document.documentElement.style.removeProperty('--primary-block-in-delay');
    document.documentElement.style.removeProperty('--primary-reflow-offset');
}

function cssMs(name, fallback) {
    const raw = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
    if (raw.endsWith('ms')) return parseFloat(raw) || fallback;
    if (raw.endsWith('s')) return (parseFloat(raw) || fallback / 1000) * 1000;
    return fallback;
}
