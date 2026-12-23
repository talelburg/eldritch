//! Scenarios and campaigns for Eldritch.
//!
//! Each scenario has a file of its own with its entry, a [`Scenario`]: its id,
//! its printed name, how many resolutions its guide prints and, once it is
//! built, its [`ScenarioModule`]. An entry with no module is a **stub**: it has a
//! name, and it can't be started. A [`Campaign`] says which scenario comes next,
//! and [`night_of_the_zealot`] is the one campaign.
//!
//! # Engine integration
//!
//! The engine (in `game-core`) can't depend on this crate (cycle).
//! Engine code that needs a scenario lookup goes through a
//! [`game_core::scenario::ScenarioRegistry`]. This crate exposes [`REGISTRY`]
//! as a ready-made value that the host hands to every
//! [`game_core::engine::apply`].
//!
//! [`the_gathering`] (Night of the Zealot, scenario 1) is the one scenario with
//! a module. **Every module in this crate is shipped content** — there is no
//! test fixture to route around, so anything [`module_for`] resolves is a
//! scenario a player is meant to be able to start ([ADR 0016]). A test that
//! needs a scenario module builds its own shell locally, as
//! `crates/game-core/tests/integration/scenario_resolution.rs` and
//! `crates/server/tests/integration/common/mod.rs` do.
//!
//! [ADR 0016]: https://github.com/talelburg/eldritch/blob/main/docs/adr/0016-a-synthetic-fixture-models-a-primitive-never-a-printed-card.md

pub mod campaign;
pub mod night_of_the_zealot;
pub mod the_devourer_below;
pub mod the_gathering;
pub mod the_midnight_masks;

#[cfg(feature = "test-support")]
use game_core::engine::Registries;
use game_core::scenario::{ScenarioId, ScenarioModule, ScenarioRegistry};

use crate::campaign::Campaign;

/// One scenario, built or not, as a constant of its own file.
#[derive(Debug, Clone, Copy)]
pub struct Scenario {
    /// Its stable id, a [`ScenarioId`]'s string.
    pub id: &'static str,
    /// Its printed name.
    pub name: &'static str,
    /// How many resolutions its guide prints, numbered from 1, a stub's
    /// included. "No resolution" isn't counted.
    pub resolutions: u8,
    /// What the engine runs to play it, or `None` for a stub.
    pub module: Option<&'static ScenarioModule>,
}

/// Every scenario's entry.
const SCENARIOS: [Scenario; 3] = [
    the_gathering::SCENARIO,
    the_midnight_masks::SCENARIO,
    the_devourer_below::SCENARIO,
];

/// The entry of the scenario `id`, or `None` for an id not known to this crate.
fn scenario_for(id: &ScenarioId) -> Option<Scenario> {
    SCENARIOS.into_iter().find(|s| s.id == id.as_str())
}

/// Look up a scenario module by id. Returns `None` for a stub and for an id not
/// known to this crate.
#[must_use]
pub fn module_for(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    scenario_for(id)?.module
}

/// The printed name of the scenario `id`, a stub's included. Returns `None` for
/// an id not known to this crate.
#[must_use]
pub fn name_for(id: &ScenarioId) -> Option<&'static str> {
    scenario_for(id).map(|s| s.name)
}

/// How many resolutions the guide prints for the scenario `id`, numbered from
/// 1, a stub's included. Returns `None` for an id not known to this crate.
#[must_use]
pub fn resolutions_for(id: &ScenarioId) -> Option<u8> {
    scenario_for(id).map(|s| s.resolutions)
}

/// Every campaign.
pub const CAMPAIGNS: &[Campaign] = &[night_of_the_zealot::CAMPAIGN];

/// The campaign whose id is `id`, or `None` for an id not known to this crate.
#[must_use]
pub fn campaign_for(id: &str) -> Option<&'static Campaign> {
    CAMPAIGNS.iter().find(|campaign| campaign.id == id)
}

/// Ready-made [`ScenarioRegistry`] backed by this crate's scenario
/// modules. The host passes it to every [`game_core::engine::apply`]
/// inside a [`game_core::engine::Registries`].
pub const REGISTRY: ScenarioRegistry = ScenarioRegistry { module_for };

/// The registries a scenario test names: [`cards::TEST_REGISTRY`] (the real
/// corpus with the synthetic test cards) paired with this crate's [`REGISTRY`].
///
/// Lives here because `cards` cannot see `scenarios`; a card test, which needs
/// no scenario module, names [`cards::TEST_REGISTRIES`].
#[cfg(feature = "test-support")]
pub const TEST_REGISTRIES: Registries = Registries {
    cards: &cards::TEST_REGISTRY,
    scenarios: &REGISTRY,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_id_has_no_module_and_no_name() {
        let id = ScenarioId::new("not-a-real-scenario");
        assert!(module_for(&id).is_none());
        assert_eq!(name_for(&id), None);
    }

    #[test]
    fn a_campaign_is_found_by_its_id_and_an_unknown_id_finds_none() {
        let found = campaign_for("night-of-the-zealot").map(|campaign| campaign.name);
        assert_eq!(found, Some("Night of the Zealot"));
        assert!(campaign_for("not-a-real-campaign").is_none());
    }

    /// Regression for #878: the toy scenario's id `"synthetic"` is not
    /// routable, so a `POST` of `{"scenario_id":"synthetic"}` cannot start a
    /// one-location demo on the production server. The fixture lives outside
    /// `src/`, which makes this structurally true; the test is insurance
    /// against a future re-export rather than the guarantee itself.
    #[test]
    fn module_for_returns_none_for_the_retired_synthetic_id() {
        let id = ScenarioId::new("synthetic");
        assert!(module_for(&id).is_none());
    }

    #[test]
    fn registry_resolves_the_gathering_and_rejects_unknown() {
        let id = ScenarioId::new(the_gathering::ID);
        assert!((REGISTRY.module_for)(&id).is_some());
        let unknown = ScenarioId::new("does-not-exist");
        assert!(
            (REGISTRY.module_for)(&unknown).is_none(),
            "unknown id resolves to None"
        );
    }

    /// The engine looks a scenario's reference card up in the card registry
    /// when a symbol is revealed, and panics on a code with no record.
    #[test]
    fn every_reference_card_has_a_record() {
        for scenario in SCENARIOS {
            let Some(module) = scenario.module else {
                continue;
            };
            let code = module
                .reference_card
                .unwrap_or_else(|| panic!("{} names no reference card", scenario.name));
            assert!(
                cards::REGISTRY.abilities_for(code).is_some(),
                "{}: reference card {code} has no record",
                scenario.name,
            );
        }
    }
}
