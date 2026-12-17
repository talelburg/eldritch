//! The skill test's verdict: the difficulty and skill-value reads, the
//! verdict they feed, and the ST step functions that compute and apply it.

use card_dsl::dsl::{Determination, Effect, ResultContribution, ResultController, TestOutcome};

use crate::card_registry::CardRegistry;
use crate::engine::dispatch::actions::{evade, fight, investigate};
use crate::engine::dispatch::emit::TimingEvent;
use crate::engine::dispatch::skill_test::results::collect_result_contributions;
use crate::engine::dispatch::{coordinator, emit};
use crate::engine::evaluator::{self, EvalContext};
use crate::engine::modified_value::{
    self, ContributionSource, ModifiedQuantity, ModifierBreakdown, ModifierTarget, ReadContext,
};
use crate::engine::outcome::EngineOutcome;
use crate::engine::Cx;
use crate::event::{Event, FailureReason, SuccessReason};
use crate::state::{
    CardCode, CommittedCard, GameState, InFlightSkillTest, InvestigatorId, ResolvedTest, SkillKind,
    SkillTestFollowUp, SkillTestStep, Verdict,
};

/// Read the determination stashed on the in-flight test at the
/// `DetermineOutcome` step (RR ST.5–ST.6). Every later driver step reads the
/// outcome here instead of threading `succeeded`/`failed_by` through cursor
/// payloads; the `.expect` is the structural witness that the test is past
/// `DetermineOutcome` (the cursor never reaches these steps before it runs).
pub(super) fn resolved<'a>(cx: &'a Cx) -> &'a ResolvedTest {
    cx.state
        .current_skill_test()
        .expect("resolved: the SkillTest frame must persist")
        .resolved()
        .expect("resolved: set at the DetermineOutcome step (ST.5–ST.6) for every later step")
}

/// RR ST.7 head — the [`ApplyResultModifiers`](SkillTestStep::ApplyResultModifiers)
/// step. Collect the committed cards' [result
/// modifiers](ResultContribution::Modifies) whose outcome matches the resolved
/// test (Vicious Blow 01025's `BoostAttackDamage`, Deduction 01039's
/// `DiscoverAdditionalClues`), combine them into one
/// [`Effect::Seq`](card_dsl::dsl::Effect::Seq), and `push_effect` it for the
/// drive loop (push nothing if none matches). Pre-advances the cursor to
/// [`ApplyFollowUp`](SkillTestStep::ApplyFollowUp) **before** the push, so a
/// suspending effect would resume past this step.
///
/// A modifier changes a consequence the test already produces, so it runs
/// before `ApplyFollowUp` produces it, and outside the results the performer
/// orders (**Result modifier** in `GLOSSARY.md`). Both in-scope effects are
/// non-suspending accumulator writes, so the loop drives the `Seq` and
/// re-dispatches this `SkillTest` at `ApplyFollowUp`, which reads the
/// now-populated accumulators.
///
/// The combined `Seq` runs for the performer, so each modifier's
/// [`ResultController`] is not read: every modifier declares
/// [`Performer`](ResultController::Performer) ([`card_dsl::dsl::modifies_result`]),
/// and a debug build asserts it, so a modifier declaring
/// [`Committer`](ResultController::Committer) can't silently run for the
/// performer.
pub(super) fn apply_result_modifiers_step(
    cx: &mut Cx,
    investigator: InvestigatorId,
    committed: &[CommittedCard],
) {
    let succeeded = resolved(cx).succeeded;
    let effects: Vec<Effect> =
        collect_result_contributions(cx.cards, committed, succeeded, ResultContribution::Modifies)
            .into_iter()
            .map(|(index, effect, controller)| {
                debug_assert_eq!(
                    controller,
                    ResultController::Performer,
                    "the result modifier on committed card {index:?} declares {controller:?}, \
                     but modifiers run for the performer",
                );
                effect
            })
            .collect();
    cx.state
        .current_skill_test_mut()
        .expect("the SkillTest frame must persist across driver steps")
        .continuation = SkillTestStep::ApplyFollowUp;
    if !effects.is_empty() {
        let seq = Effect::Seq(effects);
        evaluator::push_effect(cx, &seq, EvalContext::for_controller(investigator));
    }
}

