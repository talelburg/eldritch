//! ST.7 results: collecting, ordering and applying the results of a
//! skill test, with the contributions that feed them.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{
    Ability, Effect, ResultContribution, ResultController, TestOutcome, TokenOutcome, Trigger,
};

use crate::action::InputResponse;
use crate::card_registry::CardRegistry;
use crate::engine::dispatch::skill_test::delayed_effects;
use crate::engine::dispatch::skill_test::reveal::{chaos_symbol_effect, initiating_card_context};
use crate::engine::dispatch::skill_test::verdict::resolved;
use crate::engine::dispatch::{choice, prompt};
use crate::engine::evaluator::{self, EvalContext};
use crate::engine::outcome::{ChoiceOption, EngineOutcome, InputRequest, OptionId, OptionTarget};
use crate::engine::Cx;
use crate::state::{
    ChaosToken, CommittedCard, CommittedIndex, Continuation, GameState, InFlightSkillTest,
    InvestigatorId, PendingResults, SkillTestStep, St7Result,
};

/// RR ST.7 — the [`CollectResults`](SkillTestStep::CollectResults) step. Settle
/// which **ST.7 results** (`GLOSSARY.md`) are pending, once, now that the
/// follow-up has resolved, and set the cursor to
/// [`ApplyResults`](SkillTestStep::ApplyResults) with them:
///
/// - the card result, when the test carries an effect for its outcome
///   (`on_success` on a pass, `on_fail` on a failure);
/// - the token result, when the revealed token's outcome
///   ([`chaos_symbol_effect`]) has a part for the test's outcome. No token was
///   revealed when a determination skipped the draw, so there is none;
/// - one addition per committed card's [result
///   addition](ResultContribution::Adds) whose outcome matches.
///
/// A result whose whole effect is an [`Effect::AfterThisTest`] is not one of
/// them: it isn't applied during the test, so there is nothing for the performer
/// to order. Its effect is queued here instead. A result with other parts too is
/// pending as any other, and queues that part when it reaches it.
///
/// The set is not recomputed: nothing during ST.7 changes what decides
/// membership. Each entry's effect is looked up again when it is applied.
pub(super) fn collect_results_step(
    cx: &mut Cx,
    investigator: InvestigatorId,
    committed: &[CommittedCard],
) {
    let succeeded = resolved(cx).succeeded;
    let (card, revealed) = {
        let t = cx
            .state
            .current_skill_test()
            .expect("collect_results_step: the SkillTest frame must persist");
        let card = if succeeded {
            t.on_success.is_some()
        } else {
            t.on_fail.is_some()
        };
        (card, t.revealed())
    };
    let token = revealed.is_some_and(|revealed| {
        chaos_symbol_effect(cx, revealed.token, revealed.counts_as, investigator)
            .0
            .is_some_and(|outcome| token_result_part(&outcome, succeeded).is_some())
    });
    let additions =
        collect_result_contributions(cx.cards, committed, succeeded, ResultContribution::Adds)
            .len();
    let mut pending = PendingResults::new(card, token, additions);
    for result in pending.iter() {
        if let Some((Effect::AfterThisTest(body), ctx)) =
            result_effect(cx, investigator, committed, result)
        {
            let queued = delayed_effects::delay_until_after_this_test(cx, &body, ctx);
            debug_assert_eq!(
                queued,
                EngineOutcome::Done,
                "collect_results_step: the test in flight takes what waits on it"
            );
            pending = pending.without(result);
        }
    }
    cx.state
        .current_skill_test_mut()
        .expect("the SkillTest frame must persist across driver steps")
        .continuation = SkillTestStep::ApplyResults { pending };
}

