//! Schema migrations: a fresh database brought up by the embedded migrator,
//! and one that already holds games.

use cards::impls::{agnes_baker, daisy_walker, knife, roland_banks};
use game_core::state::{CampaignRecord, InvestigatorRecord};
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

/// A database from before every pick was imported, holding a begun campaign
/// with a game being played and a lobby with a pick that imported no deck and
/// one that did: nothing is converted, every campaign goes with its game, and
/// both accounts stay. The column of how a pick met its *"1 random basic
/// weakness"* goes too.
#[tokio::test]
async fn every_pick_imported_deletes_every_campaign_and_keeps_the_accounts() {
    let pool = migrated_to(14).await;
    let tester = common::test_account(&pool).await;
    let other = common::add_account(&pool, OTHER_ACCOUNT).await;
    let rows = format!(
        "INSERT INTO campaigns (campaign_id, campaign, creator, lead, record, record_format, \
         created_at) VALUES ('begun', '{campaign}', {tester}, '{roland}', '{{}}', 1, 0), \
         ('open', '{campaign}', {tester}, NULL, NULL, NULL, 0); \
         INSERT INTO games (game_id, campaign_id, format_version, created_build, inputs, \
         start_fingerprint, setup_fingerprint, created_at) \
         VALUES ('played', 'begun', 4, 'an older build', '{{}}', '{{}}', NULL, 0); \
         UPDATE campaigns SET current_game = 'played' WHERE campaign_id = 'begun'; \
         INSERT INTO actions (game_id, seq, answer, draws, at) VALUES ('played', 0, '{{}}', 0, 0); \
         INSERT INTO campaign_members (campaign_id, account_id) VALUES ('begun', {tester}), \
         ('begun', {other}), ('open', {tester}), ('open', {other}); \
         INSERT INTO campaign_investigators (campaign_id, investigator, holder, weakness, \
         position, decklist, deck_name) \
         VALUES ('begun', '{roland}', {tester}, 'fixed', 0, NULL, NULL), \
         ('open', '{roland}', {tester}, 'fixed', 0, NULL, NULL), \
         ('open', '{daisy}', {other}, 'random', 1, '{{\"01002\":1}}', 'A deck for Daisy');",
        tester = tester.0,
        other = other.0,
        campaign = common::TEST_CAMPAIGN.id,
        daisy = daisy_walker::CODE,
        roland = roland_banks::CODE,
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(rows))
        .execute(&pool)
        .await
        .expect("store a begun campaign with its game, and a lobby");

    MIGRATOR
        .run(&pool)
        .await
        .expect("migrate to the current schema");

    for table in [
        "SELECT COUNT(*) FROM campaigns",
        "SELECT COUNT(*) FROM campaign_members",
        "SELECT COUNT(*) FROM campaign_investigators",
        "SELECT COUNT(*) FROM games",
        "SELECT COUNT(*) FROM actions",
    ] {
        assert_eq!(count(&pool, table).await, 0, "{table}");
    }
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM pragma_table_info('campaign_investigators') \
             WHERE name = 'weakness'"
        )
        .await,
        0,
        "the weakness column is gone"
    );

    let addr = common::spawn_server(pool).await;
    for name in [TEST_ACCOUNT, OTHER_ACCOUNT] {
        // Listing signs in: the account is still on the allowlist.
        let listing = your_games::listing_for(addr, name).await;
        assert!(listing.is_empty(), "{name}'s campaigns: {listing:?}");
    }
    for gone in ["begun", "open"] {
        let mut ws = common::connect(addr, gone).await;
        common::assert_closed_with(&mut ws, CLOSE_GAME_NOT_FOUND).await;
    }
}

