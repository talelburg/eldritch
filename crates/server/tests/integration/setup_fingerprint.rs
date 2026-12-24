//! What a reload checks of a scenario's start and of its setup (ADR 0022).
//!
//! A game is played under one scenario module and reloaded under another
//! whose setup does something else, as a deploy that changed it would. The
//! `_sf_*` cards are probes: two locations, an act, an agenda, two fillers for
//! the encounter deck, and an enemy whose own Forced ability makes setup wait
//! for a click.
//!
//! What no setup can place yet is checked the other way round: the record is
//! replaced by the one a table with one thing changed would have left.

use std::sync::LazyLock;

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, ClueValue, HealthValue, Prey};
use card_dsl::dsl::{self, EventPattern, EventTiming};
use game_core::action::InputResponse;
use game_core::engine::{EngineOutcome, Registries, SetupCx};
use game_core::scenario::{ScenarioId, ScenarioModule, ScenarioRegistry};
use game_core::state::{
    CardInPlay, CardInstanceId, ChaosToken, Enemy, EnemyId, GameState, Investigator,
    InvestigatorId, Location, LocationId, Owner,
};
use game_core::test_support::{self, MockRegistry, NO_OP_MODULE};
use protocol::campaign_page::Start;
use protocol::{GameId, UnresumableCause};
use server::fingerprint::{FingerprintMismatch, FingerprintPart, Zone};
use server::session::{GameSession, SessionError, UnresumableReason};
use sqlx::SqlitePool;

use crate::common;

const ONE: InvestigatorId = InvestigatorId(1);

const STREET: CardCode = CardCode::from_static("_sf_street");
const CELLAR: CardCode = CardCode::from_static("_sf_cellar");
const ACT: CardCode = CardCode::from_static("_sf_act");
const AGENDA: CardCode = CardCode::from_static("_sf_agenda");
const FILLER: CardCode = CardCode::from_static("_sf_filler");
const OTHER: CardCode = CardCode::from_static("_sf_other");
const HERALD: CardCode = CardCode::from_static("_sf_herald");

// The ids the engine mints as setup puts each into play, in that order.
const STREET_ID: LocationId = LocationId(0);
const CELLAR_ID: LocationId = LocationId(1);
const HERALD_ID: EnemyId = EnemyId(0);

fn herald() -> CardMetadata {
    let kind = CardKind::Enemy {
        fight: 1,
        evade: 1,
        damage: 0,
        horror: 0,
        health: Some(HealthValue::Fixed(2)),
        victory: None,
        spawn: None,
        surge: false,
        peril: false,
        hunter: false,
        retaliate: false,
        prey: Prey::Default,
        quantity: 1,
    };
    test_support::test_card_metadata(HERALD, "Probe Herald", kind)
}

/// Two locations with everyone in the street, and the scenario's decks, the
/// encounter deck `encounter_deck` unshuffled.
fn set_up(cx: &mut SetupCx, encounter_deck: [CardCode; 3]) -> EngineOutcome {
    let street = cx.put_location_into_play(&STREET);
    cx.put_location_into_play(&CELLAR);
    cx.set_aside(&HERALD);
    cx.start_investigators_at(street);
    cx.add_to_encounter_deck(encounter_deck);
    cx.set_agenda_deck([AGENDA]);
    cx.set_act_deck([ACT]);
    EngineOutcome::Done
}

/// [`set_up`], with the herald spawned in the cellar, whose Forced ability
/// waits to be acknowledged before round 1 begins.
fn set_up_with_a_herald(cx: &mut SetupCx, encounter_deck: [CardCode; 3]) -> EngineOutcome {
    set_up(cx, encounter_deck);
    cx.put_set_aside_card_into_play(&HERALD, Some(&CELLAR), Owner::EncounterDeck)
}

const fn module(setup: fn(&mut SetupCx) -> EngineOutcome) -> ScenarioModule {
    ScenarioModule {
        setup,
        ..NO_OP_MODULE
    }
}

