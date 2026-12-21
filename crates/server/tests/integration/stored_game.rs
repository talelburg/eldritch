//! A stored game is its creation inputs plus its action log (ADR 0022): a
//! reload starts the game again from those inputs and replays the log, and a
//! game it can't rebuild is reported as an unresumable game with its rows kept.
//!
//! These tests are about the rows: what is stored, and what a load makes of
//! rows it can't read. Each kind of replay drift is a value test on
//! `LiveGame::replay`, in `protocol`'s live-game tests.

use std::time::{SystemTime, UNIX_EPOCH};

use cards::impls::{amnesia, daisy_walker, roland_banks, silver_twilight_acolyte};
use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::{EngineOutcome, OptionId};
use game_core::event::Event;
use game_core::scenario::ScenarioId;
use game_core::state::game_state::GameState;
use game_core::state::investigator::InvestigatorId;
use game_core::state::{
    CampaignNote, CampaignRecord, ChaosBag, ChaosToken, Difficulty, InvestigatorRecord,
};
use game_core::test_support;
use protocol::campaign_page::Start;
use protocol::event_log::{Answered, BatchHeader, MultiPick};
use protocol::GameId;
use scenarios::the_gathering;
use server::session::{GameSession, SessionError, UnresumableReason};
use sqlx::{Row as _, SqlitePool};

use crate::common;
use crate::common::arkham_build::{starter_decklist, DAISY_STARTER, ROLAND_STARTER};

#[tokio::test]
async fn a_played_game_resumes_at_the_same_state_and_outcome() {
    let pool = common::memory_pool().await;
    let mut session = common::create_game(&pool, "played").await.session;
    common::keep_hand(&pool, &mut session).await;
    common::start_setup(&pool, &mut session).await;
    session
        .apply(
            common::test_account(&pool).await,
            session.live().prompt(),
            pick(turn_option(&session, "Gain resource")),
        )
        .await
        .expect("accepted");

    let loaded = GameSession::load(pool, common::REGISTRIES, &GameId::new("played"))
        .await
        .unwrap()
        .expect("game exists");

    assert_eq!(loaded.live().state(), session.live().state());
    assert_eq!(loaded.live().outcome(), session.live().outcome());
    let headers: Vec<_> = loaded.live().log().iter().map(|b| &b.header).collect();
    assert_eq!(
        headers,
        [
            &BatchHeader::Start,
            &BatchHeader::Answer {
                by: InvestigatorId(1),
                what: Answered::PickMultiple {
                    picking: MultiPick::Mulligan,
                    labels: Vec::new(),
                    hidden: true,
                },
            },
            &BatchHeader::Answer {
                by: InvestigatorId(1),
                what: Answered::Confirm,
            },
            &BatchHeader::Answer {
                by: InvestigatorId(1),
                what: Answered::Pick {
                    label: "Gain resource".to_string(),
                    hidden: false,
                },
            },
        ],
        "Start's batch, then one per answer",
    );
    assert_eq!(
        loaded.live().log(),
        session.live().log(),
        "the reloaded event log is the live session's, batch for batch",
    );
}

