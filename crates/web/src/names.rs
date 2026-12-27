//! Display names for the web UI: a scenario's or a campaign's id as its printed
//! name, or raw when it has none. A card's is [`protocol::card_names`]'s.
//!
//! It also words a scenario's ending, a campaign's, a skill test's outcome, a
//! waiting test and an additional action's restriction.
//!
//! UI display only — never used for engine input.

use card_dsl::card_data::{CardCode, SkillKind};
use card_dsl::dsl::{AdditionalActionRestriction, CardFilter, Determination};
use game_core::event::{Event, FailureReason, SkillTestWait, SuccessReason};
use game_core::scenario::{ScenarioEnding, ScenarioId};
use game_core::state::{Difficulty, ResolvedTest};
use protocol::{card_names, CampaignReading, HowItEnded};

/// A skill's name, capitalised to head a line: *"Combat 5: printed 4, Beat Cop
/// +1"*.
#[must_use]
pub fn skill_name(skill: SkillKind) -> &'static str {
    match skill {
        SkillKind::Willpower => "Willpower",
        SkillKind::Intellect => "Intellect",
        SkillKind::Combat => "Combat",
        SkillKind::Agility => "Agility",
    }
}

/// What marks an automatic success, wherever the client words an outcome.
pub const AUTO_SUCCESS_NOTE: &str = " (auto-success)";

/// What marks an automatic failure, wherever the client words an outcome.
pub const AUTO_FAIL_NOTE: &str = " (auto-fail)";

/// How a test ended, in the words the event log's line says it: *"succeeded by
/// 1"*, *"failed by 2 (auto-fail)"*. `None` for an event that isn't a test's
/// outcome. Pure.
#[must_use]
pub fn outcome_words(event: &Event) -> Option<String> {
    match event {
        Event::SkillTestSucceeded { reason, margin, .. } => Some(succeeded_words(
            *margin,
            matches!(reason, SuccessReason::AutoSuccess),
        )),
        Event::SkillTestFailed { reason, by, .. } => {
            Some(failed_words(*by, matches!(reason, FailureReason::AutoFail)))
        }
        _ => None,
    }
}

/// How a test ended, from the final verdict stored on it, in the words its
/// logged event says it in ([`outcome_words`]). The panel's result part shows
/// it. Pure.
#[must_use]
pub fn verdict_words(verdict: &ResolvedTest) -> String {
    match verdict.failed_by() {
        None => succeeded_words(
            verdict.margin,
            verdict.determination == Some(Determination::AutomaticSuccess),
        ),
        Some(by) => failed_words(
            by,
            verdict.determination == Some(Determination::AutomaticFailure),
        ),
    }
}

fn succeeded_words(margin: impl std::fmt::Display, automatic: bool) -> String {
    let note = if automatic { AUTO_SUCCESS_NOTE } else { "" };
    format!("succeeded by {margin}{note}")
}

fn failed_words(by: impl std::fmt::Display, automatic: bool) -> String {
    let note = if automatic { AUTO_FAIL_NOTE } else { "" };
    format!("failed by {by}{note}")
}

/// That the test of the card `code` is waiting, and for what: *"Arkham Woods'
/// test waits until this action is finished"*. With no card to name, it is *"A
/// skill test"*. Pure.
#[must_use]
pub fn waiting_test_words(code: Option<&CardCode>, until: SkillTestWait) -> String {
    let test = code.map_or_else(
        || "A skill test".to_owned(),
        |code| {
            let name = card_names::card_name(&cards::REGISTRY, code);
            let possessive = if name.ends_with('s') { "'" } else { "'s" };
            format!("{name}{possessive} test")
        },
    );
    let over = match until {
        SkillTestWait::Action => "this action",
        SkillTestWait::Test => "this skill test",
    };
    format!("{test} waits until {over} is finished")
}

/// What a restricted additional action may be used on, in the client's words.
/// Daisy Walker 01002's reads `only for action abilities on Tome cards`.
#[must_use]
pub fn restriction_words(restriction: &AdditionalActionRestriction) -> String {
    match restriction {
        AdditionalActionRestriction::ActivatedAbilityOn(CardFilter {
            trait_: Some(trait_name),
            kind: None,
            non_weakness: false,
        }) => format!("only for action abilities on {trait_name} cards"),
        AdditionalActionRestriction::ActivatedAbilityOn(_) => {
            "only for certain action abilities".to_owned()
        }
    }
}

/// How a scenario ended, in the client's words: "Resolution 1", or "No
/// resolution reached".
///
/// The resolution overlay shows the campaign guide's own heading instead, where
/// the scenario's module carries one. This names the ending rather than declaring a win or a
/// loss (`docs/adr/0012-a-scenario-ends-at-a-resolution-point-or-at-none.md`).
#[must_use]
pub fn ending_title(ending: ScenarioEnding) -> String {
    match ending {
        ScenarioEnding::Resolution(resolution) => resolution.to_string(),
        ScenarioEnding::NoResolution => "No resolution reached".to_owned(),
    }
}

/// [`ending_title`], as it reads after a colon: "no resolution reached".
#[must_use]
pub fn ending_in_a_sentence(ending: ScenarioEnding) -> String {
    match ending {
        ScenarioEnding::Resolution(_) => ending_title(ending),
        ScenarioEnding::NoResolution => "no resolution reached".to_owned(),
    }
}

/// How an ended campaign ended, in one word where there is one: "Won", "Lost",
/// "Survived" or "Ended by the players".
#[must_use]
pub fn how_it_ended(how: HowItEnded) -> &'static str {
    match how.reading() {
        None => "Ended by the players",
        Some(CampaignReading::Won) => "Won",
        Some(CampaignReading::Lost) => "Lost",
        Some(CampaignReading::Survived) => "Survived",
    }
}

/// The printed name of the scenario `id`, or the raw id for a scenario
/// `scenarios` doesn't know.
#[must_use]
pub fn scenario_name(id: &ScenarioId) -> &str {
    scenarios::name_for(id).unwrap_or(id.as_str())
}

/// The printed name of the campaign `id`, or the raw id for a campaign
/// `scenarios` doesn't know.
#[must_use]
pub fn campaign_name(id: &str) -> &str {
    scenarios::campaign_for(id).map_or(id, |campaign| campaign.name)
}

/// The difficulty's name.
#[must_use]
pub fn difficulty_name(difficulty: Difficulty) -> &'static str {
    match difficulty {
        Difficulty::Easy => "Easy",
        Difficulty::Standard => "Standard",
        Difficulty::Hard => "Hard",
        Difficulty::Expert => "Expert",
    }
}
