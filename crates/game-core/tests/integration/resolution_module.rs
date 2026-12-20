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
    self, Effect, EventPattern, EventTiming, HarmKind, HarmTakenScope, InvestigatorTarget,
    InvestigatorTargetSet,
};
use game_core::action::{Action, InputResponse, PlayerAction};
use game_core::engine::enumerate::{legal_actions, TurnAction};
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, InputKind, NativeCx, OptionId, Registries, ResolutionCx};
use game_core::event::Event;
use game_core::scenario::{
    ResolutionId, ScenarioEnding, ScenarioId, ScenarioModule, ScenarioRegistry,
};
use game_core::state::{
    AdjustmentSource, CampaignNote, CampaignRecord, ChaosBag, Difficulty, EarnedExperience,
    ExperienceLine, GameState, GameStateBuilder, InvestigatorFate, InvestigatorId,
    InvestigatorRecord, LocationId, Offer, Status,
};
use game_core::test_support::{
    self, act, enemy, location, seat, BoardLookup as _, MockRegistry, Seat, Share, TestSession,
};
use game_core::{assert_event, assert_event_count, assert_event_sequence, assert_no_event};

/// The one seated investigator, whose turn is open.
const INV: InvestigatorId = InvestigatorId(1);

/// A second investigator, for a test that seats one.
const OTHER: InvestigatorId = InvestigatorId(2);

/// A third investigator, for a test that seats one.
const THIRD: InvestigatorId = InvestigatorId(3);

const ADVANCE_ACT: TurnAction = TurnAction::AdvanceAct { investigator: INV };

/// The scenario whose resolution is [`notes`].
const NOTES: &str = "notes";
/// The scenario whose resolution is [`harm_then_notes`].
const HARM_THEN_NOTES: &str = "harm-then-notes";
/// The scenario whose resolution is [`reads_past_pending_work`].
const READS_PAST_PENDING_WORK: &str = "reads-past-pending-work";
/// The scenario whose resolution is [`asks_for_input`].
const ASKS_FOR_INPUT: &str = "asks-for-input";

/// The scenario whose resolution is [`adjusts`].
const ADJUSTS: &str = "adjusts";
/// The scenario whose resolution is [`penalizes`].
const PENALIZES: &str = "penalizes";
/// The scenario whose resolution is [`harm_then_bonus`].
const HARM_THEN_BONUS: &str = "harm-then-bonus";
/// The scenario whose resolution is [`offers`].
const OFFERS: &str = "offers";
/// The scenario whose resolution is [`harm_then_offer`].
const HARM_THEN_OFFER: &str = "harm-then-offer";
/// The scenario whose resolution is [`kills`].
const KILLS: &str = "kills";
/// A scenario no module answers to.
const NO_MODULE: &str = "no-module";

const VICTORY_LOCATION: CardCode = CardCode::from_static("_rm_victory_location");
/// An ally with 2 health, so a deal of damage asks where its point goes.
const SOAKER: CardCode = CardCode::from_static("_rm_soaker");
/// Its controller may gain 1 resource after they take horror.
const WARY: CardCode = CardCode::from_static("_rm_wary");

/// A card a resolution offers.
const STORY_ASSET: CardCode = CardCode::from_static("_rm_story_asset");
/// A second card a resolution offers.
const OTHER_STORY_ASSET: CardCode = CardCode::from_static("_rm_other_story_asset");

/// The health a stock seat prints.
const LETHAL: u8 = 8;
/// A treachery whose Revelation deals its drawer lethal damage.
const LETHAL_TREACHERY: CardCode = CardCode::from_static("_rm_lethal_treachery");
/// The tag of [`defeat_then_draw`].
const DEFEAT_THEN_DRAW: &str = "_rm:defeat-then-draw";

/// Defeats [`OTHER`], then has [`THIRD`] draw [`LETHAL_TREACHERY`], whose
/// Revelation is an effect inside this one.
fn defeat_then_draw(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    cx.defeat_investigator(OTHER);
    cx.resolve_encounter_card(THIRD, LETHAL_TREACHERY)
}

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

