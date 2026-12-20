//! The choice a table is offered when the moment that defeated everyone left
//! also accomplished the objective: resolve the objective, or end the scenario
//! with no resolution.
//!
//! The ruling on Dynamite Blast 01024 (<https://arkhamdb.com/card/01024>): *"If
//! Dynamite Blast defeated both you and your enemy-objective in a solo game, we
//! rule that you can decide which resolution you resolve, since you both
//! accomplished the objective and were defeated."* It covers a solo game. For a
//! group, whoever led when the effect began decides, which is our extension of
//! it (ADR 0019).
//!
//! It rests on the [`TimingPointFrame`] of the enemy defeat's `at` cell, the
//! cell an objective such as act 01110's *"If the Ghoul Priest is Defeated,
//! advance."* fires in, as [`TimingSub::ChooseEnding`].

use card_dsl::dsl::EventTiming;

use crate::action::InputResponse;
use crate::engine::dispatch::emit::TimingEvent;
use crate::engine::dispatch::{act_agenda, cursor, reaction_windows};
use crate::engine::outcome::{ChoiceOption, EngineOutcome, InputRequest, OptionId};
use crate::engine::Cx;
use crate::scenario::ScenarioEnding;
use crate::state::{
    AbilitySource, CandidateSource, GameState, ResolutionCandidate, TimingPointFrame, TimingSub,
};

/// The option that resolves the objective. Not "advance": agenda 01145's
/// reverse prints *"If Umôrdhoth is defeated, **(→R2)**"*, which advances
/// nothing.
const OBJECTIVE: OptionId = OptionId(0);
/// The option that ends the scenario with no resolution.
const NO_RESOLUTION: OptionId = OptionId(1);

/// Whether `hit` is an ability on the current act or agenda.
fn is_objective(hit: &ResolutionCandidate) -> bool {
    matches!(
        hit.source,
        CandidateSource::Ability(AbilitySource::Act | AbilitySource::Agenda)
    )
}

/// Whether the choice comes before `forced`, the forced abilities `event`
/// reaches in its `bucket` cell: an enemy's defeat, in the cell objectives fire
/// in, reaching one with nobody left.
///
/// With anyone left nothing is asked. Once the scenario has ended the scan binds
/// an objective to nobody, so there is none here to ask about.
pub(super) fn is_owed(
    state: &GameState,
    event: &TimingEvent,
    bucket: EventTiming,
    forced: &[ResolutionCandidate],
) -> bool {
    matches!(event, TimingEvent::EnemyDefeated { .. })
        && bucket == EventTiming::At
        && cursor::the_lead(state).is_none()
        && forced.iter().any(is_objective)
}

/// What a timing point at [`TimingSub::ChooseEnding`] asks: the two endings, on
/// the card the objective is printed on. At every other step, nothing. One of
/// the [prompt table](super::prompt::request)'s helpers.
pub(super) fn request(frame: &TimingPointFrame) -> Option<InputRequest> {
    let TimingSub::ChooseEnding(forced) = &frame.sub else {
        return None;
    };
    let objective = forced
        .iter()
        .find(|hit| is_objective(hit))
        .expect("ending_choice: owed only with an objective among the cell's abilities");
    let anchor = reaction_windows::candidate_anchor(objective);
    let option = |id, label| ChoiceOption::new(id, label).at(anchor.clone());
    Some(
        InputRequest::pick_single(
            "The objective is accomplished, and nobody is left. Choose how the scenario ends.",
            vec![
                option(OBJECTIVE, "Resolve the objective"),
                option(NO_RESOLUTION, "No resolution"),
            ],
        )
        .at(anchor.clone())
        .deciding(),
    )
}

/// Resume a timing point resting at [`TimingSub::ChooseEnding`].
///
/// The objective resolves as the cell would have resolved it. "No resolution"
/// ends the scenario there and drops the objective from the cell. Any other
/// forced ability of the cell resolves either way.
pub(super) fn resume(cx: &mut Cx, response: &InputResponse) -> EngineOutcome {
    let frame = cx.state.continuations.top_mut::<TimingPointFrame>();
    let TimingSub::ChooseEnding(forced) = &mut frame.sub else {
        unreachable!("ending_choice: a timing point is a prompt only while it asks this");
    };
    match response {
        InputResponse::PickSingle(id) if *id == OBJECTIVE => {
            frame.sub = TimingSub::Forced(std::mem::take(forced));
        }
        InputResponse::PickSingle(id) if *id == NO_RESOLUTION => {
            forced.retain(|hit| !is_objective(hit));
            frame.sub = TimingSub::Forced(std::mem::take(forced));
            act_agenda::end_scenario(cx.state, ScenarioEnding::NoResolution);
        }
        other => {
            return EngineOutcome::Rejected {
                reason: format!(
                    "ending choice: expected PickSingle of the objective or no resolution, got \
                     {other:?}"
                )
                .into(),
            };
        }
    }
    EngineOutcome::Done
}