static FILLERS: ScenarioModule = module(|cx| set_up(cx, [FILLER, FILLER, FILLER]));
static CHANGED_DECK: ScenarioModule = module(|cx| set_up(cx, [FILLER, FILLER, OTHER]));
static HERALDED: ScenarioModule = module(|cx| set_up_with_a_herald(cx, [FILLER, FILLER, FILLER]));
static HERALDED_CHANGED_DECK: ScenarioModule =
    module(|cx| set_up_with_a_herald(cx, [FILLER, OTHER, FILLER]));

/// The probes, over the mock scenario.
fn probes() -> Registries {
    static CARDS: LazyLock<Registries> = LazyLock::new(|| {
        let location = || CardKind::Location {
            shroud: 2,
            printed_clues: ClueValue::PerInvestigator(1),
            victory: None,
        };
        let treachery = || CardKind::Treachery {
            surge: false,
            peril: false,
            quantity: 1,
        };
        let act = CardKind::Act {
            printed_clues: Some(ClueValue::PerInvestigator(2)),
            victory: None,
        };
        let agenda = CardKind::Agenda { doom_threshold: 4 };
        let mut cards = MockRegistry::new().with_card(herald());
        for (code, kind) in [
            (STREET, location()),
            (CELLAR, location()),
            (ACT, act),
            (AGENDA, agenda),
            (FILLER, treachery()),
            (OTHER, treachery()),
        ] {
            cards = cards.with_card(test_support::test_card_metadata(code, "Probe", kind));
        }
        Registries {
            cards: cards
                .with_abilities(HERALD, || {
                    dsl::abilities![dsl::forced_on_event(
                        EventPattern::EnteredPlay,
                        EventTiming::After,
                        dsl::native("sf:herald"),
                    )]
                })
                .with_native_effect("sf:herald", |_, _| EngineOutcome::Done)
                .build(),
            ..common::REGISTRIES
        }
    });
    *CARDS
}

/// The [`probes`], under which every scenario's module is the one `module_for`
/// names. A registry lives as long as the program, so each call leaks one.
fn serving(module_for: fn(&ScenarioId) -> Option<&'static ScenarioModule>) -> Registries {
    Registries {
        scenarios: Box::leak(Box::new(ScenarioRegistry { module_for })),
        ..probes()
    }
}

fn fillers() -> Registries {
    serving(|_| Some(&FILLERS))
}

fn changed_deck() -> Registries {
    serving(|_| Some(&CHANGED_DECK))
}

fn heralded() -> Registries {
    serving(|_| Some(&HERALDED))
}

fn heralded_changed_deck() -> Registries {
    serving(|_| Some(&HERALDED_CHANGED_DECK))
}

/// A one-investigator game at its mulligan, with three cards left in its
/// deck.
async fn start(pool: &SqlitePool, registries: Registries) -> GameSession {
    let tester = common::test_account(pool).await;
    let deck = vec![FILLER; 8];
    let start = Start {
        roster: vec![test_support::roster_entry(test_support::TEST_INV, deck)],
        ..common::solo_start(tester)
    };
    common::start_game(pool, registries, "g", tester, start)
        .await
        .session
}

/// Resolve the herald's Forced ability, the one option of the prompt.
async fn acknowledge(pool: &SqlitePool, session: &mut GameSession) {
    let EngineOutcome::AwaitingInput { request, .. } = session.live().outcome() else {
        panic!("expected a prompt, got {:?}", session.live().outcome());
    };
    assert_eq!(request.options.len(), 1, "the herald's ability alone");
    let resolve = InputResponse::PickSingle(request.options[0].id);
    common::answer(pool, session, resolve)
        .await
        .expect("it resolves");
}

async fn load(pool: &SqlitePool, registries: Registries) -> Result<GameSession, SessionError> {
    GameSession::load(pool.clone(), registries, &GameId::new("g"))
        .await
        .map(|loaded| loaded.expect("the game is stored"))
}