/// RR ST.7 part 1 — apply the action-specific [`SkillTestFollowUp`].
///
/// On **success** the follow-up runs: the Investigate follow-up pushes its
/// `discover_clue` effect and the Evade follow-up its `EnemyEvaded` timing
/// event (each yielding to the drive loop), while Fight / None mutate
/// synchronously. On **failure** the follow-up is skipped, except a Fight's:
/// its failure path deals the attack's damage to the investigator engaged
/// with the attacked enemy, if that is someone other than the fighter
/// (`glossary/Fight_Action.md`), and that deal pushes its frame the way the
/// Investigate discovery does. The cursor is pre-advanced to
/// [`CollectResults`](SkillTestStep::CollectResults) **before** any push,
/// so a suspending discovery (Cover Up 01007's before-discover interrupt) or
/// evasion (Pickpocketing 01046's after-evade reaction window) resumes at
/// `CollectResults` rather than re-running the follow-up. (The
/// "after you successfully investigate" timing point already fired at the
/// preceding [`DetermineOutcome`](SkillTestStep::DetermineOutcome) step,
/// before this discovery — RR ST.6 success precedes the ST.7 consequence.)
///
/// When the Investigate or Evade follow-up, or a failed Fight's redirected
/// damage, pushes its frame the `advance` loop's top-frame check yields on the
/// next iteration (that frame is now `last()`); otherwise nothing is pushed and
/// the loop `continue`s on this frame straight into `CollectResults`.
///
/// The Fight follow-up evaluates its `extra_damage` here, on either outcome,
/// and an expression the evaluator can't answer comes back as the rejection
/// the driver returns, rolling the apply back. Any other outcome but `Done` is
/// returned the same way.
pub(super) fn apply_follow_up_step(cx: &mut Cx, investigator: InvestigatorId) -> EngineOutcome {
    let follow_up = cx
        .state
        .current_skill_test()
        .expect("apply_follow_up_step: the SkillTest frame must exist")
        .follow_up
        .clone();

    // Pre-advance BEFORE any push, so a suspending discovery resumes past here.
    cx.state
        .current_skill_test_mut()
        .expect("the SkillTest frame was present immediately above")
        .continuation = SkillTestStep::CollectResults;

    // Each basic action owns its after-test step; the test procedure only
    // dispatches by kind and outcome.
    match (resolved(cx).succeeded, follow_up) {
        (true, SkillTestFollowUp::Investigate) => investigate::after_test(cx, investigator),
        (
            true,
            SkillTestFollowUp::Fight {
                enemy,
                extra_damage,
            },
        ) => {
            if let Err(rejection) =
                fight::after_test(cx, investigator, enemy, extra_damage.as_ref())
            {
                return rejection;
            }
        }
        (
            false,
            SkillTestFollowUp::Fight {
                enemy,
                extra_damage,
            },
        ) => return fight::after_failed_test(cx, investigator, enemy, extra_damage.as_ref()),
        (true, SkillTestFollowUp::Evade { enemy }) => evade::after_test(cx, investigator, enemy),
        (_, SkillTestFollowUp::None)
        | (false, SkillTestFollowUp::Investigate | SkillTestFollowUp::Evade { .. }) => {}
    }
    EngineOutcome::Done
}