/// RR ST.7 — the [`ApplyResults`](SkillTestStep::ApplyResults) step. Take the
/// next pending ST.7 result, pre-advance the cursor to `ApplyResults` with the
/// rest **before** pushing its effect, so a result that suspends (a sanity soak
/// on an `Effect::Deal`) resumes at the next entry, and apply it
/// ([`apply_result`]). The push (if any) makes an Effect frame the new top, and
/// the `advance` loop yields to drive it. With nothing pending, advance to
/// [`PostRetaliate`](SkillTestStep::PostRetaliate).
///
/// RR ST.7: *"If there are multiple results to be applied during this step,
/// the investigator performing the test applies those results in the order of
/// his or her choice."* So while two or more results are pending, this step
/// applies none: it parks the cursor at
/// [`AwaitingResultOrder`](SkillTestStep::AwaitingResultOrder) and suspends on
/// the "which next" prompt ([`result_order_request`]), which
/// [`resume_result_order`] answers. With one pending, it applies without
/// asking.
pub(super) fn apply_results_step(
    cx: &mut Cx,
    investigator: InvestigatorId,
    committed: &[CommittedCard],
    pending: PendingResults,
) -> Option<EngineOutcome> {
    if pending.iter().nth(1).is_some() {
        cx.state
            .current_skill_test_mut()
            .expect("the SkillTest frame must persist across driver steps")
            .continuation = SkillTestStep::AwaitingResultOrder { pending };
        return Some(prompt::suspend(cx.state, cx.cards));
    }
    let next = pending.iter().next();
    cx.state
        .current_skill_test_mut()
        .expect("the SkillTest frame must persist across driver steps")
        .continuation = match next {
        Some(result) => SkillTestStep::ApplyResults {
            pending: pending.without(result),
        },
        None => SkillTestStep::PostRetaliate,
    };
    if let Some(result) = next {
        apply_result(cx, investigator, committed, result);
    }
    None
}

/// What a skill test at its result-order pick asks (the
/// [`AwaitingResultOrder`](SkillTestStep::AwaitingResultOrder) step): which
/// pending ST.7 result applies next, one option per
/// [pending](PendingResults::iter) result, in that order. One of the
/// [prompt table](crate::engine::dispatch::prompt::request)'s helpers; the performer answers it.
///
/// A `PickSingle` [`Selection`](crate::engine::PromptNature::Selection), not
/// skippable, like the multiple-attacks order pick. Each option anchors to the
/// board entity its result comes from, when there is one:
///
/// - the card result, to the source of the test when it is still on the board
///   (Frozen in Fear 01164 in a threat area). A Revelation in limbo (Rotting
///   Remains 01163) has none, so the option is label-only, named after the
///   encounter card resolving beneath the test;
/// - the elder sign's token result, to the performer's investigator card,
///   which prints it. A scenario token's (the Cultist's horror) is label-only:
///   the scenario reference card is not on the board;
/// - a committed card's result addition, to that card's position in the
///   committed list ([`OptionTarget::CommittedCard`]): a committed card has no
///   instance id during the test, and the position keeps two copies apart.
///
/// # Panics
///
/// If no skill test is in flight at that step.
pub(in crate::engine::dispatch) fn result_order_request(
    state: &GameState,
    cards: &CardRegistry,
) -> InputRequest {
    let test = state
        .current_skill_test()
        .expect("result_order_request: in-flight test must exist");
    let SkillTestStep::AwaitingResultOrder { pending } = test.continuation else {
        unreachable!("result_order_request: the prompt table asks only at AwaitingResultOrder")
    };
    let options = pending
        .iter()
        .zip(0u32..)
        .map(|(result, i)| {
            let (label, target) = result_option(state, cards, test, result);
            ChoiceOption::new(OptionId(i), label).maybe_at(target)
        })
        .collect();
    InputRequest::pick_single(
        "Choose which result of the skill test to apply next.",
        options,
    )
}

