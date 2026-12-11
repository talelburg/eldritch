//! Eldritch web client entrypoint: install the panic hook and mount the app.

use leptos::{mount, view};
use web::app::App;
use web::{card_image, registry};

fn main() {
    console_error_panic_hook::set_once();
    mount::mount_to_body(|| {
        // The card registry every render path reads: card faces, names, and
        // investigator capacity (`max_health` / `max_sanity`).
        registry::provide_cards(&cards::REGISTRY);
        // Where card images are hotlinked from.
        card_image::provide_image_base(card_image::ARKHAMDB);
        view! { <App/> }
    });
}