/// Reload the game, which must come back where `session` is.
async fn assert_reloads(pool: &SqlitePool, registries: Registries, session: &GameSession) {
    let loaded = load(pool, registries)
        .await
        .unwrap_or_else(|error| panic!("the game reloads: {error}"));
    assert_eq!(loaded.live().state(), session.live().state());
    assert_eq!(loaded.live().outcome(), session.live().outcome());
}

/// Reload the game, which must be unresumable, and return why.
async fn expect_unresumable(pool: &SqlitePool, registries: Registries) -> UnresumableReason {
    match load(pool, registries).await {
        Err(SessionError::Unresumable { reason, .. }) => *reason,
        Err(other) => panic!("expected an unresumable game, got {other:?}"),
        Ok(_) => panic!("expected an unresumable game, but it loaded"),
    }
}

fn differs(zone: Zone, position: usize) -> UnresumableReason {
    UnresumableReason::Fingerprint(FingerprintMismatch { zone, position })
}

#[tokio::test]
async fn a_game_reloads_where_it_was_at_every_stop_on_the_way_to_round_one() {
    let pool = common::memory_pool().await;
    let mut session = start(&pool, heralded()).await;
    assert_reloads(&pool, heralded(), &session).await;

    common::keep_hand(&pool, &mut session).await;
    assert_reloads(&pool, heralded(), &session).await;

    common::start_setup(&pool, &mut session).await;
    assert!(
        !session.live().state().setup_has_finished(),
        "setup waits for a click"
    );
    assert_eq!(session.live().state().locations.len(), 2);
    assert_reloads(&pool, heralded(), &session).await;

    acknowledge(&pool, &mut session).await;
    assert!(session.live().state().setup_has_finished());
    assert_reloads(&pool, heralded(), &session).await;
}

#[tokio::test]
async fn a_changed_encounter_deck_is_caught_once_setup_has_run_and_not_before() {
    let pool = common::memory_pool().await;
    let mut session = start(&pool, fillers()).await;
    assert_reloads(&pool, changed_deck(), &session).await;
    common::keep_hand(&pool, &mut session).await;
    assert_reloads(&pool, changed_deck(), &session).await;

    common::start_setup(&pool, &mut session).await;
    assert_reloads(&pool, fillers(), &session).await;
    let reason = expect_unresumable(&pool, changed_deck()).await;

    assert_eq!(reason, differs(Zone::EncounterDeck, 2));
    assert_eq!(
        reason.to_string(),
        "Start or setup now decides differently: the encounter deck differs at position 2",
    );
    assert_eq!(common::stored_rows(&pool, "g").await, (1, 2));
}

#[tokio::test]
async fn a_paused_setup_is_recorded_by_the_answer_that_finishes_it_not_before() {
    let pool = common::memory_pool().await;
    let mut session = start(&pool, heralded()).await;
    common::keep_hand(&pool, &mut session).await;
    common::start_setup(&pool, &mut session).await;
    assert!(!session.live().state().setup_has_finished());
    assert_eq!(setup_part(&pool).await, None);
    assert!(
        load(&pool, heralded_changed_deck()).await.is_ok(),
        "nothing setup decided is compared before it has finished"
    );

    acknowledge(&pool, &mut session).await;

    assert!(setup_part(&pool).await.is_some());
    assert_eq!(
        expect_unresumable(&pool, heralded_changed_deck()).await,
        differs(Zone::EncounterDeck, 1),
    );
}

