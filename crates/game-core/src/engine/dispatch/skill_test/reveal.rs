//! Chaos token reveal: drawing a token, counting it, and resolving its
//! symbol effect and printed contribution.

use card_dsl::dsl::{Determination, Effect, IntExpr, TokenOutcome};

use crate::engine::evaluator::{self, EvalContext};
use crate::engine::outcome::EngineOutcome;
use crate::engine::{abilities_in_effect, modified_value, Cx};
use crate::scenario;
use crate::state::{
    AbilitySource, ChaosToken, EffectOrigin, InFlightSkillTest, InvestigatorId, Lifetime,
    RecordedModifier, RevealedToken, SkillTestStep, TestToken, TokenResolution,
};

/// The resolve step of the
/// [`ChaosTokenRevealed`](crate::engine::dispatch::emit::TimingEvent::ChaosTokenRevealed)
/// condition: what Skill Test Timing step 3 does with a token once it is out,
/// and step 4's symbol effect. Reached only when no `when`-cell ability
/// cancelled the token, so a cancelled token writes nothing and every symbol
/// trigger misses it — Wendy Adams 01005's ruling
/// (<https://arkhamdb.com/card/01005>): *"treat it as if you've never revealed
/// that token, for purposes of effects that trigger if a specific symbol is
/// revealed"*.
///
/// In order: the token's contribution becomes a recorded row (or the
/// automatic failure an `[auto_fail]` latches), the frame records the token
/// as [`Revealed`](TestToken::Revealed), the ST.4 immediate effect is
/// pushed, and the initiating card's reveal clause is pushed last so it
/// resolves first. The chaos symbol effect is looked up again here from the
/// counted token, off the board as the `when` cell left it. Nothing else is
/// stashed: the outcome's result-conditional parts (Cultist horror, an elder
/// sign's "If you succeed") are looked up again from `revealed` at ST.7, once
/// the result that picks between them is known.
///
/// The test's cursor is already at `DetermineOutcome`, and the pushed effects
/// sit above the coordinator, so a soak suspend inside them resumes into the
/// reveal's `at` cell and then the test's ST.5, never re-drawing the token.
pub(in crate::engine::dispatch) fn resolve_reveal(
    cx: &mut Cx,
    investigator: InvestigatorId,
    revealed: RevealedToken,
) {
    let RevealedToken {
        token,
        counts_as,
        resolution,
    } = revealed;
    let (outcome, ctx) = chaos_symbol_effect(cx, token, counts_as, investigator);
    record_token_contribution(cx, investigator, resolution, outcome.as_ref(), &ctx);
    cx.state
        .current_skill_test_mut()
        .expect("resolve_reveal: the SkillTest frame must exist")
        .token = TestToken::Revealed(revealed);

    // ST.4 push the outcome's immediate part (Tablet damage when Ghouls are
    // present; an `Effect::Deal` routes through the interactive soak and may
    // suspend). If pushed, it becomes the top frame and the loop resumes at
    // DetermineOutcome.
    if let Some(effect) = outcome.as_ref().and_then(|o| o.immediate.as_ref()) {
        evaluator::push_effect(cx, effect, ctx);
    }

    // ST.3 the initiating card's reveal clause, pushed last so it resolves
    // first: Shrivelling 01060's ruling (https://arkhamdb.com/card/01060),
    // *"The "If a symbol is revealed..." effect triggers during Step 3 of the
    // Skill Test Timing."*, ahead of the ST.4 symbol effect above.
    let t = cx
        .state
        .current_skill_test()
        .expect("resolve_reveal: the SkillTest frame must exist");
    if let (Some(clause), Some(symbol)) = (&t.reveal_clause, counts_as.symbol()) {
        if clause.fires_on(symbol) {
            let effect = clause.effect.clone();
            let ctx = initiating_card_context(t);
            evaluator::push_effect(cx, &effect, ctx);
        }
    }
}

/// The context an effect of the card that started `test` resolves in once the
/// test is under way: the performer's, acting from the parked
/// [`source`](InFlightSkillTest::source) and named after the parked
/// [`origin_card`](InFlightSkillTest::origin_card). A test no card starts has
/// neither.
pub(super) fn initiating_card_context(test: &InFlightSkillTest) -> EvalContext {
    let ctx = EvalContext::for_controller_with_optional_source(test.investigator, test.source);
    match &test.origin_card {
        Some(code) => ctx.with_card_origin(code.clone()),
        None => ctx,
    }
}

