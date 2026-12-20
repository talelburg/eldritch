//! The scenario result: what a finished scenario leaves beside the
//! [campaign record](super::campaign).

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use serde::{Deserialize, Serialize};

use crate::state::InvestigatorId;

/// What one scenario leaves beside the campaign record: what each
/// investigator's experience was counted from, and the cards its resolution
/// offered.
///
/// It is no part of the record, which carries only what goes from one scenario
/// to the next. How the scenario ended is
/// [`GameState::ending`](crate::state::GameState::ending), and isn't repeated
/// here. [`GameState`](crate::state::GameState) holds one from creation, empty,
/// and only the engine writes it, so the mutators are crate-private.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ScenarioResult {
    experience: BTreeMap<InvestigatorId, EarnedExperience>,
    offers: Vec<Offer>,
}

/// A card a resolution lets an investigator add to their deck, not yet accepted
/// or declined.
///
/// It is nobody's earned card: the campaign asks about it once the scenario is
/// over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    /// The card offered.
    pub card: CardCode,
    /// Who may add it, or `None` when the guide has the group choose, as The
    /// Gathering's Resolution 3 does: *"choose an investigator to earn the Lita
    /// Chantler card."*
    #[serde(deserialize_with = "crate::wire::required_option")]
    pub investigator: Option<InvestigatorId>,
}

/// The experience one investigator earned from the scenario.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EarnedExperience {
    /// What it was counted from, in the order to show it: the victory cards,
    /// then the adjustments in the order they were made. Before the count it
    /// holds only the adjustments made so far.
    pub lines: Vec<ExperienceLine>,
    /// The sum of the lines, or 0 when they come to less. It is 0 until the
    /// scenario's end, when the experience is counted.
    pub total: u32,
}

/// One thing an investigator's experience was counted from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExperienceLine {
    /// A card in the victory display.
    VictoryCard {
        /// The card.
        code: CardCode,
        /// Its printed victory value.
        victory: u8,
    },
    /// A bonus or a penalty.
    Adjustment {
        /// What gave it.
        source: AdjustmentSource,
        /// How much experience it adds, or takes when negative.
        amount: i8,
    },
}

/// What adjusted an investigator's experience.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdjustmentSource {
    /// The scenario's resolution.
    Resolution,
    /// The card with this code. TODO(#1062): the exit that names one. No line
    /// does until then.
    Card(CardCode),
}

impl ExperienceLine {
    /// The experience the line adds, or takes when negative.
    #[must_use]
    pub fn amount(&self) -> i32 {
        match self {
            Self::VictoryCard { victory, .. } => i32::from(*victory),
            Self::Adjustment { amount, .. } => i32::from(*amount),
        }
    }
}

impl ScenarioResult {
    /// What each investigator's experience was counted from. An investigator
    /// with no line has no entry.
    #[must_use]
    pub fn experience(&self) -> &BTreeMap<InvestigatorId, EarnedExperience> {
        &self.experience
    }

    /// The cards the resolution offered, in the order it offered them.
    #[must_use]
    pub fn offers(&self) -> &[Offer] {
        &self.offers
    }

    /// Keep `offer`, after those already made.
    pub(crate) fn add_offer(&mut self, offer: Offer) {
        self.offers.push(offer);
    }

    /// Adjust the experience `investigator` will earn by `amount`, as a line of
    /// its own.
    pub(crate) fn adjust_experience(
        &mut self,
        investigator: InvestigatorId,
        source: AdjustmentSource,
        amount: i8,
    ) {
        self.experience
            .entry(investigator)
            .or_default()
            .lines
            .push(ExperienceLine::Adjustment { source, amount });
    }

    /// Count the experience of `investigator`, who earns every line of
    /// `victory_cards` beside their own adjustments. The sum is floored at 0
    /// once, over all the lines. Returns the total, or `None` when they have no
    /// line. Call it once per investigator: each call adds `victory_cards`
    /// again.
    pub(crate) fn count_experience(
        &mut self,
        investigator: InvestigatorId,
        victory_cards: &[ExperienceLine],
    ) -> Option<u32> {
        if victory_cards.is_empty() && !self.experience.contains_key(&investigator) {
            return None;
        }
        let earned = self.experience.entry(investigator).or_default();
        earned.lines.splice(0..0, victory_cards.iter().cloned());
        let sum: i32 = earned.lines.iter().map(ExperienceLine::amount).sum();
        earned.total = sum.max(0).unsigned_abs();
        Some(earned.total)
    }
}