/// RR ST.5–ST.6 — the [`DetermineOutcome`](SkillTestStep::DetermineOutcome)
/// step. Sum the **modified skill value** (ST.5) and compare it against the
/// difficulty (ST.6) — [`verdict`] — stashing the result on
/// [`InFlightSkillTest::verdict`](crate::state::InFlightSkillTest::verdict) as
/// [`Provisional`](Verdict::Provisional),
/// then fire the general `SkillTestResolved` timing point for **every** test and
/// both outcomes (the `{ Investigate, Success }` narrowing is Obscuring Fog 01168
/// forced with Dr. Milan 01033 reaction; one `queue_event` so forced precedes
/// reaction — RR p.2).
///
/// The verdict announced here is **provisional**: the condition's own resolve
/// step ([`resolve_verdict`]) re-totals after the `when` cell, logs the
/// [`SkillTestSucceeded`](crate::event::Event::SkillTestSucceeded) /
/// [`SkillTestFailed`](crate::event::Event::SkillTestFailed), and sends the test
/// back here if a `when`-cell modifier turned it into the other verdict (Lucky!
/// 01080).
///
/// The sum happens **here** rather than at
/// [`Resolving`](SkillTestStep::Resolving) because
/// `Appendix_II_Timing_and_Gameplay.md` orders ST.4 (*"Apply chaos symbol
/// effect(s)"*) before ST.5, and ST.5 reads *"all active card abilities that
/// are modifying the investigator's skill value"* — active **at ST.5**. An
/// ST.4 effect that discards a modifying asset (a `[tablet]`'s damage soaked
/// onto a lethally-damaged Beat Cop 01018) must therefore have taken its `+1`
/// away by the time this runs.
///
/// The forced/reaction scans (and an empty candidate set) decide whether any
/// window actually opens, so a test no card listens to costs nothing.
/// Pre-advances the cursor to [`AcknowledgeOutcome`](SkillTestStep::AcknowledgeOutcome)
/// **before** the emit, so a suspending reaction window resumes past this step.
pub(super) fn determine_outcome_step(cx: &mut Cx, investigator: InvestigatorId) {
    let provisional = verdict(cx.state, cx.cards);
    let outcome = outcome_of(&provisional);
    let t = cx
        .state
        .current_skill_test_mut()
        .expect("determine_outcome_step: the SkillTest frame must persist");
    t.verdict = Verdict::Provisional(Box::new(provisional));
    t.continuation = SkillTestStep::AcknowledgeOutcome;
    let kind = t.kind;
    emit::queue_event(
        cx,
        &TimingEvent::SkillTestResolved {
            investigator,
            kind,
            outcome,
        },
    );
}

/// [`verdict_as_it_stands`], for a caller inside the test: the engine's own
/// read. The resolve step of `SkillTestResolved` re-totals with it
/// ([`resolve_verdict`]), and an open `when` cell asks it whether the verdict
/// it was opened for still holds (`reaction_windows`).
///
/// # Panics
///
/// With no skill test in flight — every caller is inside one.
pub(crate) fn verdict(state: &GameState, cards: &CardRegistry) -> ResolvedTest {
    verdict_as_it_stands(state, cards, &[]).expect("verdict: a skill test must be in flight")
}

