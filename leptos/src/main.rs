use ifengine_leptos::App;

fn main() {
    console_error_panic_hook::set_once();
    ifengine_leptos::theme::install();
    leptos::mount::mount_to_body(App);
}
