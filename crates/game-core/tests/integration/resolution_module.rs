//! A scenario's resolution, run by the engine as the scenario's last step.
//!
//! Each test ends a synthetic scenario, by advancing a terminal act whose
//! reverse latches `Resolution(1)`, and reads what its resolution left. Each
//! scenario here has one resolution function, named after it. The `_rm_*` cards
//! are probes: a location worth a victory point, an ally that can take damage,
//! and an asset that answers to horror.

use std::sync::LazyLock;

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, Class, ClueValue, SkillIcons, Slot};
use card_dsl::dsl::{
    self, EventPattern, EventTiming, HarmKind, HarmTakenScope, InvestigatorTarget,
};
use game_core::action::{Action, InputResponse, PlayerAction};
use game_core::engine::enumerate::{legal_actions, TurnAction};
use game_core::engine::{EngineOutcome, InputKind, OptionId, Registries, ResolutionCx};
use game_core::event::Event;
use game_core::scenario::{
    ResolutionId, ScenarioEnding, ScenarioId, ScenarioModule, ScenarioRegistry,
};
use game_core::state::{
    CampaignNote, CampaignRecord, ChaosBag, Difficulty, GameState, GameStateBuilder,
    InvestigatorId, LocationId,
};
use game_core::test_support::{
    self, act, location, seat, BoardLookup as _, MockRegistry, Seat, Share, TestSession,
};
use game_core::{assert_event, assert_event_count, assert_event_sequence, assert_no_event};

/// The one seated investigator, whose turn is open.
const INV: InvestigatorId = InvestigatorId(1);

const ADVANCE_ACT: TurnAction = TurnAction::AdvanceAct { investigator: INV };

/// The scenario whose resolution is [`notes`].
const NOTES: &str = "notes";
/// The scenario whose resolution is [`harm_then_notes`].
const HARM_THEN_NOTES: &str = "harm-then-notes";
/// The scenario whose resolution is [`reads_past_pending_work`].
const READS_PAST_PENDING_WORK: &str = "reads-past-pending-work";
/// The scenario whose resolution is [`asks_for_input`].
const ASKS_FOR_INPUT: &str = "asks-for-input";

const VICTORY_LOCATION: CardCode = CardCode::from_static("_rm_victory_location");
/// An ally with 2 health, so a deal of damage asks where its point goes.
const SOAKER: CardCode = CardCode::from_static("_rm_soaker");
/// Its controller may gain 1 resource after they take horror.
const WARY: CardCode = CardCode::from_static("_rm_wary");

/// The note a resolution records.
const ENDED: CampaignNote = CampaignNote::from_static("the probe has ended");
/// A note the campaign holds before the scenario, which [`notes`] crosses out.
const UNSETTLED: CampaignNote = CampaignNote::from_static("the probe is unsettled");

/// Records [`ENDED`] at Resolution 1, and crosses [`UNSETTLED`] out.
fn notes(ending: ScenarioEnding, cx: &mut ResolutionCx) -> EngineOutcome {
    if ending == ScenarioEnding::Resolution(ResolutionId::new(1)) {
        cx.record_note(ENDED);
    }
    cx.cross_out_note(UNSETTLED);
    EngineOutcome::Done
}

/// Deals 1 damage and 1 horror, then records and crosses out as [`notes`] does.
fn harm_then_notes(ending: ScenarioEnding, cx: &mut ResolutionCx) -> EngineOutcome {
    let dealt = cx.deal_harm(INV, 1, 1);
    notes(ending, cx);
    dealt
}

/// A deal of harm leaves its assignment pending, and the game is read after it.
fn reads_past_pending_work(_ending: ScenarioEnding, cx: &mut ResolutionCx) -> EngineOutcome {
    let dealt = cx.deal_harm(INV, 1, 0);
    let _ = cx.state().investigators.len();
    dealt
}