/// [`Effect::RevealChaosToken`]: set the skill test in flight back to its draw
/// step, so once the cancelled reveal's sequence is abandoned the driver draws
/// a new token and opens a fresh `when` cell for it — Wendy Adams 01005's
/// *"Reveal a new chaos token."* The cancelled token needs no returning: a draw
/// indexes the bag and never removes from it.
///
/// Rejected with no test in flight. A redraw after the token has already
/// resolved is a malformed card, not a game state: the effect belongs in the
/// reveal's `when` cell, before [`resolve_reveal`] runs.
pub(in crate::engine) fn reveal_new_token(cx: &mut Cx) -> EngineOutcome {
    let Some(test) = cx.state.current_skill_test_mut() else {
        return EngineOutcome::Rejected {
            reason: "RevealChaosToken resolved with no skill test in flight: there is no test \
                     to reveal a chaos token for."
                .into(),
        };
    };
    debug_assert!(
        test.revealed().is_none(),
        "Effect::RevealChaosToken after the token resolved — a card revealing a new token \
         outside the reveal's `when` cell"
    );
    test.continuation = SkillTestStep::Resolving;
    EngineOutcome::Done
}

/// The token a `drawn` chaos token counts as when `investigator` reveals it:
/// the `to` of the first in-effect
/// [`Effect::TreatRevealedToken`] on `investigator`'s own cards whose `from`
/// is the drawn symbol, or `drawn` itself when none applies.
///
/// The Necronomicon 01009: *"Treat each \[elder_sign\] you reveal on a chaos
/// token as a \[auto_fail\]."* — *"you reveal"*, so the constant is read off
/// the performer's cards ([`constants_of`](abilities_in_effect::constants_of):
/// investigator card, play area, threat area) and no one else's. A numeric
/// token shows no symbol, so nothing substitutes it. One substitution, not a
/// chain: the counted symbol is not looked up again.
pub(super) fn counted_token(
    cx: &Cx,
    drawn: ChaosToken,
    investigator: InvestigatorId,
) -> ChaosToken {
    let Some(symbol) = drawn.symbol() else {
        return drawn;
    };
    abilities_in_effect::constants_of(cx.state, cx.cards, investigator)
        .into_iter()
        .find_map(|(_, ability)| match ability.effect {
            Effect::TreatRevealedToken { from, to } if from == symbol => Some(ChaosToken::from(to)),
            _ => None,
        })
        .unwrap_or(drawn)
}

/// The chaos symbol effect a revealed token initiates, with the context its
/// parts evaluate under — `None` for a token that initiates none.
///
/// `counts_as` is what picks the effect. `drawn` is what everything the effect
/// records is named after, its bonus and an automatic result alike: an elder
/// sign that The Necronomicon 01009 makes an automatic failure is still the
/// token the player saw come out of the bag.
///
/// A scenario symbol's is the scenario reference card's, through the
/// scenario module's [`resolve_symbol`](scenario::ScenarioModule::resolve_symbol)
/// hook, and its context has no source: the reference card is not a card in play
/// to source it from. The elder sign's is the performer's
/// investigator card's [`elder_sign_outcome`](modified_value::elder_sign_outcome),
/// sourced to that card, which its expressions are evaluated from.
///
/// Called at ST.3 by [`run_resolution`](crate::engine::dispatch::skill_test::run_resolution)
/// and again at ST.7 by
/// [`collect_results_step`](crate::engine::dispatch::skill_test::results::collect_results_step)
/// and `apply_result` in [`results`](crate::engine::dispatch::skill_test::results), so
/// each step reads the outcome as the board stands when it uses it (ADR 0005)
/// rather than a copy parked at reveal.
pub(super) fn chaos_symbol_effect(
    cx: &Cx,
    drawn: ChaosToken,
    counts_as: ChaosToken,
    investigator: InvestigatorId,
) -> (Option<TokenOutcome>, EvalContext) {
    let (outcome, source) = match counts_as {
        ChaosToken::Skull | ChaosToken::Cultist | ChaosToken::Tablet | ChaosToken::ElderThing => (
            scenario::resolve_symbol_token(cx.scenario, cx.state, counts_as, investigator),
            None,
        ),
        ChaosToken::ElderSign => (
            modified_value::elder_sign_outcome(cx.state, cx.cards, investigator),
            cx.state
                .investigators
                .get(&investigator)
                .map(|inv| AbilitySource::InPlay(inv.investigator_card.instance_id)),
        ),
        _ => (None, None),
    };
    let ctx = EvalContext::for_controller_with_optional_source(investigator, source)
        .with_origin(EffectOrigin::ChaosToken(drawn));
    (outcome, ctx)
}