/// The answer reaches the log and the record reaches its game together, so a
/// record that can't be written takes the answer back with it.
#[tokio::test]
async fn an_answer_finishing_setup_is_not_stored_if_what_setup_decided_is_not() {
    let pool = common::memory_pool().await;
    let mut session = start(&pool, fillers()).await;
    common::keep_hand(&pool, &mut session).await;
    let waiting = session.live().state().clone();
    sqlx::query(
        "CREATE TRIGGER refuse_setup BEFORE UPDATE ON games \
         BEGIN SELECT RAISE(ABORT, 'refused by the test'); END",
    )
    .execute(&pool)
    .await
    .expect("install the trigger");

    assert!(common::answer(&pool, &mut session, InputResponse::Confirm)
        .await
        .is_err());

    assert_eq!(common::stored_rows(&pool, "g").await, (1, 1));
    assert_eq!(setup_part(&pool).await, None);
    assert_eq!(session.live().state(), &waiting, "the game has not moved");
    assert_reloads(&pool, fillers(), &session).await;

    sqlx::query("DROP TRIGGER refuse_setup")
        .execute(&pool)
        .await
        .expect("drop the trigger");
    common::start_setup(&pool, &mut session).await;
    assert_reloads(&pool, fillers(), &session).await;
}

#[tokio::test]
async fn a_game_past_setup_with_no_record_of_it_is_a_corrupt_row_not_unresumable() {
    let pool = common::memory_pool().await;
    let _ = past_setup(&pool, fillers()).await;
    store_part(&pool, "setup_fingerprint", None).await;

    assert!(matches!(
        load(&pool, fillers()).await,
        Err(SessionError::Serde(_))
    ));
}

/// The stored game was in round 1. Under a build whose setup stops to ask
/// something first, its last answer leaves it short of that.
#[tokio::test]
async fn a_finished_setup_that_now_waits_for_another_answer_is_unresumable() {
    let pool = common::memory_pool().await;
    let _ = past_setup(&pool, fillers()).await;

    let reason = expect_unresumable(&pool, heralded()).await;

    assert_eq!(reason, UnresumableReason::SetupUnfinished);
    assert_eq!(reason.cause(), UnresumableCause::Fingerprint);
}

/// A change to one thing on the table, and the zone and position that name it.
type Change = (fn(&mut GameState), Zone, usize);

#[tokio::test]
async fn a_changed_deal_at_start_is_unresumable_naming_the_zone() {
    let changes: [Change; 4] = [
        (|table| one(table).hand[2] = OTHER, Zone::Hand(ONE), 2),
        (|table| one(table).deck[1] = OTHER, Zone::Deck(ONE), 1),
        (
            |table| one(table).setaside.push(OTHER),
            Zone::OpeningHandSetAside(ONE),
            0,
        ),
        (
            |table| table.chaos_bag.tokens[0] = ChaosToken::Numeric(-7),
            Zone::ChaosBag,
            0,
        ),
    ];
    let pool = common::memory_pool().await;
    let mut session = start(&pool, fillers()).await;
    let dealt = session.live().state().clone();
    common::keep_hand(&pool, &mut session).await;

    for (change, zone, position) in changes {
        let mut then = dealt.clone();
        change(&mut then);
        let part = FingerprintPart::start(&then);
        store_part(&pool, "start_fingerprint", Some(&part)).await;

        let reason = expect_unresumable(&pool, fillers()).await;
        assert_eq!(reason, differs(zone, position));
    }
    assert_eq!(common::stored_rows(&pool, "g").await, (1, 1));
}

