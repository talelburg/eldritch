//! The effects that wait during a skill test: those that resolve once the test
//! is over ([`Effect::AfterThisTest`]), and the skill tests that would have
//! started inside it. This module queues them, and resolves them once the test,
//! or the action it was part of, is over.
//!
//! `glossary/Delayed_Effects.md`: *"Each delayed effect initiates automatically
//! and immediately (as a forced ability) if its future timing point or future
//! condition occurs."*

use card_dsl::dsl::Effect;

use crate::action::InputResponse;
use crate::card_registry::CardRegistry;
use crate::engine::dispatch::choice;
use crate::engine::dispatch::skill_test::results;
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::evaluator::{self, EvalContext};
use crate::engine::outcome::{ChoiceOption, EngineOutcome, InputRequest, OptionId, OptionTarget};
use crate::engine::Cx;
use crate::event::{Event, SkillTestWait};
use crate::state::{
    DelayedEffect, DelayedEffectsFrame, EffectOrigin, GameState, InvestigatorTurnFrame, Status,
};

/// [`Effect::AfterThisTest`]: queue `effect` on the skill test in flight, to
/// resolve once it is over. Nothing else happens now.
///
/// It keeps `ctx`, but for its [committed card](delayed).
///
/// Rejected with no test in flight.
pub(in crate::engine) fn delay_until_after_this_test(
    cx: &mut Cx,
    effect: &Effect,
    ctx: EvalContext,
) -> EngineOutcome {
    let Some(test) = cx.state.current_skill_test_mut() else {
        return EngineOutcome::Rejected {
            reason: "AfterThisTest resolved with no skill test in flight: there is no test to \
                     wait for."
                .into(),
        };
    };
    test.delayed.push(delayed(effect, ctx));
    EngineOutcome::Done
}

/// Have `test`, an [`Effect::SkillTest`] resolving while another test is in
/// flight, wait for that one instead of starting.
///
/// `glossary/Nested_Skill_Tests.md`: *"If during the resolution of a skill test
/// another skill test would initiate, instead the second skill test does not
/// initiate until the first skill test has finished resolving. If the first
/// skill test was part of an action, the second skill test does not initiate
/// until that action has finished resolving."* So it waits on the turn while an
/// action is in progress, and on the test in flight otherwise.
///
/// It keeps `ctx` as [`delay_until_after_this_test`] does.
///
/// # Panics
///
/// If no skill test is in flight.
pub(in crate::engine) fn wait_to_start(
    cx: &mut Cx,
    test: &Effect,
    ctx: EvalContext,
) -> EngineOutcome {
    let investigator = ctx.controller;
    let code = ctx.origin_card().cloned();
    let waiting = delayed(test, ctx);
    let turn = cx
        .state
        .continuations
        .topmost_of_mut::<InvestigatorTurnFrame>()
        .filter(|turn| turn.action_in_progress());
    let until = if let Some(turn) = turn {
        turn.waiting_tests.push(waiting);
        SkillTestWait::Action
    } else {
        cx.state
            .current_skill_test_mut()
            .expect("wait_to_start: a skill test is in flight")
            .delayed
            .push(waiting);
        SkillTestWait::Test
    };
    cx.events.push(Event::SkillTestWaiting {
        investigator,
        code,
        until,
    });
    EngineOutcome::Done
}

/// `effect` as it waits, with the `ctx` it was created in, except the position
/// of the committed card it is printed on: the committed cards are gone by the
/// time it resolves.
fn delayed(effect: &Effect, ctx: EvalContext) -> DelayedEffect {
    DelayedEffect {
        effect: effect.clone(),
        ctx: EvalContext {
            committed_card: None,
            ..ctx
        },
    }
}

/// The `drive` loop's step for a [`DelayedEffectsFrame`] on top: drop the
/// effects of anyone no longer in the game, then ask the lead which resolves
/// next, or start one unasked when there is nothing to pick between. With none
/// left the frame is spent.
///
/// Reached first as the test, or the action it was part of, ends, and again
/// after each effect has resolved in full, with everything it caused.
pub(in crate::engine::dispatch) fn drive(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, drive_owned)
}

