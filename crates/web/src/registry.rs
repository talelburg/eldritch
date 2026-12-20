//! The registries the client renders against, provided once at mount.
//!
//! The binary provides the real corpus and the real scenarios (`main.rs`); a
//! test provides the pair it chooses. Components read a half with [`use_cards`]
//! or [`use_scenarios`], so no render path has a registry it didn't receive.

use game_core::card_registry::CardRegistry;
use game_core::engine::Registries;
use game_core::scenario::ScenarioRegistry;
use leptos::prelude::{provide_context, use_context};

/// The context value carrying the registries.
#[derive(Clone, Copy)]
struct Provided(Registries);

/// Provide `registries` to everything mounted under the current owner. Call it
/// once, inside the mount closure, before the app's views.
pub fn provide_registries(registries: Registries) {
    provide_context(Provided(registries));
}

/// The registries provided at mount.
fn use_registries() -> Registries {
    use_context::<Provided>()
        .expect("registries provided at mount (`registry::provide_registries`)")
        .0
}

/// The card registry provided at mount, which the metadata helpers and
/// `max_health` / `max_sanity` take.
///
/// # Panics
///
/// Panics if no registries were provided — a mount that skipped
/// [`provide_registries`].
#[must_use]
pub fn use_cards() -> &'static CardRegistry {
    use_registries().cards
}

/// The scenario registry provided at mount, which gives a game's scenario
/// module by its id.
///
/// # Panics
///
/// Panics if no registries were provided — a mount that skipped
/// [`provide_registries`].
#[must_use]
pub fn use_scenarios() -> &'static ScenarioRegistry {
    use_registries().scenarios
}
