//! Display names for the web UI: an entity code or id as its printed name, or
//! raw when it has none.
//!
//! It also words a skill test's outcome and an additional action's restriction.
//!
//! UI display only — never used for engine input.

use card_dsl::card_data::{CardCode, SkillKind};
use card_dsl::dsl::{AdditionalActionRestriction, CardFilter, Determination};
use game_core::card_registry::CardRegistry;
use game_core::event::{Event, FailureReason, SuccessReason};
use game_core::scenario::ScenarioId;
use game_core::state::ResolvedTest;

/// Printed card name for `code` in `cards`, or the raw code when `cards` has
/// no metadata for it (an unimplemented-stub card).
pub fn card_name(cards: &CardRegistry, code: &CardCode) -> String {
    cards
        .metadata_for(code)
        .map_or_else(|| code.to_string(), |m| m.name.clone())
}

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

/// The display name of the scenario `id`, or the raw id for a scenario this
/// client has no name for.
#[must_use]
pub fn scenario_name(id: &ScenarioId) -> &str {
    match id.as_str() {
        "the-gathering" => "The Gathering",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use cards::REGISTRY;
    use game_core::test_support::TEST_REGISTRY;

    use super::*;

    #[test]
    fn card_name_returns_printed_name_with_registry() {
        assert_eq!(
            card_name(&REGISTRY, &CardCode::new("01030")),
            "Magnifying Glass"
        );
    }

    #[test]
    fn card_name_falls_back_to_code_for_unknown() {
        // Unknown code ⇒ no metadata ⇒ the raw code is shown.
        assert_eq!(card_name(&TEST_REGISTRY, &CardCode::new("99999")), "99999");
    }
}
