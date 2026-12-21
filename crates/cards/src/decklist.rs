//! A **decklist**: the deck a player imported from arkham.build, as Start
//! seats it.
//!
//! [`import`] turns what arkham.build serves of a deck, an [`ArkhamBuildDeck`],
//! into a [`Decklist`]: it maps every reprint's code to the card it reprints,
//! refuses a parallel investigator, leaves out what the campaign supplies,
//! and refuses the deck whole if any card can't be played.
//! [`Decklist::seated`] then seats it, with what the campaign record keeps for
//! the investigator. Reading the JSON is the host's: this crate parses none.
//!
//! Nothing else is checked: not the deck's size, its copy limits or its
//! signature cards. A player who leaves Cover Up out on arkham.build plays
//! without it.

use std::collections::BTreeMap;

use card_dsl::card_data::{CardCode, WeaknessKind};
use game_core::action::RosterEntry;
use game_core::card_registry::CardRegistry;
use game_core::state::InvestigatorRecord;
use serde::{Deserialize, Serialize};

use crate::impls::lita_chantler;
use crate::{codes, reprints};

/// What the importer reads of a deck arkham.build serves, or exports as JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArkhamBuildDeck {
    /// `investigator_code`: the investigator's card code, as listed.
    pub investigator: CardCode,
    /// `slots`: each card's code, as listed, with its count. A count may be
    /// zero or negative: arkham.build's schema accepts any number.
    pub slots: Vec<(CardCode, i64)>,
    /// `meta`'s `alternate_front` and `alternate_back`, those set: the card
    /// each side of the investigator is played as.
    pub sides: Vec<CardCode>,
    /// `taboo_id`: the taboo list the deck is built on, if any.
    pub taboo: Option<u32>,
}

/// A deck imported from arkham.build: its investigator, and every other card
/// it seats, by the code of the card it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decklist {
    /// The investigator's card code.
    pub investigator: CardCode,
    /// Each card the deck holds with how many copies, signature cards
    /// included. Never the `01000` placeholder, a basic weakness or Lita
    /// Chantler 01117: the campaign record supplies those.
    pub cards: BTreeMap<CardCode, u32>,
    /// The taboo list the deck was built on, if any. TODO(#1063): apply it.
    pub taboo: Option<u32>,
}

impl Decklist {
    /// Every card the deck holds, a copy at a time, in ascending code order.
    pub fn cards(&self) -> impl Iterator<Item = CardCode> + '_ {
        self.cards
            .iter()
            .flat_map(|(code, count)| {
                let count = usize::try_from(*count).expect("a u32 count fits a usize");
                std::iter::repeat_n(code.clone(), count)
            })
    }

    /// The deck as Start seats it in a campaign: its [`cards`](Self::cards),
    /// then the basic weaknesses its investigator's `record` keeps, then the
    /// cards the record says they have earned.
    #[must_use]
    pub fn seated(&self, record: &InvestigatorRecord) -> RosterEntry {
        RosterEntry {
            investigator: self.investigator.clone(),
            deck: self
                .cards()
                .chain(record.basic_weaknesses.iter().cloned())
                .chain(record.earned_cards.iter().cloned())
                .collect(),
        }
    }
}

/// Why [`import`] refused a deck.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportRefusal {
    /// The deck plays a parallel investigator: a side of it, or the
    /// investigator itself, is this parallel card.
    Parallel {
        /// The parallel card's code, as the deck names it.
        investigator: CardCode,
    },
    /// The deck holds cards that can't be played, each with its count: the
    /// investigator first, if they can't be, then the cards in ascending code
    /// order.
    Unplayable {
        /// The cards.
        cards: Vec<UnplayableCard>,
    },
}

/// One card of a deck that can't be played, and how many copies the deck
/// holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnplayableCard {
    /// Its card code, a reprint's mapped to the card it reprints.
    pub code: CardCode,
    /// Its name, or `None` when the corpus doesn't hold it.
    pub name: Option<String>,
    /// How many copies the deck holds.
    pub count: u32,
}

/// Import `deck` as a [`Decklist`] whose every card `cards` can play.
///
/// In order: every code, the investigator's included, is mapped through the
/// reprint map ([`reprints::original_of`]); a parallel investigator is
/// refused; the `01000` placeholder, every basic weakness and Lita Chantler
/// 01117 are left out, as is a card whose count isn't positive; and every
/// card left, with the investigator, must be playable
/// ([`CardRegistry::is_playable`]). A side of the investigator that maps back
/// to the investigator itself is not a parallel: Roland with the Revised Core
/// Roland 01501 on both sides is Roland. `taboo` is kept as it is.
///
/// # Errors
///
/// [`ImportRefusal::Parallel`] for a parallel investigator, then
/// [`ImportRefusal::Unplayable`] naming every card that can't be played.
pub fn import(deck: &ArkhamBuildDeck, cards: &CardRegistry) -> Result<Decklist, ImportRefusal> {
    let original = |code: &CardCode| reprints::original_of(code).unwrap_or_else(|| code.clone());
    if let Some(parallel) = std::iter::once(&deck.investigator)
        .chain(&deck.sides)
        .find(|side| reprints::parallel_of(&original(side)).is_some())
    {
        return Err(ImportRefusal::Parallel {
            investigator: parallel.clone(),
        });
    }
    let investigator = original(&deck.investigator);
    let mut listed: BTreeMap<CardCode, u32> = BTreeMap::new();
    for (code, count) in &deck.slots {
        let Ok(count) = u32::try_from(*count) else {
            continue;
        };
        let code = original(code);
        if count == 0 || supplied_by_the_campaign(&code, cards) {
            continue;
        }
        *listed.entry(code).or_default() += count;
    }
    let unplayable: Vec<UnplayableCard> = std::iter::once((&investigator, 1))
        .chain(listed.iter().map(|(code, count)| (code, *count)))
        .filter(|(code, _)| !cards.is_playable(code))
        .map(|(code, count)| UnplayableCard {
            code: code.clone(),
            name: cards.metadata_for(code).map(|meta| meta.name.clone()),
            count,
        })
        .collect();
    if !unplayable.is_empty() {
        return Err(ImportRefusal::Unplayable { cards: unplayable });
    }
    Ok(Decklist {
        investigator,
        cards: listed,
        taboo: deck.taboo,
    })
}

/// Whether the card `code` is one a decklist leaves to the campaign: the
/// `01000` placeholder and every basic weakness, which Begin campaign deals,
/// and Lita Chantler 01117, whom the campaign record says is earned.
fn supplied_by_the_campaign(code: &CardCode, cards: &CardRegistry) -> bool {
    *code == codes::RANDOM_BASIC_WEAKNESS
        || *code == lita_chantler::CODE
        || cards
            .metadata_for(code)
            .is_some_and(|meta| meta.weakness == Some(WeaknessKind::Basic))
}