/// The in-flight skill test's verdict as it would stand if it were determined
/// now, or `None` with no test in flight.
///
/// It is RR ST.5–ST.6 read off the board: the total modified skill value,
/// compared against the current difficulty, with any determination applied.
///
/// A pure read at any point of the test, and the calculation that decides it,
/// so a client can show the total before the verdict and never disagree with
/// it. Nothing is stored: `glossary/Modifiers.md` has the quantity
/// *"recalculated from the start"* at each change. A revealed token counts once
/// it has resolved, so not while a reaction can still cancel it.
///
/// `previewed` counts as committed on top of the cards that are, which is how a
/// client shows what a selection would make the total. They are inputs because
/// icons added to a returned total would miss the clamp: *"after all active
/// modifiers have been applied, any resultant value below zero is treated as
/// zero"*. Whether the cards may legally be committed together isn't checked.
#[must_use]
pub fn verdict_as_it_stands(
    state: &GameState,
    cards: &CardRegistry,
    previewed: &[CardCode],
) -> Option<ResolvedTest> {
    let t = state.current_skill_test()?;
    // ST.6's determination, resolved once for the whole test across both
    // quantities it can substitute — automatic failure beating automatic
    // success whichever was latched first (ADR 0007). The `[auto_fail]`
    // token wrote its row at ST.3 like any other latch; nothing here knows
    // a token was involved.
    let determination = modified_value::test_determination(state, ReadContext::DuringTest(t.kind));
    // The total difficulty, read the same way as the total skill value: off
    // the board as it stands now, not as it stood at ST.1. An enemy's
    // modified fight value *is* the difficulty of a Fight action, so a card
    // that changed it after initiation has changed this test.
    let difficulty_breakdown = difficulty_breakdown(state, cards);

    // ST.5 modified skill value, read off the board as it stands, with the
    // clamp applied once at the end. By the time ST.5 itself runs, the ST.4
    // symbol effects have left their mark on that board, and the revealed
    // token's own row is among the modifiers it folds.
    let total_breakdown = sum_skill_value(state, cards, t, previewed);
    let (total, difficulty) = (narrow(&total_breakdown), narrow(&difficulty_breakdown));
    // Both quantities above already carry the ST.6 substitution, applied as
    // the last stage of the fold that produced them:
    // `glossary/Automatic_Failure_Success.md` — *"If a skill test
    // automatically fails, the investigator's total skill value for that
    // test is considered 0"*, *"If a skill test automatically succeeds, the
    // total difficulty of that test is considered 0"*. So the margin is a
    // real one either way: skill value 0 against difficulty 3 fails **by
    // 3**, which is what an "if you fail by 2 or more" clause on the same
    // test needs to read.
    let margin = total.saturating_sub(difficulty);
    // The verdict itself is the determination's where there is one, and the
    // comparison's otherwise. The comparison carries no "…and it wasn't an
    // auto-fail" term, which would name the *token*; the determination says
    // so, and says it for a card-latched failure as readily as for the
    // token's.
    //
    // The failure arm is not merely a restatement of the substituted
    // comparison. At every difficulty of 1 or more it agrees with it — skill
    // value 0 loses — but a difficulty of **0** is reachable (a printed
    // `Fixed(0)`, or Flashlight 01087's *"-2 shroud"* on a shroud-2
    // location), and there 0 against 0 compares as a success. The official
    // FAQ states the verdict directly, so the substitution is how the
    // **margin** comes out right rather than how the outcome is decided:
    // *"No. No matter what, if you automatically fail a test, you have
    // failed the test, regardless of how your skill value and the difficulty
    // compare."* (`data/official-faq/Frequently_Asked_Questions.md`.)
    // `perform_skill_test_autofail_at_difficulty_zero_still_fails` is the
    // guard.
    //
    // The success arm *is* a restatement — the difficulty is substituted to
    // 0 and a total is clamped at 0, so the comparison already passes — and
    // is spelled out anyway so the verdict reads off the determination
    // rather than off a coincidence of two clamps.
    let succeeded = match determination {
        Some(Determination::AutomaticFailure) => false,
        Some(Determination::AutomaticSuccess) => true,
        None => margin >= 0,
    };
    Some(ResolvedTest {
        succeeded,
        margin,
        determination,
        total,
        difficulty,
        total_breakdown,
        difficulty_breakdown,
    })
}

/// The [`TestOutcome`] a verdict announces.
pub(crate) fn outcome_of(resolved: &ResolvedTest) -> TestOutcome {
    if resolved.succeeded {
        TestOutcome::Success
    } else {
        TestOutcome::Failure
    }
}

