//! Display names for the web UI: an entity code or id as its printed name, or
//! raw when it has none.
//!
//! It also words a skill test's outcome and an additional action's restriction.
//!
//! UI display only — never used for engine input.

use card_dsl::card_data::SkillKind;
use card_dsl::dsl::{AdditionalActionRestriction, CardFilter};
use game_core::card_registry::CardRegistry;
use game_core::event::{Event, FailureReason, SuccessReason};
use game_core::scenario::ScenarioId;
use game_core::state::CardCode;

/// Printed card name for `code` in `cards`, or the raw code when `cards` has
/// no metadata for it (an unimplemented-stub card).
pub fn card_name(cards: &CardRegistry, code: &CardCode) -> String {
    (cards.metadata_for)(code).map_or_else(|| code.to_string(), |m| m.name.clone())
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

/// How a test ended, in the words the event log's line and the panel's result
/// share: *"succeeded by 1"*, *"failed by 2 (auto-fail)"*. `None` for an event
/// that isn't a test's outcome. Pure.
#[must_use]
pub fn outcome_words(event: &Event) -> Option<String> {
    match event {
        Event::SkillTestSucceeded { reason, margin, .. } => {
            let note = match reason {
                SuccessReason::AutoSuccess => AUTO_SUCCESS_NOTE,
                SuccessReason::Total => "",
            };
            Some(format!("succeeded by {margin}{note}"))
        }
        Event::SkillTestFailed { reason, by, .. } => {
            let note = match reason {
                FailureReason::AutoFail => AUTO_FAIL_NOTE,
                FailureReason::Total => "",
            };
            Some(format!("failed by {by}{note}"))
        }
        _ => None,
    }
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
