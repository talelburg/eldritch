//! Running a scenario's setup once the mulligans are done, and the board
//! changes only a setup makes.

use card_dsl::card_data::{CardCode, CardKind, CardMetadata};

use crate::action::InputResponse;
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::dispatch::{engagement, phases, placement, set_aside};
use crate::engine::outcome::{EngineOutcome, InputRequest};
use crate::engine::setup_cx::SetupCx;
use crate::engine::{evaluator, Cx};
use crate::state::{Act, Agenda, LocationId, ScenarioSetupFrame, ScenarioSetupStep, TailSource};

/// What the [`ScenarioSetup`](crate::state::Continuation::ScenarioSetup) frame
/// asks the lead before it runs setup. One of the
/// [prompt table](super::prompt::request)'s helpers.
pub(super) fn start_request() -> InputRequest {
    InputRequest::confirm("Set up the scenario.")
}

/// Resume the [`ScenarioSetup`](crate::state::Continuation::ScenarioSetup)
/// frame awaiting the lead: a `Confirm` has the `drive` loop run setup next.
pub(super) fn resume(cx: &mut Cx, response: &InputResponse) -> EngineOutcome {
    if !matches!(response, InputResponse::Confirm) {
        return EngineOutcome::Rejected {
            reason: format!(
                "ResolveInput: starting the scenario's setup expects InputResponse::Confirm, \
                 got {response:?}",
            )
            .into(),
        };
    }
    cx.state.continuations.top_mut::<ScenarioSetupFrame>().step = ScenarioSetupStep::Run;
    EngineOutcome::Done
}

/// Step the [`ScenarioSetup`](crate::state::Continuation::ScenarioSetup) frame
/// on top.
pub(super) fn drive(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, drive_owned)
}

/// [`drive`] on the frame it was handed (ADR 0025).
///
/// Running setup keeps the frame beneath everything setup pushed, so round 1
/// begins when all of that has resolved.
fn drive_owned(cx: &mut Cx, mut frame: ScenarioSetupFrame) -> Step<ScenarioSetupFrame> {
    match frame.step {
        ScenarioSetupStep::AwaitConfirm => Step::Suspend(frame),
        ScenarioSetupStep::Run => match run_setup(cx) {
            EngineOutcome::Done => {
                frame.step = ScenarioSetupStep::BeginRoundOne;
                Step::Keep(frame)
            }
            // Setup may have changed the board before it was rejected, so the
            // apply's rollback restores the frame with the rest.
            refused => Step::Done(refused),
        },
        ScenarioSetupStep::BeginRoundOne => Step::Done(phases::investigation_phase(cx)),
    }
}

/// Run the scenario module's setup as one effect: an
/// [`EffectBase`](crate::state::Continuation::EffectBase) marker beneath
/// whatever it pushes holds the *"after…"* abilities it raises until all of it
/// has resolved (ADR 0021). The exits it called after one that left work
/// pending are parked beneath that work as its tail (ADR 0020).
///
/// `Done` once setup has been called, whatever it left to resolve. `Rejected`
/// when the scenario has no module, when setup is rejected, or when it read the
/// game after an exit left work pending.
fn run_setup(cx: &mut Cx) -> EngineOutcome {
    let Some(module) = cx.scenario else {
        return EngineOutcome::Rejected {
            reason: format!(
                "no scenario module is registered for {:?}, whose setup is due",
                cx.state.scenario_id
            )
            .into(),
        };
    };
    evaluator::push_effect_base(cx);
    let mut setup_cx = SetupCx::for_setup(Cx {
        state: &mut *cx.state,
        events: &mut *cx.events,
        cards: cx.cards,
        scenario: cx.scenario,
    });
    let outcome = (module.setup)(&mut setup_cx);
    if setup_cx.read_after_deferral() {
        return EngineOutcome::Rejected {
            reason: "The scenario's setup read the game after one of its exits left work \
                     pending; the board it read is not yet the board that work will leave"
                .into(),
        };
    }
    setup_cx.park_tail_of(TailSource::Setup);
    match outcome {
        // No exit suspends and a setup has nothing to suspend on, so this is a
        // request the setup made up, which no frame would answer.
        EngineOutcome::AwaitingInput { .. } => EngineOutcome::Rejected {
            reason: "The scenario's setup asked for input; only an exit can pause it".into(),
        },
        done_or_rejected => done_or_rejected,
    }
}