/// Records a note, then returns a request no exit raised.
fn asks_for_input(_ending: ScenarioEnding, cx: &mut ResolutionCx) -> EngineOutcome {
    cx.record_note(ENDED);
    test_support::awaiting_confirm_input("Was it worth it?")
}

const fn module(
    resolution: fn(ScenarioEnding, &mut ResolutionCx) -> EngineOutcome,
) -> ScenarioModule {
    ScenarioModule {
        resolve_symbol: None,
        setup: |_| EngineOutcome::Done,
        resolution,
        layout: &[],
    }
}

static NOTES_MODULE: ScenarioModule = module(notes);
static HARM_THEN_NOTES_MODULE: ScenarioModule = module(harm_then_notes);
static READS_PAST_PENDING_WORK_MODULE: ScenarioModule = module(reads_past_pending_work);
static ASKS_FOR_INPUT_MODULE: ScenarioModule = module(asks_for_input);

fn module_for(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    match id.as_str() {
        NOTES => Some(&NOTES_MODULE),
        HARM_THEN_NOTES => Some(&HARM_THEN_NOTES_MODULE),
        READS_PAST_PENDING_WORK => Some(&READS_PAST_PENDING_WORK_MODULE),
        ASKS_FOR_INPUT => Some(&ASKS_FOR_INPUT_MODULE),
        _ => None,
    }
}

fn asset(code: CardCode, health: Option<u8>) -> CardMetadata {
    let kind = CardKind::Asset {
        class: Class::Neutral,
        cost: Some(0),
        xp: None,
        slots: health.map(|_| Slot::Ally).into_iter().collect(),
        health,
        sanity: None,
        skill_icons: SkillIcons::default(),
        is_fast: false,
        deck_limit: 1,
        uses: None,
        play_only_during_turn: false,
    };
    test_support::test_card_metadata(code, "Probe Asset", kind)
}

/// The probe cards and this file's scenarios. The mock's base, the test
/// registry, serves the reverse of the terminal act card: without it the advance
/// would reach no ending (ADR 0013).
fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| {
        let location = CardKind::Location {
            shroud: 2,
            printed_clues: ClueValue::Fixed(0),
            victory: Some(1),
        };
        Registries {
            cards: MockRegistry::new()
                .with_card(test_support::test_card_metadata(
                    VICTORY_LOCATION,
                    "Probe Location",
                    location,
                ))
                .with_card(asset(SOAKER, Some(2)))
                .with_card(asset(WARY, None))
                .with_abilities(WARY, || {
                    vec![dsl::reaction_on_event(
                        EventPattern::HarmTaken {
                            kind: HarmKind::Horror,
                            scope: HarmTakenScope::You,
                        },
                        EventTiming::After,
                        dsl::gain_resources(InvestigatorTarget::You, 1),
                    )]
                })
                .build(),
            scenarios: &ScenarioRegistry { module_for },
        }
    });
    *REGISTRIES
}

/// `scenario` at `INV`'s turn menu in the Investigation phase, whose current
/// (only) act is terminal — it is the only card in the deck (ADR 0013) — and
/// whose investigator is `seat`. One clue is exactly enough to advance it. A
/// single `AdvanceAct` flips it, and its reverse latches `Resolution(1)`.
fn terminal_act_board(scenario: &str, seat: Seat) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat)
        .with_campaign_record(
            CampaignRecord::new(Difficulty::Standard, ChaosBag::new([])).with_note(UNSETTLED),
        )
        .open_turn(INV)
        .with_scenario_id(ScenarioId::new(scenario))
        .with_act_deck([act(test_support::terminal_code(1), 1)])
}

/// The scenario [`NOTES`] after `INV` advances its terminal act.
fn advanced() -> TestSession {
    terminal_act_board(NOTES, seat(1).clues(1))
        .session()
        .take(&ADVANCE_ACT)
}

/// What [`notes`] leaves in the log: the unsettled note crossed out, then its own.
const BOTH_WRITTEN: [(&str, bool); 2] = [
    ("the probe is unsettled", true),
    ("the probe has ended", false),
];