/// The label and anchor of the option offering `result` in the
/// [`result_order_request`] (see there for the anchors).
fn result_option(
    state: &GameState,
    cards: &CardRegistry,
    test: &InFlightSkillTest,
    result: St7Result,
) -> (String, Option<OptionTarget>) {
    match result {
        St7Result::Card => {
            let target = test
                .source
                .and_then(|source| OptionTarget::for_live_source(source, state));
            let name = match &target {
                Some(target) => Some(choice::anchor_label(state, cards, target)),
                None => card_whose_revelation_is_testing(state)
                    .map(|code| choice::card_name(cards, code)),
            };
            let label = name.map_or_else(
                || "Result of the test".to_owned(),
                |name| format!("Result of {name}"),
            );
            (label, target)
        }
        St7Result::Token => {
            let token = test.revealed().map(|revealed| revealed.counts_as);
            let target = match token {
                Some(ChaosToken::ElderSign) => state
                    .investigators
                    .get(&test.investigator)
                    .map(|inv| OptionTarget::CardInstance(inv.investigator_card.instance_id)),
                _ => None,
            };
            let label = format!(
                "Result of the {} token",
                token.map_or("chaos", token_symbol_name)
            );
            (label, target)
        }
        St7Result::Addition { index } => {
            // Map the addition to the committed card that prints it.
            let card = test.resolved().and_then(|resolved| {
                collect_result_contributions(
                    cards,
                    &test.committed,
                    resolved.succeeded,
                    ResultContribution::Adds,
                )
                .get(index.to_usize())
                .map(|&(card, _, _)| card)
            });
            let target = card.map(|index| OptionTarget::CommittedCard { index });
            let label = target.as_ref().map_or_else(
                || "Result of a committed card".to_owned(),
                |target| format!("Result of {}", choice::anchor_label(state, cards, target)),
            );
            (label, target)
        }
    }
}

/// The encounter card whose Revelation started the in-flight test: the card
/// on the [`EncounterCard`](Continuation::EncounterCard) frame beneath the
/// test, past the frames its Revelation resolves in (the draw's timing event,
/// and the effect walk that pushed the test). `None` when another kind of frame
/// comes first, such as a card being played, so a test some other card started
/// is never named after a Revelation still resolving further down. `None` too
/// once the card has left limbo: what runs above the frame then is the spawned
/// enemy's own ability, not a Revelation.
fn card_whose_revelation_is_testing(state: &GameState) -> Option<&CardCode> {
    state
        .continuations
        .iter()
        .rev()
        .skip_while(|frame| !matches!(frame, Continuation::SkillTest(_)))
        .skip(1)
        .find(|frame| {
            !matches!(
                frame,
                Continuation::Effect(_) | Continuation::EffectBase(_) | Continuation::EmitEvent(_)
            )
        })
        .and_then(|frame| match frame {
            Continuation::EncounterCard(frame) => frame.in_limbo(),
            _ => None,
        })
}

/// A chaos symbol's name as a card prints it, for a prompt label.
pub(super) fn token_symbol_name(token: ChaosToken) -> &'static str {
    match token {
        ChaosToken::Skull => "Skull",
        ChaosToken::Cultist => "Cultist",
        ChaosToken::Tablet => "Tablet",
        ChaosToken::ElderThing => "Elder Thing",
        ChaosToken::ElderSign => "Elder Sign",
        ChaosToken::AutoFail => "Auto-fail",
        ChaosToken::Numeric(_) => "chaos",
    }
}

/// Resume the result-order pick: the performer named the pending ST.7 result
/// to apply next. Validate-first: the cursor must be at
/// [`AwaitingResultOrder`](SkillTestStep::AwaitingResultOrder) and the answer a
/// `PickSingle` naming one of the options [`result_order_request`] offered;
/// anything else is rejected with the prompt left up for a retry. A valid pick
/// pre-advances the cursor to [`ApplyResults`](SkillTestStep::ApplyResults)
/// without the picked result, **before** pushing its effect (as
/// [`apply_results_step`] does), and returns `Done`: the drive loop resolves
/// the effect and re-enters [`advance`](crate::engine::dispatch::skill_test::advance),
/// which asks again while two or more results remain.
pub(in crate::engine::dispatch) fn resume_result_order(
    cx: &mut Cx,
    response: &InputResponse,
) -> EngineOutcome {
    let Some(t) = cx.state.current_skill_test() else {
        return EngineOutcome::Rejected {
            reason: "skill-test result order: no in-flight skill test to resume".into(),
        };
    };
    let SkillTestStep::AwaitingResultOrder { pending } = t.continuation else {
        return EngineOutcome::Rejected {
            reason: format!(
                "skill-test result order: not at the result-order pick (continuation {:?})",
                t.continuation,
            )
            .into(),
        };
    };
    let InputResponse::PickSingle(OptionId(i)) = response else {
        return EngineOutcome::Rejected {
            reason: format!(
                "ResolveInput: the result-order pick expects InputResponse::PickSingle, got \
                 {response:?}"
            )
            .into(),
        };
    };
    let Some(result) = usize::try_from(*i).ok().and_then(|i| pending.iter().nth(i)) else {
        return EngineOutcome::Rejected {
            reason: format!(
                "ResolveInput: result-order option {i} out of range (0..{})",
                pending.iter().count(),
            )
            .into(),
        };
    };
    let (investigator, committed) = (t.investigator, t.committed.clone());
    cx.state
        .current_skill_test_mut()
        .expect("the SkillTest frame was present immediately above")
        .continuation = SkillTestStep::ApplyResults {
        pending: pending.without(result),
    };
    apply_result(cx, investigator, &committed, result);
    EngineOutcome::Done
}