/// Record the revealed token's contribution to this test's ST.5 total as a
/// [`RecordedModifier`] over the tested skill, scoped to this test.
///
/// ADR 0005 names *"the revealed chaos token's ±N"* among the lifetimes that
/// are recorded rather than derived from where a card sits: there is nothing
/// on the board to sweep for it, and it expires with the test. Recording it
/// is what lets the whole ST.5 total — base, every additive row, the clamp —
/// be a single fold with the clamp genuinely last, instead of a query whose
/// result the driver then adds to and clamps itself.
///
/// The three resolutions:
///
/// - [`Modifier(n)`](TokenResolution::Modifier) records `n` as a literal,
///   including `0`, so the breakdown always names the token — unless the
///   token is a scenario symbol, whose `outcome`'s modifier is recorded
///   **unevaluated** instead (`n` is only its value at reveal).
/// - [`ElderSign`](TokenResolution::ElderSign) records the modifier of the
///   investigator card's elder-sign `outcome` **unevaluated**. Roland Banks 01001's
///   *"\[elder_sign\] effect: +1 for each clue on your location."*
///   (`data/arkhamdb-snapshot/pack/core/core.json`) counts the clues on his
///   location when ST.5 reads the row, not the ones that were there when the
///   token came out — the ST.4 window sits between the two. An investigator
///   with no elder-sign ability records no row.
/// - [`AutoFail`](TokenResolution::AutoFail) records a **determination**
///   rather than a modifier: it carries no ±N, and what it does instead —
///   *"the investigator's total skill value for that test is considered
///   0"* (`glossary/Automatic_Failure_Success.md`) — is the fold's stage-5
///   substitution, read through
///   [`test_determination`](crate::engine::modified_value::test_determination).
///   Recording it here rather than special-casing the token at ST.6 is what
///   makes a card-latched automatic failure
///   ([`Effect::AutoResolve`](card_dsl::dsl::Effect::AutoResolve)) the same one
///   rule and not a second one.
///
/// `ctx` is the chaos symbol effect's own ([`chaos_symbol_effect`]). The row is
/// evaluated from its source, the investigator card for an elder sign and
/// nothing for every other token, and named after its origin, the token drawn.
fn record_token_contribution(
    cx: &mut Cx,
    investigator: InvestigatorId,
    resolution: TokenResolution,
    outcome: Option<&TokenOutcome>,
    ctx: &EvalContext,
) {
    let (test_id, skill) = {
        let t = cx
            .state
            .current_skill_test()
            .expect("record_token_contribution: the SkillTest frame must exist");
        (t.id, t.skill)
    };
    let delta = match resolution {
        TokenResolution::Modifier(n) => {
            outcome.map_or(IntExpr::Lit(n), |outcome| outcome.modifier.clone())
        }
        TokenResolution::ElderSign => {
            let Some(outcome) = outcome else {
                return;
            };
            outcome.modifier.clone()
        }
        TokenResolution::AutoFail => {
            cx.state.recorded_modifiers.push(
                RecordedModifier::determination(
                    investigator,
                    Determination::AutomaticFailure,
                    Lifetime::SkillTest(test_id),
                    ctx.source_instance(),
                )
                .with_origin(ctx.origin.clone()),
            );
            return;
        }
    };
    cx.state.recorded_modifiers.push(
        RecordedModifier::new(
            investigator,
            modified_value::stat_for_skill(skill),
            delta,
            Lifetime::SkillTest(test_id),
            ctx.source_instance(),
        )
        .with_origin(ctx.origin.clone()),
    );
}
