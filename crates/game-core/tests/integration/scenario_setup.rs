//! A scenario's setup, run by the engine once the mulligans are done.
//!
//! Each test starts a synthetic scenario from creation inputs, keeps every
//! hand and reads the table its setup left. The `_ss_*` cards are probes: two
//! locations that connect, an act, an agenda, a filler for the encounter deck,
//! an enemy that records a note after it enters play, a weakness, and an
//! investigator who records a note after they take horror.

use std::sync::LazyLock;

use card_dsl::card_data::{
    CardCode, CardKind, CardMetadata, ClueValue, HealthValue, Prey, WeaknessKind,
};
use card_dsl::dsl::{self, EventPattern, EventTiming, HarmKind, HarmTakenScope};
use game_core::action::{InputResponse, RosterEntry};
use game_core::creation::CreationInputs;
use game_core::engine::{
    self, EngineOutcome, InputKind, OptionTarget, Registries, Responder, SetupCx,
};
use game_core::event::Event;
use game_core::scenario::{LocationLayout, ScenarioId, ScenarioModule, ScenarioRegistry};
use game_core::state::{
    CampaignNote, GameState, GameStateBuilder, InvestigatorId, LocationId, Owner,
};
use game_core::test_support::{
    roster_entry, seat_roster, start_keeping_hands, stock_inputs, test_card_metadata, test_inv,
    test_investigator_card, MockRegistry, TestSession,
};
use game_core::{assert_event, assert_event_sequence, assert_no_event};

const FIRST: InvestigatorId = InvestigatorId(1);
const SECOND: InvestigatorId = InvestigatorId(2);

const STREET: CardCode = CardCode::from_static("_ss_street");
const CELLAR: CardCode = CardCode::from_static("_ss_cellar");
const ACT: CardCode = CardCode::from_static("_ss_act");
const AGENDA: CardCode = CardCode::from_static("_ss_agenda");
const FILLER: CardCode = CardCode::from_static("_ss_filler");
const HERALD: CardCode = CardCode::from_static("_ss_herald");
const DREAD: CardCode = CardCode::from_static("_ss_dread");
const LISTENER: CardCode = CardCode::from_static("_ss_listener");

/// What the [`HERALD`] records after it enters play.
const HERALDED: CampaignNote = CampaignNote::from_static("the herald entered play");
/// What the [`LISTENER`] records after they take horror.
const HORRIFIED: CampaignNote = CampaignNote::from_static("the listener took horror");
/// The note [`reads_the_table`] looks for.
const CELLAR_FOUND: CampaignNote = CampaignNote::from_static("the cellar was found");

fn location(code: CardCode) -> CardMetadata {
    let kind = CardKind::Location {
        shroud: 2,
        printed_clues: ClueValue::PerInvestigator(1),
        victory: None,
    };
    test_card_metadata(code, "Probe Location", kind)
}

fn herald() -> CardMetadata {
    let kind = CardKind::Enemy {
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
    };
    test_card_metadata(HERALD, "Probe Herald", kind)
}

fn treachery(code: CardCode) -> CardMetadata {
    let kind = CardKind::Treachery {
        surge: false,
        peril: false,
        quantity: 1,
    };
    test_card_metadata(code, "Probe Treachery", kind)
}

fn dread() -> CardMetadata {
    CardMetadata {
        weakness: Some(WeaknessKind::Other),
        ..treachery(DREAD)
    }
}

/// The street, with everyone in it, then the decks.
fn street_then_decks(cx: &mut SetupCx) -> EngineOutcome {
    let street = cx.put_location_into_play(&STREET);
    cx.set_aside(&HERALD);
    cx.start_investigators_at(street);
    cx.add_to_encounter_deck([FILLER, FILLER, DREAD]);
    cx.shuffle_encounter_deck();
    cx.set_agenda_deck([AGENDA]);
    cx.set_act_deck([ACT]);
    EngineOutcome::Done
}

/// The cellar too if the campaign found it, and a filler per investigator.
fn reads_the_table(cx: &mut SetupCx) -> EngineOutcome {
    let found = cx
        .state()
        .campaign_record()
        .log()
        .is_recorded(&CELLAR_FOUND);
    let seats = cx.state().investigators.len();
    cx.put_location_into_play(&STREET);
    if found {
        cx.put_location_into_play(&CELLAR);
    }
    cx.add_to_encounter_deck(vec![FILLER; seats]);
    EngineOutcome::Done
}