/// A database from before a scenario result kept the record at its Start,
/// holding two finished games of one campaign: one in the stored-game format
/// whose inputs carry the record, and one in an older format. The first
/// result takes its game's record; the second is left without one.
#[tokio::test]
async fn keeping_the_record_at_start_takes_it_from_each_readable_games_inputs() {
    let pool = migrated_to(16).await;
    let tester = common::test_account(&pool).await;
    let at_start = common::new_record().with_investigator(
        roland_banks::CODE,
        InvestigatorRecord {
            mental_trauma: 1,
            ..InvestigatorRecord::default()
        },
    );
    let inputs = serde_json::json!({
        "scenario_id": common::TEST_SCENARIO_ID,
        "seed": u64::MAX,
        "campaign_record": at_start,
    });
    let rows = format!(
        "INSERT INTO campaigns (campaign_id, campaign, creator, lead, record, record_format, \
         created_at) VALUES ('begun', '{campaign}', {tester}, '{roland}', '{{}}', 1, 0); \
         INSERT INTO games (game_id, campaign_id, format_version, created_build, inputs, \
         start_fingerprint, setup_fingerprint, created_at) \
         VALUES ('readable', 'begun', 4, 'an older build', '{inputs}', '{{}}', NULL, 0), \
         ('older', 'begun', 3, 'an older build', '{inputs}', '{{}}', NULL, 1); \
         INSERT INTO scenario_results (game_id, campaign_id, scenario, ending, record, result, \
         format_version, finished_at) \
         VALUES ('readable', 'begun', 'the-gathering', '\"NoResolution\"', '{{}}', '{{}}', 1, 0), \
         ('older', 'begun', 'the-gathering', '\"NoResolution\"', '{{}}', '{{}}', 1, 1);",
        tester = tester.0,
        campaign = common::TEST_CAMPAIGN.id,
        roland = roland_banks::CODE,
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(rows))
        .execute(&pool)
        .await
        .expect("store a campaign with two finished games");

    MIGRATOR
        .run(&pool)
        .await
        .expect("migrate to the current schema");

    let kept: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT game_id, record_at_start FROM scenario_results ORDER BY result_id")
            .fetch_all(&pool)
            .await
            .expect("read the results");
    let kept: Vec<(&str, Option<CampaignRecord>)> = kept
        .iter()
        .map(|(game_id, record)| {
            let record = record
                .as_deref()
                .map(|json| serde_json::from_str(json).expect("the kept record reads"));
            (game_id.as_str(), record)
        })
        .collect();
    assert_eq!(kept, [("readable", Some(at_start)), ("older", None)]);
}

/// The scenario each of the campaign `campaign_id`'s investigators was first
/// seated for, by card code in seating order, and whether any sits out.
async fn first_seated_for(pool: &SqlitePool, campaign_id: &str) -> Vec<(String, Option<String>)> {
    let rows: Vec<(String, Option<String>, bool)> = sqlx::query_as(
        "SELECT investigator, first_seated_for, sitting_out FROM campaign_investigators \
         WHERE campaign_id = ? ORDER BY position",
    )
    .bind(campaign_id)
    .fetch_all(pool)
    .await
    .expect("read the investigators");
    assert!(
        rows.iter().all(|(_, _, sitting_out)| !sitting_out),
        "nobody sits out: {rows:?}"
    );
    rows.into_iter()
        .map(|(investigator, scenario, _)| (investigator, scenario))
        .collect()
}

/// A database from before an investigator could sit out: before it,
/// every Start seated every investigator, so each investigator of a campaign
/// with a game is used since the campaign's first game's scenario. One whose
/// campaign is still in its lobby isn't, and nobody sits out.
#[tokio::test]
async fn every_investigator_of_a_campaign_with_a_game_is_used_since_its_first_scenario() {
    let pool = migrated_to(17).await;
    let tester = common::test_account(&pool).await;
    let other = common::add_account(&pool, OTHER_ACCOUNT).await;
    let investigator = |campaign: &str, code: &str, holder: i64, position: i64| {
        format!("('{campaign}', '{code}', {holder}, {position}, '{{}}', 'a deck')")
    };
    let rows = format!(
        "INSERT INTO campaigns (campaign_id, campaign, creator, lead, record, record_format, \
         created_at) VALUES ('played', '{campaign}', {tester}, '{roland}', '{{}}', 1, 0), \
         ('open', '{campaign}', {tester}, NULL, NULL, NULL, 0); \
         INSERT INTO games (game_id, campaign_id, format_version, created_build, inputs, \
         start_fingerprint, setup_fingerprint, created_at) \
         VALUES ('second', 'played', 4, 'an older build', \
         '{{\"scenario_id\":\"the-midnight-masks\",\"seed\":18446744073709551615}}', '{{}}', NULL, 2), \
         ('first', 'played', 4, 'an older build', \
         '{{\"scenario_id\":\"the-gathering\",\"seed\":18446744073709551615}}', '{{}}', NULL, 1); \
         INSERT INTO campaign_members (campaign_id, account_id) VALUES ('played', {tester}), \
         ('played', {other}), ('open', {tester}); \
         INSERT INTO campaign_investigators (campaign_id, investigator, holder, position, \
         decklist, deck_name) VALUES {roland_played}, {daisy_played}, {agnes_open};",
        tester = tester.0,
        campaign = common::TEST_CAMPAIGN.id,
        roland = roland_banks::CODE,
        roland_played = investigator("played", roland_banks::CODE.as_str(), tester.0, 0),
        daisy_played = investigator("played", daisy_walker::CODE.as_str(), other.0, 1),
        agnes_open = investigator("open", agnes_baker::CODE.as_str(), tester.0, 0),
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(rows))
        .execute(&pool)
        .await
        .expect("store a campaign with two games, and a lobby");

    MIGRATOR
        .run(&pool)
        .await
        .expect("migrate to the current schema");

    let gathering = Some("the-gathering".to_string());
    assert_eq!(
        first_seated_for(&pool, "played").await,
        [
            (roland_banks::CODE.to_string(), gathering.clone()),
            (daisy_walker::CODE.to_string(), gathering)
        ]
    );
    assert_eq!(
        first_seated_for(&pool, "open").await,
        [(agnes_baker::CODE.to_string(), None)]
    );
}