/// `INV` earns 2 more experience and 1 fewer, and [`OTHER`] 1 more.
fn adjusts(_ending: ScenarioEnding, cx: &mut ResolutionCx) -> EngineOutcome {
    cx.adjust_experience(INV, 2);
    cx.adjust_experience(INV, -1);
    cx.adjust_experience(OTHER, 1);
    EngineOutcome::Done
}

/// `INV` earns 3 fewer experience, then 1 more.
fn penalizes(_ending: ScenarioEnding, cx: &mut ResolutionCx) -> EngineOutcome {
    cx.adjust_experience(INV, -3);
    cx.adjust_experience(INV, 1);
    EngineOutcome::Done
}

/// Deals 1 damage and 1 horror, then gives `INV` 2 more experience.
fn harm_then_bonus(_ending: ScenarioEnding, cx: &mut ResolutionCx) -> EngineOutcome {
    let dealt = cx.deal_harm(INV, 1, 1);
    cx.adjust_experience(INV, 2);
    dealt
}

/// Offers [`STORY_ASSET`] to the lead, then [`OTHER_STORY_ASSET`] to nobody in
/// particular.
fn offers(_ending: ScenarioEnding, cx: &mut ResolutionCx) -> EngineOutcome {
    cx.offer_card(STORY_ASSET, Some(cx.lead()));
    cx.offer_card(OTHER_STORY_ASSET, None);
    EngineOutcome::Done
}

/// Deals the lead lethal damage, then offers them [`STORY_ASSET`].
fn harm_then_offer(_ending: ScenarioEnding, cx: &mut ResolutionCx) -> EngineOutcome {
    let dealt = cx.deal_harm(cx.lead(), LETHAL, 0);
    cx.offer_card(STORY_ASSET, Some(cx.lead()));
    dealt
}