/// The herald spawns before anyone stands anywhere and before the encounter
/// deck is shuffled.
fn spawns_a_herald(cx: &mut SetupCx) -> EngineOutcome {
    cx.put_location_into_play(&STREET);
    let cellar = cx.put_location_into_play(&CELLAR);
    cx.set_aside(&HERALD);
    let spawned = cx.put_set_aside_card_into_play(&HERALD, Some(&STREET), Owner::EncounterDeck);
    cx.start_investigators_at(cellar);
    cx.add_to_encounter_deck([FILLER, FILLER]);
    cx.shuffle_encounter_deck();
    spawned
}

/// The herald waits where two investigators start, so the lead breaks the tie
/// for whom it engages while every exit after that one waits.
fn ties_then_goes_on(cx: &mut SetupCx) -> EngineOutcome {
    let street = cx.put_location_into_play(&STREET);
    cx.set_aside(&HERALD);
    let spawned = cx.put_set_aside_card_into_play(&HERALD, Some(&STREET), Owner::EncounterDeck);
    cx.start_investigators_at(street);
    cx.set_aside(&CELLAR);
    cx.add_to_encounter_deck([FILLER, FILLER]);
    cx.shuffle_encounter_deck();
    cx.set_agenda_deck([AGENDA]);
    cx.set_act_deck([ACT]);
    spawned
}

/// A deal of harm leaves its assignment pending, and the encounter deck is
/// built after it.
fn deals_horror_then_goes_on(cx: &mut SetupCx) -> EngineOutcome {
    let dealt = cx.deal_harm(FIRST, 0, 1);
    cx.add_to_encounter_deck([FILLER, FILLER]);
    cx.shuffle_encounter_deck();
    dealt
}

/// A deal of harm leaves its assignment pending, and the board is read after
/// it.
fn reads_past_pending_work(cx: &mut SetupCx) -> EngineOutcome {
    cx.put_location_into_play(&STREET);
    let dealt = cx.deal_harm(FIRST, 0, 1);
    let _ = cx.state().locations.len();
    dealt
}

/// Puts the street into play only if no weakness is still set aside from an
/// opening hand.
fn street_once_weaknesses_are_back(cx: &mut SetupCx) -> EngineOutcome {
    if cx.state().investigators[&FIRST].setaside.is_empty() {
        cx.put_location_into_play(&STREET);
    }
    EngineOutcome::Done
}

const LAYOUT: LocationLayout = &[(STREET, CELLAR)];

const fn module(setup: fn(&mut SetupCx) -> EngineOutcome) -> ScenarioModule {
    ScenarioModule {
        resolve_symbol: None,
        setup,
        resolution: |_, _| EngineOutcome::Done,
        layout: LAYOUT,
        map_cells: &[],
        introduction: |_| Vec::new(),
        resolution_texts: &[],
    }
}

static STREET_THEN_DECKS: ScenarioModule = module(street_then_decks);
static READS_THE_TABLE: ScenarioModule = module(reads_the_table);
static SPAWNS_A_HERALD: ScenarioModule = module(spawns_a_herald);
static TIES_THEN_GOES_ON: ScenarioModule = module(ties_then_goes_on);
static DEALS_HORROR_THEN_GOES_ON: ScenarioModule = module(deals_horror_then_goes_on);
static READS_PAST_PENDING_WORK: ScenarioModule = module(reads_past_pending_work);
static WEAKNESSES_BACK: ScenarioModule = module(street_once_weaknesses_are_back);

fn module_for(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    match id.as_str() {
        "street-then-decks" => Some(&STREET_THEN_DECKS),
        "reads-the-table" => Some(&READS_THE_TABLE),
        "spawns-a-herald" => Some(&SPAWNS_A_HERALD),
        "ties-then-goes-on" => Some(&TIES_THEN_GOES_ON),
        "deals-horror-then-goes-on" => Some(&DEALS_HORROR_THEN_GOES_ON),
        "reads-past-pending-work" => Some(&READS_PAST_PENDING_WORK),
        "weaknesses-back" => Some(&WEAKNESSES_BACK),
        _ => None,
    }
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(location(STREET))
            .with_card(location(CELLAR))
            .with_card(test_card_metadata(
                ACT,
                "Probe Act",
                CardKind::Act {
                    printed_clues: Some(ClueValue::PerInvestigator(2)),
                    victory: None,
                },
            ))
            .with_card(test_card_metadata(
                AGENDA,
                "Probe Agenda",
                CardKind::Agenda { doom_threshold: 4 },
            ))
            .with_card(treachery(FILLER))
            .with_card(dread())
            .with_card(herald())
            .with_abilities(HERALD, || {
                vec![dsl::forced_on_event(
                    EventPattern::EnteredPlay,
                    EventTiming::After,
                    dsl::native("test:heralded"),
                )]
            })
            .with_native_effect("test:heralded", |cx, _| {
                cx.record_note(HERALDED);
                EngineOutcome::Done
            })
            .with_card(test_investigator_card(LISTENER))
            .with_abilities(LISTENER, || {
                vec![dsl::forced_on_event(
                    EventPattern::HarmTaken {
                        kind: HarmKind::Horror,
                        scope: HarmTakenScope::You,
                    },
                    EventTiming::After,
                    dsl::native("test:horrified"),
                )]
            })
            .with_native_effect("test:horrified", |cx, _| {
                cx.record_note(HORRIFIED);
                EngineOutcome::Done
            })
            .build(),
        scenarios: &ScenarioRegistry { module_for },
    });
    *REGISTRIES
}

