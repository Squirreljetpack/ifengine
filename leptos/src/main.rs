use ifengine_leptos::App;

fn main() {
    console_error_panic_hook::set_once();
    ifengine_leptos::theme::install();
    // The answer to a choice is a new block: it must enter with the passage instead of
    // crossfading into the option list's slot ahead of it.
    ifengine::core::key::set_resolve_choice_in_place(false);
    leptos::mount::mount_to_body(App);
}
