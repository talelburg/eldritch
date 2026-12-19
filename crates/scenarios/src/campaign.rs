//! What a campaign is: a small value naming its chaos bag and which scenario
//! comes next.
//!
//! The engine knows no campaign. What one carries between its scenarios is
//! [`CampaignRecord`](game_core::state::CampaignRecord)'s.

use game_core::scenario::{ScenarioEnding, ScenarioId};
use game_core::state::{CampaignLog, CampaignRecord, ChaosBag, ChaosToken, Difficulty};

/// One campaign, as a constant of its own module.
#[derive(Debug, Clone, Copy)]
pub struct Campaign {
    /// Its stable id.
    pub id: &'static str,
    /// Its printed name.
    pub name: &'static str,
    /// The tokens its guide puts in the chaos bag at Standard difficulty.
    /// TODO(#862): the other three difficulties' bags.
    pub standard_chaos_bag: &'static [ChaosToken],
    /// The scenario to play next, given the scenarios played so far, in order,
    /// and the campaign log. `None` once the campaign is over. The scenario it
    /// names may have no module yet, and then
    /// [`module_for`](crate::module_for) doesn't know it.
    pub next_scenario: fn(&[PlayedScenario], &CampaignLog) -> Option<ScenarioId>,
}

impl Campaign {
    /// The record of this campaign before anyone has played it, at Standard
    /// difficulty: the Standard bag, an empty log and no investigator.
    #[must_use]
    pub fn new_standard_record(&self) -> CampaignRecord {
        let bag = ChaosBag::new(self.standard_chaos_bag.iter().copied());
        CampaignRecord::new(Difficulty::Standard, bag)
    }
}

/// A scenario a campaign has finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayedScenario {
    /// Which scenario.
    pub scenario: ScenarioId,
    /// How it ended.
    pub ending: ScenarioEnding,
}
