//! An enemy's own *"After … enters play"* ability fires however the enemy was
//! spawned: drawn from the encounter deck, or put into play by a native.
//!
//! Two probe enemies each print a forced ability in the `after` cell of the
//! `EnteredPlay` condition, which records a note of that enemy's own and places
//! 1 doom on the agenda. The note says which enemy heard an entry; the doom
//! counts how many were heard, since a note recorded twice is logged once. A
//! probe investigator's activated abilities spawn the enemies.

use std::sync::LazyLock;

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, HealthValue, Prey};
use card_dsl::dsl::{self, Ability, EventPattern, EventTiming};
use game_core::assert_event_sequence;
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx, OptionTarget, Registries, Responder};
use game_core::event::Event;
use game_core::scenario::ScenarioRegistry;
use game_core::state::{
    AbilitySource, CampaignNote, GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame,
    MythosResume, Owner, Phase,
};
use game_core::test_support::{
    agenda, enemy, location, seat, test_investigator_card, MockRegistry, TestSession,
};

/// The investigator whose activated abilities spawn the probe enemies.
const SPAWNER: &str = "_eep_spawner";
const FIRST: CardCode = CardCode::from_static("_eep_first");
const SECOND: CardCode = CardCode::from_static("_eep_second");
const HERE_CODE: CardCode = CardCode::from_static("_eep_here");

const FIRST_ENTERED: CampaignNote = CampaignNote::from_static("the first enemy entered play");
const SECOND_ENTERED: CampaignNote = CampaignNote::from_static("the second enemy entered play");
const SPAWNED: CampaignNote = CampaignNote::from_static("the native went on past its spawn");

const INV: InvestigatorId = InvestigatorId(1);
const OTHER: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);

/// The spawner's activated abilities, in printed order.
const SPAWN_FIRST: u8 = 0;
const SPAWN_BOTH: u8 = 1;
const SPAWN_THEN_RECORD: u8 = 2;

fn probe_enemy(code: CardCode) -> CardMetadata {
    CardMetadata {
        name: code.to_string(),
        code,
        text: None,
        traits: Vec::new(),
        back_name: None,
        back_text: None,
        pack_code: "_eep".into(),
        weakness: None,
        is_unique: false,
        kind: CardKind::Enemy {
            fight: 1,
            evade: 1,
            damage: 0,
            horror: 0,
            health: Some(HealthValue::Fixed(1)),
            victory: None,
            spawn: None,
            surge: false,
            peril: false,
            hunter: false,
            retaliate: false,
            prey: Prey::Default,
            quantity: 1,
        },
    }
}

/// *"Forced - After this enemy enters play: …"*, resolving the native `tag`.
fn after_entering(tag: &str) -> Vec<Ability> {
    dsl::abilities![dsl::forced_on_event(
        EventPattern::EnteredPlay,
        EventTiming::After,
        dsl::native(tag),
    )]
}

fn heard(cx: &mut NativeCx, note: CampaignNote) -> EngineOutcome {
    cx.record_note(note);
    cx.place_doom(AbilitySource::Agenda, 1);
    EngineOutcome::Done
}

fn spawn(cx: &mut NativeCx, code: &CardCode) -> EngineOutcome {
    cx.put_set_aside_card_into_play(code, Some(&HERE_CODE), Owner::EncounterDeck)
}

fn spawn_first(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    spawn(cx, &FIRST)
}

fn spawn_both(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    match spawn(cx, &FIRST) {
        EngineOutcome::Done => spawn(cx, &SECOND),
        refused => refused,
    }
}

/// Spawn, then read the board and record a note: both are part of the effect
/// that spawned the enemy.
fn spawn_then_record(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    let spawned = spawn(cx, &FIRST);
    if cx.state().enemies.values().any(|e| e.code == FIRST) {
        cx.record_note(SPAWNED);
    }
    spawned
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(probe_enemy(FIRST))
            .with_abilities(FIRST, || after_entering("test:first-heard"))
            .with_native_effect("test:first-heard", |cx, _| heard(cx, FIRST_ENTERED))
            .with_card(probe_enemy(SECOND))
            .with_abilities(SECOND, || after_entering("test:second-heard"))
            .with_native_effect("test:second-heard", |cx, _| heard(cx, SECOND_ENTERED))
            .with_card(test_investigator_card(SPAWNER))
            .with_abilities(SPAWNER, || {
                ["test:spawn-first", "test:spawn-both", "test:spawn-record"]
                    .map(|tag| dsl::activated(0, vec![], dsl::native(tag)).into())
                    .into()
            })
            .with_native_effect("test:spawn-first", spawn_first)
            .with_native_effect("test:spawn-both", spawn_both)
            .with_native_effect("test:spawn-record", spawn_then_record)
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// The spawner at `HERE`, with an agenda to count doom on.
fn board() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE).code(HERE_CODE))
        .with_seat(seat(1).as_card(SPAWNER).at(HERE))
        .with_agenda_deck([agenda("_eep_agenda", 10)])
}

