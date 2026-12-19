//! The campaign record: what the engine's exits write into it, and who may
//! read it.
//!
//! Two probe investigators with codes of their own carry one activated ability
//! per native, so each native runs through the real `apply` path from the turn
//! menu. Stock seats all share one investigator code, and so would share one
//! entry in the record.

use std::sync::LazyLock;

use card_dsl::dsl::{self, Ability, IntExpr, TokenOutcome};
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx, Registries};
use game_core::event::{Event, TraumaKind};
use game_core::scenario::{ScenarioId, ScenarioModule, ScenarioRegistry, SymbolCtx};
use game_core::state::{
    CampaignNote, ChaosBag, ChaosToken, GameState, GameStateBuilder, InvestigatorFate,
    InvestigatorId, InvestigatorRecord, LocationId, SkillKind, Status, TokenResolution,
};
use game_core::test_support::{
    agenda, location, seat, test_investigator_card, MockRegistry, TestSession,
};
use game_core::{assert_event, assert_event_count, assert_event_sequence, assert_no_event};

const ALPHA: &str = "_cr_alpha";
const BETA: &str = "_cr_beta";
const A: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

/// The probe investigators' natives, in printed order: the position of a tag
/// is the number [`TestSession::activate`] takes.
const TAGS: [&str; 6] = [
    "test:trauma",
    "test:defeat-then-trauma",
    "test:record",
    "test:read",
    "test:cross-out",
    "test:harm-then-record",
];

const TRAUMA: u8 = 0;
const DEFEAT_THEN_TRAUMA: u8 = 1;
const RECORD: u8 = 2;
const READ: u8 = 3;
const CROSS_OUT: u8 = 4;
const HARM_THEN_RECORD: u8 = 5;

/// The note the probes write and read.
const NOTE: CampaignNote = CampaignNote::from_static("the probe was here");
/// A note nothing records.
const OTHER_NOTE: CampaignNote = CampaignNote::from_static("the probe was elsewhere");

fn abilities() -> Vec<Ability> {
    TAGS.map(|tag| dsl::activated(0, vec![], dsl::native(tag)))
        .into()
}

fn trauma(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    cx.suffer_trauma(ctx.controller, TraumaKind::Physical, 1);
    cx.suffer_trauma(ctx.controller, TraumaKind::Mental, 2);
    EngineOutcome::Done
}

fn defeat_then_trauma(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    cx.defeat_investigator(ctx.controller);
    cx.suffer_trauma(ctx.controller, TraumaKind::Physical, 1);
    EngineOutcome::Done
}

fn record(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    cx.record_note(NOTE);
    EngineOutcome::Done
}

/// Place 1 doom on the agenda if the note is recorded.
fn read(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    if cx.state().campaign_record().log().is_recorded(&NOTE) {
        cx.place_doom_on_agenda(1);
    }
    EngineOutcome::Done
}

fn cross_out(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    cx.cross_out_note(NOTE);
    EngineOutcome::Done
}

fn harm_then_record(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    let dealt = cx.deal_harm(ctx.controller, 1, 0);
    cx.record_note(NOTE);
    cx.cross_out_note(NOTE);
    dealt
}

/// `[cultist]` reads `-4` while the note is recorded, and `0` otherwise.
fn resolve_symbol(_token: ChaosToken, cx: &SymbolCtx) -> TokenOutcome {
    let recorded = cx.state().campaign_record().log().is_recorded(&NOTE);
    TokenOutcome::modifier(IntExpr::Lit(if recorded { -4 } else { 0 }))
}

static MODULE: ScenarioModule = ScenarioModule {
    resolve_symbol: Some(resolve_symbol),
    setup: || GameStateBuilder::new().build(),
    apply_resolution: |_, _, _| {},
    layout: &[],
};

const SCENARIO: &str = "campaign-record-mock";

fn module_for(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    (id.as_str() == SCENARIO).then_some(&MODULE)
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(test_investigator_card(ALPHA))
            .with_abilities(ALPHA, abilities)
            .with_card(test_investigator_card(BETA))
            .with_abilities(BETA, abilities)
            .with_native_effect("test:trauma", trauma)
            .with_native_effect("test:defeat-then-trauma", defeat_then_trauma)
            .with_native_effect("test:record", record)
            .with_native_effect("test:read", read)
            .with_native_effect("test:cross-out", cross_out)
            .with_native_effect("test:harm-then-record", harm_then_record)
            .build(),
        scenarios: &ScenarioRegistry { module_for },
    });
    *REGISTRIES
}

/// Alpha and Beta at `HERE`, on Alpha's open turn.
fn board() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE))
        .with_seat(seat(1).as_card(ALPHA).at(HERE))
        .with_seat(seat(2).as_card(BETA).at(HERE))
        .with_agenda_deck([agenda("_cr_agenda", 10)])
        .with_chaos_bag(ChaosBag::new([ChaosToken::Cultist]))
        .with_scenario_id(ScenarioId::new(SCENARIO))
        .open_turn(A)
}

fn session() -> TestSession {
    TestSession::new(board().build(), registries())
}

fn entry<'a>(state: &'a GameState, code: &str) -> &'a InvestigatorRecord {
    &state.campaign_record().investigators()[&code.into()]
}

#[test]
fn every_investigator_starts_with_a_blank_entry() {
    let state = board().build();
    assert_eq!(state.campaign_record().investigators().len(), 2);
    for code in [ALPHA, BETA] {
        let entry = entry(&state, code);
        assert_eq!((entry.physical_trauma, entry.mental_trauma), (0, 0));
        assert_eq!(entry.experience_earned, 0);
        assert!(entry.earned_cards.is_empty());
        assert_eq!(entry.fate, InvestigatorFate::Alive);
    }
}

