//! Updating a campaign investigator's deck between scenarios: a check, which
//! compares the deck now on arkham.build with the one they have, then a
//! confirm, which gives them exactly the deck checked.
//!
//! The rules are [`CampaignPage`]'s, in its
//! [`check_update`](crate::campaign_page::CampaignPage::check_update) and
//! [`update_deck`](crate::campaign_page::CampaignPage::update_deck). The
//! [`DeckUpdate`] a check makes stays with the connection that asked for it,
//! and a [`CheckNumber`] ties each answer and each confirm to one check, so
//! nobody confirms a deck they weren't shown.
//!
//! [`CampaignPage`]: crate::campaign_page::CampaignPage

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use cards::decklist::Decklist;
use serde::{Deserialize, Serialize};

use crate::campaign_page::CampaignPageRefusal;
use crate::lobby::ImportedDeck;

/// Which check of its connection's a message is about: the client numbers its
/// checks, and the server echoes the number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CheckNumber(pub u64);

impl CheckNumber {
    /// The number of the check after this one.
    #[must_use]
    pub fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

/// A checked deck that a confirm can apply, as the server keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckUpdate {
    /// The deck checked.
    pub deck: ImportedDeck,
    /// As [`CheckedDeck::fixed_link`].
    pub fixed_link: bool,
    /// The investigator's decklist it was compared with: a confirm is refused
    /// once they have another.
    pub compared_with: Decklist,
}

impl DeckUpdate {
    /// What the account that asked for the check is shown of it.
    #[must_use]
    pub fn checked(&self) -> CheckedDeck {
        CheckedDeck {
            deck: self.deck.clone(),
            fixed_link: self.fixed_link,
            difference: DeckDifference::between(&self.compared_with, &self.deck.decklist),
        }
    }
}

/// The body of [`UpdateAnswer::Checked`]: the deck a check read, and what
/// confirming it would change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckedDeck {
    /// The deck, with its notes and warnings.
    pub deck: ImportedDeck,
    /// Whether the deck's link stays on this version, so an upgrade has
    /// another link: an `ArkhamDB` deck's, a published decklist's or an old
    /// share link. Pasted JSON has no link to stay anywhere.
    pub fixed_link: bool,
    /// How its cards differ from those the investigator has.
    pub difference: DeckDifference,
}

/// How one decklist's cards differ from another's: each card with the copies
/// added, and each with the copies removed.
///
/// It compares what a [`Decklist`] holds. So a reprint is the card it
/// reprints, and the cards the campaign supplies are never in it: the import
/// leaves out basic weaknesses and Lita Chantler 01117. A signature card is
/// the list's own, so one the new list drops is removed.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DeckDifference {
    /// The cards the new list holds more copies of, with how many more.
    pub added: BTreeMap<CardCode, u32>,
    /// The cards the new list holds fewer copies of, with how many fewer.
    pub removed: BTreeMap<CardCode, u32>,
}

impl DeckDifference {
    /// What going from `old` to `new` adds and removes.
    fn between(old: &Decklist, new: &Decklist) -> Self {
        Self {
            added: more_copies(new, old),
            removed: more_copies(old, new),
        }
    }
}

/// The cards `list` holds more copies of than `other`, with how many more.
fn more_copies(list: &Decklist, other: &Decklist) -> BTreeMap<CardCode, u32> {
    list.cards
        .iter()
        .filter_map(|(code, count)| {
            let more = count.saturating_sub(other.cards.get(code).copied().unwrap_or_default());
            (more > 0).then(|| (code.clone(), more))
        })
        .collect()
}

/// The body of [`ServerMessage::DeckUpdate`](crate::ServerMessage::DeckUpdate):
/// what the check, or the confirm of it, came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateAnswer {
    /// The check read a deck that can be confirmed. Nothing is stored.
    Checked(CheckedDeck),
    /// The confirmed deck is the investigator's. The page holding it was sent
    /// before this.
    Confirmed,
    /// The check or the confirm was refused, and there is nothing to confirm:
    /// the investigator keeps the deck they have.
    Refused(CampaignPageRefusal),
}