#[tokio::test]
async fn a_card_changed_in_any_zone_after_setup_is_unresumable_naming_the_zone() {
    let changes: [Change; 21] = [
        (|table| one(table).hand[2] = OTHER, Zone::Hand(ONE), 2),
        (|table| one(table).deck[1] = OTHER, Zone::Deck(ONE), 1),
        (
            |table| one(table).setaside.push(OTHER),
            Zone::OpeningHandSetAside(ONE),
            0,
        ),
        (
            |table| one(table).discard.push(OTHER),
            Zone::Discard(ONE),
            0,
        ),
        (
            |table| one(table).removed_from_game.push(OTHER),
            Zone::RemovedFromGame(ONE),
            0,
        ),
        (
            |table| one(table).cards_in_play.push(card()),
            Zone::PlayArea(ONE),
            0,
        ),
        (
            |table| one(table).threat_area.push(card()),
            Zone::ThreatArea(ONE),
            0,
        ),
        (
            |table| one(table).investigator_card.code = OTHER,
            Zone::Investigators,
            0,
        ),
        (|table| cellar(table).code = OTHER, Zone::Locations, 1),
        (
            |table| cellar(table).attachments.push(card()),
            Zone::LocationAttachments(CELLAR_ID),
            0,
        ),
        (
            |table| cellar(table).cards_at_location.push(card()),
            Zone::CardsAtLocation(CELLAR_ID),
            0,
        ),
        (|table| the_herald(table).code = OTHER, Zone::Enemies, 0),
        (
            |table| the_herald(table).attachments.push(card()),
            Zone::EnemyAttachments(HERALD_ID),
            0,
        ),
        (
            |table| table.encounter_deck[1] = OTHER,
            Zone::EncounterDeck,
            1,
        ),
        (
            |table| table.encounter_discard.push(OTHER),
            Zone::EncounterDiscard,
            0,
        ),
        (|table| table.set_aside_cards.push(OTHER), Zone::SetAside, 0),
        (|table| table.act_deck[0].code = OTHER, Zone::ActDeck, 0),
        (
            |table| table.agenda_deck[0].code = OTHER,
            Zone::AgendaDeck,
            0,
        ),
        (
            |table| table.victory_display.push(OTHER),
            Zone::VictoryDisplay,
            0,
        ),
        (
            |table| table.removed_from_game.push(OTHER),
            Zone::ScenarioRemovedFromGame,
            0,
        ),
        (
            |table| table.encounter_deck.push_back(OTHER),
            Zone::EncounterDeck,
            3,
        ),
    ];
    assert_each_named(&changes).await;
}

#[tokio::test]
async fn a_changed_place_bag_or_token_after_setup_is_unresumable_naming_it() {
    // In play, in order: the investigator, the street, the cellar, the herald,
    // the agenda.
    let changes: [Change; 14] = [
        (
            |table| one(table).current_location = Some(CELLAR_ID),
            Zone::InvestigatorPlaces,
            0,
        ),
        (
            |table| the_herald(table).current_location = Some(STREET_ID),
            Zone::EnemyPlaces,
            0,
        ),
        (
            |table| test_support::seed_engagement(table, HERALD_ID, ONE),
            Zone::EnemyPlaces,
            0,
        ),
        (
            |table| table.chaos_bag.tokens.push(ChaosToken::Skull),
            Zone::ChaosBag,
            16,
        ),
        (|table| one(table).clues += 1, Zone::Clues, 0),
        (|table| cellar(table).clues += 1, Zone::Clues, 2),
        (
            |table| one(table).investigator_card.clues += 1,
            Zone::Clues,
            0,
        ),
        (
            |table| one(table).investigator_card.in_play.doom += 1,
            Zone::Doom,
            0,
        ),
        (|table| cellar(table).in_play.doom += 1, Zone::Doom, 2),
        (|table| the_herald(table).in_play.doom += 1, Zone::Doom, 3),
        (
            |table| table.agenda_deck[0].in_play.doom += 1,
            Zone::Doom,
            4,
        ),
        (
            |table| one(table).investigator_card.accumulated_damage += 1,
            Zone::Damage,
            0,
        ),
        (|table| the_herald(table).damage += 1, Zone::Damage, 3),
        (
            |table| one(table).investigator_card.accumulated_horror += 1,
            Zone::Horror,
            0,
        ),
    ];
    assert_each_named(&changes).await;
}

/// Record what setup would have decided had it left the table with each of
/// `changes` alone, and require the reload to name that change.
async fn assert_each_named(changes: &[Change]) {
    let pool = common::memory_pool().await;
    let session = past_setup(&pool, heralded()).await;
    let placed = session.live().state().clone();

    for &(change, zone, position) in changes {
        let mut then = placed.clone();
        change(&mut then);
        let part = FingerprintPart::setup(&then).expect("setup has finished");
        store_part(&pool, "setup_fingerprint", Some(&part)).await;

        let reason = expect_unresumable(&pool, heralded()).await;
        assert_eq!(reason, differs(zone, position));
    }
}