/// The notes in the campaign log, each with its crossed-out mark.
fn logged(state: &GameState) -> Vec<(&str, bool)> {
    let notes = state.campaign_record().log().notes().iter();
    notes
        .map(|logged| (logged.note.as_str(), logged.crossed_out))
        .collect()
}

#[test]
fn a_resolution_records_a_note_and_crosses_one_out() {
    let result = advanced().finish();
    assert_eq!(
        result.outcome,
        EngineOutcome::Done,
        "the scenario has ended"
    );
    assert_event!(
        result.events,
        Event::ScenarioResolved {
            ending: ScenarioEnding::Resolution(id)
        } if *id == ResolutionId::new(1)
    );
    assert_eq!(logged(&result.state), BOTH_WRITTEN);
    assert_event!(result.events, Event::CampaignNoteRecorded { note } if *note == ENDED);
    assert_event!(result.events, Event::CampaignNoteCrossedOut { note } if *note == UNSETTLED);
}

/// Regression for #566: a resolution cancels the framework sequence it was
/// suspended in, so the engine stops offering the turn menu.
#[test]
fn resolution_cancels_the_open_turn_and_does_not_refire() {
    // `terminal_act_board` opens the turn: AdvanceAct latches the terminal
    // act's resolution.
    let session = advanced();
    assert_event_count!(session.events(), 1, Event::ScenarioResolved { .. });
    assert_event_count!(session.events(), 1, Event::CampaignNoteRecorded { .. });
    // The scenario ended, so the framework sequence it was suspended in is
    // cancelled: the open turn and its phase anchor are gone, and with them
    // every legal action, so nothing cascades into the next round's Mythos
    // phase. A stack invariant: no frame survives the ending.
    assert!(
        session.state().continuations.is_empty(),
        "the open turn and phase anchor are cancelled: {:?}",
        session.state().continuations,
    );
    assert!(legal_actions(session.state(), registries().cards).is_empty());

    // A later answer finds no prompt outstanding and rejects; the
    // already-finished resolution does not re-fire. The subject is that
    // stray wire action itself, so it is sent raw.
    let second = session
        .apply(Action::Player(PlayerAction::ResolveInput {
            investigator: INV,
            response: InputResponse::PickSingle(OptionId(0)),
        }))
        .finish();
    assert!(matches!(second.outcome, EngineOutcome::Rejected { .. }));
    assert_no_event!(second.events, Event::ScenarioResolved { .. });
    assert_no_event!(second.events, Event::CampaignNoteRecorded { .. });
}

#[test]
fn resolution_skipped_on_rejected_outcome() {
    let session = terminal_act_board(NOTES, seat(1)).session();
    // With 0 clues AdvanceAct is illegal, so it is not enumerated — there is
    // no OptionId to submit (OptionId routing expresses illegality as
    // non-enumeration).
    let legal = legal_actions(session.state(), registries().cards);
    assert!(!legal
        .iter()
        .any(|a| matches!(a, TurnAction::AdvanceAct { .. })));
    // Submitting an out-of-range OptionId rejects, and a Rejected outcome must
    // run no resolution (no ScenarioResolved fires). The subject is
    // that malformed wire action itself, so it is sent raw.
    let session = session.apply(Action::Player(PlayerAction::ResolveInput {
        investigator: INV,
        response: InputResponse::PickSingle(OptionId(u32::try_from(legal.len()).unwrap())),
    }));
    session.expect_rejected();
    assert_no_event!(session.finish().events, Event::ScenarioResolved { .. });
}

#[test]
fn resolution_places_no_victory_without_qualifying_locations() {
    // No victory-bearing locations in play → nothing placed, no event,
    // no panic (covers the registry-absent / no-location path).
    let result = advanced().finish();
    assert!(result.state.victory_display.is_empty());
    assert_no_event!(result.events, Event::EnteredVictoryDisplay { .. });
}