fn roster(seats: u8) -> Vec<RosterEntry> {
    (1..=seats)
        .map(|n| roster_entry(test_inv(n), vec![]))
        .collect()
}

/// The inputs that start `scenario` with `seats` investigators.
fn inputs(scenario: &str, seats: u8) -> CreationInputs {
    CreationInputs {
        scenario_id: ScenarioId::new(scenario),
        ..stock_inputs(roster(seats))
    }
}

/// The codes of the locations in play, in the order they entered.
fn locations(state: &GameState) -> Vec<&CardCode> {
    state.locations.values().map(|l| &l.code).collect()
}

fn heralded(session: &TestSession) -> bool {
    session
        .state()
        .campaign_record()
        .log()
        .is_recorded(&HERALDED)
}

#[test]
fn every_mulligan_is_answered_with_no_board_and_setup_follows_the_last() {
    let opened =
        engine::start_game(&inputs("street-then-decks", 2), registries()).expect("the game starts");
    let assert_no_board = |state: &GameState| {
        assert!(state.locations.is_empty());
        assert!(state.act_deck.is_empty() && state.agenda_deck.is_empty());
        assert!(state.encounter_deck.is_empty() && state.set_aside_cards.is_empty());
        assert_eq!(state.investigators[&FIRST].current_location, None);
        assert_eq!(state.round_position, None);
    };
    assert_no_board(&opened.state);
    assert_no_event!(opened.events, Event::EncounterDeckShuffled);

    let session = TestSession::new(opened.state, registries()).choose_from_hand(&[]);
    assert_eq!(session.state().current_mulligan(), Some(SECOND));
    assert_no_board(session.state());

    let session = session.choose_from_hand(&[]);
    let state = session.state();
    let (&street, location) = state.locations.first_key_value().expect("the street");
    assert_eq!(locations(state), [&STREET]);
    assert!(location.revealed, "where everyone begins is revealed");
    assert_eq!(location.clues, 2, "1 per investigator");
    for id in [FIRST, SECOND] {
        assert_eq!(state.investigators[&id].current_location, Some(street));
    }
    assert_eq!(state.set_aside_cards, [HERALD]);
    let mut deck: Vec<_> = state.encounter_deck.iter().cloned().collect();
    deck.sort();
    assert_eq!(deck, [DREAD, FILLER, FILLER]);
    assert_event!(session.events(), Event::EncounterDeckShuffled);
    assert_eq!(state.agenda_deck[0].doom_threshold, 4);
    assert_eq!(state.act_deck[0].clues_to_advance(state), Some(4));
    assert!(state.round_position.is_some(), "round 1 has begun");
    session.choose_turn(FIRST).assert_at_turn_menu(FIRST);
}

#[test]
fn setup_reads_a_campaign_note_and_the_number_of_investigators() {
    let with_note = |seats| CreationInputs {
        campaign_record: stock_inputs(vec![]).campaign_record.with_note(CELLAR_FOUND),
        ..inputs("reads-the-table", seats)
    };
    for (inputs, rooms, fillers) in [
        (inputs("reads-the-table", 1), vec![&STREET], 1),
        (with_note(1), vec![&STREET, &CELLAR], 1),
        (with_note(3), vec![&STREET, &CELLAR], 3),
    ] {
        let session = start_keeping_hands(&inputs, registries());
        assert_eq!(locations(session.state()), rooms);
        assert_eq!(session.state().encounter_deck.len(), fillers);
    }
}

#[test]
fn locations_setup_puts_into_play_connect_as_the_layout_prints() {
    let found = CreationInputs {
        campaign_record: stock_inputs(vec![]).campaign_record.with_note(CELLAR_FOUND),
        ..inputs("reads-the-table", 1)
    };
    let session = start_keeping_hands(&found, registries());

    let state = session.state();
    let ids: Vec<LocationId> = state.locations.keys().copied().collect();
    assert_eq!(state.locations[&ids[0]].connections, [ids[1]]);
    assert_eq!(state.locations[&ids[1]].connections, [ids[0]]);
}

