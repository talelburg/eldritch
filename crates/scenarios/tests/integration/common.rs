//! What this binary's tests of The Gathering start from.

use game_core::action::RosterEntry;
use game_core::creation::CreationInputs;
use game_core::scenario::ScenarioId;
use game_core::state::{CampaignRecord, ChaosBag, ChaosToken, Difficulty};
use game_core::test_support::stock_inputs;
use scenarios::{night_of_the_zealot, the_gathering};

/// The creation inputs that start The Gathering with `roster`, in a new
/// Standard campaign: the Standard bag, seed 0, the first seat leading and the
/// acknowledge flag off.
pub(crate) fn gathering_inputs(roster: Vec<RosterEntry>) -> CreationInputs {
    CreationInputs {
        scenario_id: ScenarioId::new(the_gathering::ID),
        campaign_record: night_of_the_zealot::CAMPAIGN.new_standard_record(),
        ..stock_inputs(roster)
    }
}

/// [`gathering_inputs`] with a chaos bag of one `0` token, so every skill test
/// resolves predictably.
pub(crate) fn gathering_inputs_with_a_zero_bag(roster: Vec<RosterEntry>) -> CreationInputs {
    let bag = ChaosBag::new([ChaosToken::Numeric(0)]);
    CreationInputs {
        campaign_record: CampaignRecord::new(Difficulty::Standard, bag),
        ..gathering_inputs(roster)
    }
}
