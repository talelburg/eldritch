//! A **decklist**: the deck a player imported from arkham.build, as Start
//! seats it.
//!
//! [`import`] turns what arkham.build serves of a deck, an [`ArkhamBuildDeck`],
//! into a [`Decklist`]: it maps every reprint's code to the card it reprints,
//! refuses a parallel investigator, leaves out what the campaign supplies,
//! and refuses the deck whole if any card can't be played. What it left out,
//! and what every member should know before playing the deck, it says beside
//! it, as notes and warnings.
//! [`Decklist::seated`] then seats it, with what the campaign record keeps for
//! the investigator. Reading the JSON is the host's: this crate parses none.
//!
//! Nothing else is checked: not the deck's size, its copy limits or its
//! signature cards. A player who leaves Cover Up out on arkham.build plays
//! without it.

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use game_core::action::RosterEntry;
use game_core::card_registry::CardRegistry;
use game_core::state::InvestigatorRecord;
use serde::{Deserialize, Serialize};

use crate::impls::lita_chantler;
use crate::{codes, reprints, taboo};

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
    /// `problem`: arkham.build's last complaint about how the deck is built,
    /// such as `too_few_cards`, if any.
    pub problem: Option<String>,
}

/// A deck imported from arkham.build: its investigator, and every other card
/// it seats, by the code of the card it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decklist {
    /// The investigator's card code.
    pub investigator: CardCode,
    /// Each card the deck holds with how many copies, signature cards
    /// included, by its printed code whatever its text on the deck's
    /// [`taboo`](Self::taboo) list. Never the `01000` placeholder, a basic
    /// weakness or Lita Chantler 01117: the campaign record supplies those.
    pub cards: BTreeMap<CardCode, u32>,
    /// The number of the taboo list the deck was built on, if any.
    /// [`seated`](Self::seated) plays each card's version on it.
    pub taboo: Option<u32>,
    /// What the import left out of the list, and why.
    #[serde(default)]
    pub notes: Vec<DeckNote>,
    /// What every member should know about the deck before playing it. None
    /// of them refused it.
    #[serde(default)]
    pub warnings: Vec<DeckWarning>,
}

/// A card [`import`] left out of a deck's list, because the campaign supplies
/// it.
///
/// The lobby shows each beside the deck; between scenarios it is read
/// against the campaign record, which may already hold the card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "note", rename_all = "snake_case")]
pub enum DeckNote {
    /// The list holds Lita Chantler 01117, whom an investigator has only by
    /// earning her.
    LitaLeftOut,
    /// The list holds the basic weakness `card`, as arkham.build's draw button
    /// puts one in place of the `01000` placeholder: the campaign draws the
    /// investigator's instead.
    BasicWeaknessLeftOut {
        /// The basic weakness the list holds.
        card: CardCode,
        /// Its name, which the snapshot gives even for a card the corpus
        /// doesn't hold.
        name: String,
    },
}

/// Something about an imported deck every member should know, shown beside
/// it. None refuses the deck.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "warning", rename_all = "snake_case")]
pub enum DeckWarning {
    /// arkham.build's own complaint about how the deck is built, such as
    /// `too_few_cards` for an upgrade saved before its cards were chosen.
    Problem {
        /// The complaint, as arkham.build words it.
        problem: String,
    },
}

impl Decklist {
    /// Every card the deck holds, a copy at a time, in ascending code order.
    pub fn cards(&self) -> impl Iterator<Item = CardCode> + '_ {
        self.cards
            .iter()
            .flat_map(|(code, count)| (0..*count).map(move |_| code.clone()))
    }

    /// The deck as Start seats it in a campaign: its [`cards`](Self::cards),
    /// each as its version on the deck's own taboo list
    /// ([`taboo::version_on`]), then the basic weaknesses its investigator's
    /// `record` keeps, then the cards the record says they have earned. The
    /// record's cards are as printed: none has a taboo version.
    #[must_use]
    pub fn seated(&self, record: &InvestigatorRecord) -> RosterEntry {
        RosterEntry {
            investigator: self.investigator.clone(),
            deck: self
                .cards()
                .map(|code| self.version_played(code))
                .chain(record.basic_weaknesses.iter().cloned())
                .chain(record.earned_cards.iter().cloned())
                .collect(),
        }
    }

    /// The card this deck plays for its printed card `code`.
    fn version_played(&self, code: CardCode) -> CardCode {
        self.taboo
            .and_then(|list| taboo::version_on(&code, list))
            .unwrap_or(code)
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
    /// Its name, or `None` when the corpus doesn't hold it, or holds it only
    /// as a taboo version, which no deck lists.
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
/// A taboo version's own code, such as `01050-t4`, is refused as a card the
/// corpus doesn't hold, implemented or not: a deck lists printed cards and
/// says which list it is on, and [`Decklist::seated`] picks the versions.
///
/// A basic weakness or Lita left out is noted ([`DeckNote`]), and arkham.build's
/// `problem` is a warning ([`DeckWarning`]). Neither refuses the deck.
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
    let mut notes = Vec::new();
    for (code, count) in &deck.slots {
        let Ok(count) = u32::try_from(*count) else {
            continue;
        };
        let code = original(code);
        if count == 0 {
            continue;
        }
        if let Listed::LeftOut(note) = keeps(&code) {
            notes.extend(note);
            continue;
        }
        *listed.entry(code).or_default() += count;
    }
    let is_version = |code: &CardCode| taboo::printed_card_of(code).is_some();
    let unplayable: Vec<UnplayableCard> = std::iter::once((&investigator, 1))
        .chain(listed.iter().map(|(code, count)| (code, *count)))
        .filter(|(code, _)| is_version(code) || !cards.is_playable(code))
        .map(|(code, count)| UnplayableCard {
            code: code.clone(),
            name: cards
                .metadata_for(code)
                .filter(|_| !is_version(code))
                .map(|meta| meta.name.clone()),
            count,
        })
        .collect();
    if !unplayable.is_empty() {
        return Err(ImportRefusal::Unplayable { cards: unplayable });
    }
    let warnings = deck
        .problem
        .iter()
        .map(|problem| DeckWarning::Problem {
            problem: problem.clone(),
        })
        .collect();
    Ok(Decklist {
        investigator,
        cards: listed,
        taboo: deck.taboo,
        notes,
        warnings,
    })
}

/// Whether a decklist keeps a listed card, or leaves it to the campaign.
enum Listed {
    /// The decklist holds it.
    Kept,
    /// The campaign supplies it, and the note saying so, if one is owed.
    LeftOut(Option<DeckNote>),
}

/// Whether the decklist keeps the card `code`, or leaves it to the campaign:
/// the `01000` placeholder, which needs no note, and every basic weakness of
/// any cycle ([`reprints::basic_weakness_name`]), which Begin campaign deals
/// instead; and Lita Chantler 01117, whom the campaign record says is earned.
fn keeps(code: &CardCode) -> Listed {
    if *code == codes::RANDOM_BASIC_WEAKNESS {
        Listed::LeftOut(None)
    } else if *code == lita_chantler::CODE {
        Listed::LeftOut(Some(DeckNote::LitaLeftOut))
    } else if let Some(name) = reprints::basic_weakness_name(code) {
        Listed::LeftOut(Some(DeckNote::BasicWeaknessLeftOut {
            card: code.clone(),
            name: name.to_string(),
        }))
    } else {
        Listed::Kept
    }
}
