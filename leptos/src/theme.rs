//! Story-scoped visual overrides.
//!
//! The shared stylesheet holds the base schedule; a story may override any of those
//! custom properties from its own `theme.css`. The file is compiled into the frontend
//! and injected into the document head before the first render, so the very first
//! transition already sees the story's values.

cfg_if::cfg_if! {
    if #[cfg(any(feature = "test", feature = "chant", feature = "forest"))] {
        const STORY_THEME: &str = "";
    } else if #[cfg(feature = "saltwrack")] {
        const STORY_THEME: &str = include_str!("../../story/saltwrack/theme.css");
    } else {
        const STORY_THEME: &str = "";
    }
}

/// Injects the compiled story's theme overrides into the document head.
pub fn install() {
    if STORY_THEME.is_empty() {
        return;
    }
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(head) = document.head() else { return };
    let Ok(style) = document.create_element("style") else {
        return;
    };
    let _ = style.set_attribute("data-story-theme", "");
    style.set_text_content(Some(STORY_THEME));
    let _ = head.append_child(&style);
}
