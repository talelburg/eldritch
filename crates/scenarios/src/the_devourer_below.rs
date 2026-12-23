//! The Devourer Below (Night of the Zealot, scenario 3), a stub that knows only
//! how each of its endings ends the campaign.

use game_core::scenario::ScenarioEnding;

use crate::campaign::CampaignReading;
use crate::Scenario;

/// The Devourer Below. TODO(#1689): its module.
pub const SCENARIO: Scenario = Scenario {
    id: "the-devourer-below",
    name: "The Devourer Below",
    resolutions: 3,
    module: None,
};

/// How the campaign ended, by what the campaign guide prints for `ending`: *"The
/// investigators win!"* for Resolutions 1 and 2, *"The investigators have
/// survived, but their actions weigh heavily on their consciences."* for
/// Resolution 3, and *"The investigators lose."* if no resolution was reached.
///
/// # Panics
///
/// On any other resolution, which the guide doesn't print. Nothing stores one: a
/// stub can't be started, and a dev campaign refuses an ending past
/// [`SCENARIO`]'s `resolutions`. TODO(#1689): the test that the module's cards
/// reach only these.
pub(crate) fn reading(ending: ScenarioEnding) -> CampaignReading {
    match ending {
        ScenarioEnding::Resolution(resolution) => match resolution.number() {
            1 | 2 => CampaignReading::Won,
            3 => CampaignReading::Survived,
            _ => unreachable!("reading: The Devourer Below has no {resolution}"),
        },
        ScenarioEnding::NoResolution => CampaignReading::Lost,
    }
}