/// Push one ST.7 result's effect ([`result_effect`]), looked up now. An entry
/// whose effect is gone when it is applied pushes nothing.
fn apply_result(
    cx: &mut Cx,
    investigator: InvestigatorId,
    committed: &[CommittedCard],
    result: St7Result,
) {
    if let Some((effect, ctx)) = result_effect(cx, investigator, committed, result) {
        evaluator::push_effect(cx, &effect, ctx);
    }
}

/// One ST.7 result's effect and the context it resolves in, with the test's
/// margin bound as every ST.7 result has it:
/// [`Quantity::SkillTestSucceededBy`](card_dsl::dsl::Quantity::SkillTestSucceededBy)
/// on a pass, `Quantity::SkillTestFailedBy` on a failure (Grasping Hands 01162,
/// Rotting Remains 01163 scale by it).
///
/// - [`St7Result::Card`]: the test's `on_success` / `on_fail` (Frozen in Fear
///   01164's self-discard, Crypt Chill 01167's discard choice), in a context
///   rebuilt by [`initiating_card_context`]. So across the suspend/resume
///   boundary `Effect::DiscardSelf` finds itself, a `ChooseOne` in either
///   branch keeps the anchor the activation gave it, and what the effect does
///   is named after the card. The parked
///   [`kept_investigator`](InFlightSkillTest::kept_investigator) is put back
///   too; that field's doc says why nothing else crosses. Only this arm
///   restores the kept pick; the token and addition arms build their own
///   contexts without it.
/// - [`St7Result::Token`]: the revealed token's part, looked up again through
///   [`chaos_symbol_effect`] from the token on
///   [`revealed`](InFlightSkillTest::revealed), the way the committed cards'
///   abilities are looked up: an elder sign from the investigator card, sourced
///   to it; a scenario symbol from the scenario reference card, controller-only.
/// - [`St7Result::Addition`]: the committed card's added effect, named after that
///   card, with its position, so the effect can act on its own card (Opportunist
///   01053 returns itself to hand).
///
/// `None` for a result whose effect is gone.
fn result_effect(
    cx: &Cx,
    investigator: InvestigatorId,
    committed: &[CommittedCard],
    result: St7Result,
) -> Option<(Effect, EvalContext)> {
    let resolved_test = resolved(cx);
    let (effect, mut ctx) = match result {
        St7Result::Card => {
            let t = cx
                .state
                .current_skill_test()
                .expect("result_effect: the SkillTest frame must persist");
            let effect = if resolved_test.succeeded {
                &t.on_success
            } else {
                &t.on_fail
            };
            effect.clone().map(|effect| {
                let mut ctx = initiating_card_context(t);
                if let Some(kept) = t.kept_investigator {
                    ctx.set_kept_investigator(kept);
                }
                (effect, ctx)
            })
        }
        St7Result::Token => cx
            .state
            .current_skill_test()
            .expect("result_effect: the SkillTest frame must persist")
            .revealed()
            .and_then(|revealed| {
                let (outcome, ctx) =
                    chaos_symbol_effect(cx, revealed.token, revealed.counts_as, investigator);
                outcome
                    .and_then(|outcome| token_result_part(&outcome, resolved_test.succeeded))
                    .map(|effect| (effect, ctx))
            }),
        St7Result::Addition { index } => collect_result_contributions(
            cx.cards,
            committed,
            resolved_test.succeeded,
            ResultContribution::Adds,
        )
        .into_iter()
        .nth(index.to_usize())
        .map(|(card_index, effect, controller)| {
            // Overpower 01091's ruling (https://arkhamdb.com/card/01091): *"If
            // you commit this card to another player's skill test, and the test
            // is successful, you draw a card (not the other player)."*
            let card = &committed[card_index.to_usize()];
            let controller = match controller {
                ResultController::Committer => card.committer,
                ResultController::Performer => investigator,
            };
            let mut ctx =
                EvalContext::for_controller(controller).with_card_origin(card.code.clone());
            ctx.set_committed_card(card_index.0);
            (effect, ctx)
        }),
    }?;
    ctx.bind_resolved(resolved_test);
    Some((effect, ctx))
}

