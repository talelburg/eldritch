//! A stored game whose replay panics is an unresumable game (ADR 0022): the
//! load fails at the answer that panics, its rows are kept, "Your games"
//! lists it with where it stopped, and its creator can delete it.
//!
//! The deploy that broke it is simulated with a probe card: its play runs a
//! native effect that is harmless under [`harmless`] and panics under
//! [`panicking`]. A game is played and stored under the first and reloaded
//! under the second.

use std::sync::LazyLock;

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, Class, SkillIcons};
use card_dsl::dsl;
use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::{EngineOutcome, Registries};
use game_core::state::investigator::InvestigatorId;
use game_core::test_support::{self, MockRegistry};
use protocol::logged_answer::ReplayFailure;
use protocol::{GameEntryState, GameId, ReplayCause, UnresumableCause, CLOSE_GAME_NOT_FOUND};
use reqwest::StatusCode;
use server::session::{GameSession, SessionError, UnresumableReason};
use sqlx::SqlitePool;

use crate::common::{self, TEST_ACCOUNT};
use crate::your_games;

/// The probe: a mock event whose play runs [`PROBE_TAG`]'s native effect.
const PROBE: CardCode = CardCode::from_static("REPLAY-PROBE");

/// The native effect [`PROBE`]'s play runs.
const PROBE_TAG: &str = "replay:probe";

/// What the probe's effect panics with under [`panicking`].
const PANIC_MESSAGE: &str = "the probe panics";

/// [`PROBE`]'s metadata: a free event, so the turn menu offers its play.
fn probe_metadata() -> CardMetadata {
    CardMetadata {
        code: PROBE,
        name: "Replay Probe".to_owned(),
        traits: Vec::new(),
        text: None,
        back_name: None,
        back_text: None,
        pack_code: "_mock".to_owned(),
        weakness: None,
        kind: CardKind::Event {
            class: Class::Neutral,
            cost: Some(0),
            xp: Some(0),
            skill_icons: SkillIcons::default(),
            is_fast: false,
            deck_limit: 2,
            play_only_during_turn: false,
        },
    }
}

/// The registries the game is played under: [`PROBE`]'s effect does nothing.
fn harmless() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(probe_metadata())
            .with_abilities(PROBE, || vec![dsl::on_play(dsl::native(PROBE_TAG))])
            .with_native_effect(PROBE_TAG, |_, _| EngineOutcome::Done)
            .build(),
        ..common::REGISTRIES
    });
    *REGISTRIES
}

/// The registries the game is reloaded under: [`PROBE`]'s effect panics, as
/// an engine handler a deploy broke would.
fn panicking() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(probe_metadata())
            .with_abilities(PROBE, || vec![dsl::on_play(dsl::native(PROBE_TAG))])
            .with_native_effect(PROBE_TAG, |_, _| panic!("{PANIC_MESSAGE}"))
            .build(),
        ..common::REGISTRIES
    });
    *REGISTRIES
}

/// A game of the mock scenario the [`TEST_ACCOUNT`] created, holds and is a
/// member of, played under [`harmless`]: the mulligan kept (seq 0), setup
/// started (seq 1), then [`PROBE`] played (seq 2).
async fn probe_played(pool: &SqlitePool, game_id: &str) {
    let tester = common::test_account(pool).await;
    let start = protocol::lobby::Start {
        roster: vec![test_support::roster_entry(test_support::TEST_INV, vec![PROBE]).into()],
        ..common::solo_start(tester)
    };
    let mut session = common::start_game(pool, harmless(), game_id, tester, start).await;
    session
        .apply(
            tester,
            session.live().prompt(),
            answer(InputResponse::PickMultiple { selected: vec![] }),
        )
        .await
        .expect("the mulligan is accepted");
    session
        .apply(tester, session.live().prompt(), common::start_setup())
        .await
        .expect("the lead starts setup");
    let EngineOutcome::AwaitingInput { request, .. } = session.live().outcome() else {
        panic!("expected the turn menu, got {:?}", session.live().outcome());
    };
    let play = request
        .options
        .iter()
        .find(|option| option.label == "Play Replay Probe")
        .unwrap_or_else(|| panic!("the turn menu offers the probe: {:?}", request.options))
        .id;
    session
        .apply(
            tester,
            session.live().prompt(),
            answer(InputResponse::PickSingle(play)),
        )
        .await
        .expect("the probe's play is accepted");
    sqlx::query("INSERT INTO game_members (game_id, account_id) VALUES (?, ?)")
        .bind(game_id)
        .bind(tester.0)
        .execute(pool)
        .await
        .expect("add the Tester as a member");
}

fn answer(response: InputResponse) -> PlayerAction {
    PlayerAction::ResolveInput {
        investigator: InvestigatorId(1),
        response,
    }
}

#[tokio::test]
async fn a_game_whose_replay_panics_is_unresumable_at_the_answer_that_panics() {
    let pool = common::memory_pool().await;
    probe_played(&pool, "broken").await;

    let loaded = GameSession::load(pool.clone(), panicking(), &GameId::new("broken")).await;

    match loaded {
        Err(SessionError::Unresumable { game_id, reason }) => {
            assert_eq!(game_id, GameId::new("broken"));
            assert_eq!(
                *reason,
                UnresumableReason::Replay {
                    seq: 2,
                    reason: ReplayFailure::Panicked(PANIC_MESSAGE.to_owned()),
                },
            );
        }
        Err(other) => panic!("expected an unresumable game, got {other:?}"),
        Ok(_) => panic!("expected an unresumable game, but it loaded"),
    }
    assert_eq!(common::stored_rows(&pool, "broken").await, (1, 3));
}

/// Beside a game that still loads, so the panicking one is seen not to fail
/// the member's whole listing.
#[tokio::test]
async fn a_game_whose_replay_panics_is_listed_where_it_stopped_and_its_creator_deletes_it() {
    let pool = common::memory_pool().await;
    probe_played(&pool, "broken").await;
    your_games::played_by_an_older_build(&pool, "intact").await;
    let addr = common::spawn_server_on(pool, panicking()).await;

    let listing = your_games::listing_for(addr, TEST_ACCOUNT).await;

    let state = |game_id: &str| {
        listing
            .iter()
            .find(|entry| entry.game_id.as_str() == game_id)
            .unwrap_or_else(|| panic!("{game_id} is listed: {listing:?}"))
            .state
            .clone()
    };
    let GameEntryState::Unresumable(summary) = state("broken") else {
        panic!("the broken game is listed unresumable: {listing:?}");
    };
    assert_eq!(
        summary.reason,
        UnresumableCause::Replay {
            seq: 2,
            cause: ReplayCause::Panicked,
        }
    );
    assert_eq!(summary.logged_answers, 3);
    assert!(
        matches!(state("intact"), GameEntryState::Live(_)),
        "the other game still loads: {listing:?}"
    );

    let cookie = common::sign_in_over_http(addr, TEST_ACCOUNT).await;
    let deleted = common::send_with_cookie(
        common::http().delete(format!("http://{addr}/games/broken")),
        Some(&cookie),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

    let listing = your_games::listing_for(addr, TEST_ACCOUNT).await;
    assert_eq!(
        listing
            .iter()
            .map(|entry| entry.game_id.as_str())
            .collect::<Vec<_>>(),
        ["intact"]
    );
    let mut again = common::connect(addr, "broken").await;
    common::assert_closed_with(&mut again, CLOSE_GAME_NOT_FOUND).await;
}
