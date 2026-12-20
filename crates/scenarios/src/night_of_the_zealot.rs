//! The Night of the Zealot campaign: its Standard chaos bag and the order of its
//! three scenarios.
//!
//! What it can record in its log is in [`cards::night_of_the_zealot_log`],
//! where the cards can name it too.

use game_core::scenario::ScenarioId;
use game_core::state::{CampaignLog, ChaosToken};

use crate::campaign::{Campaign, PlayedScenario};
use crate::{the_devourer_below, the_gathering, the_midnight_masks};

/// The Night of the Zealot.
pub const CAMPAIGN: Campaign = Campaign {
    id: "night-of-the-zealot",
    name: "Night of the Zealot",
    standard_chaos_bag: STANDARD_CHAOS_BAG,
    next_scenario,
};

/// The scenarios in the order they are played. Campaign guide, *The Ghouls
/// Hunger…*: *"While playing a campaign, the players advance from one scenario
/// to the next in sequential order"*.
const SCENARIOS: [&str; 3] = [
    the_gathering::SCENARIO.id,
    the_midnight_masks::SCENARIO.id,
    the_devourer_below::SCENARIO.id,
];

/// The first scenario not yet played. No ending and no note changes the order.
fn next_scenario(played: &[PlayedScenario], _log: &CampaignLog) -> Option<ScenarioId> {
    SCENARIOS
        .into_iter()
        .find(|id| played.iter().all(|p| p.scenario.as_str() != *id))
        .map(ScenarioId::new)
}

/// The Standard bag. Campaign guide, Campaign Setup step 4: *"Standard (I want a
/// challenge): +1, 0, 0, –1, –1, –1, –2, –2, –3, –4, \[skull\], \[skull\],
/// \[cultist\], \[tablet\], \[auto_fail\], \[elder_sign\]."*
const STANDARD_CHAOS_BAG: &[ChaosToken] = &[
    ChaosToken::Numeric(1),
    ChaosToken::Numeric(0),
    ChaosToken::Numeric(0),
    ChaosToken::Numeric(-1),
    ChaosToken::Numeric(-1),
    ChaosToken::Numeric(-1),
    ChaosToken::Numeric(-2),
    ChaosToken::Numeric(-2),
    ChaosToken::Numeric(-3),
    ChaosToken::Numeric(-4),
    ChaosToken::Skull,
    ChaosToken::Skull,
    ChaosToken::Cultist,
    ChaosToken::Tablet,
    ChaosToken::AutoFail,
    ChaosToken::ElderSign,
];

#[cfg(test)]
mod tests {
    use game_core::scenario::{ResolutionId, ScenarioEnding};
    use game_core::state::Difficulty;

    use super::*;

    /// The next scenario once `played` have been, in order.
    fn next(played: &[(&str, ScenarioEnding)]) -> Option<String> {
        let played: Vec<PlayedScenario> = played
            .iter()
            .map(|&(id, ending)| PlayedScenario {
                scenario: ScenarioId::new(id),
                ending,
            })
            .collect();
        (CAMPAIGN.next_scenario)(&played, &CampaignLog::default()).map(|id| id.as_str().to_owned())
    }

    #[test]
    fn the_three_scenarios_follow_each_other_and_then_the_campaign_is_over() {
        let r1 = ScenarioEnding::Resolution(ResolutionId::new(1));
        let none = ScenarioEnding::NoResolution;
        assert_eq!(next(&[]).as_deref(), Some("the-gathering"));
        assert_eq!(
            next(&[("the-gathering", none)]).as_deref(),
            Some("the-midnight-masks")
        );
        assert_eq!(
            next(&[("the-gathering", none), ("the-midnight-masks", r1)]).as_deref(),
            Some("the-devourer-below")
        );
        assert_eq!(
            next(&[
                ("the-gathering", none),
                ("the-midnight-masks", r1),
                ("the-devourer-below", r1)
            ]),
            None
        );
    }

    /// The bag's tokens in the order the guide prints them.
    #[test]
    fn a_new_standard_campaign_holds_the_printed_bag_and_an_empty_log() {
        let record = CAMPAIGN.new_standard_record();
        assert_eq!(record.difficulty(), Difficulty::Standard);
        let numbers = [1, 0, 0, -1, -1, -1, -2, -2, -3, -4].map(ChaosToken::Numeric);
        let symbols = [
            ChaosToken::Skull,
            ChaosToken::Skull,
            ChaosToken::Cultist,
            ChaosToken::Tablet,
            ChaosToken::AutoFail,
            ChaosToken::ElderSign,
        ];
        assert_eq!(
            record.chaos_bag().tokens,
            [numbers.as_slice(), symbols.as_slice()].concat()
        );
        assert!(record.log().notes().is_empty() && record.log().lists().is_empty());
        assert!(record.investigators().is_empty());
    }

    /// The names as the campaign guide heads its three parts, whether or not the
    /// scenario is built.
    #[test]
    fn the_three_scenarios_have_their_printed_names() {
        let names = ["the-gathering", "the-midnight-masks", "the-devourer-below"]
            .map(|id| crate::name_for(&ScenarioId::new(id)));
        assert_eq!(
            names,
            [
                Some("The Gathering"),
                Some("The Midnight Masks"),
                Some("The Devourer Below")
            ]
        );
    }

    /// A scenario the sequence names can be started only once it has a module.
    #[test]
    fn only_the_gathering_can_be_started() {
        let known = SCENARIOS.map(|id| crate::module_for(&ScenarioId::new(id)).is_some());
        assert_eq!(known, [true, false, false]);
    }
}