/// Roland and Daisy start The Gathering in a campaign already under way, with
/// their starter decks, Roland dealt Silver Twilight Acolyte 01102 and Daisy
/// Amnesia 01096. Everything the campaign brought is in the reloaded game,
/// and the weaknesses left over are still stored.
#[tokio::test]
async fn a_reloaded_game_keeps_its_trauma_bag_log_and_remaining_weakness_pool() {
    let pool = common::memory_pool().await;
    let creator = common::test_account(&pool).await;
    let note = CampaignNote::from_static("a note of the last scenario");
    let record = CampaignRecord::new(
        Difficulty::Hard,
        ChaosBag::new([ChaosToken::Skull, ChaosToken::Numeric(-5)]),
    )
    .with_investigator(
        roland_banks::CODE,
        InvestigatorRecord {
            physical_trauma: 2,
            mental_trauma: 1,
            basic_weaknesses: vec![silver_twilight_acolyte::CODE],
            ..InvestigatorRecord::default()
        },
    )
    .with_investigator(
        daisy_walker::CODE,
        InvestigatorRecord {
            basic_weaknesses: vec![amnesia::CODE],
            ..InvestigatorRecord::default()
        },
    )
    .with_note(note.clone());
    let seated = |starter: &str| {
        let decklist = starter_decklist(starter);
        decklist.seated(&record.investigators()[&decklist.investigator])
    };
    let roster = vec![seated(ROLAND_STARTER), seated(DAISY_STARTER)];
    let start = Start {
        scenario_id: ScenarioId::new(the_gathering::ID),
        assignment: common::assign_all(creator, &roster),
        roster,
        lead: 0,
    };
    let new_game = GameSession::set_up(
        server::REGISTRIES,
        GameId::new("campaign"),
        start.clone(),
        record.clone(),
    )
    .expect("the game is set up");
    let session = common::store_game(&pool, creator, &start, new_game)
        .await
        .session;

    let loaded = GameSession::load(pool.clone(), server::REGISTRIES, &GameId::new("campaign"))
        .await
        .expect("the game loads")
        .expect("the game exists");

    let state = loaded.live().state();
    assert_eq!(state, session.live().state());
    let roland = &state.investigators[&InvestigatorId(1)];
    assert_eq!((roland.damage(), roland.horror()), (2, 1));
    assert_eq!(
        state.chaos_bag.tokens,
        [ChaosToken::Skull, ChaosToken::Numeric(-5)]
    );
    assert!(state.campaign_record().log().is_recorded(&note));
    assert_eq!(state.campaign_record().difficulty(), Difficulty::Hard);

    let inputs = common::stored_inputs(&pool, "campaign").await;
    assert_eq!(inputs.campaign_record, record);
    let remaining = inputs.remaining_weakness_pool;
    assert_eq!(
        remaining.len(),
        8,
        "a Core Set's ten, less Roland's Silver Twilight Acolyte and Daisy's Amnesia: {remaining:?}"
    );
    assert!(!remaining.contains(&silver_twilight_acolyte::CODE));
    let amnesias = remaining.iter().filter(|&card| *card == amnesia::CODE);
    assert_eq!(amnesias.count(), 1, "the box's other Amnesia");
}

#[tokio::test]
async fn no_stored_column_holds_serialized_engine_state() {
    let pool = common::memory_pool().await;
    let mut session = common::create_game(&pool, "inputs-only").await.session;
    common::keep_hand(&pool, &mut session).await;

    for (table, select) in [
        ("games", "SELECT * FROM games"),
        ("actions", "SELECT * FROM actions"),
    ] {
        let rows = sqlx::query(select).fetch_all(&pool).await.unwrap();
        assert!(!rows.is_empty(), "`{table}` holds the game");
        for row in rows {
            for column in 0..row.len() {
                // An INTEGER column doesn't decode as text, and holds no JSON.
                let Ok(text) = row.try_get::<String, _>(column) else {
                    continue;
                };
                assert!(
                    serde_json::from_str::<GameState>(&text).is_err()
                        && serde_json::from_str::<EngineOutcome>(&text).is_err()
                        && serde_json::from_str::<Vec<Event>>(&text).is_err(),
                    "`{table}` column {column} holds serialized engine state: {text}",
                );
            }
        }
    }
}

#[tokio::test]
async fn each_logged_action_records_when_it_was_applied() {
    let pool = common::memory_pool().await;
    let mut session = common::create_game(&pool, "timed").await.session;
    let before = unix_millis();
    common::keep_hand(&pool, &mut session).await;
    let after = unix_millis();

    let (at,): (i64,) = sqlx::query_as("SELECT at FROM actions WHERE game_id = ? AND seq = 0")
        .bind("timed")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(
        (before..=after).contains(&at),
        "`at` {at} is when the action was applied, between {before} and {after}",
    );
}

#[tokio::test]
async fn a_game_whose_scenario_is_gone_is_unresumable() {
    let pool = common::memory_pool().await;
    let mut session = common::create_game(&pool, "unregistered").await.session;
    common::keep_hand(&pool, &mut session).await;
    // As if a PR had removed the game's scenario from the registry.
    sqlx::query(
        "UPDATE games SET inputs = json_set(inputs, '$.scenario_id', 'no-such-scenario') \
         WHERE game_id = ?",
    )
    .bind("unregistered")
    .execute(&pool)
    .await
    .unwrap();

    let reason = expect_unresumable(&pool, "unregistered").await;

    assert_eq!(
        reason,
        UnresumableReason::Start("unknown scenario: no-such-scenario".to_owned()),
    );
    assert_eq!(common::stored_rows(&pool, "unregistered").await, (1, 1));
}

