use card_dsl::card_data::CardMetadata;
use card_dsl::dsl::{self, Ability, Choose, SkillTestKind};

use super::*;
use crate::action::InputResponse;
use crate::engine::dispatch::coordinator;
use crate::state::{
    CardInPlay, GameStateBuilder, InFlightSkillTest, RecordedModifierKind, SkillKind, SkillTestId,
    Status,
};
use crate::test_support::{
    agenda, enemy, location, objective_act, seat, BoardLookup as _, TEST_REGISTRIES,
};
use crate::{assert_event, assert_no_event, test_support};

mod act_progress;
mod action_restrictions;
mod can_change_state;
mod choose_one;
mod chosen_targets;
mod conditions_and_quantities;
mod control_flow;
mod deal_and_heal;
mod discard_self;
mod discover_clue;
mod effect_base;
mod eval_context;
mod for_each;
mod gain_resources;
mod leaf_effects;
mod modify;
mod place_doom;
mod search_deck;

fn ctx(id: u32) -> EvalContext {
    EvalContext::for_controller(InvestigatorId(id))
}

/// The location the investigator stands at.
const HERE: LocationId = LocationId(10);

/// A state with investigator 1 standing on [`HERE`], which holds `clues`.
fn state_with_clues_at_location(clues: u8) -> GameState {
    let loc = location(HERE).clues(clues);
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(loc)
        .with_seat(seat(1).at(HERE))
        .build()
}

/// Bounded effect driver, test-only. Steps the top contiguous run until it
/// shrinks to `base` (run complete → `Done`) or a leaf suspends for a pick
/// (`AwaitingInput`), WITHOUT touching fixture frames beneath `base` (an
/// in-flight `SkillTest` carrying `tested_location`, say). The production
/// path does not need this — the global `drive` loop drives the parked run
/// and then *does* advance the enclosing frame — but a unit test parks
/// fixtures it does not want driven, so it drives bounded instead.
///
/// The run includes the timing coordinator, because a leaf can emit a
/// triggering condition whose *own resolution* the coordinator performs —
/// `Effect::DiscoverClue` only caps the count and emits, and the
/// clues move at the coordinator's resolve step. Stopping at the `EmitEvent`
/// frame would leave the effect half-resolved in a way `apply` never does.
fn drive_effect_run_to(cx: &mut Cx, base: usize) -> EngineOutcome {
    loop {
        if cx.state.continuations.len() <= base {
            return EngineOutcome::Done;
        }
        let outcome = match cx.state.continuations.top() {
            Some(Continuation::Effect(_)) => step_effect_frame(cx),
            Some(Continuation::EmitEvent(_)) => coordinator::dispatch_emit_event(cx),
            Some(Continuation::TimingPoint(_)) => coordinator::dispatch_timing_point(cx),
            // `Effect::Deal` parks one of these and returns in tail position:
            // the two steps of dealing the damage are the frame's,
            // not the effect walk's. The real `drive` loop dispatches it, so
            // this bounded stand-in must too, or `Deal` in a unit test
            // assigns damage that is never placed.
            Some(Continuation::DealDamage(_)) => combat::drive_deal_damage(cx),
            // The marker at the bottom of the effect `run` pushed: once
            // exposed, the effect is over and the real loop closes it,
            // releasing the coordinators parked on it onto this run.
            Some(Continuation::EffectBase(_)) => close_effect_base(cx),
            _ => return EngineOutcome::Done,
        };
        match outcome {
            EngineOutcome::Done => {}
            other => return other,
        }
    }
}

/// Push an effect's root frame and drive **only that run** to completion or
/// a controller-pick suspension. `Done` stays `Done`; a 2+ controller pick
/// stays `AwaitingInput`.
fn run(cx: &mut Cx, effect: &Effect, ctx: EvalContext) -> EngineOutcome {
    let base = cx.state.continuations.len();
    push_effect(cx, effect, ctx);
    drive_effect_run_to(cx, base)
}

/// Resume a suspended-in-place effect choice with `PickSingle(i)` — the same
/// path `apply(ResolveInput)` routes to. Records the pick on the top `Leaf`
/// via `resume_effect_choice` (which cedes to the global loop), then drives
/// the resumed top effect run **bounded** — in a unit test there is no
/// `apply()`→`drive()` afterward to step it.
fn resume_pick(state: &mut GameState, events: &mut Vec<Event>, i: u32) -> EngineOutcome {
    resume_pick_with_cx(&mut Cx::for_test(state, events), i)
}

/// [`resume_pick`] against the registry `cx` names, for a test running probe
/// cards of its own.
fn resume_pick_with_cx(cx: &mut Cx, i: u32) -> EngineOutcome {
    let recorded = choice::resume_effect_choice(cx, &InputResponse::PickSingle(OptionId(i)));
    // A reject (bad pick / top not a Leaf) propagates as-is; otherwise the
    // pick is recorded and the resumed run is driven bounded (base = depth
    // just below the top contiguous Effect run and its base marker, so
    // fixtures stay untouched).
    if !matches!(recorded, EngineOutcome::Done) {
        return recorded;
    }
    let base = cx
        .state
        .continuations
        .iter()
        .rposition(|c| !matches!(c, Continuation::Effect(_) | Continuation::EffectBase(_)))
        .map_or(0, |idx| idx + 1);
    drive_effect_run_to(cx, base)
}

/// Number of options offered by a suspending `AwaitingInput`.
fn offered_count(outcome: &EngineOutcome) -> usize {
    match outcome {
        EngineOutcome::AwaitingInput { request, .. } => request.options.len(),
        other => panic!("expected AwaitingInput, got {other:?}"),
    }
}

/// Assert the top frame is an effect node suspended in place for a pick.
#[track_caller]
fn assert_suspended_leaf(state: &GameState) {
    assert!(
        matches!(
            state.continuations.top(),
            Some(Continuation::Effect(EffectFrame::Leaf { .. })),
        ),
        "expected a suspended effect Leaf frame on top, got {:?}",
        state.continuations.top(),
    );
}

/// Investigator 1 with `codes` in play, in order.
fn state_with_cards_in_play(codes: &[&str]) -> (GameState, InvestigatorId) {
    let id = InvestigatorId(1);
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(id.0).in_play(codes.iter().copied()))
        .build();
    (state, id)
}

/// The investigator the session-driven tests resolve effects as.
const INV: InvestigatorId = InvestigatorId(1);

/// [`INV`], seated as `seat` says, at their turn menu: the rest a
/// session-driven test resolves an effect from.
fn at_turn_menu(seat: test_support::Seat) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat)
        .open_turn(INV)
}