/// The revealed token's result-conditional part for the test's outcome:
/// `on_success` on a pass, `on_fail` on a failure (Cultist 01104's horror).
fn token_result_part(outcome: &TokenOutcome, succeeded: bool) -> Option<Effect> {
    if succeeded {
        outcome.on_success.clone()
    } else {
        outcome.on_fail.clone()
    }
}

/// Collect, in committed-card order, the effects of every committed card's
/// [`Trigger::OnSkillTestResolution`] ability that makes the given
/// `contribution` and matches the resolved outcome.
///
/// The one collector behind both ST.7 steps, so they can't drift in how they
/// gate or source effects.
/// [`ApplyResultModifiers`](SkillTestStep::ApplyResultModifiers) combines the
/// [`Modifies`](ResultContribution::Modifies) list into one `Seq`;
/// [`CollectResults`](SkillTestStep::CollectResults) counts the
/// [`Adds`](ResultContribution::Adds) list as pending ST.7 results, and
/// [`ApplyResults`](SkillTestStep::ApplyResults) indexes into it, pushing one
/// effect per visit, in the order the performer picks, so they
/// cursor-sequence (no LIFO). At collection time the committed cards are in
/// limbo on the in-flight record (discard happens at teardown), which also
/// still holds the tested location, so [`LocationTarget::TestedLocation`]
/// resolves cleanly.
///
/// Each effect comes paired with its card's position in `committed`, which
/// `ApplyResults` binds for the effect to name its own card, and with the
/// ability's [`ResultController`], which `ApplyResults` reads for whose "you"
/// an addition is. Modifiers are evaluated for the performer, the controller
/// every `modifies_result` declares.
///
/// No abilities for the codes → empty list: engine-only tests that don't touch
/// card data never reach a committed card's ability. Silent skip mirrors
/// `constant_skill_modifier`'s behavior.
pub(super) fn collect_result_contributions(
    cards: &CardRegistry,
    committed: &[CommittedCard],
    succeeded: bool,
    contribution: ResultContribution,
) -> Vec<(CommittedIndex, Effect, ResultController)> {
    let outcome_now = if succeeded {
        TestOutcome::Success
    } else {
        TestOutcome::Failure
    };

    let mut effects = Vec::new();
    for (index, CommittedCard { code, .. }) in committed.iter().enumerate() {
        // Committed cards come out of a hand, which `hand_pick::picked`
        // already indexes by `u8`.
        let index =
            CommittedIndex(u8::try_from(index).expect("committed cards are hand-indexed by u8"));
        let Some(abilities) = cards.abilities_for(code) else {
            continue;
        };
        for ability in abilities.iter().filter_map(Ability::as_initiated) {
            let Trigger::OnSkillTestResolution {
                outcome,
                contributes,
                controller,
            } = ability.trigger
            else {
                continue;
            };
            if outcome != outcome_now || contributes != contribution {
                continue;
            }
            effects.push((index, ability.effect.clone(), controller));
        }
    }
    effects
}
