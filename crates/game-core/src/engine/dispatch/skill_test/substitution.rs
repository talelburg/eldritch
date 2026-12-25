//! Skill substitution (Mind over Matter 01036) and the committed-card
//! moves that go with it.

use crate::action::InputResponse;
use crate::engine::dispatch::choice;
use crate::engine::outcome::{EngineOutcome, InputRequest, OptionId};
use crate::engine::Cx;
use crate::state::{
    CommittedCardDestination, GameState, InvestigatorId, LastingEffect, LastingEffectKind,
    Lifetime, SkillKind, SkillSubstitution, SubstitutionPromptFrame,
};

/// Register `substitution` for the rest of the round: a later test of one of
/// its `for_skills` by its investigator offers the "use X in place of Y?"
/// choice at initiation. A card-local native (Mind over Matter 01036) reaches
/// it as
/// [`NativeCx::substitute_skill_until_end_of_round`](crate::engine::NativeCx::substitute_skill_until_end_of_round).
/// Stamped [`Lifetime::Round`]: Mind over Matter's is the only substitution in
/// scope, and it lasts *"Until the end of the round"*. No event announces it.
pub(crate) fn substitute_skill_until_end_of_round(cx: &mut Cx, substitution: SkillSubstitution) {
    cx.state.lasting_effects.push(LastingEffect {
        lifetime: Lifetime::Round,
        kind: LastingEffectKind::SkillSubstitution(substitution),
    });
}

/// Send the in-flight test's committed card at `index` back to hand at RR ST.8
/// instead of the discard pile, by setting its
/// [destination](crate::state::CommittedCard::destination). A card-local native reaches it
/// as
/// [`NativeCx::return_committed_card_to_hand`](crate::engine::NativeCx::return_committed_card_to_hand),
/// with the index its effect was bound to
/// ([`EvalContext::committed_card`](crate::engine::evaluator::EvalContext::committed_card)).
/// Nothing moves until ST.8, which announces it.
///
/// A missing test or card is a caller bug: `debug_assert!`, and nothing
/// changes in release.
pub(crate) fn return_committed_card_to_hand(cx: &mut Cx, index: u8) {
    let card = cx
        .state
        .current_skill_test_mut()
        .and_then(|t| t.committed.get_mut(usize::from(index)));
    debug_assert!(
        card.is_some(),
        "return_committed_card_to_hand: no committed card at {index} on an in-flight test",
    );
    if let Some(card) = card {
        card.destination = CommittedCardDestination::Hand;
    }
}

/// Whether `investigator` has an active substitution covering a `skill` test
/// (Mind over Matter 01036: Intellect for Combat/Agility).
pub(super) fn substitution_covers(
    state: &GameState,
    investigator: InvestigatorId,
    skill: SkillKind,
) -> bool {
    state.lasting_effects.iter().any(|e| match &e.kind {
        LastingEffectKind::SkillSubstitution(s) => {
            s.investigator == investigator && s.for_skills.contains(&skill)
        }
        LastingEffectKind::CannotBeAttacked { .. } => false,
    })
}

/// What a [`SubstitutionPromptFrame`] asks: whether to use Intellect in place of
/// the skill of the test beneath it. One of the
/// [prompt table](crate::engine::dispatch::prompt::request)'s helpers.
///
/// A decision, not a selection (ADR 0015): the two options are the
/// alternatives Mind over Matter 01036 offers, not board entities. It is
/// un-anchored because the event has left play by now — the ruling has it
/// played "before the skill test begins" (<https://arkhamdb.com/card/01036>).
///
/// # Panics
///
/// If no skill test is in flight. The frame is pushed above the test it
/// substitutes in, so one always is.
pub(in crate::engine::dispatch) fn substitution_request(state: &GameState) -> InputRequest {
    let skill = state
        .current_skill_test()
        .expect("substitution_request: a substitution prompt sits above its skill test")
        .skill;
    let use_skill = skill_name(SkillKind::Intellect); // sole substitution in scope
    let skill = skill_name(skill);
    choice::effect_request(&choice::decision_prompt(
        format!("Use {use_skill} in place of {skill} for this test?"),
        vec![format!("Use {use_skill}"), format!("Keep {skill}")],
        None,
    ))
}

/// A skill's name as prompt text prints it.
pub(super) fn skill_name(skill: SkillKind) -> &'static str {
    match skill {
        SkillKind::Willpower => "Willpower",
        SkillKind::Intellect => "Intellect",
        SkillKind::Combat => "Combat",
        SkillKind::Agility => "Agility",
    }
}

/// Resume the Mind over Matter substitution prompt: `PickSingle(0)`
/// rewrites the in-flight test to an Intellect test (dropping any weapon combat
/// bonus per the ruling "ignore any bonuses to Combat or Agility",
/// <https://arkhamdb.com/card/01036>); `PickSingle(1)`
/// keeps the printed skill (a genuine "may" — a player may decline to fail on
/// purpose). Either way, parks for the `drive` loop, which opens the next window
/// (the ST.1 player window, or the commit prompt on auto-skip).
pub(in crate::engine) fn resume_substitution_choice(
    cx: &mut Cx,
    response: &InputResponse,
) -> EngineOutcome {
    let InputResponse::PickSingle(OptionId(opt)) = response else {
        return EngineOutcome::Rejected {
            reason: "substitution prompt expects PickSingle(0|1)".into(),
        };
    };
    if *opt > 1 {
        return EngineOutcome::Rejected {
            reason: format!("substitution prompt: PickSingle({opt}) out of range (0|1)").into(),
        };
    }
    // Pop the SubstitutionPrompt frame we validated against (it is the top
    // frame, above the SkillTest frame the mutation below reaches).
    cx.state
        .continuations
        .pop_expect::<SubstitutionPromptFrame>();
    if *opt == 0 {
        // Use Intellect: the test becomes an Intellect test (base / icons /
        // bonuses all key off `skill`). A weapon's combat bonus falls away on
        // its own — it is a row over `Stat::Combat`, and an Intellect test
        // never reads one — which is the FAQ's "ignore any bonuses to Combat
        // or Agility" without a second mechanism to keep in step. Bonus damage
        // (`extra_damage` / `bonus_attack_damage`) is separate and untouched.
        let t = cx
            .state
            .current_skill_test_mut()
            .expect("resume_substitution_choice: in-flight test must exist");
        t.skill = SkillKind::Intellect;
    }
    // Park: return `Done` so the `drive` loop's `SkillTest` arm drives the test
    // from its pre-commit cursor — opening the ST.1 player window, then
    // (on auto-skip) the commit prompt reading the now-possibly-rewritten skill,
    // or parking at the window if a Fast play is available. The frame is on top
    // and `resolve_input`'s caller drives it.
    EngineOutcome::Done
}
