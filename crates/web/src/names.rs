//! Display-name helpers for the web UI: resolve entity codes/ids to their
//! printed names, falling back to the raw code/id when unavailable.
//!
//! UI display only — never used for engine input.

use card_dsl::card_data::SkillKind;
use game_core::card_registry::CardRegistry;
use game_core::scenario::ScenarioId;
use game_core::state::CardCode;

/// Printed card name for `code` in `cards`, or the raw code when `cards` has
/// no metadata for it (an unimplemented-stub card).
pub fn card_name(cards: &CardRegistry, code: &CardCode) -> String {
    (cards.metadata_for)(code).map_or_else(|| code.to_string(), |m| m.name.clone())
}

/// A skill's name, capitalised to head a line: *"Combat vs 4"*.
#[must_use]
pub fn skill_name(skill: SkillKind) -> &'static str {
    match skill {
        SkillKind::Willpower => "Willpower",
        SkillKind::Intellect => "Intellect",
        SkillKind::Combat => "Combat",
        SkillKind::Agility => "Agility",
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
