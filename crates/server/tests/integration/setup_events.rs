//! Regression for #512: the events emitted during scenario setup
//! (`seat_and_open`) are delivered in the reconnect baseline `Hello`, as the
//! event log's first batch, so the client's event log can show the opening
//! draws / shuffles / weakness set-aside.
//!
//! This is the path the live client hits: `POST /games` creates and persists
//! the session, then the websocket connection reloads it from the DB (the
//! in-memory created session is not held), so the events must come back from
//! the reload's re-run of setup — not just live in memory.

use game_core::event::Event;
use protocol::event_log::BatchHeader;
use protocol::ServerMessage;

use crate::common;

#[tokio::test]
async fn hello_carries_setups_batch_after_reload_from_db() {
    let pool = common::memory_pool().await;
    // Create + persist a game (as `POST /games` does), then spin a server that
    // serves it purely from the DB — proving the events come from the reload,
    // not a retained in-memory session.
    common::create_game(&pool, "g-setup-events").await;
    let addr = common::spawn_server(pool).await;

    let mut c = common::connect(addr, "g-setup-events").await;
    match common::recv(&mut c).await {
        ServerMessage::Hello { log, .. } => {
            let [setup] = log.as_slice() else {
                panic!("a game with no answers logs only setup's batch; got {log:?}");
            };
            assert_eq!(setup.header, BatchHeader::Setup);
            // ScenarioStarted is always emitted at setup, so it must be present.
            assert!(
                setup
                    .events
                    .iter()
                    .any(|e| matches!(e, Event::ScenarioStarted)),
                "setup's batch should include ScenarioStarted; got {:?}",
                setup.events,
            );
        }
        other => panic!("expected Hello, got {other:?}"),
    }
}