/// `board` resting at `INV`'s Mythos encounter draw, with `FIRST` on top.
fn drawing_first(board: GameStateBuilder) -> TestSession {
    let session = board
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([INV])
        .with_encounter_deck([FIRST])
        .session();
    session.assert_at_encounter_draw();
    session
}

/// `board` on `INV`'s turn, with both probe enemies set aside.
fn spawning(board: GameStateBuilder) -> TestSession {
    let mut state = board.open_turn(INV).build();
    state.set_aside_cards.extend([FIRST, SECOND]);
    TestSession::new(state, registries())
}

/// The notes in the campaign log, in the order they were recorded.
fn notes(session: &TestSession) -> Vec<&CampaignNote> {
    let log = session.state().campaign_record().log();
    log.notes().iter().map(|logged| &logged.note).collect()
}

#[test]
fn a_drawn_enemys_own_forced_ability_fires() {
    let session = drawing_first(board()).confirm();
    assert_eq!(notes(&session), [&FIRST_ENTERED]);
}

#[test]
fn an_enemy_a_native_spawns_fires_its_own_forced_ability() {
    let session = spawning(board()).activate(INV, SPAWNER, SPAWN_FIRST);
    assert_eq!(notes(&session), [&FIRST_ENTERED]);
}

/// The second enemy is already in play when the first enters, and says nothing.
#[test]
fn an_enemy_in_play_does_not_hear_another_enter() {
    let onlooker = enemy(7).code(SECOND).at(HERE);
    let session = spawning(board().with_enemy(onlooker)).activate(INV, SPAWNER, SPAWN_FIRST);
    assert_eq!(notes(&session), [&FIRST_ENTERED]);
}

/// Both are in play by the time either entry resolves, so an ability that heard
/// the other's entry would place a third doom.
#[test]
fn two_enemies_entering_play_together_each_hear_only_their_own_entry() {
    let session = spawning(board()).activate(INV, SPAWNER, SPAWN_BOTH);
    let recorded = notes(&session);
    assert_eq!(recorded.len(), 2, "{recorded:?}");
    assert!(recorded.contains(&&FIRST_ENTERED) && recorded.contains(&&SECOND_ENTERED));
    assert_eq!(session.state().agenda_doom(), 2);
}

/// `INV` draws the enemy and is engaged with it, but nobody controls it and the
/// entry names no investigator, so the lead resolves its forced ability.
#[test]
fn the_lead_acknowledges_a_spawned_enemys_forced_ability() {
    let session = drawing_first(
        board()
            .with_seat(seat(2).at(HERE))
            .with_lead(OTHER)
            .with_interactive_acknowledge(true),
    )
    .confirm();
    // The drawn card is shown to its drawer first.
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));
    let session = session.pick(OptionTarget::DrawnEncounterCard);
    let (&spawned, _) = session
        .state()
        .enemies
        .first_key_value()
        .expect("the drawn enemy is in play");
    assert_eq!(session.offered_at(&OptionTarget::Enemy(spawned)), 1);
    assert_eq!(session.prompt().responder, Responder::Investigator(OTHER));
    assert!(notes(&session).is_empty(), "it waits to be acknowledged");

    let resolved = session.pick(OptionTarget::Enemy(spawned));
    assert_eq!(notes(&resolved), [&FIRST_ENTERED]);
}

/// The announcement holds only the entry's timing cells, so the rest of the
/// native that spawned the enemy resolves before them, and may read the board.
#[test]
fn an_exit_called_after_a_spawn_runs_at_once() {
    let session = spawning(board()).activate(INV, SPAWNER, SPAWN_THEN_RECORD);
    assert_eq!(notes(&session), [&SPAWNED, &FIRST_ENTERED]);
}

#[test]
fn a_tied_engagement_is_settled_before_the_enemys_own_ability_resolves() {
    let session = spawning(board().with_seat(seat(2).at(HERE))).activate(INV, SPAWNER, SPAWN_FIRST);
    session.assert_lead_asked_between(INV, &[INV, OTHER]);
    assert!(notes(&session).is_empty());

    let anchor = session.state().investigators[&OTHER].card_anchor();
    let session = session.pick(anchor);
    assert_event_sequence!(
        session.events(),
        Event::EnemyEngaged { investigator: OTHER, .. },
        Event::CampaignNoteRecorded { note } if *note == FIRST_ENTERED,
    );
}