/// A database from before a deck could be updated between scenarios, holding
/// a campaign that finished one: nobody's deck was updated since. Both
/// investigators are kept, ready mark included.
#[tokio::test]
async fn every_investigator_stored_before_deck_updates_is_kept_as_not_updated() {
    let pool = migrated_to(21).await;
    let tester = common::test_account(&pool).await;
    let rows = format!(
        "INSERT INTO campaigns (campaign_id, campaign, creator, lead, record, record_format, \
         created_at) VALUES ('played', '{campaign}', {tester}, '{roland}', '{{}}', 1, 0); \
         INSERT INTO campaign_members (campaign_id, account_id) VALUES ('played', {tester}); \
         INSERT INTO campaign_investigators (campaign_id, investigator, holder, position, \
         decklist, deck_name, ready, first_seated_for) VALUES \
         ('played', '{roland}', {tester}, 0, '{{}}', 'a deck', 1, 'the-gathering'), \
         ('played', '{daisy}', {tester}, 1, '{{}}', 'a deck', 0, 'the-gathering');",
        tester = tester.0,
        campaign = common::TEST_CAMPAIGN.id,
        roland = roland_banks::CODE,
        daisy = daisy_walker::CODE,
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(rows))
        .execute(&pool)
        .await
        .expect("store a campaign between scenarios");

    MIGRATOR
        .run(&pool)
        .await
        .expect("migrate to the current schema");

    let investigators: Vec<(String, bool, bool)> = sqlx::query_as(
        "SELECT investigator, ready, deck_updated FROM campaign_investigators \
         WHERE campaign_id = 'played' ORDER BY position",
    )
    .fetch_all(&pool)
    .await
    .expect("read the investigators");
    assert_eq!(
        investigators,
        [
            (roland_banks::CODE.to_string(), true, false),
            (daisy_walker::CODE.to_string(), false, false)
        ]
    );
}

/// A database from before a deck on a taboo list played by it, holding decks
/// warned that their list wasn't applied: that warning goes, and every other
/// one stays, in order. The campaign's members can still list it, which they
/// couldn't with a warning that doesn't read.
#[tokio::test]
async fn the_warning_that_a_taboo_list_isnt_applied_is_dropped_and_every_other_kept() {
    const TABOO: &str = r#"{"warning":"taboo_not_applied"}"#;
    const TOO_FEW: &str = r#"{"warning":"problem","problem":"too_few_cards"}"#;
    const TOO_MANY: &str = r#"{"warning":"problem","problem":"too_many_cards"}"#;
    let pool = migrated_to(22).await;
    let tester = common::test_account(&pool).await;
    let investigator = |code: &str, position: i64, taboo: &str, warnings: &str| {
        format!(
            "('open', '{code}', {tester}, {position}, '{{\"{knife}\":2}}', {taboo}, 'a deck', \
             '[{warnings}]')",
            tester = tester.0,
            knife = knife::CODE,
        )
    };
    let rows = format!(
        "INSERT INTO campaigns (campaign_id, campaign, creator, created_at) \
         VALUES ('open', '{campaign}', {tester}, 0); \
         INSERT INTO campaign_members (campaign_id, account_id) VALUES ('open', {tester}); \
         INSERT INTO campaign_investigators (campaign_id, investigator, holder, position, \
         decklist, taboo, deck_name, warnings) VALUES {roland}, {daisy}, {agnes};",
        tester = tester.0,
        campaign = common::TEST_CAMPAIGN.id,
        roland = investigator(roland_banks::CODE.as_str(), 0, "9", TABOO),
        daisy = investigator(
            daisy_walker::CODE.as_str(),
            1,
            "9",
            &format!("{TOO_FEW},{TABOO},{TOO_MANY}")
        ),
        agnes = investigator(agnes_baker::CODE.as_str(), 2, "NULL", TOO_FEW),
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(rows))
        .execute(&pool)
        .await
        .expect("store a lobby of three decks");

    MIGRATOR
        .run(&pool)
        .await
        .expect("migrate to the current schema");

    let kept: Vec<(String, Option<i64>, String)> = sqlx::query_as(
        "SELECT investigator, taboo, warnings FROM campaign_investigators ORDER BY position",
    )
    .fetch_all(&pool)
    .await
    .expect("read the investigators");
    assert_eq!(
        kept,
        [
            (roland_banks::CODE.to_string(), Some(9), "[]".to_string()),
            (
                daisy_walker::CODE.to_string(),
                Some(9),
                format!("[{TOO_FEW},{TOO_MANY}]")
            ),
            (agnes_baker::CODE.to_string(), None, format!("[{TOO_FEW}]")),
        ]
    );

    let addr = common::spawn_server(pool).await;
    let listing = your_games::listing_for(addr, TEST_ACCOUNT).await;
    assert!(!listing.is_empty(), "the campaign is listed: {listing:?}");
}
