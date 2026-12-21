//! Regression for #512: the events emitted when a game starts are delivered in
//! the reconnect baseline `Hello`, as the event log's first batch, so the
//! client's event log can show the opening draws / shuffles / weakness
//! set-aside.
//!
//! This is the path the live client hits: Start creates and persists the
//! session, then the websocket connection reloads it from the DB (the
//! in-memory created session is not held), so the events must come back from
//! the reload, which starts the game again — not just live in memory.

use game_core::event::Event;
use protocol::event_log::BatchHeader;
use protocol::ServerMessage;

use crate::common;

#[tokio::test]
async fn hello_carries_starts_batch_after_reload_from_db() {
    let pool = common::memory_pool().await;
    // Create + persist a game (as Start does), then spin a server that
    // serves it purely from the DB — proving the events come from the reload,
    // not a retained in-memory session.
    let campaign = common::create_game(&pool, "g-start-events")
        .await
        .campaign_id;
    let addr = common::spawn_server(pool).await;

    let mut c = common::connect(addr, campaign.as_str()).await;
    match common::recv(&mut c).await {
        ServerMessage::Hello { log, .. } => {
            let [start] = log.as_slice() else {
                panic!("a game with no answers logs only Start's batch; got {log:?}");
            };
            assert_eq!(start.header, BatchHeader::Start);
            // ScenarioStarted is always emitted at Start, so it must be present.
            assert!(
                start
                    .events
                    .iter()
                    .any(|e| matches!(e, Event::ScenarioStarted)),
                "Start's batch should include ScenarioStarted; got {:?}",
                start.events,
            );
        }
        other => panic!("expected Hello, got {other:?}"),
    }
}