/// The resolve step of `SkillTestResolved`: **re-total**, then either
/// confirm the verdict the condition announced or void it.
///
/// Lucky! 01080 prints *"Fast. Play when you would fail a skill test. Get +2 to
/// your skill value for that test."*, so a `when`-cell modifier can change the
/// total after the provisional verdict was announced. The fresh result is
/// always written back to the frame, margin included, so an `after`-cell margin
/// narrowing ("Look what I found!" 01079's *"by 2 or less"*) reads the
/// re-totalled margin even when the verdict stands.
///
/// - **The verdict stands:** log the
///   [`SkillTestSucceeded`](crate::event::Event::SkillTestSucceeded) /
///   [`SkillTestFailed`](crate::event::Event::SkillTestFailed), after the ST.4
///   symbol effects and the `when` cell, and let the sequence run on to its `at`
///   and `after` cells.
/// - **The verdict flipped:** void the rest of this sequence — the stale
///   verdict's `at` and `after` cells never run, and nothing is logged for it —
///   and rewind the cursor to
///   [`DetermineOutcome`](SkillTestStep::DetermineOutcome), which announces the
///   fresh verdict in a sequence of its own. The revealed token and its recorded
///   row stay, so ST.3 and ST.4 do not run again (the 01080 ruling's *"If you
///   reveal an \[auto_fail\] auto-fail token, your total skill value is
///   considered to be 0, overriding any modifiers"* holds on the re-total for the
///   same reason, <https://arkhamdb.com/card/01080>).
///
/// The verdict it logs becomes [`Final`](Verdict::Final), and nothing writes
/// over it after. A flipped one is written back as
/// [`Provisional`](Verdict::Provisional), so it stays
/// [`resolved`](InFlightSkillTest::resolved) across the rewind and the past-ST.6
/// guard on target-left-play abandonment does not reopen.
///
/// `announced` is the outcome the condition was raised with: the provisional
/// verdict, not the final one.
pub(in crate::engine::dispatch) fn resolve_verdict(
    cx: &mut Cx,
    investigator: InvestigatorId,
    announced: TestOutcome,
) -> EngineOutcome {
    let fresh = verdict(cx.state, cx.cards);
    let t = cx
        .state
        .current_skill_test_mut()
        .expect("resolve_verdict: the SkillTest frame must persist under its condition");
    let skill = t.skill;
    if outcome_of(&fresh) != announced {
        t.verdict = Verdict::Provisional(Box::new(fresh));
        t.continuation = SkillTestStep::DetermineOutcome;
        coordinator::void_remaining_sequence(cx);
        return EngineOutcome::Done;
    }
    t.verdict = Verdict::Final(Box::new(fresh.clone()));
    if fresh.succeeded {
        cx.events.push(Event::SkillTestSucceeded {
            investigator,
            skill,
            reason: match fresh.determination {
                Some(Determination::AutomaticSuccess) => SuccessReason::AutoSuccess,
                _ => SuccessReason::Total,
            },
            total: fresh.total,
            difficulty: fresh.difficulty,
            margin: fresh.margin,
        });
    } else {
        cx.events.push(Event::SkillTestFailed {
            investigator,
            skill,
            reason: match fresh.determination {
                Some(Determination::AutomaticFailure) => FailureReason::AutoFail,
                _ => FailureReason::Total,
            },
            total: fresh.total,
            difficulty: fresh.difficulty,
            // `failed_by` is a non-negative margin as a `u8`; the event field
            // is `i8`. Realistic margins are tiny, so the conversion never
            // saturates.
            by: i8::try_from(fresh.failed_by().unwrap_or(0)).unwrap_or(i8::MAX),
        });
    }
    EngineOutcome::Done
}

/// The in-flight test's **modified difficulty**, recalculated from the
/// board at this read: the modified shroud of the location being
/// investigated, or the modified fight or evade value of the enemy being
/// attacked or evaded, clamped once at zero after every modifier.
///
/// The `i8` face of the query, for the callers that announce or compare a
/// difficulty; [`DifficultyBasis`](crate::state::DifficultyBasis) carries
/// the rule that makes it a query at all, and the ST.6 check that sets it.
///
/// `0` with no test in flight.
pub(super) fn current_difficulty(state: &GameState, cards: &CardRegistry) -> i8 {
    narrow(&difficulty_breakdown(state, cards))
}

