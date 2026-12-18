//! A stored game whose scenario setup now panics is an unresumable game: the
//! reload reports setup as no longer running from the stored inputs, quoting
//! the panic, and keeps the game's rows so that rolling the deploy back
//! recovers it.
//!
//! The panic comes from a scenario module whose setup panics, served for the
//! mock scenario's id in place of the module the game was created under.

use game_core::engine::Registries;
use game_core::event::Event;
use game_core::scenario::{ScenarioEnding, ScenarioId, ScenarioModule, ScenarioRegistry};
use game_core::state::GameState;
use protocol::GameId;
use server::session::{GameSession, SessionError, UnresumableReason};

use crate::common::{self, TEST_SCENARIO_ID};

fn setup_panics() -> GameState {
    panic!("the probe's setup panics")
}

fn noop_resolution(_: ScenarioEnding, _: &mut GameState, _: &mut Vec<Event>) {}

static SETUP_PANICS: ScenarioModule = ScenarioModule {
    resolve_symbol: None,
    setup: setup_panics,
    apply_resolution: noop_resolution,
    layout: &[],
};

fn module_for(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    (id.as_str() == TEST_SCENARIO_ID).then_some(&SETUP_PANICS)
}

/// The mock registries, except that the mock scenario's setup panics: what a
/// later build that broke the scenario's setup serves.
const SETUP_PANICKING: Registries = Registries {
    scenarios: &ScenarioRegistry { module_for },
    ..common::REGISTRIES
};

#[tokio::test]
async fn a_game_whose_setup_now_panics_is_unresumable_and_kept() {
    let pool = common::memory_pool().await;
    let _ = common::create_game(&pool, "setup-panics").await;

    let result =
        GameSession::load(pool.clone(), SETUP_PANICKING, &GameId::new("setup-panics")).await;

    match result {
        Err(SessionError::Unresumable { reason, .. }) => assert_eq!(
            *reason,
            UnresumableReason::Setup("setup panicked: the probe's setup panics".to_owned()),
        ),
        Err(other) => panic!("expected an unresumable game, got {other}"),
        Ok(_) => panic!("expected an unresumable game, but it loaded"),
    }
    assert_eq!(common::stored_rows(&pool, "setup-panics").await, (1, 0));
}
