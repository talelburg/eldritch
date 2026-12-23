//! The Night of the Zealot campaign: its introduction, its Standard chaos bag and
//! the order of its three scenarios.
//!
//! What it can record in its log is in [`cards::night_of_the_zealot_log`],
//! where the cards can name it too.

use cards::night_of_the_zealot_log;
use game_core::scenario::{GuideLine, Passage, ScenarioId};
use game_core::state::{CampaignLog, ChaosToken};

use crate::campaign::{Campaign, NextScenario, PlayedScenario};
use crate::{the_devourer_below, the_gathering, the_midnight_masks};

/// The Night of the Zealot.
pub const CAMPAIGN: Campaign = Campaign {
    id: "night-of-the-zealot",
    name: "Night of the Zealot",
    standard_chaos_bag: STANDARD_CHAOS_BAG,
    introduction: Some(INTRODUCTION),
    notes: night_of_the_zealot_log::NOTES,
    lists: night_of_the_zealot_log::LISTS,
    next_scenario,
};

/// Campaign guide, *The Ghouls Hunger…* and *Campaign Setup*. All four
/// difficulties' bags are here, though only Standard can be played.
const INTRODUCTION: Passage = &[
    GuideLine::Heading("The Ghouls Hunger…"),
    GuideLine::Paragraph(
        "*Friday, September 18, 1925. Arkham, Massachusetts. It is the end of a long and \
         abnormally hot summer. The first hints of autumn beckon, but a heavy heat persists, \
         relentless. A silent, unspoken anger grips the town. Tempers are short, and in the last \
         week alone there have been numerous reports of townspeople coming to heated, violent \
         blows with one another over simple misunderstandings.*",
    ),
    GuideLine::Paragraph(
        "*And now, a call from James Hankerson. He claims to have found a dismembered body in his \
         barn.*",
    ),
    GuideLine::Paragraph(
        "*Blaming the weather would be too easy. There is something wrong with this town, and not \
         a whole lot this old soothsayer can do to stop the slide. My auguries indicate a small \
         group of investigators will soon take note of these strange happenings and set forth to \
         make things right. I’ll be watching their progress…but I won’t be holding my breath.*",
    ),
    GuideLine::Paragraph(
        "*Night of the Zealot* is a campaign for *Arkham Horror: The Card Game* for 1–4 players. \
         It consists of the following scenarios: “The Gathering,” “The Midnight Masks,” and “The \
         Devourer Below.” The cards for each of these scenarios can be found in the *Arkham \
         Horror: The Card Game* core set.",
    ),
    GuideLine::Paragraph(
        "While playing a campaign, the players advance from one scenario to the next in \
         sequential order, with the results of their performance and their decisions in each \
         scenario carrying over to influence the next. Additionally, as the players advance \
         through the story, they earn experience, which they can use to purchase new cards or \
         upgrade existing cards for their deck.",
    ),
    GuideLine::Heading("Campaign Setup"),
    GuideLine::Paragraph(
        "To set up the *Night of the Zealot* campaign, perform the following steps in order.",
    ),
    GuideLine::Step(
        "**1. Choose investigator(s).** Each player chooses a different investigator to play and \
         records his or her choice in the Campaign Log.",
    ),
    GuideLine::Step(
        "**2. Each player assembles his or her investigator deck.** The full rules for deck \
         customization can be found on page 8 of the Rules Reference.",
    ),
    GuideLine::Step(
        "**3. Choose difficulty level.** There are four levels of difficulty in *Arkham Horror: \
         The Card Game*: Easy, Standard, Hard, and Expert. The players decide which difficulty \
         best suits their group, and they keep this difficulty for the duration of the campaign.",
    ),
    GuideLine::Step(
        "**4. Assemble the campaign chaos bag.** Place the chaos tokens indicated below into the \
         chaos bag, and return the other chaos tokens to the game box.",
    ),
    GuideLine::SubBullet(
        "**Easy (*I want to experience the story*):** +1, +1, 0, 0, 0, –1, –1, –1, –2, –2, \
         [skull], [skull], [cultist], [tablet], [auto_fail], [elder_sign].",
    ),
    GuideLine::SubBullet(
        "**Standard (*I want a challenge*):** +1, 0, 0, –1, –1, –1, –2, –2, –3, –4, [skull], \
         [skull], [cultist], [tablet], [auto_fail], [elder_sign].",
    ),
    GuideLine::SubBullet(
        "**Hard (*I want a true nightmare*):** 0, 0, 0, –1, –1, –2, –2, –3, –3, –4, –5, [skull], \
         [skull], [cultist], [tablet], [auto_fail], [elder_sign].",
    ),
    GuideLine::SubBullet(
        "**Expert (*I want Arkham Horror*):** 0, –1, –1, –2, –2, –3, –3, –4, –4, –5, –6, –8, \
         [skull], [skull], [cultist], [tablet], [auto_fail], [elder_sign].",
    ),
    GuideLine::Paragraph("Players are now ready to set up Part I: The Gathering."),
];

