//! The campaign record: what the engine's exits write into it, and who may
//! read it.
//!
//! Two probe investigators with codes of their own carry one activated ability
//! per native, so each native runs through the real `apply` path from the turn
//! menu. Stock seats all share one investigator code, and so would share one
//! entry in the record.

use std::sync::LazyLock;

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, ScenarioSymbol, TokenOutcome};
use game_core::card_registry::CardRegistry;
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx, Registries, Responder};
use game_core::event::{Event, TraumaKind};
use game_core::scenario::{ScenarioId, ScenarioModule, ScenarioRegistry};
use game_core::state::{
    AbilitySource, CampaignNote, CampaignRecord, ChaosBag, ChaosToken, Difficulty,
    EliminationCause, GameState, GameStateBuilder, InvestigatorFate, InvestigatorId,
    InvestigatorRecord, LocationId, SkillKind, Status, TokenResolution,
};
use game_core::test_support::{
    agenda, location, seat, test_investigator_card, MockRegistry, TestSession, NO_OP_MODULE,
};
use game_core::{assert_event, assert_event_count, assert_event_sequence, assert_no_event};

const ALPHA: &str = "_cr_alpha";
const BETA: &str = "_cr_beta";
/// The mock scenario's reference card.
const REFERENCE: CardCode = CardCode::from_static("_cr_reference");
const A: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

/// The probe investigators' natives, in printed order: the position of a tag
/// is the number [`TestSession::activate`] takes.
const TAGS: [&str; 7] = [
    "test:trauma",
    "test:defeat-then-trauma",
    "test:record",
    "test:read",
    "test:cross-out",
    "test:harm-then-record",
    "test:lethal-both-ways",
];

const TRAUMA: u8 = 0;
const DEFEAT_THEN_TRAUMA: u8 = 1;
const RECORD: u8 = 2;
const READ: u8 = 3;
const CROSS_OUT: u8 = 4;
const HARM_THEN_RECORD: u8 = 5;
const LETHAL_BOTH_WAYS: u8 = 6;

/// The note the probes write and read.
const NOTE: CampaignNote = CampaignNote::from_static("the probe was here");
/// A note nothing records.
const OTHER_NOTE: CampaignNote = CampaignNote::from_static("the probe was elsewhere");

fn abilities() -> Vec<Ability> {
    TAGS.map(|tag| dsl::activated(0, vec![], dsl::native(tag)).into())
        .into()
}

fn trauma(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    cx.suffer_trauma(ctx.controller, TraumaKind::Physical, 1);
    cx.suffer_trauma(ctx.controller, TraumaKind::Mental, 2);
    EngineOutcome::Done
}

