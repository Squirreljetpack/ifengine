use leptos::prelude::*;

use crate::context::StoryContext;

/// Story footer component rendering Save/Load/Options buttons (left-aligned) and engine attribution.
#[component]
pub fn Footer() -> impl IntoView {
    let ctx = use_context::<StoryContext>();

    let on_save = move |_| {
        if let Some(ctx) = ctx {
            ctx.open_save_modal.run(());
        }
    };

    let on_load = move |_| {
        if let Some(ctx) = ctx {
            ctx.open_load_modal.run(());
        }
    };

    let on_options = move |_| {
        if let Some(ctx) = ctx {
            ctx.open_options_modal.run(());
        }
    };

    let expand = move |_| {
        if let Some(ctx) = ctx {
            ctx.footer_collapsed.set(false);
        }
    };

    view! {
        <footer class="passage-footer">
            {move || {
                let collapsed = ctx.is_some_and(|ctx| ctx.footer_collapsed.get());
                if collapsed {
                    view! {
                        <button
                            type="button"
                            class="footer-btn"
                            aria-label="Expand footer"
                            on:click=expand
                        >
                            "———"
                        </button>
                    }
                        .into_any()
                } else {
                    view! {
                        <div class="footer-left">
                            <button type="button" class="footer-btn" on:click=on_save>
                                "Save"
                            </button>
                            <button type="button" class="footer-btn" on:click=on_load>
                                "Load"
                            </button>
                            <button type="button" class="footer-btn" on:click=on_options>
                                "Options"
                            </button>
                        </div>
                        <a
                            href="https://github.com/Squirreljetpack/ifengine"
                            target="_blank"
                            rel="noopener noreferrer"
                            class="footer-attribution-link"
                        >
                            "Made with IfEngine"
                        </a>
                    }
                        .into_any()
                }
            }}
        </footer>
    }
}
