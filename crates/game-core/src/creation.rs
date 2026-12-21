//! What a game is created from, and why it can't be.
//!
//! [`start_game`](crate::engine::start_game) takes a [`CreationInputs`] and
//! gives the game at its first mulligan, or a [`StartRefusal`].

use std::error::Error;
use std::fmt;

use card_dsl::card_data::CardCode;
use serde::{Deserialize, Serialize};

use crate::action::RosterEntry;
use crate::scenario::ScenarioId;
use crate::state::CampaignRecord;

/// Everything a game is created from: what the campaign carries into the
/// scenario, what the group decided, and the seed of every random draw.
///
/// Equal inputs under the same registries start equal games, so a host keeps
/// this value and starts the game from it again to rebuild it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreationInputs {
    /// The scenario to play.
    pub scenario_id: ScenarioId,
    /// The seed of the game's RNG.
    pub seed: u64,
    /// Who plays, each with their complete deck, in seating order.
    pub roster: Vec<RosterEntry>,
    /// The index in [`roster`](Self::roster) of the lead investigator.
    /// Appendix III step 3: *"Choose one of those investigators to be the lead
    /// investigator for this game."*
    pub lead: usize,
    /// Whether the engine pauses for players to acknowledge what happened:
    /// [`GameState::interactive_acknowledge`](crate::state::GameState::interactive_acknowledge).
    pub interactive_acknowledge: bool,
    /// The campaign so far. The game's chaos bag starts as a copy of the
    /// record's, and an investigator with no entry in it gets a blank one.
    pub campaign_record: CampaignRecord,
    /// The weakness pool less the basic weaknesses the campaign record keeps
    /// for every investigator still alive, one code per copy. Nothing reads
    /// them yet.
    pub remaining_weakness_pool: Vec<CardCode>,
}

/// Why [`start_game`](crate::engine::start_game) refused its inputs. No game
/// exists then, so there is no state to hand back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartRefusal {
    /// No scenario module is registered under the inputs' id.
    UnknownScenario(ScenarioId),
    /// The roster can't be seated. The reason reads to a player, and names the
    /// investigator or the cards at fault.
    Seating(String),
}

impl fmt::Display for StartRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownScenario(id) => write!(f, "unknown scenario: {}", id.as_str()),
            Self::Seating(reason) => write!(f, "seating rejected: {reason}"),
        }
    }
}

impl Error for StartRefusal {}