fn defeat_then_trauma(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    cx.defeat_investigators([ctx.controller]);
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
        cx.place_doom(AbilitySource::Agenda, 1);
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

fn lethal_both_ways(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    cx.deal_harm(ctx.controller, 8, 8)
}

/// `[cultist]` reads `-4` while the note is recorded, and `0` otherwise.
fn symbols() -> Vec<Ability> {
    dsl::abilities![dsl::scenario_symbol(
        ScenarioSymbol::Cultist,
        TokenOutcome::modifier(dsl::native_number("test:minus-four-if-noted")),
    )]
}

fn minus_four_if_noted(state: &GameState, _cards: &CardRegistry, _ctx: &EvalContext) -> i8 {
    if state.campaign_record().log().is_recorded(&NOTE) {
        -4
    } else {
        0
    }
}

static MODULE: ScenarioModule = ScenarioModule {
    reference_card: Some(&REFERENCE),
    ..NO_OP_MODULE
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
            .with_abilities(REFERENCE, symbols)
            .with_native_number("test:minus-four-if-noted", minus_four_if_noted)
            .with_native_effect("test:trauma", trauma)
            .with_native_effect("test:defeat-then-trauma", defeat_then_trauma)
            .with_native_effect("test:record", record)
            .with_native_effect("test:read", read)
            .with_native_effect("test:cross-out", cross_out)
            .with_native_effect("test:harm-then-record", harm_then_record)
            .with_native_effect("test:lethal-both-ways", lethal_both_ways)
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

/// The trauma recorded for `code`: physical, then mental.
fn traumas(state: &GameState, code: &str) -> (u8, u8) {
    let entry = entry(state, code);
    (entry.physical_trauma, entry.mental_trauma)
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

/// `glossary/Defeat.md`: *"an investigator that is defeated by taking damage
/// equal to his or her health suffers 1 physical trauma. An investigator that
/// is defeated by taking horror equal to his or her sanity suffers 1 mental
/// trauma."*
#[test]
fn a_defeat_by_damage_or_horror_gives_one_trauma_of_its_kind() {
    let by_damage = session().take_damage(A, 8);
    let by_horror = session().take_horror(A, 8);
    for (session, kind, expected) in [
        (by_damage, TraumaKind::Physical, (1, 0)),
        (by_horror, TraumaKind::Mental, (0, 1)),
    ] {
        assert_eq!(session.state().investigators[&A].status, Status::Defeated);
        assert_eq!(traumas(session.state(), ALPHA), expected);
        assert_eq!(traumas(session.state(), BETA), (0, 0));
        assert_event_count!(session.events(), 1, Event::TraumaSuffered { .. });
        assert_event_sequence!(
            session.events(),
            Event::InvestigatorEliminated { investigator: A, .. },
            Event::TraumaSuffered { investigator: A, kind: suffered, amount: 1 }
                if *suffered == kind,
        );
    }
}

/// `glossary/Campaign_Play.md`: *"If an investigator is defeated by
/// simultaneously taking damage equal to his or her health *and* horror equal to
/// his or her sanity, he or she chooses which type of trauma to suffer."*
#[test]
fn a_deal_lethal_both_ways_gives_one_trauma_of_the_kind_the_investigator_chooses() {
    for (option, kind, expected) in [
        (0, TraumaKind::Physical, (1, 0)),
        (1, TraumaKind::Mental, (0, 1)),
    ] {
        let asked = session().activate(A, ALPHA, LETHAL_BOTH_WAYS);
        assert_eq!(asked.state().investigators[&A].status, Status::Defeated);
        assert_event!(
            asked.events(),
            Event::InvestigatorEliminated {
                investigator: A,
                cause: EliminationCause::DamageAndHorror,
            }
        );
        assert_no_event!(asked.events(), Event::TraumaSuffered { .. });
        assert_eq!(asked.prompt().responder, Responder::Investigator(A));

        let chosen = asked.pick_nth(option);
        assert_eq!(traumas(chosen.state(), ALPHA), expected);
        assert_eq!(traumas(chosen.state(), BETA), (0, 0));
        assert_event_count!(chosen.events(), 1, Event::TraumaSuffered { .. });
        assert_event!(
            chosen.events(),
            Event::TraumaSuffered { investigator: A, kind: suffered, amount: 1 }
                if *suffered == kind
        );
        assert_eq!(
            chosen.state().investigators[&A].current_location,
            None,
            "the elimination's steps ran"
        );
    }
}

/// [`session`] with `physical` and `mental` trauma already recorded for Alpha.
fn session_with_prior_trauma(physical: u8, mental: u8) -> TestSession {
    let record = CampaignRecord::new(Difficulty::Standard, ChaosBag::new([ChaosToken::Cultist]))
        .with_investigator(
            ALPHA,
            InvestigatorRecord {
                physical_trauma: physical,
                mental_trauma: mental,
                ..InvestigatorRecord::default()
            },
        );
    TestSession::new(board().with_campaign_record(record).build(), registries())
}

/// `glossary/Killed_Insane_Investigators.md`: *"An investigator with physical
/// trauma equal to or higher than his or her printed health is killed."* and
/// *"An investigator with mental trauma equal to or higher than his or her
/// printed sanity is driven insane."* Alpha prints 8 of each.
#[test]
fn trauma_reaching_the_printed_health_or_sanity_kills_or_drives_insane() {
    let by_damage = session_with_prior_trauma(7, 0).take_damage(A, 8);
    let by_horror = session_with_prior_trauma(0, 7).take_horror(A, 8);
    for (session, expected) in [
        (by_damage, InvestigatorFate::Killed),
        (by_horror, InvestigatorFate::Insane),
    ] {
        assert_eq!(entry(session.state(), ALPHA).fate, expected);
        assert_eq!(entry(session.state(), BETA).fate, InvestigatorFate::Alive);
        assert_event_sequence!(
            session.events(),
            Event::TraumaSuffered { investigator: A, .. },
            Event::InvestigatorFateSet { investigator: A, fate } if *fate == expected,
        );
    }
}

/// Each option shows the total it would bring Alpha to, of the 8 health or 8
/// sanity they print. Either choice can be the one that takes them from the
/// campaign.
#[test]
fn a_chosen_trauma_shows_its_total_and_can_kill_or_drive_insane() {
    for (prior, option, labels, expected) in [
        (
            (7, 3),
            0,
            ["1 physical trauma (8 of 8)", "1 mental trauma (4 of 8)"],
            InvestigatorFate::Killed,
        ),
        (
            (2, 7),
            1,
            ["1 physical trauma (3 of 8)", "1 mental trauma (8 of 8)"],
            InvestigatorFate::Insane,
        ),
    ] {
        let asked =
            session_with_prior_trauma(prior.0, prior.1).activate(A, ALPHA, LETHAL_BOTH_WAYS);
        assert_eq!(asked.offered_labels(), labels);
        assert_eq!(entry(asked.state(), ALPHA).fate, InvestigatorFate::Alive);

        let chosen = asked.pick_nth(option);
        assert_eq!(entry(chosen.state(), ALPHA).fate, expected);
        assert_event_sequence!(
            chosen.events(),
            Event::TraumaSuffered { investigator: A, .. },
            Event::InvestigatorFateSet { investigator: A, fate } if *fate == expected,
        );
    }
}

#[test]
fn trauma_one_short_of_the_printed_health_or_sanity_does_neither() {
    let by_damage = session_with_prior_trauma(6, 0).take_damage(A, 8);
    let by_horror = session_with_prior_trauma(0, 6).take_horror(A, 8);
    for (session, expected) in [(by_damage, (7, 0)), (by_horror, (0, 7))] {
        assert_eq!(traumas(session.state(), ALPHA), expected);
        assert_eq!(entry(session.state(), ALPHA).fate, InvestigatorFate::Alive);
        assert_no_event!(session.events(), Event::InvestigatorFateSet { .. });
    }
}

/// One ability gives Alpha 1 physical trauma, which kills them, and then 2
/// mental, which would have driven them insane. The fate is the campaign's, so
/// they play on in this scenario.
#[test]
fn a_killed_investigator_stays_killed_and_stays_in_the_scenario() {
    let session = session_with_prior_trauma(7, 7).activate(A, ALPHA, TRAUMA);

    assert_eq!(traumas(session.state(), ALPHA), (8, 9));
    assert_eq!(entry(session.state(), ALPHA).fate, InvestigatorFate::Killed);
    assert_event_count!(session.events(), 1, Event::InvestigatorFateSet { .. });
    assert_eq!(session.state().investigators[&A].status, Status::Active);
    session.assert_at_turn_menu(A);
}

#[test]
fn a_recorded_note_reads_as_recorded_until_it_is_crossed_out() {
    let unrecorded = session().activate(A, ALPHA, READ);
    assert_eq!(unrecorded.state().agenda_doom(), 0);

    let recorded = unrecorded.activate(A, ALPHA, RECORD);
    assert_event!(recorded.events(), Event::CampaignNoteRecorded { note } if *note == NOTE);
    let log = recorded.state().campaign_record().log();
    assert!(log.is_recorded(&NOTE));
    assert!(!log.is_recorded(&OTHER_NOTE));
    let read = recorded.activate(A, ALPHA, READ);
    assert_eq!(read.state().agenda_doom(), 1);

    let crossed_out = read.activate(A, ALPHA, CROSS_OUT);
    assert_event!(crossed_out.events(), Event::CampaignNoteCrossedOut { note } if *note == NOTE);
    let reread = crossed_out.activate(A, ALPHA, READ);
    assert_eq!(
        reread.state().agenda_doom(),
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