#[tokio::test]
async fn a_game_stored_in_another_format_version_is_a_version_error() {
    // 1 is the format before a logged answer named what it answered, 2 the
    // format before it named the investigator answering, and 3 the format
    // before the creation inputs were stored as one value.
    for version in [0_i64, 1, 2, 3, 99] {
        let pool = common::memory_pool().await;
        let mut session = common::create_game(&pool, "versioned").await.session;
        common::keep_hand(&pool, &mut session).await;
        common::set_format_version(&pool, "versioned", version).await;

        let reason = expect_unresumable(&pool, "versioned").await;

        assert_eq!(reason, UnresumableReason::Version { found: version });
        assert_eq!(common::stored_rows(&pool, "versioned").await, (1, 1));
    }
}

/// A row of this build's format version holds inputs this build wrote, so one
/// it can't read is a corrupt row rather than a game of another build.
#[tokio::test]
async fn a_current_game_whose_inputs_dont_parse_is_a_corrupt_row_not_unresumable() {
    let pool = common::memory_pool().await;
    common::create_game(&pool, "corrupt").await;
    common::set_inputs(&pool, "corrupt", "{}").await;

    let loaded = GameSession::load(pool, common::REGISTRIES, &GameId::new("corrupt")).await;

    assert!(matches!(loaded, Err(SessionError::Serde(_))));
}

/// The campaign's investigator is the one place its holder is stored, so a
/// game seating one its campaign lacks is a corrupt row: nobody would answer
/// for it, and nothing falls back to the creator.
#[tokio::test]
async fn a_game_seating_an_investigator_its_campaign_lacks_is_a_corrupt_row() {
    let pool = common::memory_pool().await;
    let campaign = common::create_game(&pool, "unheld").await.campaign_id;
    sqlx::query("DELETE FROM campaign_investigators WHERE campaign_id = ?")
        .bind(campaign.as_str())
        .execute(&pool)
        .await
        .expect("delete the campaign's investigator");

    let loaded = GameSession::load(pool, common::REGISTRIES, &GameId::new("unheld")).await;

    assert!(
        matches!(&loaded, Err(SessionError::NoHolder(code)) if code.as_str() == test_support::TEST_INV),
        "{:?}",
        loaded.err()
    );
}

#[tokio::test]
async fn an_unknown_game_is_absent_not_unresumable() {
    let pool = common::memory_pool().await;

    let loaded = GameSession::load(pool, common::REGISTRIES, &GameId::new("nope"))
        .await
        .expect("an unknown game is not an error");

    assert!(loaded.is_none());
}

fn pick(option: OptionId) -> PlayerAction {
    PlayerAction::ResolveInput {
        investigator: InvestigatorId(1),
        response: InputResponse::PickSingle(option),
    }
}

/// The id of the option labelled `label` on the prompt `session` awaits.
fn turn_option(session: &GameSession, label: &str) -> OptionId {
    let EngineOutcome::AwaitingInput { request, .. } = &session.live().outcome() else {
        panic!("expected a prompt, got {:?}", session.live().outcome());
    };
    request
        .options
        .iter()
        .find(|option| option.label == label)
        .unwrap_or_else(|| panic!("no `{label}` option in {:?}", request.options))
        .id
}

/// Load `game_id`, which must fail as unresumable under its own id, and
/// return the reason.
async fn expect_unresumable(pool: &SqlitePool, game_id: &str) -> UnresumableReason {
    match GameSession::load(pool.clone(), common::REGISTRIES, &GameId::new(game_id)).await {
        Err(SessionError::Unresumable {
            game_id: failed,
            reason,
        }) => {
            assert_eq!(failed.as_str(), game_id, "the failure names its game");
            *reason
        }
        Err(other) => panic!("expected an unresumable game, got {other:?}"),
        Ok(_) => panic!("expected an unresumable game, but it loaded"),
    }
}

fn unix_millis() -> i64 {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after the epoch")
        .as_millis();
    i64::try_from(millis).expect("millis fit an i64")
}
