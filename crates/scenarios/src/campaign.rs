//! What a campaign is: a small value naming its chaos bag, its introduction and
//! which scenario comes next.
//!
//! The engine knows no campaign. What one carries between its scenarios is
//! [`CampaignRecord`]'s.

use game_core::scenario::{Passage, ScenarioEnding, ScenarioId};
use game_core::state::{
    CampaignListName, CampaignLog, CampaignNote, CampaignRecord, ChaosBag, ChaosToken, Difficulty,
};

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
    /// The **campaign introduction**: what its guide prints before its first
    /// scenario, verbatim, or `None` for a campaign that has none.
    pub introduction: Option<Passage>,
    /// Every note its scenarios can record in the campaign log.
    pub notes: &'static [CampaignNote],
    /// Every named list of cards its campaign log has.
    pub lists: &'static [CampaignListName],
    /// The campaign's sequence: what comes next, given the scenarios played so
    /// far, in order, and the campaign log.
    pub next_scenario: fn(&[PlayedScenario], &CampaignLog) -> NextScenario,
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

/// What a campaign's sequence says comes after the scenarios it has played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NextScenario {
    /// This scenario, which may be a stub ([`Scenario`](crate::Scenario)) that
    /// can't be started.
    Play(ScenarioId),
    /// None: the campaign is over, and its last ending reads so.
    Over(CampaignReading),
}

/// What a campaign's guide says of its last scenario's ending: whether the
/// investigators won, lost or survived the campaign. Read from the ending each
/// time, and stored nowhere (ADR 0012).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampaignReading {
    /// The investigators won.
    Won,
    /// The investigators lost.
    Lost,
    /// The investigators neither won nor lost, but survived.
    Survived,
}

/// A scenario a campaign has finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayedScenario {
    /// Which scenario.
    pub scenario: ScenarioId,
    /// How it ended.
    pub ending: ScenarioEnding,
}
