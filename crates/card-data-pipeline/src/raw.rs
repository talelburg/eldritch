//! The upstream JSON schema: the fields the pipeline reads, and the ones it
//! knowingly doesn't.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

/// Fields that say nothing about how a card plays.
const NOT_NEEDED: &[&str] = &[
    // Presentation.
    "back_flavor",
    "back_illustrator",
    "back_subname",
    "flavor",
    "illustrator",
    // `ArkhamDB`'s own bookkeeping: the number printed within the pack, the date
    // of the last erratum, search tags, and the two fields joining an entry to
    // the separate entry for its other side.
    "back_link",
    "errata_date",
    "hidden",
    "position",
    "tags",
    // The number of an act or agenda. A scenario's setup lists its decks in
    // order, so nothing reads it.
    "stage",
    // How a deck may be built. `docs/product-decisions.md`: *"Don't build a
    // deckbuilder"*, and import *"checks that every card has an implementation,
    // and nothing else refuses a deck"*.
    "deck_options",
    "deck_requirements",
    "restrictions",
];

/// Fields the corpus should carry and doesn't yet.
const NOT_INGESTED_YET: &[&str] = &[
    // TODO(#579): the rest of the umbrella.
    "double_sided",
    "encounter_position",
    "exceptional",
    "exile",
    "permanent",
    "subname",
];

/// An entry in `packs.json`. Only the two fields the completeness check
/// needs: which pack, and which cycle it belongs to.
#[derive(Debug, Deserialize)]
pub(crate) struct RawPack {
    pub(crate) code: String,
    pub(crate) cycle_code: String,
}

/// Fields of a taboo entry that say nothing about how the card plays: what the
/// card costs and how many copies a deck may hold, which are the deckbuilder's
/// (`docs/product-decisions.md`: *"Don't build a deckbuilder"*).
const TABOO_NOT_NEEDED: &[&str] = &[
    "deck_limit",
    "deck_options",
    "deck_requirements",
    "exceptional",
    "xp",
];

/// One taboo list in `taboos.json`.
#[derive(Debug, Deserialize)]
pub(crate) struct RawTabooList {
    /// The list's number, padded with zeros: `"004"`. Its `id` is the same
    /// number, but only the later lists have one.
    pub(crate) code: String,
    pub(crate) cards: Vec<RawTabooEntry>,
}

/// What a taboo list says of one card.
#[derive(Debug, Deserialize)]
pub(crate) struct RawTabooEntry {
    /// The printed card's code.
    pub(crate) code: String,
    /// What the list says of the card, where it says more than a number.
    pub(crate) text: Option<String>,
    /// Every field not declared above.
    #[serde(flatten)]
    pub(crate) undeclared: BTreeMap<String, Value>,
}

/// One entry of a pack file.
///
/// A number is wider than any card needs, and a field every card has is still an
/// `Option`, so that [`build_corpus`](crate::corpus::build_corpus) sees a bad
/// entry and refuses it naming the card. A failure to deserialize names only the
/// file.
#[derive(Debug, Deserialize)]
pub(crate) struct RawCard {
    pub(crate) code: String,
    pub(crate) name: Option<String>,
    pub(crate) text: Option<String>,
    pub(crate) back_name: Option<String>,
    pub(crate) back_text: Option<String>,
    pub(crate) traits: Option<String>,
    pub(crate) slot: Option<String>,
    pub(crate) cost: Option<i64>,
    pub(crate) xp: Option<i64>,
    pub(crate) health: Option<i64>,
    pub(crate) sanity: Option<i64>,
    pub(crate) deck_limit: Option<i64>,
    pub(crate) quantity: Option<i64>,
    pub(crate) pack_code: Option<String>,
    pub(crate) faction_code: Option<String>,
    pub(crate) type_code: Option<String>,
    pub(crate) skill_willpower: Option<i64>,
    pub(crate) skill_intellect: Option<i64>,
    pub(crate) skill_combat: Option<i64>,
    pub(crate) skill_agility: Option<i64>,
    pub(crate) skill_wild: Option<i64>,
    // Encounter-card stats (locations / acts / agendas / enemies).
    pub(crate) shroud: Option<i64>,
    pub(crate) clues: Option<i64>,
    pub(crate) clues_fixed: Option<bool>,
    pub(crate) victory: Option<i64>,
    pub(crate) doom: Option<i64>,
    pub(crate) enemy_fight: Option<i64>,
    pub(crate) enemy_evade: Option<i64>,
    pub(crate) enemy_damage: Option<i64>,
    pub(crate) enemy_horror: Option<i64>,
    pub(crate) health_per_investigator: Option<bool>,
    pub(crate) subtype_code: Option<String>,
    /// The packs the corpus is built from leave it off a card that isn't unique.
    pub(crate) is_unique: Option<bool>,
    /// The encounter set the card belongs to. Read only to tell a card the
    /// scenario brings from one a player does.
    // TODO(#579): ingest it.
    pub(crate) encounter_code: Option<String>,
    /// Every field not declared above.
    #[serde(flatten)]
    pub(crate) undeclared: BTreeMap<String, Value>,
}

/// One entry of any vendored pack file, read only for what it is a printing
/// of. Every other field is ignored, so this reads files whose cards the
/// corpus doesn't ingest, such as `rcore.json`'s skeletons.
#[derive(Debug, Deserialize)]
pub(crate) struct RawPrinting {
    pub(crate) code: String,
    /// The card this entry reprints.
    pub(crate) duplicate_of: Option<String>,
    /// The card this entry is an alternate version of.
    pub(crate) alternate_of: Option<String>,
    /// The card's name. A reprint's skeleton entry may leave it off.
    pub(crate) name: Option<String>,
    /// `basicweakness` for a basic weakness.
    pub(crate) subtype_code: Option<String>,
}

impl RawCard {
    /// The first field that is neither read nor on one of the two lists of
    /// fields knowingly left unread.
    pub(crate) fn unknown_field(&self) -> Option<&str> {
        self.undeclared
            .keys()
            .map(String::as_str)
            .find(|field| !NOT_NEEDED.contains(field) && !NOT_INGESTED_YET.contains(field))
    }
}

impl RawTabooEntry {
    /// The first field that is neither read nor knowingly left unread.
    pub(crate) fn unknown_field(&self) -> Option<&str> {
        self.undeclared
            .keys()
            .map(String::as_str)
            .find(|field| !TABOO_NOT_NEEDED.contains(field))
    }
}
