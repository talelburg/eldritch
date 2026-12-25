//! The effects that wait until a skill test is over
//! ([`Effect::AfterThisTest`]): queueing one on the test in flight, and
//! resolving them once the test has been torn down.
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
use crate::state::{DelayedEffect, DelayedEffectsFrame, EffectOrigin, GameState, Status};

/// [`Effect::AfterThisTest`]: queue `effect` on the skill test in flight, to
/// resolve once it is over. Nothing else happens now.
///
/// It keeps `ctx`, except the position of the committed card it is printed on:
/// the committed cards are gone by the time it resolves.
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
    test.delayed.push(DelayedEffect {
        effect: effect.clone(),
        ctx: EvalContext {
            committed_card: None,
            ..ctx
        },
    });
    EngineOutcome::Done
}

/// The `drive` loop's step for a [`DelayedEffectsFrame`] on top: drop the
/// effects of anyone no longer in the game, then ask the lead which resolves
/// next, or start the only one unasked. With none left the frame is spent.
///
/// Reached first as the test ends, and again after each effect has resolved in
/// full, with everything it caused.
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
    match frame.waiting.len() {
        0 => Step::Done(EngineOutcome::Done),
        1 => start(cx, frame, 0),
        _ => Step::Suspend(frame),
    }
}

/// What a [`DelayedEffectsFrame`] asks: which waiting effect resolves next, one
/// option each, in the order they were queued. One of the
/// [prompt table](crate::engine::dispatch::prompt::request)'s helpers.
///
/// An effect whose source is on the board is anchored to it. Any other (a
/// scenario token's, a committed card's) is a labelled button. Two un-anchored
/// effects with one label, such as two committed copies of a card, could not be
/// told apart on replay (ADR 0022). No card in the corpus produces that.
pub(in crate::engine::dispatch) fn request(
    state: &GameState,
    cards: &CardRegistry,
    frame: &DelayedEffectsFrame,
) -> InputRequest {
    let options = (0..)
        .zip(&frame.waiting)
        .map(|(id, delayed)| {
            let (label, target) = option(state, cards, &delayed.ctx);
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
        (None, None) => "Effect waiting on the test".to_owned(),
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
    let index = *picked as usize;
    if index >= frame.waiting.len() {
        let reason = format!(
            "ResolveInput: waiting effect option {picked} out of range (0..{})",
            frame.waiting.len()
        );
        return Step::Reject(frame, reason.into());
    }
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