/// [`drive`] on the frame it was handed (ADR 0025).
fn drive_owned(cx: &mut Cx, mut frame: DelayedEffectsFrame) -> Step<DelayedEffectsFrame> {
    frame.waiting.retain(|delayed| {
        cx.state
            .investigators
            .get(&delayed.ctx.controller)
            .is_some_and(|inv| inv.status == Status::Active)
    });
    if frame.waiting.is_empty() {
        Step::Done(EngineOutcome::Done)
    } else if frame.asks_the_order() {
        Step::Suspend(frame)
    } else {
        start(cx, frame, 0)
    }
}

/// What a [`DelayedEffectsFrame`] asks: which waiting effect resolves next, one
/// option for each it [offers](DelayedEffectsFrame::offers), in the order they
/// were queued. One of the
/// [prompt table](crate::engine::dispatch::prompt::request)'s helpers.
///
/// An effect whose source is on the board is anchored to it. Any other (a
/// scenario token's, a committed card's) is a labelled button. Two different
/// effects with one label and anchor could not be told apart on replay (ADR
/// 0022). No card in the corpus produces that.
pub(in crate::engine::dispatch) fn request(
    state: &GameState,
    cards: &CardRegistry,
    frame: &DelayedEffectsFrame,
) -> InputRequest {
    let options = (0..)
        .zip(frame.offers())
        .map(|(id, index)| {
            let (label, target) = option(state, cards, &frame.waiting[index].ctx);
            ChoiceOption::new(OptionId(id), label).maybe_at(target)
        })
        .collect();
    InputRequest::pick_single("Choose which effect resolves next.", options)
}

/// The label and anchor of the option offering the effect queued with `ctx`.
fn option(
    state: &GameState,
    cards: &CardRegistry,
    ctx: &EvalContext,
) -> (String, Option<OptionTarget>) {
    let target = ctx
        .ability_source
        .and_then(|source| OptionTarget::for_live_source(source, state));
    let label = match (&target, &ctx.origin) {
        (Some(target), _) => choice::anchor_label(state, cards, target),
        (None, Some(EffectOrigin::Card { code, .. })) => choice::card_name(cards, code),
        (None, Some(EffectOrigin::ChaosToken(token))) => {
            format!("{} token", results::token_symbol_name(*token))
        }
        (None, None) => "Waiting effect".to_owned(),
    };
    (label, target)
}

/// Resume a [`DelayedEffectsFrame`] with the lead's pick, a
/// `PickSingle(OptionId)` naming one of the waiting effects, and start it. A
/// pick out of range, or a response of another kind, rejects with nothing
/// changed.
pub(in crate::engine::dispatch) fn resume(cx: &mut Cx, response: &InputResponse) -> EngineOutcome {
    step_owned(cx, |cx, frame| resume_owned(cx, frame, response))
}

/// [`resume`] on the frame it was handed (ADR 0025).
fn resume_owned(
    cx: &mut Cx,
    frame: DelayedEffectsFrame,
    response: &InputResponse,
) -> Step<DelayedEffectsFrame> {
    let InputResponse::PickSingle(OptionId(picked)) = response else {
        let reason = format!(
            "ResolveInput: the order of effects after a test expects PickSingle, got {response:?}"
        );
        return Step::Reject(frame, reason.into());
    };
    let offers = frame.offers();
    let Some(&index) = offers.get(*picked as usize) else {
        let reason = format!(
            "ResolveInput: waiting effect option {picked} out of range (0..{})",
            offers.len()
        );
        return Step::Reject(frame, reason.into());
    };
    start(cx, frame, index)
}

/// Start the waiting effect at `index`. The frame stays beneath it even with
/// nothing else waiting: it bounds what the effect causes (ADR 0021), which
/// would otherwise wait for an effect enclosing the test.
fn start(cx: &mut Cx, mut frame: DelayedEffectsFrame, index: usize) -> Step<DelayedEffectsFrame> {
    let DelayedEffect { effect, ctx } = frame.waiting.remove(index);
    evaluator::push_effect(cx, &effect, ctx);
    Step::Keep(frame)
}
