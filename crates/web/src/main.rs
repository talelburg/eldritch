//! Eldritch web client entrypoint: install the panic hook and mount the app.

use game_core::engine::Registries;
use leptos::{mount, view};
use web::app::App;
use web::{card_image, registry};

fn main() {
    console_error_panic_hook::set_once();
    mount::mount_to_body(|| {
        // The registries every render path reads: the cards for their faces,
        // names and investigator capacity (`max_health` / `max_sanity`), and
        // the scenarios for where each location stands on the map.
        registry::provide_registries(Registries {
            cards: &cards::REGISTRY,
            scenarios: &scenarios::REGISTRY,
        });
        // Where card images are hotlinked from.
        card_image::provide_image_base(card_image::ARKHAMDB);
        view! { <App/> }
    });
}