/// The in-flight test's modified difficulty, as [`current_difficulty`], with
/// what it is made of.
fn difficulty_breakdown(state: &GameState, cards: &CardRegistry) -> ModifierBreakdown {
    modified_value::modified_value(
        state,
        cards,
        ModifierTarget::Test,
        ModifiedQuantity::Difficulty,
        ReadContext::from_state(state),
    )
}

/// The `i8` a test compares and announces for a breakdown's total. Saturates
/// for the absurd case; a realistic total or difficulty is a small number.
fn narrow(breakdown: &ModifierBreakdown) -> i8 {
    i8::try_from(breakdown.total()).unwrap_or(i8::MAX)
}

/// RR ST.5's **total** modified skill value: the investigator's
/// [modified value](modified_value) for `skill` — base plus every
/// modifier the board carries and every recorded row scoped to this
/// test, recalculated here rather than banked earlier — with the one
/// contribution that is a property of this test rather than of the
/// board, the committed cards' matching and wild icons, pushed into the
/// same breakdown. A weapon's one-shot *"+N \[combat\] for this attack"*
/// is a recorded row the query itself folds in, and so is the
/// revealed token's ±N and the elder sign's bonus.
///
/// `previewed` cards are pushed after the committed ones, under their own
/// [source](ContributionSource::Previewed).
///
/// Nothing is left to add to the breakdown returned: the icons go
/// into it rather than onto its result, so the clamp is last
/// and `Modifiers.md`'s worked example comes out right — base 4 with a
/// −8 token and a +2 is −2 → 0, not 0 + 2 → 2.
///
/// Cards the registry can't address contribute 0 — the same
/// silent-skip policy the sweep uses.
fn sum_skill_value(
    state: &GameState,
    cards: &CardRegistry,
    test: &InFlightSkillTest,
    previewed: &[CardCode],
) -> ModifierBreakdown {
    let InFlightSkillTest {
        investigator,
        skill,
        kind,
        ..
    } = *test;
    assert!(
        state.investigators.contains_key(&investigator),
        "sum_skill_value: investigator {investigator:?} disappeared while test was in flight; \
         this is a state-corruption invariant violation"
    );
    let mut breakdown = modified_value::modified_value(
        state,
        cards,
        ModifierTarget::Investigator(investigator),
        ModifiedQuantity::Skill(skill),
        ReadContext::DuringTest(kind),
    );
    let committed = test.committed.iter().map(|card| &card.code);
    push_icons(cards, &mut breakdown, skill, committed, |code| {
        ContributionSource::Committed { code }
    });
    push_icons(cards, &mut breakdown, skill, previewed, |code| {
        ContributionSource::Previewed { code }
    });
    breakdown
}

/// Push the skill-icon contribution of the `counted` cards (RR ST.5) onto a
/// breakdown: each card adds its matching-skill icons plus its wild icons,
/// under the source `source` makes of its code. Cards whose code isn't in the
/// registry contribute nothing.
///
/// They are contributions rather than a number added to the fold's result so
/// that the clamp stays last (see [`sum_skill_value`]) and so the breakdown
/// can say which committed card bought which point.
///
/// The caller names the cards: those the commit hop moved into limbo, and any
/// a client previews. A committed card is **not** looked up in the hand, which
/// the ST.2→ST.3 player window between the commit and ST.5 is free to mutate.
fn push_icons<'a>(
    cards: &CardRegistry,
    out: &mut ModifierBreakdown,
    skill: SkillKind,
    counted: impl IntoIterator<Item = &'a CardCode>,
    source: impl Fn(CardCode) -> ContributionSource,
) {
    for code in counted {
        let Some(meta) = cards.metadata_for(code) else {
            continue;
        };
        let icons = meta.skill_icons();
        let delta =
            i8::try_from(icons.matching(skill).saturating_add(icons.wild)).unwrap_or(i8::MAX);
        out.push(source(code.clone()), delta);
    }
}
