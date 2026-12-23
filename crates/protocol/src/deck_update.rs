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
    /// How it differs from the deck the investigator has.
    pub difference: DeckDifference,
}

/// How one decklist differs from another: each card with the copies added, each
/// with the copies removed, and the taboo list if it changes.
///
/// The list counts because the same cards may play differently on another one.
/// The default is no difference.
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
    /// The taboo list each is built on, or `None` if it is the same one, or
    /// none for both.
    pub taboo: Option<TabooListChange>,
}

/// The change from one decklist's taboo list to another's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabooListChange {
    /// The number of the old decklist's taboo list, if it is on one.
    pub from: Option<u32>,
    /// The number of the new decklist's, if it is on one.
    pub to: Option<u32>,
}

impl DeckDifference {
    /// What going from `old` to `new` changes.
    fn between(old: &Decklist, new: &Decklist) -> Self {
        Self {
            added: more_copies(new, old),
            removed: more_copies(old, new),
            taboo: (old.taboo != new.taboo).then_some(TabooListChange {
                from: old.taboo,
                to: new.taboo,
            }),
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

#[cfg(test)]
mod tests {
    use cards::impls::{knife, roland_banks};

    use super::*;
    use crate::fixtures;

    /// What a check says of going from [`fixtures::deck`] on the taboo list
    /// `from`, to `cards` on `to`.
    fn difference(
        from: Option<u32>,
        to: Option<u32>,
        cards: &BTreeMap<CardCode, u32>,
    ) -> DeckDifference {
        let mut deck = fixtures::deck(roland_banks::CODE);
        let mut compared_with = deck.decklist.clone();
        compared_with.taboo = from;
        deck.decklist.taboo = to;
        deck.decklist.cards.clone_from(cards);
        DeckUpdate {
            deck,
            fixed_link: false,
            compared_with,
        }
        .checked()
        .difference
    }

    #[test]
    fn the_same_cards_on_another_taboo_list_differ_by_the_list_alone() {
        let cards = fixtures::decklist(roland_banks::CODE).cards;
        for (from, to) in [(None, Some(10)), (Some(10), None), (Some(9), Some(10))] {
            assert_eq!(
                difference(from, to, &cards),
                DeckDifference {
                    taboo: Some(TabooListChange { from, to }),
                    ..DeckDifference::default()
                }
            );
        }
    }

    #[test]
    fn a_deck_that_stays_on_its_taboo_list_differs_by_its_cards_alone() {
        let mut cards = fixtures::decklist(roland_banks::CODE).cards;
        for list in [None, Some(10)] {
            assert_eq!(difference(list, list, &cards), DeckDifference::default());
        }
        cards.remove(&knife::CODE);
        assert_eq!(
            difference(Some(10), Some(10), &cards),
            DeckDifference {
                removed: BTreeMap::from([(knife::CODE, 2)]),
                ..DeckDifference::default()
            }
        );
    }
}