/// Why a card a setup names can be relied on, which every panic about one ends
/// with. The test is the scenarios crate's.
const PROVED_BY: &str = "a test that runs the scenario's setup proves its cards, as \
                         the_board_is_set_up_after_the_mulligans_at_every_player_count \
                         does for The Gathering";

/// The metadata of `code`, which `caller` sets up.
///
/// # Panics
///
/// Panics, naming `caller`, if the card registry doesn't know it.
fn set_up_card(cx: &Cx, code: &CardCode, caller: &str) -> &'static CardMetadata {
    cx.cards
        .metadata_for(code)
        .unwrap_or_else(|| panic!("{caller}: the card registry knows no {code}; {PROVED_BY}"))
}

/// Put the location `code` into play: the engine half of
/// [`SetupCx::put_location_into_play`].
///
/// # Panics
///
/// Panics if `code` is no location's the card registry knows.
pub(crate) fn put_location_into_play(cx: &mut Cx, code: &CardCode) -> LocationId {
    let metadata = set_up_card(cx, code, "put_location_into_play");
    assert!(
        matches!(metadata.kind, CardKind::Location { .. }),
        "put_location_into_play: {code} is not a location; {PROVED_BY}",
    );
    set_aside::enter_location(cx, metadata)
}

/// Set `code` aside: the engine half of [`SetupCx::set_aside`].
///
/// # Panics
///
/// Panics if the card registry doesn't know it.
pub(crate) fn set_card_aside(cx: &mut Cx, code: &CardCode) {
    let metadata = set_up_card(cx, code, "set_aside");
    cx.state.add_set_aside_card(metadata);
}

/// Start every investigator at `location`, then engage each ready enemy
/// standing with one: the engine half of [`SetupCx::start_investigators_at`].
pub(crate) fn start_investigators_and_engage(cx: &mut Cx, location: LocationId) {
    placement::start_investigators_at(cx, location);
    engagement::engage_ready_enemies(cx);
}

/// Add `codes` to the bottom of the encounter deck, in order: the engine half
/// of [`SetupCx::add_to_encounter_deck`].
///
/// # Panics
///
/// Panics if the card registry doesn't know one of them.
pub(crate) fn add_to_encounter_deck(cx: &mut Cx, codes: Vec<CardCode>) {
    for code in &codes {
        set_up_card(cx, code, "add_to_encounter_deck");
    }
    cx.state.encounter_deck.extend(codes);
}

/// Set the agenda deck: the engine half of [`SetupCx::set_agenda_deck`].
///
/// # Panics
///
/// Panics if one of `codes` is no agenda's the card registry knows.
pub(crate) fn set_agenda_deck(cx: &mut Cx, codes: &[CardCode]) {
    let agenda = |code| {
        Agenda::from_metadata(set_up_card(cx, code, "set_agenda_deck"))
            .unwrap_or_else(|| panic!("set_agenda_deck: {code} is not an agenda; {PROVED_BY}"))
    };
    let deck = codes.iter().map(agenda).collect();
    cx.state.agenda_deck = deck;
}

/// Set the act deck: the engine half of [`SetupCx::set_act_deck`].
///
/// # Panics
///
/// Panics if one of `codes` is no act's the card registry knows.
pub(crate) fn set_act_deck(cx: &mut Cx, codes: &[CardCode]) {
    let act = |code| {
        Act::from_metadata(set_up_card(cx, code, "set_act_deck"))
            .unwrap_or_else(|| panic!("set_act_deck: {code} is not an act; {PROVED_BY}"))
    };
    let deck = codes.iter().map(act).collect();
    cx.state.act_deck = deck;
}
