//! A scenario whose setup panics or is rejected, which the lead's answer
//! starting it runs. That answer is refused and not stored. A stored game
//! already past a setup that now panics is an unresumable game: the reload
//! reports the answer as no longer replaying, quoting the panic, and keeps the
//! game's rows so that rolling the deploy back recovers it.
//!
//! The failure comes from a scenario module whose setup fails, served for the
//! mock scenario's id in place of the module the game was created under.

use game_core::action::InputResponse;
use game_core::engine::Registries;
use game_core::scenario::{ScenarioId, ScenarioModule, ScenarioRegistry};
use protocol::live::Refused;
use protocol::logged_answer::ReplayFailure;
use protocol::GameId;
use server::session::{ApplyError, GameSession, SessionError, UnresumableReason};

use crate::common::{self, SETUP_PANICS, SETUP_REJECTS, TEST_SCENARIO_ID};

/// Serves [`SETUP_PANICS`] for the mock scenario.
fn setup_panics_for_mock_scenario(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    (id.as_str() == TEST_SCENARIO_ID).then_some(&SETUP_PANICS)
}

/// The mock registries, except that the mock scenario's setup panics: what a
/// later build that broke the scenario's setup serves.
const SETUP_PANICKING: Registries = Registries {
    scenarios: &ScenarioRegistry {
        module_for: setup_panics_for_mock_scenario,
    },
    ..common::REGISTRIES
};

/// Serves [`SETUP_REJECTS`] for the mock scenario.
fn setup_rejects_for_mock_scenario(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    (id.as_str() == TEST_SCENARIO_ID).then_some(&SETUP_REJECTS)
}

/// The mock registries, except that the mock scenario's setup is rejected.
const SETUP_REJECTING: Registries = Registries {
    scenarios: &ScenarioRegistry {
        module_for: setup_rejects_for_mock_scenario,
    },
    ..common::REGISTRIES
};

/// What the panic is reported as.
const PANIC_MESSAGE: &str = "the probe's setup panics";

#[tokio::test]
async fn the_answer_that_runs_a_panicking_setup_is_refused_and_not_stored() {
    let pool = common::memory_pool().await;
    let _ = common::create_game(&pool, "setup-panics").await.session;
    let mut session =
        GameSession::load(pool.clone(), SETUP_PANICKING, &GameId::new("setup-panics"))
            .await
            .expect("a game whose setup has not run loads")
            .expect("the game is stored");

    common::keep_hand(&pool, &mut session).await;
    let waiting = session.live().outcome().clone();

    let refused = common::answer(&pool, &mut session, InputResponse::Confirm).await;

    match refused {
        Err(ApplyError::Refused(Refused::Panicked(message))) => assert_eq!(message, PANIC_MESSAGE),
        other => panic!("expected the answer refused for the panic, got {other:?}"),
    }
    assert_eq!(
        session.live().outcome(),
        &waiting,
        "the game still waits for setup to be started"
    );
    assert_eq!(common::stored_rows(&pool, "setup-panics").await, (1, 1));
}

#[tokio::test]
async fn the_answer_that_runs_a_rejected_setup_is_refused_and_not_stored() {
    let pool = common::memory_pool().await;
    let tester = common::test_account(&pool).await;
    let start = common::solo_start(tester);
    let mut session = common::start_game(&pool, SETUP_REJECTING, "setup-rejects", tester, start)
        .await
        .session;
    common::keep_hand(&pool, &mut session).await;
    let state = session.live().state().clone();
    let outcome = session.live().outcome().clone();
    let prompt = session.live().prompt();

    let refused = common::answer(&pool, &mut session, InputResponse::Confirm).await;

    match refused {
        Err(ApplyError::Refused(Refused::Engine(reason))) => {
            assert_eq!(reason, "the probe's setup rejects");
        }
        other => panic!("expected the answer refused by the engine, got {other:?}"),
    }
    assert_eq!(session.live().state(), &state, "the game has not moved");
    assert_eq!(session.live().outcome(), &outcome);
    assert_eq!(session.live().prompt(), prompt);
    assert_eq!(common::stored_rows(&pool, "setup-rejects").await, (1, 1));
    let loaded = GameSession::load(pool, SETUP_REJECTING, &GameId::new("setup-rejects"))
        .await
        .expect("the game loads")
        .expect("the game is stored");
    assert_eq!(loaded.live().state(), &state);
}

#[tokio::test]
async fn a_game_whose_setup_now_panics_is_unresumable_and_kept() {
    let pool = common::memory_pool().await;
    let mut session = common::create_game(&pool, "setup-panics").await.session;
    common::keep_hand(&pool, &mut session).await;
    common::start_setup(&pool, &mut session).await;

    let result =
        GameSession::load(pool.clone(), SETUP_PANICKING, &GameId::new("setup-panics")).await;

    match result {
        Err(SessionError::Unresumable { reason, .. }) => assert_eq!(
            *reason,
            UnresumableReason::Replay {
                seq: 1,
                reason: ReplayFailure::Panicked(PANIC_MESSAGE.to_owned()),
            },
        ),
        Err(other) => panic!("expected an unresumable game, got {other}"),
        Ok(_) => panic!("expected an unresumable game, but it loaded"),
    }
    assert_eq!(common::stored_rows(&pool, "setup-panics").await, (1, 2));
}