/// `data/arkhamdb-faq/core/01169.md` has an enemy's *"After … enters play"*
/// ability trigger during setup. Setup is one effect, so the ability waits for
/// all of it (`glossary/Effects.md`).
#[test]
fn an_enemy_setup_spawns_resolves_its_own_ability_after_the_rest_of_setup() {
    let session = start_keeping_hands(&inputs("spawns-a-herald", 1), registries());

    assert!(heralded(&session));
    assert_event_sequence!(
        session.events(),
        Event::EnemySpawned { .. },
        Event::EncounterDeckShuffled,
        Event::CampaignNoteRecorded { .. },
        Event::PhaseStarted { .. },
    );
    session.assert_at_turn_menu(FIRST);
}

/// `glossary/Effects.md`: *"All aspects of an effect have timing priority over
/// all "after..." triggering conditions that might arise as a consequence of
/// that effect."* The horror is placed before the encounter deck is built, and
/// the ability that answers to it waits until the deck is shuffled.
#[test]
fn an_ability_that_answers_to_setup_waits_for_all_of_it() {
    let inputs = CreationInputs {
        roster: vec![roster_entry(LISTENER, vec![])],
        ..inputs("deals-horror-then-goes-on", 1)
    };

    let session = start_keeping_hands(&inputs, registries());

    assert_event_sequence!(
        session.events(),
        Event::HorrorPlacedOnInvestigator { .. },
        Event::EncounterDeckShuffled,
        Event::CampaignNoteRecorded { .. },
        Event::PhaseStarted { .. },
    );
    session.assert_at_turn_menu(FIRST);
}

/// `Appendix_III_Setting_Up_The_Game.md` puts *"Read the scenario introduction in
/// the campaign guide."* (step 9) between the opening hands and setup, so human
/// play stops there. The lead is seat 2, so nobody is asked for being first.
#[test]
fn the_lead_starts_setup_once_every_hand_is_settled() {
    let interactive = CreationInputs {
        interactive_acknowledge: true,
        lead: 1,
        ..inputs("street-then-decks", 2)
    };
    let mut session = start_keeping_hands(&interactive, registries());

    let prompt = session.prompt();
    assert_eq!(prompt.kind, InputKind::Confirm);
    assert_eq!(prompt.responder, Responder::Lead(SECOND));
    assert!(!prompt.skippable, "setup can't be declined");
    let waiting = session.state().clone();
    assert!(waiting.locations.is_empty());
    assert!(waiting.act_deck.is_empty() && waiting.encounter_deck.is_empty());
    assert_eq!(waiting.round_position, None);

    for (who, response) in [
        (FIRST, InputResponse::Confirm),
        (SECOND, InputResponse::Skip),
        (SECOND, InputResponse::PickMultiple { selected: vec![] }),
    ] {
        let resting = TestSession::new(waiting.clone(), registries());
        resting.assert_rejects(|session| session.answer_as(who, response));
    }

    session = session.answer_as(SECOND, InputResponse::Confirm);
    assert_eq!(locations(session.state()), [&STREET]);
    session.choose_turn(FIRST).assert_at_turn_menu(FIRST);
}

#[test]
fn a_game_awaits_setup_from_the_last_mulligan_until_the_lead_confirms() {
    let interactive = CreationInputs {
        interactive_acknowledge: true,
        ..inputs("street-then-decks", 2)
    };
    let opened = engine::start_game(&interactive, registries()).expect("the game starts");
    let mut session = TestSession::new(opened.state, registries());
    for mulligan in [FIRST, SECOND] {
        assert_eq!(session.state().current_mulligan(), Some(mulligan));
        assert!(!session.state().awaits_setup());
        session = session.choose_from_hand(&[]);
    }
    assert!(session.state().awaits_setup());

    assert!(!session.confirm().state().awaits_setup());
}

/// The lead has confirmed, and setup rests at a choice of its own.
#[test]
fn a_setup_paused_for_a_choice_is_not_awaited() {
    let interactive = CreationInputs {
        interactive_acknowledge: true,
        ..inputs("ties-then-goes-on", 2)
    };
    let session = start_keeping_hands(&interactive, registries()).confirm();

    session.assert_lead_asked_between(FIRST, &[FIRST, SECOND]);
    assert!(!session.state().setup_has_finished());
    assert!(!session.state().awaits_setup());
}