/// The doom counts exactly as a stored game holds them: one entry for each card
/// in play but the act. One entry more or less would strand every stored game
/// past its setup.
#[tokio::test]
async fn the_stored_doom_counts_have_no_entry_for_the_act() {
    let pool = common::memory_pool().await;
    past_setup(&pool, heralded()).await;
    let stored = setup_part(&pool).await.expect("setup has finished");
    let zones: serde_json::Value = serde_json::from_str(&stored).expect("JSON");
    let doom = zones
        .as_array()
        .expect("a list of zones")
        .iter()
        .find(|record| record["zone"] == "Doom")
        .expect("the doom zone");
    assert_eq!(
        doom["entries"],
        serde_json::json!([
            "TEST_INV: 0",
            "_sf_street: 0",
            "_sf_cellar: 0",
            "_sf_herald: 0",
            "_sf_agenda: 0",
        ])
    );
}

/// A printed stat, a connection or a revealed flag is the card data's, so a
/// correction to one strands no game.
#[tokio::test]
async fn a_corrected_stat_connection_or_revealed_flag_strands_no_game() {
    let pool = common::memory_pool().await;
    let session = past_setup(&pool, heralded()).await;
    let mut then = session.live().state().clone();
    cellar(&mut then).shroud += 1;
    cellar(&mut then).revealed = true;
    cellar(&mut then).connections.push(STREET_ID);
    the_herald(&mut then).max_health += 1;
    the_herald(&mut then).fight += 1;
    then.agenda_deck[0].doom_threshold += 1;
    let part = FingerprintPart::setup(&then).expect("setup has finished");
    store_part(&pool, "setup_fingerprint", Some(&part)).await;

    assert_reloads(&pool, heralded(), &session).await;
}

/// A game whose setup under `registries` has finished.
async fn past_setup(pool: &SqlitePool, registries: Registries) -> GameSession {
    let mut session = start(pool, registries).await;
    common::keep_hand(pool, &mut session).await;
    common::start_setup(pool, &mut session).await;
    if !session.live().state().setup_has_finished() {
        acknowledge(pool, &mut session).await;
    }
    assert!(session.live().state().setup_has_finished());
    session
}

/// Setup's part as it is stored.
async fn setup_part(pool: &SqlitePool) -> Option<String> {
    let (part,): (Option<String>,) =
        sqlx::query_as("SELECT setup_fingerprint FROM games WHERE game_id = 'g'")
            .fetch_one(pool)
            .await
            .expect("the game is stored");
    part
}

/// Store `part` in `column` of the game's row.
async fn store_part(pool: &SqlitePool, column: &str, part: Option<&FingerprintPart>) {
    let json = part.map(|part| serde_json::to_string(part).expect("serialize the part"));
    let update = format!("UPDATE games SET {column} = ? WHERE game_id = 'g'");
    let edited = sqlx::query(sqlx::AssertSqlSafe(update))
        .bind(json)
        .execute(pool)
        .await
        .expect("edit the stored part");
    assert_eq!(edited.rows_affected(), 1, "one game's part is edited");
}

fn one(table: &mut GameState) -> &mut Investigator {
    table.investigators.get_mut(&ONE).expect("seated")
}

fn cellar(table: &mut GameState) -> &mut Location {
    table
        .locations
        .values_mut()
        .find(|location| location.code == CELLAR)
        .expect("the cellar is in play")
}

fn the_herald(table: &mut GameState) -> &mut Enemy {
    table.enemies.values_mut().next().expect("it spawned")
}

/// A card put into play by hand.
fn card() -> CardInPlay {
    CardInPlay::enter_play(OTHER, CardInstanceId(99), Owner::Scenario)
}