/// The resolution runs last: after the ending is announced and the victory
/// locations are in the victory display.
#[test]
fn the_ending_is_announced_then_victory_locations_are_placed_then_the_resolution_runs() {
    let session = terminal_act_board(NOTES, seat(1).clues(1))
        .with_location(location(LocationId(10)).as_card(VICTORY_LOCATION))
        .session()
        .take(&ADVANCE_ACT);

    assert_event_sequence!(
        session.events(),
        Event::ActAdvanced { .. },
        Event::ScenarioResolved { .. },
        Event::EnteredVictoryDisplay { .. },
        Event::CampaignNoteRecorded { .. },
        Event::CampaignNoteCrossedOut { .. },
    );
    assert_eq!(session.state().victory_display, [VICTORY_LOCATION]);
}

/// The exits after the harm wait for the player's assignment (ADR 0020), and a
/// game stored there goes on from a copy.
#[test]
fn a_resolution_that_deals_harm_waits_for_its_assignment_and_then_goes_on() {
    let seat = seat(1).clues(1).in_play([SOAKER]);
    let paused = terminal_act_board(HARM_THEN_NOTES, seat)
        .session()
        .take(&ADVANCE_ACT);

    assert!(matches!(paused.prompt().kind, InputKind::Assign(_)));
    assert_event_count!(paused.events(), 1, Event::ScenarioResolved { .. });
    assert_eq!(logged(paused.state()), [(UNSETTLED.as_str(), false)]);

    let json = serde_json::to_string(paused.state()).expect("serialize");
    let copy: GameState = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(&copy, paused.state());
    let soaker = copy.card(INV, SOAKER);

    let session = TestSession::new(copy, registries()).assign([(soaker, Share::damage(1))]);

    assert_eq!(logged(session.state()), BOTH_WRITTEN);
    assert_event_sequence!(
        session.events(),
        Event::HorrorPlacedOnInvestigator { .. },
        Event::CampaignNoteRecorded { .. },
        Event::CampaignNoteCrossedOut { .. },
    );
    assert_event_count!(session.events(), 1, Event::CampaignNoteRecorded { .. });
    assert_no_event!(session.events(), Event::ScenarioResolved { .. });
    let finished = session.finish();
    assert_eq!(finished.outcome, EngineOutcome::Done);
    // A stack invariant: no frame survives the ending.
    assert!(finished.state.continuations.is_empty());
}

/// An opportunity to act that the resolution raises is cancelled, as any other
/// is once the scenario has ended (ADR 0004).
#[test]
fn a_reaction_to_what_a_resolution_does_is_not_offered() {
    let board = || terminal_act_board(HARM_THEN_NOTES, seat(1).clues(1).in_play([WARY]));
    let during_play = board().session().take_horror(INV, 1);
    let wary = during_play.state().card(INV, WARY);
    assert_eq!(during_play.offered_at(&wary), 1, "offered while it lasts");

    let ended = board().session().take(&ADVANCE_ACT).finish();

    assert_event!(ended.events, Event::HorrorPlacedOnInvestigator { .. });
    assert_eq!(ended.outcome, EngineOutcome::Done);
    assert_eq!(logged(&ended.state), BOTH_WRITTEN);
}

/// Each refuses the answer that ended the scenario, and the game stays at its
/// turn menu.
#[test]
fn a_resolution_that_asks_or_reads_past_pending_work_is_rejected() {
    for (scenario, why) in [
        (ASKS_FOR_INPUT, "The scenario's resolution asked for input"),
        (
            READS_PAST_PENDING_WORK,
            "The scenario's resolution read the game after",
        ),
    ] {
        let reason = terminal_act_board(scenario, seat(1).clues(1))
            .session()
            .assert_rejects(|session| session.take(&ADVANCE_ACT));
        assert!(reason.contains(why), "{reason}");
    }
}