/// Kills `INV`, twice.
fn kills(_ending: ScenarioEnding, cx: &mut ResolutionCx) -> EngineOutcome {
    cx.kill_investigator(INV);
    cx.kill_investigator(INV);
    EngineOutcome::Done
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
static ADJUSTS_MODULE: ScenarioModule = module(adjusts);
static PENALIZES_MODULE: ScenarioModule = module(penalizes);
static HARM_THEN_BONUS_MODULE: ScenarioModule = module(harm_then_bonus);
static OFFERS_MODULE: ScenarioModule = module(offers);
static HARM_THEN_OFFER_MODULE: ScenarioModule = module(harm_then_offer);
static KILLS_MODULE: ScenarioModule = module(kills);
static READS_PAST_PENDING_WORK_MODULE: ScenarioModule = module(reads_past_pending_work);
static ASKS_FOR_INPUT_MODULE: ScenarioModule = module(asks_for_input);

fn module_for(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    match id.as_str() {
        NOTES => Some(&NOTES_MODULE),
        HARM_THEN_NOTES => Some(&HARM_THEN_NOTES_MODULE),
        ADJUSTS => Some(&ADJUSTS_MODULE),
        PENALIZES => Some(&PENALIZES_MODULE),
        HARM_THEN_BONUS => Some(&HARM_THEN_BONUS_MODULE),
        OFFERS => Some(&OFFERS_MODULE),
        HARM_THEN_OFFER => Some(&HARM_THEN_OFFER_MODULE),
        KILLS => Some(&KILLS_MODULE),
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
        let treachery = CardKind::Treachery {
            surge: false,
            peril: false,
            quantity: 1,
        };
        Registries {
            cards: MockRegistry::new()
                .with_card(test_support::test_card_metadata(
                    LETHAL_TREACHERY,
                    "Probe Treachery",
                    treachery,
                ))
                .with_abilities(LETHAL_TREACHERY, || {
                    vec![dsl::revelation(dsl::deal_damage(
                        InvestigatorTarget::You,
                        LETHAL,
                    ))]
                })
                .with_native_effect(DEFEAT_THEN_DRAW, defeat_then_draw)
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

/// What `investigator`'s experience was counted from.
fn earned(state: &GameState, investigator: InvestigatorId) -> &EarnedExperience {
    &state.scenario_result().experience()[&investigator]
}

/// The experience in the campaign record of `INV`, who is a stock seat.
fn recorded_experience(state: &GameState) -> u32 {
    state.campaign_record().investigators()[&test_support::TEST_INV.into()].experience_earned
}

/// The line for [`VICTORY_LOCATION`] in the victory display.
const VICTORY_LINE: ExperienceLine = ExperienceLine::VictoryCard {
    code: VICTORY_LOCATION,
    victory: 1,
};

/// The line for an adjustment of `amount` the resolution made.
const fn by_the_resolution(amount: i8) -> ExperienceLine {
    ExperienceLine::Adjustment {
        source: AdjustmentSource::Resolution,
        amount,
    }
}

/// `glossary/Campaign_Play.md`: *"Each investigator earns experience equal to
/// the total victory value of all cards in the victory display"*. The one
/// location that is revealed with no clues on it goes there; the other holds a
/// clue.
#[test]
fn a_cleared_victory_location_is_counted_as_experience_and_one_with_clues_is_not() {
    let ended = terminal_act_board(NOTES, seat(1).clues(1))
        .with_location(location(LocationId(10)).as_card(VICTORY_LOCATION))
        .with_location(location(LocationId(11)).as_card(VICTORY_LOCATION).clues(1))
        .session()
        .take(&ADVANCE_ACT)
        .finish();

    let earned = earned(&ended.state, INV);
    assert_eq!(earned.lines, [VICTORY_LINE]);
    assert_eq!(earned.total, 1);
    assert_eq!(recorded_experience(&ended.state), 1);
    assert_event_count!(ended.events, 1, Event::ExperienceEarned { .. });
    assert_event_sequence!(
        ended.events,
        Event::CampaignNoteCrossedOut { .. },
        Event::ExperienceEarned {
            investigator: INV,
            total: 1
        },
    );
}

/// The victory cards come first, then each adjustment in the order it was made,
/// and each investigator has their own.
#[test]
fn each_adjustment_is_a_line_after_the_victory_cards() {
    let ended = terminal_act_board(ADJUSTS, seat(1).clues(1))
        .with_seat(seat(2))
        .with_location(location(LocationId(10)).as_card(VICTORY_LOCATION))
        .session()
        .take(&ADVANCE_ACT)
        .finish();

    let first = earned(&ended.state, INV);
    assert_eq!(
        first.lines,
        [VICTORY_LINE, by_the_resolution(2), by_the_resolution(-1)]
    );
    assert_eq!(first.total, 2);
    let second = earned(&ended.state, OTHER);
    assert_eq!(second.lines, [VICTORY_LINE, by_the_resolution(1)]);
    assert_eq!(second.total, 2);
    assert_event_count!(ended.events, 2, Event::ExperienceEarned { total: 2, .. });
}

/// The victory card's 1 and the adjustments come to -1. The floor is on that
/// sum, not on each step, which would leave 1.
#[test]
fn a_total_below_0_earns_0_and_takes_nothing_earned_before() {
    let earlier = InvestigatorRecord {
        experience_earned: 5,
        ..InvestigatorRecord::default()
    };
    let record = CampaignRecord::new(Difficulty::Standard, ChaosBag::new([]))
        .with_investigator(test_support::TEST_INV, earlier);
    let ended = terminal_act_board(PENALIZES, seat(1).clues(1))
        .with_campaign_record(record)
        .with_location(location(LocationId(10)).as_card(VICTORY_LOCATION))
        .session()
        .take(&ADVANCE_ACT)
        .finish();

    let earned = earned(&ended.state, INV);
    assert_eq!(
        earned.lines,
        [VICTORY_LINE, by_the_resolution(-3), by_the_resolution(1)]
    );
    assert_eq!(earned.total, 0);
    assert_eq!(recorded_experience(&ended.state), 5);
    assert_event_count!(ended.events, 1, Event::ExperienceEarned { total: 0, .. });
}

#[test]
fn experience_is_counted_once_what_the_resolution_raised_is_answered() {
    let seat = seat(1).clues(1).in_play([SOAKER]);
    let paused = terminal_act_board(HARM_THEN_BONUS, seat)
        .with_location(location(LocationId(10)).as_card(VICTORY_LOCATION))
        .session()
        .take(&ADVANCE_ACT);

    assert!(matches!(paused.prompt().kind, InputKind::Assign(_)));
    assert!(paused.state().scenario_result().experience().is_empty());
    assert_eq!(recorded_experience(paused.state()), 0);
    assert_no_event!(paused.events(), Event::ExperienceEarned { .. });

    let soaker = paused.state().card(INV, SOAKER);
    let ended = paused.assign([(soaker, Share::damage(1))]).finish();

    assert_eq!(ended.outcome, EngineOutcome::Done);
    let earned = earned(&ended.state, INV);
    assert_eq!(earned.lines, [VICTORY_LINE, by_the_resolution(2)]);
    assert_eq!(earned.total, 3);
    assert_eq!(recorded_experience(&ended.state), 3);
    assert_event_count!(ended.events, 1, Event::ExperienceEarned { .. });
}

#[test]
fn a_scenario_with_no_module_still_counts_the_victory_display() {
    let ended = terminal_act_board(NO_MODULE, seat(1).clues(1))
        .with_location(location(LocationId(10)).as_card(VICTORY_LOCATION))
        .session()
        .take(&ADVANCE_ACT)
        .finish();

    assert_eq!(earned(&ended.state, INV).lines, [VICTORY_LINE]);
    assert_eq!(recorded_experience(&ended.state), 1);
}

#[test]
fn an_investigator_with_nothing_to_count_earns_nothing_and_is_not_announced() {
    let ended = advanced().finish();
    assert!(ended.state.scenario_result().experience().is_empty());
    assert_eq!(recorded_experience(&ended.state), 0);
    assert_no_event!(ended.events, Event::ExperienceEarned { .. });
}

/// The offer of `card` to `investigator`, or to nobody in particular.
const fn offer(card: CardCode, investigator: Option<InvestigatorId>) -> Offer {
    Offer { card, investigator }
}

/// An offer is kept in the scenario result, and nobody has earned the card.
#[test]
fn a_resolution_offers_a_card_to_the_lead_and_one_to_nobody_in_particular() {
    let ended = terminal_act_board(OFFERS, seat(1).clues(1))
        .with_seat(seat(2))
        .with_lead(OTHER)
        .session()
        .take(&ADVANCE_ACT)
        .finish();

    assert_eq!(
        ended.state.scenario_result().offers(),
        [
            offer(STORY_ASSET, Some(OTHER)),
            offer(OTHER_STORY_ASSET, None)
        ]
    );
    for entry in ended.state.campaign_record().investigators().values() {
        assert!(entry.earned_cards.is_empty());
    }
}

/// The resolution asks for the lead after its own harm has been dealt, and the
/// harm defeats that lead. They led when the resolution began, so they are the
/// lead for all of it, and asking isn't a read of the game.
#[test]
fn the_lead_of_a_resolution_is_who_led_when_it_began() {
    let ended = terminal_act_board(HARM_THEN_OFFER, seat(1).clues(1))
        .with_seat(seat(2))
        .with_lead(OTHER)
        .session()
        .take(&ADVANCE_ACT)
        .finish();

    assert_eq!(ended.state.investigators[&OTHER].status, Status::Defeated);
    assert_eq!(
        ended.state.scenario_result().offers(),
        [offer(STORY_ASSET, Some(OTHER))]
    );
}

/// Killed is the campaign's word: it adds no trauma and takes nobody out of the
/// scenario. Killing someone already killed does nothing.
#[test]
fn a_resolution_kills_an_investigator_once_and_adds_no_trauma() {
    let earlier = InvestigatorRecord {
        physical_trauma: 1,
        mental_trauma: 2,
        ..InvestigatorRecord::default()
    };
    let record = CampaignRecord::new(Difficulty::Standard, ChaosBag::new([]))
        .with_investigator(test_support::TEST_INV, earlier);
    let ended = terminal_act_board(KILLS, seat(1).clues(1))
        .with_campaign_record(record)
        .session()
        .take(&ADVANCE_ACT)
        .finish();

    let recorded = &ended.state.campaign_record().investigators()[&test_support::TEST_INV.into()];
    assert_eq!(recorded.fate, InvestigatorFate::Killed);
    assert_eq!((recorded.physical_trauma, recorded.mental_trauma), (1, 2));
    assert_no_event!(ended.events, Event::TraumaSuffered { .. });
    assert_event_count!(ended.events, 1, Event::InvestigatorFateSet { .. });
    assert_event!(
        ended.events,
        Event::InvestigatorFateSet {
            investigator: INV,
            fate: InvestigatorFate::Killed
        }
    );
    assert_eq!(ended.state.investigators[&INV].status, Status::Active);
}

/// Who [`offers`] found leading, once nobody is left.
#[track_caller]
fn led_last(session: &TestSession) -> InvestigatorId {
    let state = session.state();
    assert_eq!(state.ending, Some(ScenarioEnding::NoResolution));
    let offer = &state.scenario_result().offers()[0];
    offer.investigator.expect("offered to the lead")
}

/// Appendix II 3.3's two attacks are two attacks: the lead is attacked first,
/// and the one attacked after them led in between.
#[test]
fn two_attacks_that_defeat_the_lead_and_then_the_other_leave_the_other_leading_last() {
    let session = terminal_act_board(OFFERS, seat(1))
        .with_seat(seat(2))
        .with_lead(OTHER)
        .with_enemy(enemy(1).attack_damage(LETHAL).engaged_with(INV))
        .with_enemy(enemy(2).attack_damage(LETHAL).engaged_with(OTHER))
        .turns_taken([OTHER])
        .session()
        .take(&TurnAction::EndTurn);

    assert_event_sequence!(
        session.events(),
        Event::InvestigatorEliminated {
            investigator: OTHER,
            ..
        },
        Event::InvestigatorEliminated {
            investigator: INV,
            ..
        },
    );
    assert_eq!(led_last(&session), INV);
}

/// The first seat, the stored lead, has resigned, so the second leads when
/// `effect` begins. It eliminates both who are left, the second before the
/// third.
fn the_last_two_fall_to(effect: &Effect) -> TestSession {
    let session = terminal_act_board(OFFERS, seat(1).status(Status::Resigned))
        .with_seat(seat(2))
        .with_seat(seat(3))
        .turns_taken([INV])
        .open_turn(THIRD)
        .session()
        .resolve(THIRD, effect);
    assert_event_sequence!(
        session.events(),
        Event::InvestigatorEliminated {
            investigator: OTHER,
            ..
        },
        Event::InvestigatorEliminated {
            investigator: THIRD,
            ..
        },
    );
    session
}

/// One effect takes everyone who is left, in two deals, so whoever led when it
/// began led last.
#[test]
fn one_effect_that_defeats_everyone_left_leaves_whoever_led_when_it_began() {
    let lethal = dsl::deal_damage(InvestigatorTarget::Each, LETHAL);
    let session = the_last_two_fall_to(&dsl::for_each(InvestigatorTargetSet::All, lethal));
    assert_eq!(led_last(&session), OTHER);
}

/// The third investigator leads when the Revelation begins, but it resolves
/// inside the effect that defeated the second, and the outermost counts.
#[test]
fn effects_inside_one_another_count_as_the_outermost() {
    let session = the_last_two_fall_to(&dsl::native(DEFEAT_THEN_DRAW));
    assert_eq!(led_last(&session), OTHER);
}
