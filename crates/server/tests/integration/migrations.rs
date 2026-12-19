//! Schema migrations: a fresh database brought up by the embedded migrator,
//! and one that already holds games.

use cards::decks::WeaknessChoice;
use cards::impls::{daisy_walker, roland_banks};
use protocol::{GameId, CLOSE_GAME_NOT_FOUND};
use server::db::MIGRATOR;
use sqlx::sqlite::SqlitePoolOptions;

use crate::common::{self, OTHER_ACCOUNT, TEST_ACCOUNT};
use crate::lobby;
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

/// A database from before a game's creation inputs were one value, holding a
/// started game and an open lobby of the same two members.
#[tokio::test]
async fn storing_the_inputs_as_one_value_deletes_started_games_and_keeps_lobbies() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("open in-memory sqlite");
    MIGRATOR.run_to(11, &pool).await.expect("migrate to 11");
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

    MIGRATOR
        .run(&pool)
        .await
        .expect("migrate to the current schema");

    let (members,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM game_members WHERE game_id = 'started'")
            .fetch_one(&pool)
            .await
            .expect("count the started game's members");
    assert_eq!(members, 0, "the started game's members go with it");
    let addr = common::spawn_server(pool).await;
    for name in [TEST_ACCOUNT, OTHER_ACCOUNT] {
        let listing = your_games::listing_for(addr, name).await;
        let listed: Vec<&GameId> = listing.iter().map(|entry| &entry.game_id).collect();
        assert_eq!(listed, [&GameId::new("open")], "{name}'s games");
    }
    let mut gone = common::connect(addr, "started").await;
    common::assert_closed_with(&mut gone, CLOSE_GAME_NOT_FOUND).await;

    let mut ws = common::connect(addr, "open").await;
    let (_, view, joined) = lobby::recv_lobby(&mut ws).await;
    assert!(!joined, "the creator is a member already");
    assert_eq!(view.creator, tester);
    assert_eq!(lobby::member_names(&view), [OTHER_ACCOUNT, TEST_ACCOUNT]);
    let picks: Vec<_> = view
        .picks
        .iter()
        .map(|pick| (pick.investigator.clone(), pick.account, pick.weakness))
        .collect();
    assert_eq!(
        picks,
        [
            (daisy_walker::CODE, other, WeaknessChoice::Random),
            (roland_banks::CODE, tester, WeaknessChoice::Fixed),
        ]
    );
    assert_eq!(view.lead, Some(roland_banks::CODE));
}
