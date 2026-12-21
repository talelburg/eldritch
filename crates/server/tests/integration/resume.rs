//! Reconnect + restart resume: a game paused at an in-flight
//! `AwaitingInput` is delivered to a reconnecting client (and rebuilt
//! by starting it again after a restart), and can be resolved over the wire.
//!
//! These are acceptance tests: the mechanics fall out of the generic
//! outcome handling (`load` starts from Start's outcome, replayed
//! actions overwrite; `Hello`/`Applied` carry the outcome,
//! `ResolveInput` is just another `Submit`). No new server code
//! is needed — these prove the pieces compose.

use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::{EngineOutcome, OptionId};
use game_core::state::investigator::InvestigatorId;
use protocol::{Applied, ClientMessage, LogPosition, Refusal, ServerMessage};

use crate::common;

#[tokio::test]
async fn reconnect_delivers_in_flight_awaiting_input() {
    let pool = common::memory_pool().await;
    let campaign = common::create_game(&pool, "g-resume").await.campaign_id;
    let addr = common::spawn_server(pool).await;

    // Connection A's first Hello is already AwaitingInput (the mulligan).
    let mut a = common::connect(addr, campaign.as_str()).await;
    match common::recv(&mut a).await {
        ServerMessage::Hello { outcome, .. } => {
            assert!(
                matches!(outcome, EngineOutcome::AwaitingInput { .. }),
                "first Hello must be mulligan-pending, got {outcome:?}"
            );
        }
        other => panic!("expected Hello, got {other:?}"),
    }

    // A fresh connection also sees the in-flight prompt in its Hello.
    let mut b = common::connect(addr, campaign.as_str()).await;
    match common::recv(&mut b).await {
        ServerMessage::Hello { outcome, .. } => {
            assert!(
                matches!(outcome, EngineOutcome::AwaitingInput { .. }),
                "reconnect must surface the in-flight AwaitingInput, got {outcome:?}"
            );
        }
        other => panic!("expected Hello(AwaitingInput), got {other:?}"),
    }
}

#[tokio::test]
async fn restart_restores_awaiting_input_by_starting_the_game_again() {
    let pool = common::memory_pool().await;
    let campaign = common::create_game(&pool, "g-restart").await.campaign_id;

    // "Restart": a fresh server with empty rooms over the same database.
    // The game has zero logged actions; AwaitingInput is Start's own
    // outcome, restored by starting the game again from the stored inputs.
    let addr = common::spawn_server(pool).await;
    let mut c = common::connect(addr, campaign.as_str()).await;
    match common::recv(&mut c).await {
        ServerMessage::Hello { outcome, .. } => {
            assert!(
                matches!(outcome, EngineOutcome::AwaitingInput { .. }),
                "restart must restore Start's AwaitingInput, got {outcome:?}"
            );
        }
        other => panic!("expected Hello(AwaitingInput), got {other:?}"),
    }
}

#[tokio::test]
async fn resolve_input_resumes_and_completes() {
    let pool = common::memory_pool().await;
    let campaign = common::create_game(&pool, "g-do-resolve").await.campaign_id;
    let addr = common::spawn_server(pool).await;

    let mut a = common::connect(addr, campaign.as_str()).await;
    let _ = common::recv(&mut a).await; // Hello (AwaitingInput — mulligan already pending)

    // Resolve: keep the whole hand (empty redraw). The mulligan completes and
    // the engine goes on to ask the lead to start the scenario's setup
    // (`AwaitingInput`) — i.e. the resolve is accepted and makes progress, not
    // rejected.
    common::send(
        &mut a,
        &ClientMessage::Submit {
            prompt: LogPosition(0),
            action: PlayerAction::ResolveInput {
                investigator: InvestigatorId(1),
                response: InputResponse::PickMultiple { selected: vec![] },
            },
        },
    )
    .await;
    match common::recv(&mut a).await {
        ServerMessage::Applied(Applied { outcome, .. }) => {
            assert!(
                !matches!(outcome, EngineOutcome::Rejected { .. }),
                "resolving the mulligan is accepted and drives forward, got {outcome:?}"
            );
        }
        other => panic!("expected Applied(completed), got {other:?}"),
    }
}

#[tokio::test]
async fn invalid_mulligan_response_is_rejected() {
    let pool = common::memory_pool().await;
    let campaign = common::create_game(&pool, "g-busy").await.campaign_id;
    let addr = common::spawn_server(pool).await;

    let mut a = common::connect(addr, campaign.as_str()).await;
    let _ = common::recv(&mut a).await; // Hello (AwaitingInput — mulligan already pending)

    // Submitting a ResolveInput with an out-of-range option against the
    // mulligan is rejected: OptionId(999_999) is out of bounds since the
    // deck is empty (hand size 0).
    common::send(
        &mut a,
        &ClientMessage::Submit {
            prompt: LogPosition(0),
            action: PlayerAction::ResolveInput {
                investigator: InvestigatorId(1),
                response: InputResponse::PickMultiple {
                    selected: vec![OptionId(999_999)],
                },
            },
        },
    )
    .await;
    match common::recv(&mut a).await {
        ServerMessage::Rejected(Refusal::Engine(_)) => {}
        other => panic!("expected Rejected while awaiting input, got {other:?}"),
    }
}