/// The scenarios in the order they are played. Campaign guide, *The Ghouls
/// Hunger…*: *"While playing a campaign, the players advance from one scenario
/// to the next in sequential order"*.
const SCENARIOS: [&str; 3] = [
    the_gathering::SCENARIO.id,
    the_midnight_masks::SCENARIO.id,
    the_devourer_below::SCENARIO.id,
];

/// The first scenario not yet played, and once all three are, the campaign is
/// over as The Devourer Below's ending reads. No ending and no note changes the
/// order.
fn next_scenario(played: &[PlayedScenario], _log: &CampaignLog) -> NextScenario {
    let ending_of = |id: &str| {
        let played = played.iter().find(|p| p.scenario.as_str() == id)?;
        Some(played.ending)
    };
    if let Some(next) = SCENARIOS.into_iter().find(|id| ending_of(id).is_none()) {
        return NextScenario::Play(ScenarioId::new(next));
    }
    let last = ending_of(the_devourer_below::SCENARIO.id)
        .expect("next_scenario: every scenario of SCENARIOS is played");
    NextScenario::Over(the_devourer_below::reading(last))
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
    use crate::campaign::CampaignReading;

    /// What the sequence says once `played` have been, in order.
    fn after(played: &[(&str, ScenarioEnding)]) -> NextScenario {
        let played: Vec<PlayedScenario> = played
            .iter()
            .map(|&(id, ending)| PlayedScenario {
                scenario: ScenarioId::new(id),
                ending,
            })
            .collect();
        (CAMPAIGN.next_scenario)(&played, &CampaignLog::default())
    }

    /// Resolution `n`.
    fn resolution(n: u8) -> ScenarioEnding {
        ScenarioEnding::Resolution(ResolutionId::new(n))
    }

    #[test]
    fn the_three_scenarios_follow_each_other() {
        let play = |id| NextScenario::Play(ScenarioId::new(id));
        let none = ScenarioEnding::NoResolution;
        assert_eq!(after(&[]), play("the-gathering"));
        assert_eq!(
            after(&[("the-gathering", none)]),
            play("the-midnight-masks")
        );
        assert_eq!(
            after(&[
                ("the-gathering", none),
                ("the-midnight-masks", resolution(1))
            ]),
            play("the-devourer-below")
        );
    }

    /// By what the guide prints for each of The Devourer Below's endings,
    /// whatever the first two scenarios came to: *"The investigators win!"* for
    /// Resolutions 1 and 2, *"The investigators lose."* for no resolution, and
    /// *"The investigators have survived, but their actions weigh heavily on
    /// their consciences."* for Resolution 3.
    #[test]
    fn after_the_devourer_below_the_campaign_is_over_and_its_ending_says_how() {
        for (ending, reading) in [
            (resolution(1), CampaignReading::Won),
            (resolution(2), CampaignReading::Won),
            (ScenarioEnding::NoResolution, CampaignReading::Lost),
            (resolution(3), CampaignReading::Survived),
        ] {
            assert_eq!(
                after(&[
                    ("the-gathering", ScenarioEnding::NoResolution),
                    ("the-midnight-masks", resolution(1)),
                    ("the-devourer-below", ending),
                ]),
                NextScenario::Over(reading),
                "{ending:?}"
            );
        }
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