#[test]
fn trauma_is_added_by_kind_to_the_suffering_investigators_entry_alone() {
    let session = session()
        .activate(A, ALPHA, TRAUMA)
        .activate(A, ALPHA, TRAUMA);
    let alpha = entry(session.state(), ALPHA);
    assert_eq!((alpha.physical_trauma, alpha.mental_trauma), (2, 4));
    let beta = entry(session.state(), BETA);
    assert_eq!((beta.physical_trauma, beta.mental_trauma), (0, 0));
    assert_event!(
        session.events(),
        Event::TraumaSuffered {
            investigator: A,
            kind: TraumaKind::Mental,
            amount: 2,
        }
    );
}

#[test]
fn trauma_suffered_once_eliminated_is_recorded() {
    let session = session().activate(A, ALPHA, DEFEAT_THEN_TRAUMA);
    assert_eq!(session.state().investigators[&A].status, Status::Defeated);
    assert_eq!(entry(session.state(), ALPHA).physical_trauma, 1);
    assert_eq!(entry(session.state(), BETA).physical_trauma, 0);
}

#[test]
fn a_recorded_note_reads_as_recorded_until_it_is_crossed_out() {
    let unrecorded = session().activate(A, ALPHA, READ);
    assert_eq!(unrecorded.state().agenda_doom, 0);

    let recorded = unrecorded.activate(A, ALPHA, RECORD);
    assert_event!(recorded.events(), Event::CampaignNoteRecorded { note } if *note == NOTE);
    let log = recorded.state().campaign_record().log();
    assert!(log.is_recorded(&NOTE));
    assert!(!log.is_recorded(&OTHER_NOTE));
    let read = recorded.activate(A, ALPHA, READ);
    assert_eq!(read.state().agenda_doom, 1);

    let crossed_out = read.activate(A, ALPHA, CROSS_OUT);
    assert_event!(crossed_out.events(), Event::CampaignNoteCrossedOut { note } if *note == NOTE);
    let reread = crossed_out.activate(A, ALPHA, READ);
    assert_eq!(
        reread.state().agenda_doom,
        1,
        "the crossed-out note is ignored"
    );
}

/// The notes in the log, each with its crossed-out mark.
fn notes(session: &TestSession) -> Vec<(&str, bool)> {
    session
        .state()
        .campaign_record()
        .log()
        .notes()
        .iter()
        .map(|logged| (logged.note.as_str(), logged.crossed_out))
        .collect()
}

#[test]
fn a_crossed_out_note_stays_in_the_log() {
    let session = session()
        .activate(A, ALPHA, RECORD)
        .activate(A, ALPHA, CROSS_OUT);
    assert_eq!(notes(&session), [(NOTE.as_str(), true)]);
}

#[test]
fn recording_a_recorded_note_changes_and_announces_nothing() {
    let session = session()
        .activate(A, ALPHA, RECORD)
        .activate(A, ALPHA, RECORD);
    assert_eq!(notes(&session), [(NOTE.as_str(), false)]);
    assert_event_count!(session.events(), 1, Event::CampaignNoteRecorded { .. });
}

#[test]
fn crossing_out_an_unrecorded_note_changes_and_announces_nothing() {
    let never_recorded = session().activate(A, ALPHA, CROSS_OUT);
    assert!(notes(&never_recorded).is_empty());
    assert_no_event!(
        never_recorded.events(),
        Event::CampaignNoteCrossedOut { .. }
    );

    let crossed_out_twice = never_recorded
        .activate(A, ALPHA, RECORD)
        .activate(A, ALPHA, CROSS_OUT)
        .activate(A, ALPHA, CROSS_OUT);
    assert_eq!(notes(&crossed_out_twice), [(NOTE.as_str(), true)]);
    assert_event_count!(
        crossed_out_twice.events(),
        1,
        Event::CampaignNoteCrossedOut { .. }
    );
}

/// A crossed-out note reads as not recorded, so recording it again is a new
/// line beneath the one struck through.
#[test]
fn a_crossed_out_note_can_be_recorded_again() {
    let session = session()
        .activate(A, ALPHA, RECORD)
        .activate(A, ALPHA, CROSS_OUT)
        .activate(A, ALPHA, RECORD);
    assert_eq!(
        notes(&session),
        [(NOTE.as_str(), true), (NOTE.as_str(), false)]
    );
    assert!(session.state().campaign_record().log().is_recorded(&NOTE));
}

/// Both log exits wait behind work an earlier exit left pending, in call order
/// (ADR 0020).
#[test]
fn a_note_written_after_a_deal_waits_for_the_deal() {
    let session = session().activate(A, ALPHA, HARM_THEN_RECORD);
    assert_event_sequence!(
        session.events(),
        Event::DamagePlacedOnInvestigator { .. },
        Event::CampaignNoteRecorded { .. },
        Event::CampaignNoteCrossedOut { .. },
    );
}

#[test]
fn a_scenarios_symbol_function_reads_a_note() {
    // The probes' own abilities cost no action, so each player window of the
    // test opens for them.
    let revealed = |session: TestSession, value: i8| {
        let session = session
            .test_skill(A, SkillKind::Willpower, 1)
            .skip()
            .commit(&[])
            .skip();
        assert_event!(
            session.events(),
            Event::ChaosTokenRevealed { token: ChaosToken::Cultist, resolution: TokenResolution::Modifier(m) }
                if *m == value
        );
    };
    revealed(session(), 0);
    revealed(session().activate(A, ALPHA, RECORD), -4);
}
