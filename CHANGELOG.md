## [0.2.3] - 2026-12-13

docs cleanup

## [0.2.2] - 2026-12-13

### 🚀 Features

- *(leptos)* Render compile-time images as data URLs
- *(cli)* Chant-grammar sweeps every page through harper-core
- *(leptos)* Stagger secondary transitions
- Tagged! + PData.stored()
- Feature gate registry to enable dead path analysis
- Param-less ifview pages bind the crate context type
- Opt-out of in-place choice resolution (off in leptos)
- *(grammar)* Grammar-baseline.txt
- *(leptos)* Lengthen block-in wait, collapse it without non-block fade-ins
- *(leptos)* Cap vertical slide distance before falling back to a fade

### 🐛 Bug Fixes

- *(macros)* Parse [links] in l!

### 💼 Other

- Drop unused page context params
- Narrow auto-key counter to 12 bits, reserve the top nibble

### 📚 Documentation

- Update

### 🎨 Styling

- *(leptos)* Neutral #141414 bg, cool gray text, Charter/Georgia serif, quiet mono chrome

### ⚙️ Miscellaneous Tasks

- Cargo grammar task

## [0.2.1] - 2026-12-08

### 🚀 Features

- *(core)* Punctuation-aware span joining through `Line::resolve`, with story-side `Line::trim` as an escape hatch
- *(core)* Method for starting a game at a given page
- *(renderers)* Keep underlines off frame punctuation
- *(leptos)* Crossfade reflow for css backend
- *(cli)* UX improvements
- *(leptos)* Pace primary transitions against the exit phase
- *(leptos)* Make symmetric css crossfades an opt-in const

### 🐛 Bug Fixes

- Make once!(0:) fire per page entry, not per render
- *(leptos)* Keep rewritten content in place instead of re-entering
- *(leptos)* Keep choice spacing consistent on small screens
- *(leptos)* Stop css clone crossfades from brightening text

### ⚠️ Breaking Changes

- *(core)* `Span::text` and `Line::text` replace the `content` accessors
- *(core)* `ProseFn` and `prose` return `Cow<'_, str>` instead of `String`

### 💼 Other

- *(core)* Page-entry bookkeeping runs once per page entry
- *(cli)* Command-line UX polish

## [0.2.0] - 2026-11-11

### 🚀 Features

- *(core)* `set!` and `get!` macros with `=>` link syntax, `once!`, `v!` visited
  pages and an enhanced `click!`
- *(core)* `alts!` variant prefixes, `tag!`/`untag!` with `Once:`/`Sticky:`
  prefixes, click masks on links, and multiple actions per span
- *(core)* paragraph macros build from lines and return `PData`; `paragraph!`
  replaces `dparagraph`, `dp!`/`mp!` are gone, and the trailer is now
  `:: [classes], "RenderData"`
- *(core)* in-place replacements in `l!`/`s!`, optional click limits on
  paragraphs, `Line::clear_actions`, and the `br!` spacer macro
- *(leptos)* transitions are driven by a Rust-built plan, with a dedicated
  scheduler and view-transition shim
- *(leptos)* clone-snapshot CSS backend for Gecko with FLIP reflow and in-place
  cross-fades, selected from engine capabilities or a `?vt` override
- *(leptos)* header actions, and a motion setting in a new options modal
- *(cli)* minimal CLI frontend and playtester

### 🐛 Bug Fixes

- *(leptos)* fix view-transition deadlocks, popping after fades, reflow tagging
  and secondary transition timings
- *(leptos)* classify transitions from the snapshot, keep header action
  callbacks alive across passages, and only mark delayed elements as seen once
  transitions run
- *(macros)* treat `max_clicks 0` as disabled and record content hash keys on
  replace links

### 📚 Documentation

- Align cheat sheet, macro docs, transition docs and architecture notes with the
  new macro set and transition backends

### ⚠️ Breaking Changes

- Macro syntax and link value layout changed; `dp!`/`mp!` are removed and
  `dparagraph` returns `PData` instead of an event string

## [0.1.2] - 2026-09-12

### 🚀 Features

- Extend!
- Trigger both action and choice when choice contains actions. Resolve mchoice RHS to lines.
- Remove InternalKey
- Support reentrant tunnels during simulation + other fixes

### 🐛 Bug Fixes

- Misc transitions

### 📚 Documentation

- Update

## [0.1.1] - 2026-09-09

### 🚀 Features

- *(leptos)* adjust styles
- *(core)* uniform stamping for objects
- *(core)* global pagehandle registry
- *(leptos)* save/load
- *(macros)* extend!

## [0.1.0] - 2026-09-09

### 🚀 Features

- Leptos fe
- EMBED
- Steal more from saltwrack for demo

### 📚 Documentation

- Cleanup

## [0.0.6] - 2026-05-15

### 🚀 Features

- Transitions
- Make initial menu visible, add iteration and depth counter to game state
- Scroll margin
- Fix unused fonts
- Various cleanup
- Rename some elements for clarity (link, back)

### 💼 Other

- Use egui_alignments from crates.io now that a compatible version has been published
