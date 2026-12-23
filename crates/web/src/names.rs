//! Display names for the web UI: an entity code or id as its printed name, or
//! raw when it has none.
//!
//! It also words a scenario's ending, a campaign's, a skill test's outcome and an additional
//! action's restriction.
//!
//! UI display only — never used for engine input.

use card_dsl::card_data::{CardCode, CardKind, SkillKind};
use card_dsl::dsl::{AdditionalActionRestriction, CardFilter, Determination};
use game_core::card_registry::CardRegistry;
use game_core::event::{Event, FailureReason, SuccessReason};
use game_core::scenario::{ScenarioEnding, ScenarioId};
use game_core::state::{Difficulty, ResolvedTest};
use protocol::{CampaignReading, HowItEnded};

/// Printed card name for `code` in `cards`, or the raw code when `cards` has
/// no metadata for it (an unimplemented-stub card).
pub fn card_name(cards: &CardRegistry, code: &CardCode) -> String {
    cards
        .metadata_for(code)
        .map_or_else(|| code.to_string(), |m| m.name.clone())
}

/// [`card_name`], with the card's level as [`with_level`] adds it.
pub fn card_name_with_level(cards: &CardRegistry, code: &CardCode) -> String {
    with_level(cards, code, card_name(cards, code))
}

/// `name`, the name of the card `code`, with the card's level after it when it
/// has one above 0, which tells Magnifying Glass 01030 from *"Magnifying Glass
/// (1)"* 01040.
#[must_use]
pub fn with_level(cards: &CardRegistry, code: &CardCode, name: String) -> String {
    let level = cards.metadata_for(code).and_then(|meta| match &meta.kind {
        CardKind::Asset { xp, .. } | CardKind::Event { xp, .. } | CardKind::Skill { xp, .. } => *xp,
        _ => None,
    });
    match level {
        Some(level) if level > 0 => format!("{name} ({level})"),
        _ => name,
    }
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
    match how {
        HowItEnded::ByThePlayers => "Ended by the players",
        HowItEnded::SequenceOver {
            reading: CampaignReading::Won,
            ..
        } => "Won",
        HowItEnded::SequenceOver {
            reading: CampaignReading::Survived,
            ..
        } => "Survived",
        HowItEnded::SequenceOver {
            reading: CampaignReading::Lost,
            ..
        }
        | HowItEnded::NobodyCanPlay => "Lost",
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
