//! Schema migrations: a fresh database brought up by the embedded migrator,
//! and one that already holds games.

use cards::impls::{daisy_walker, roland_banks};
use protocol::CLOSE_GAME_NOT_FOUND;
use server::db::MIGRATOR;
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

use crate::common::{self, OTHER_ACCOUNT, TEST_ACCOUNT};
use crate::your_games;

#[tokio::test]
async fn migrations_create_games_and_actions_tables() {
    // A single-connection in-memory pool keeps the whole database on one
    // connection, so migrations run on the same database the assertion
    // queries (default `sqlite::memory:` gives each connection its own).
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("open in-memory sqlite");

    MIGRATOR.run(&pool).await.expect("run migrations");

    let (count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM sqlite_master \
         WHERE type = 'table' AND name IN ('games', 'actions')",
    )
    .fetch_one(&pool)
    .await
    .expect("query sqlite_master");

    assert_eq!(count, 2, "both games and actions tables should exist");
}

/// A single-connection in-memory pool, migrated up to `version` and no further.
async fn migrated_to(version: i64) -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("open in-memory sqlite");
    MIGRATOR
        .run_to(version, &pool)
        .await
        .unwrap_or_else(|error| panic!("migrate to {version}: {error}"));
    pool
}

/// How many rows `query`, a `SELECT COUNT(*)`, counts in `pool`.
async fn count(pool: &SqlitePool, query: &'static str) -> i64 {
    let (count,): (i64,) = sqlx::query_as(query)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|error| panic!("{query}: {error}"));
    count
}

/// A database from before a game's creation inputs were one value, holding a
/// started game and an open lobby of the same two members. Migration 0012
/// deletes the game and keeps the lobby; a later migration deletes that too,
/// so the rows are read as 0012 left them.
#[tokio::test]
async fn storing_the_inputs_as_one_value_deletes_started_games_and_keeps_lobbies() {
    let pool = migrated_to(11).await;
    let tester = common::test_account(&pool).await;
    let other = common::add_account(&pool, OTHER_ACCOUNT).await;
    let rows = format!(
        "INSERT INTO games (game_id, format_version, created_build, creator, scenario_id, roster, \
         lead, rng_seed, interactive_acknowledge, setup_fingerprint, created_at) \
         VALUES ('started', 3, 'an older build', {tester}, '{scenario}', '[]', 0, 0, 1, '{{}}', 0); \
         INSERT INTO actions (game_id, seq, answer, draws, at) VALUES ('started', 0, '{{}}', 0, 0); \
         INSERT INTO game_assignments (game_id, investigator, account_id) \
         VALUES ('started', 1, {tester}); \
         INSERT INTO lobbies (game_id, scenario_id, creator, created_at, lead) \
         VALUES ('open', '{scenario}', {tester}, 0, '{roland}'); \
         INSERT INTO lobby_picks (game_id, investigator, account_id, weakness, position) \
         VALUES ('open', '{daisy}', {other}, 'random', 0), \
         ('open', '{roland}', {tester}, 'fixed', 1); \
         INSERT INTO game_members (game_id, account_id) VALUES ('started', {tester}), \
         ('open', {other}), ('started', {other}), ('open', {tester});",
        tester = tester.0,
        other = other.0,
        scenario = common::TEST_SCENARIO_ID,
        daisy = daisy_walker::CODE,
        roland = roland_banks::CODE,
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(rows))
        .execute(&pool)
        .await
        .expect("store a started game and a lobby");

    MIGRATOR.run_to(12, &pool).await.expect("migrate to 12");

    assert_eq!(count(&pool, "SELECT COUNT(*) FROM games").await, 0);
    assert_eq!(count(&pool, "SELECT COUNT(*) FROM actions").await, 0);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM game_assignments").await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM game_members WHERE game_id = 'started'"
        )
        .await,
        0,
        "the started game's members go with it"
    );
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM game_members WHERE game_id = 'open'"
        )
        .await,
        2,
        "the lobby keeps its members"
    );
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM lobby_picks WHERE game_id = 'open'"
        )
        .await,
        2,
        "the lobby keeps its picks"
    );
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM lobbies WHERE game_id = 'open' AND lead IS NOT NULL"
        )
        .await,
        1,
        "the lobby keeps its lead"
    );
}

/// A database from before a link opened a campaign, holding a started game
/// and an open lobby of the same two members: neither is converted, and both
/// accounts stay.
#[tokio::test]
async fn a_link_opening_a_campaign_deletes_every_game_and_lobby_and_keeps_the_accounts() {
    let pool = migrated_to(12).await;
    let tester = common::test_account(&pool).await;
    let other = common::add_account(&pool, OTHER_ACCOUNT).await;
    let rows = format!(
        "INSERT INTO games (game_id, format_version, created_build, creator, inputs, \
         start_fingerprint, setup_fingerprint, created_at) \
         VALUES ('started', 4, 'an older build', {tester}, '{{}}', '{{}}', NULL, 0); \
         INSERT INTO actions (game_id, seq, answer, draws, at) VALUES ('started', 0, '{{}}', 0, 0); \
         INSERT INTO game_assignments (game_id, investigator, account_id) \
         VALUES ('started', 1, {tester}); \
         INSERT INTO lobbies (game_id, scenario_id, creator, created_at, lead) \
         VALUES ('open', '{scenario}', {tester}, 0, '{roland}'); \
         INSERT INTO lobby_picks (game_id, investigator, account_id, weakness, position) \
         VALUES ('open', '{daisy}', {other}, 'random', 0), \
         ('open', '{roland}', {tester}, 'fixed', 1); \
         INSERT INTO game_members (game_id, account_id) VALUES ('started', {tester}), \
         ('open', {other}), ('started', {other}), ('open', {tester});",
        tester = tester.0,
        other = other.0,
        scenario = common::TEST_SCENARIO_ID,
        daisy = daisy_walker::CODE,
        roland = roland_banks::CODE,
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(rows))
        .execute(&pool)
        .await
        .expect("store a started game and a lobby");

    MIGRATOR
        .run(&pool)
        .await
        .expect("migrate to the current schema");

    let addr = common::spawn_server(pool).await;
    for name in [TEST_ACCOUNT, OTHER_ACCOUNT] {
        // Listing signs in: the account is still on the allowlist.
        let listing = your_games::listing_for(addr, name).await;
        assert!(listing.is_empty(), "{name}'s campaigns: {listing:?}");
    }
    for gone in ["started", "open"] {
        let mut ws = common::connect(addr, gone).await;
        common::assert_closed_with(&mut ws, CLOSE_GAME_NOT_FOUND).await;
    }
}
