//! The skill-test panel's step ladder: which of the rules' skill-test steps
//! the in-flight test is at, and which player window is open.
//!
//! Appendix II, *Skill Test Timing*
//! (`data/rules-reference/rules/Appendix_II_Timing_and_Gameplay.md`) numbers
//! eight steps, ST.1 to ST.8, with a player window after each of the first
//! two. The ladder shows one rung per step and lights the step the engine's
//! [`SkillTestPosition`] reads; the line under it says what is happening
//! there, in [`step_label`]'s words. The collapsed panel's pill shows the same
//! line.

use game_core::engine::{EngineOutcome, Responder};
use game_core::state::{InvestigatorId, SkillTestPosition};
use leptos::prelude::*;

use crate::store::{self, ClientState};

/// The in-flight test's position, or `None` while no test is in flight. Pure.
#[must_use]
pub fn position(state: &ClientState) -> Option<SkillTestPosition> {
    SkillTestPosition::of(state.game.as_ref()?)
}

/// The line naming where the in-flight test stands. Pure; the ladder and the
/// collapsed panel's pill both show it.
///
/// It names an open player window (*"Player window before commits"*), whose
/// commit is being asked at ST.2 (*"ST.2 — Daisy Walker is committing"*), or
/// otherwise the step's own name (*"ST.6 — Determine success/failure"*).
/// `None` while no test is in flight.
///
/// Whose commit it is comes from the live prompt's responder: a helper's
/// commit is addressed to the helper, the performer's to the performer.
#[must_use]
pub fn step_label(state: &ClientState) -> Option<String> {
    let position = position(state)?;
    Some(match position {
        SkillTestPosition::WindowBeforeCommits => "Player window before commits".to_string(),
        SkillTestPosition::WindowBeforeToken => {
            "Player window before the token is revealed".to_string()
        }
        SkillTestPosition::CommitCards => match committer(state) {
            Some(id) => format!("ST.2 — {} is committing", state.investigator_name(id)),
            None => format!("ST.2 — {}", step_name(position)),
        },
        _ => format!("ST.{} — {}", position.step(), step_name(position)),
    })
}

/// The investigator the live prompt is addressed to, when it is one alone.
fn committer(state: &ClientState) -> Option<InvestigatorId> {
    match &state.outcome {
        Some(EngineOutcome::AwaitingInput { request }) => match request.responder {
            Responder::Investigator(id) => Some(id),
            _ => None,
        },
        _ => None,
    }
}

/// The name of the rules step `position` is at or follows, shortened from
/// Appendix II's.
fn step_name(position: SkillTestPosition) -> &'static str {
    match position {
        SkillTestPosition::DetermineSkill | SkillTestPosition::WindowBeforeCommits => {
            "Determine skill of test"
        }
        SkillTestPosition::CommitCards | SkillTestPosition::WindowBeforeToken => "Commit cards",
        SkillTestPosition::RevealToken => "Reveal chaos token",
        SkillTestPosition::ResolveSymbol => "Resolve chaos symbol effects",
        SkillTestPosition::DetermineSkillValue => "Determine modified skill value",
        SkillTestPosition::DetermineResult => "Determine success/failure",
        SkillTestPosition::ApplyResults => "Apply skill test results",
        SkillTestPosition::TestEnds => "Skill test ends",
    }
}

/// The ladder: one rung per rules step, the test's step lit, and the
/// [`step_label`] line under it. Renders nothing while no test is in flight.
#[component]
pub fn StepLadder() -> impl IntoView {
    let store = store::use_store();
    let lit = Memo::new(move |_| store.with(position).map(SkillTestPosition::step));
    let label = move || store.with(step_label);
    let rungs = (1..=8u8)
        .map(|n| {
            view! {
                <li class="stp-rung" class:lit=move || lit.get() == Some(n)>
                    {format!("ST.{n}")}
                </li>
            }
        })
        .collect_view();
    view! {
        <ol class="stp-ladder">{rungs}</ol>
        <p class="stp-step">{label}</p>
    }
}