#[test]
fn with_the_acknowledge_flag_off_setup_follows_the_last_mulligan_unasked() {
    let opened =
        engine::start_game(&inputs("street-then-decks", 1), registries()).expect("the game starts");

    let session = TestSession::new(opened.state, registries()).choose_from_hand(&[]);

    assert_eq!(locations(session.state()), [&STREET]);
    session.assert_at_turn_menu(FIRST);
}

#[test]
fn a_spawned_enemys_ability_waits_to_be_acknowledged_and_round_one_waits_for_it() {
    let interactive = CreationInputs {
        interactive_acknowledge: true,
        lead: 1,
        ..inputs("spawns-a-herald", 2)
    };
    let session = start_keeping_hands(&interactive, registries()).confirm();

    let state = session.state();
    let (&enemy, _) = state.enemies.first_key_value().expect("the herald");
    assert_eq!(session.offered_at(&OptionTarget::Enemy(enemy)), 1);
    assert_eq!(session.prompt().responder, Responder::Investigator(SECOND));
    assert!(!heralded(&session));
    assert_eq!(state.encounter_deck.len(), 2, "setup itself is done");
    assert_eq!(state.round_position, None, "round 1 has not begun");

    let session = session.pick(OptionTarget::Enemy(enemy));
    assert!(heralded(&session));
    assert!(session.state().round_position.is_some());
}

/// *"Any time a ready unengaged enemy is at the same location as an
/// investigator, it engages that investigator"* (`glossary/Enemy_Engagement.md`),
/// so one already waiting where everyone begins does. The rest of setup is
/// parked behind the lead's choice, and a game stored there goes on from a copy.
#[test]
fn setup_goes_on_in_order_once_a_tie_it_left_is_answered() {
    let session = start_keeping_hands(&inputs("ties-then-goes-on", 2), registries());
    session.assert_lead_asked_between(FIRST, &[FIRST, SECOND]);
    let paused = session.state();
    assert!(paused.investigators[&SECOND].current_location.is_some());
    assert!(paused.encounter_deck.is_empty() && paused.act_deck.is_empty());
    assert!(!heralded(&session));

    let json = serde_json::to_string(paused).expect("serialize");
    let copy: GameState = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(&copy, paused);
    let anchor = copy.investigators[&SECOND].card_anchor();
    let session = TestSession::new(copy, registries()).pick(anchor);

    let state = session.state();
    assert_eq!(state.set_aside_cards, [CELLAR]);
    assert_eq!(state.encounter_deck, [FILLER, FILLER]);
    assert_eq!((state.act_deck.len(), state.agenda_deck.len()), (1, 1));
    assert_event_sequence!(
        session.events(),
        Event::EnemyEngaged {
            investigator: SECOND,
            ..
        },
        Event::EncounterDeckShuffled,
        Event::CampaignNoteRecorded { .. },
        Event::PhaseStarted { .. },
    );
}

/// The answer that ran it is refused, and the game stays at its last mulligan.
#[test]
fn a_setup_that_reads_the_board_past_pending_work_is_rejected() {
    let opened = engine::start_game(&inputs("reads-past-pending-work", 1), registries())
        .expect("the game starts");

    let reason = TestSession::new(opened.state, registries())
        .assert_rejects(|session| session.choose_from_hand(&[]));

    assert!(reason.contains("read the game after"), "{reason}");
}

/// `Appendix_III_Setting_Up_The_Game.md`, step 8: *"Upon completion of this
/// step, shuffle each of these weakness cards back into its owner's deck."*
/// Setup is step 10.
#[test]
fn setup_runs_once_the_set_aside_weaknesses_are_back_in_their_decks() {
    let inputs = CreationInputs {
        roster: vec![roster_entry(test_inv(1), vec![DREAD])],
        ..inputs("weaknesses-back", 1)
    };
    let opened = engine::start_game(&inputs, registries()).expect("the game starts");
    assert_eq!(opened.state.investigators[&FIRST].setaside, [DREAD]);

    let session = TestSession::new(opened.state, registries()).choose_from_hand(&[]);

    assert_eq!(session.state().investigators[&FIRST].deck, [DREAD]);
    assert_eq!(locations(session.state()), [&STREET]);
}

/// A test that stages its own board names a scenario for its symbols or its
/// ending; that scenario's setup is not for it.
#[test]
fn no_setup_runs_on_a_staged_board() {
    let staged = GameStateBuilder::new()
        .with_scenario_id(ScenarioId::new("street-then-decks"))
        .build();

    let session = seat_roster(staged, None, &roster(1), registries(), None);

    assert!(session.state().locations.is_empty());
    assert!(session.state().encounter_deck.is_empty());
    session.assert_at_turn_menu(FIRST);
}
