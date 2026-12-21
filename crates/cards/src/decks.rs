//! The decks Start seats: the lists they come from, and the basic weaknesses
//! Begin campaign deals them.
//!
//! The lists are the **weakness pool** a random basic weakness is drawn from,
//! and the **default decks** Start seats each investigator with when the
//! player brings none of their own. [`deal_basic_weaknesses`] deals each
//! investigator theirs once, at Begin campaign, for the campaign record to
//! keep, and [`DefaultDeck::seated`] seats a deck with what the record keeps.
//!
//! See **Default deck** in `GLOSSARY.md`.
//!
//! Every default deck has the structure of the 2016 Learn to Play's
//! *"Investigator Starter Decks"* sidebar (p. 4, transcribed verbatim in
//! `data/learn-to-play/starter_decks.md`): one copy of each of the ten
//! primary-class level-0 titles, one of each of the ten secondary-class
//! level-0 titles, two each of Knife 01086, Flashlight 01087 and Emergency
//! Cache 01088, and two each of two neutral skills — 10 + 10 + 6 + 4 = 30.
//! Every card is level 0, as that page's note requires: *"When building these
//! starter decks, do not include these upgraded versions."*

use std::{error::Error, fmt, iter, sync::OnceLock};

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, WeaknessKind};
use game_core::action::RosterEntry;
use game_core::state::{CampaignRecord, InvestigatorFate, InvestigatorRecord};
use serde::{Deserialize, Serialize};

use crate::codes;

/// The pack whose basic weaknesses make up the pool.
const POOL_PACK: &str = "core";

/// The weakness pool: the codes a random basic weakness is drawn from, one
/// entry per physical copy, so a title printed twice is twice as likely.
///
/// It is every [`WeaknessKind::Basic`] card whose pack is exactly `"core"`,
/// less the 01000 placeholder, repeated by its printed quantity: the ten
/// weaknesses of one core set, the pool the Official FAQ describes
/// (`data/official-faq/Frequently_Asked_Questions.md` lines 59-61). Standing
/// in for the FAQ's *"1 copy of each product they own"* until players have a
/// collection setting. See **Basic weakness / weakness pool** in
/// `GLOSSARY.md`.
///
/// A host reads it through
/// [`CardRegistry::weakness_pool`](game_core::card_registry::CardRegistry::weakness_pool)
/// and draws from it with [`deal_basic_weaknesses`].
///
/// # Panics
///
/// On first call, if a pool card is neither an Enemy nor a Treachery, so its
/// kind carries no quantity. No core card does; a later pack's asset or event
/// basic weakness would, and widening the pool to it needs a quantity source
/// first.
pub fn weakness_pool() -> &'static [CardCode] {
    static POOL: OnceLock<Vec<CardCode>> = OnceLock::new();
    POOL.get_or_init(|| build_weakness_pool(crate::all()))
        .as_slice()
}

/// Build the pool from `corpus`. See [`weakness_pool`].
fn build_weakness_pool(corpus: &[CardMetadata]) -> Vec<CardCode> {
    corpus
        .iter()
        .filter(|meta| {
            meta.weakness == Some(WeaknessKind::Basic)
                && meta.pack_code == POOL_PACK
                // The placeholder is printed as a `"basicweakness"`
                // treachery with quantity 15, but no player is dealt it.
                && meta.code != codes::RANDOM_BASIC_WEAKNESS
        })
        .flat_map(|meta| {
            let (CardKind::Enemy { quantity, .. } | CardKind::Treachery { quantity, .. }) =
                meta.kind
            else {
                panic!(
                    "basic weakness {} ({}) has no printed quantity on its kind",
                    meta.code, meta.name
                );
            };
            iter::repeat_n(meta.code.clone(), usize::from(quantity))
        })
        .collect()
}

/// How an investigator comes by their basic weakness at Begin campaign.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BasicWeakness {
    /// This one, which their deck holds in place of its *"1 random basic
    /// weakness"*.
    Fixed(CardCode),
    /// A **random basic weakness**, drawn from the [`weakness_pool`].
    Random,
}

/// The weakness pool holds too few cards for the investigators that need one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolShortfall {
    /// How many investigators need a random basic weakness.
    pub needed: usize,
    /// How many cards the pool holds, less the fixed weaknesses.
    pub available: usize,
}

impl fmt::Display for PoolShortfall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "random basic weaknesses needed: {}, but the weakness pool has only {} left",
            self.needed, self.available
        )
    }
}

impl Error for PoolShortfall {}

/// Deal each of `picks`, in order, its basic weakness: a fixed one as it is,
/// and a random one drawn from `pool`. Begin campaign deals them once, and the
/// campaign record keeps them for every Start.
///
/// The investigators share the pool, as the Official FAQ has it for one
/// collection, and draw without replacement
/// (`data/official-faq/Frequently_Asked_Questions.md` lines 59-61: *"a pool of
/// weaknesses consisting of only the 10 weaknesses in a single copy of the
/// Core Set. This leaves a pool of 8 weaknesses remaining"*). Every fixed
/// weakness is taken out of the pool before anything is drawn, so a draw never
/// duplicates a card that only one copy of exists, whichever investigator
/// comes first.
///
/// `next_index` is the randomness: given a count, at least 1, it returns an
/// index below it.
///
/// # Errors
///
/// [`PoolShortfall`] if more investigators need a random weakness than the
/// pool has left.
///
/// # Panics
///
/// If `next_index` returns an index that isn't below the count it was given.
pub fn deal_basic_weaknesses(
    pool: &[CardCode],
    picks: &[BasicWeakness],
    mut next_index: impl FnMut(usize) -> usize,
) -> Result<Vec<CardCode>, PoolShortfall> {
    let fixed = picks.iter().filter_map(|pick| match pick {
        BasicWeakness::Fixed(code) => Some(code),
        BasicWeakness::Random => None,
    });
    let mut remaining = without(pool, fixed);
    let needed = picks
        .iter()
        .filter(|pick| **pick == BasicWeakness::Random)
        .count();
    let available = remaining.len();
    if needed > available {
        return Err(PoolShortfall { needed, available });
    }
    Ok(picks
        .iter()
        .map(|pick| match pick {
            BasicWeakness::Fixed(code) => code.clone(),
            BasicWeakness::Random => remaining.remove(next_index(remaining.len())),
        })
        .collect())
}

/// The **remaining pool** a game starts with: `pool` less the basic
/// weaknesses `record` keeps for every investigator still
/// [`Alive`](InvestigatorFate::Alive).
#[must_use]
pub fn remaining_pool(pool: &[CardCode], record: &CampaignRecord) -> Vec<CardCode> {
    without(
        pool,
        record
            .investigators()
            .values()
            .filter(|investigator| investigator.fate == InvestigatorFate::Alive)
            .flat_map(|investigator| &investigator.basic_weaknesses),
    )
}

/// `pool` less one copy of each of `held`, where it has one.
fn without<'a>(pool: &[CardCode], held: impl IntoIterator<Item = &'a CardCode>) -> Vec<CardCode> {
    let mut remaining = pool.to_vec();
    for code in held {
        if let Some(at) = remaining.iter().position(|copy| copy == code) {
            remaining.remove(at);
        }
    }
    remaining
}

/// The investigator's deck as Start seats it: the counted cards and
/// signatures, plus one basic weakness either fixed in the list or drawn at
/// Begin campaign. See **Default deck** in `GLOSSARY.md`.
pub struct DefaultDeck {
    /// The investigator card's code.
    pub investigator: CardCode,
    /// One copy of each signature card the investigator's *"Deckbuilding
    /// Requirements"* name, outside the deck size.
    pub signatures: &'static [CardCode],
    /// The 30 cards counted toward the deck size, a second copy written out as
    /// a repeated code.
    pub cards: &'static [CardCode],
    /// The **fixed weakness**: the basic weakness the deck holds in place of
    /// *"1 random basic weakness"*, as the Learn to Play decks do.
    pub weakness: CardCode,
}

/// How a default deck meets its card back's *"1 random basic weakness"*. A
/// lobby pick carries one, which its member sets, and Start seats it with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeaknessChoice {
    /// The deck's [fixed weakness](DefaultDeck::weakness), seated as an
    /// ordinary deck card. A new pick's choice.
    #[default]
    Fixed,
    /// A **random basic weakness**, drawn from the [`weakness_pool`] at
    /// Begin campaign, in place of the fixed one.
    Random,
}

impl DefaultDeck {
    /// How a pick of this deck under `choice` comes by its basic weakness.
    #[must_use]
    pub fn basic_weakness(&self, choice: WeaknessChoice) -> BasicWeakness {
        match choice {
            WeaknessChoice::Fixed => BasicWeakness::Fixed(self.weakness.clone()),
            WeaknessChoice::Random => BasicWeakness::Random,
        }
    }

    /// This deck as Start seats it in a campaign: its cards, then its
    /// signatures, then the basic weaknesses its investigator's `record`
    /// keeps.
    #[must_use]
    pub fn seated(&self, record: &InvestigatorRecord) -> RosterEntry {
        RosterEntry {
            investigator: self.investigator.clone(),
            deck: self
                .cards
                .iter()
                .chain(self.signatures)
                .chain(&record.basic_weaknesses)
                .cloned()
                .collect(),
        }
    }

    /// The roster entry seating this deck with its fixed weakness.
    #[must_use]
    pub fn roster_entry(&self) -> RosterEntry {
        self.seated(&InvestigatorRecord {
            basic_weaknesses: vec![self.weakness.clone()],
            ..InvestigatorRecord::default()
        })
    }
}

/// The five default decks, in the order the lobby's pool shows them.
pub const DEFAULT_DECKS: &[DefaultDeck] = &[ROLAND, DAISY, SKIDS, AGNES, WENDY];

/// The default deck of the investigator `code`, if it has one.
#[must_use]
pub fn default_deck(code: &CardCode) -> Option<&'static DefaultDeck> {
    DEFAULT_DECKS.iter().find(|deck| deck.investigator == *code)
}

/// Roland Banks 01001's default deck.
///
/// **Source:** inspired by the 2016 Learn to Play's Investigator Starter Decks,
/// p. 4 (`data/learn-to-play/starter_decks.md`), whose Roland deck it is.
///
/// **Differences:** Silver Twilight Acolyte 01102 is the fixed weakness in
/// place of the book's Paranoia 01097, for a weakness that bites in The
/// Gathering.
///
/// **Skills:** the book's Guts 01089 and Manual Dexterity 01092: agility 2 is
/// his lowest skill, and the book takes willpower over the tied intellect 3.
///
/// **Requirements**, from his card back: *"Deck Size: 30. Deckbuilding
/// Options: Guardian cards (\[guardian\]) level 0-5, Seeker cards (\[seeker\])
/// level 0-2, Neutral cards level 0-5. Deckbuilding Requirements (do not count
/// toward deck size): Roland's .38 Special, Cover Up, 1 random basic
/// weakness."*
pub const ROLAND: DefaultDeck = DefaultDeck {
    investigator: CardCode::from_static("01001"),
    signatures: &[
        CardCode::from_static("01006"), // Roland's .38 Special
        CardCode::from_static("01007"), // Cover Up
    ],
    cards: &[
        CardCode::from_static("01016"), // .45 Automatic
        CardCode::from_static("01017"), // Physical Training
        CardCode::from_static("01018"), // Beat Cop
        CardCode::from_static("01019"), // First Aid
        CardCode::from_static("01020"), // Machete
        CardCode::from_static("01021"), // Guard Dog
        CardCode::from_static("01022"), // Evidence!
        CardCode::from_static("01023"), // Dodge
        CardCode::from_static("01024"), // Dynamite Blast
        CardCode::from_static("01025"), // Vicious Blow
        CardCode::from_static("01030"), // Magnifying Glass
        CardCode::from_static("01031"), // Old Book of Lore
        CardCode::from_static("01032"), // Research Librarian
        CardCode::from_static("01033"), // Dr. Milan Christopher
        CardCode::from_static("01034"), // Hyperawareness
        CardCode::from_static("01035"), // Medical Texts
        CardCode::from_static("01036"), // Mind over Matter
        CardCode::from_static("01037"), // Working a Hunch
        CardCode::from_static("01038"), // Barricade
        CardCode::from_static("01039"), // Deduction
        CardCode::from_static("01086"),
        CardCode::from_static("01086"), // Knife
        CardCode::from_static("01087"),
        CardCode::from_static("01087"), // Flashlight
        CardCode::from_static("01088"),
        CardCode::from_static("01088"), // Emergency Cache
        CardCode::from_static("01089"),
        CardCode::from_static("01089"), // Guts
        CardCode::from_static("01092"),
        CardCode::from_static("01092"), // Manual Dexterity
    ],
    weakness: CardCode::from_static("01102"), // Silver Twilight Acolyte
};

/// Daisy Walker 01002's default deck.
///
/// **Source:** inspired by the 2016 Learn to Play's Investigator Starter Decks,
/// p. 4 (`data/learn-to-play/starter_decks.md`), which gives no Daisy deck: this
/// one applies the book's structure to her classes.
///
/// **Differences:** the whole list is ours, with Paranoia 01097 as the fixed
/// weakness.
///
/// **Skills:** Overpower 01091 and Manual Dexterity 01092, for her two lowest
/// skills, combat 2 and agility 2.
///
/// **Requirements**, from her card back: *"Deck Size: 30. Deckbuilding
/// Options: Seeker cards (\[seeker\]) level 0-5, Mystic cards (\[mystic\]) level
/// 0-2, Neutral cards level 0-5. Deckbuilding Requirements (do not count toward
/// deck size): Daisy’s Tote Bag, The Necronomicon (John Dee Translation), 1
/// random basic weakness."*
pub const DAISY: DefaultDeck = DefaultDeck {
    investigator: CardCode::from_static("01002"),
    signatures: &[
        CardCode::from_static("01008"), // Daisy's Tote Bag
        CardCode::from_static("01009"), // The Necronomicon
    ],
    cards: &[
        CardCode::from_static("01030"), // Magnifying Glass
        CardCode::from_static("01031"), // Old Book of Lore
        CardCode::from_static("01032"), // Research Librarian
        CardCode::from_static("01033"), // Dr. Milan Christopher
        CardCode::from_static("01034"), // Hyperawareness
        CardCode::from_static("01035"), // Medical Texts
        CardCode::from_static("01036"), // Mind over Matter
        CardCode::from_static("01037"), // Working a Hunch
        CardCode::from_static("01038"), // Barricade
        CardCode::from_static("01039"), // Deduction
        CardCode::from_static("01058"), // Forbidden Knowledge
        CardCode::from_static("01059"), // Holy Rosary
        CardCode::from_static("01060"), // Shrivelling
        CardCode::from_static("01061"), // Scrying
        CardCode::from_static("01062"), // Arcane Studies
        CardCode::from_static("01063"), // Arcane Initiate
        CardCode::from_static("01064"), // Drawn to the Flame
        CardCode::from_static("01065"), // Ward of Protection
        CardCode::from_static("01066"), // Blinding Light
        CardCode::from_static("01067"), // Fearless
        CardCode::from_static("01086"),
        CardCode::from_static("01086"), // Knife
        CardCode::from_static("01087"),
        CardCode::from_static("01087"), // Flashlight
        CardCode::from_static("01088"),
        CardCode::from_static("01088"), // Emergency Cache
        CardCode::from_static("01091"),
        CardCode::from_static("01091"), // Overpower
        CardCode::from_static("01092"),
        CardCode::from_static("01092"), // Manual Dexterity
    ],
    weakness: CardCode::from_static("01097"), // Paranoia
};

/// "Skids" O'Toole 01003's default deck.
///
/// **Source:** inspired by the 2016 Learn to Play's Investigator Starter Decks,
/// p. 4 (`data/learn-to-play/starter_decks.md`), which gives no Skids deck: this
/// one applies the book's structure to his classes.
///
/// **Differences:** the whole list is ours, with Mob Enforcer 01101 as the
/// fixed weakness.
///
/// **Skills:** Guts 01089 for his lowest skill, willpower 2, and Perception
/// 01090 for intellect 3 over Overpower 01091 for the tied combat 3, because
/// his weapons cover combat.
///
/// **Requirements**, from his card back: *"Deck Size: 30. Deckbuilding
/// Options: Rogue cards (\[rogue\]) level 0-5, Guardian cards (\[guardian\]) level
/// 0-2, Neutral cards level 0-5. Deckbuilding Requirements (do not count toward
/// deck size): On the Lam, Hospital Debts, 1 random basic weakness."*
pub const SKIDS: DefaultDeck = DefaultDeck {
    investigator: CardCode::from_static("01003"),
    signatures: &[
        CardCode::from_static("01010"), // On the Lam
        CardCode::from_static("01011"), // Hospital Debts
    ],
    cards: &[
        CardCode::from_static("01044"), // Switchblade
        CardCode::from_static("01045"), // Burglary
        CardCode::from_static("01046"), // Pickpocketing
        CardCode::from_static("01047"), // .41 Derringer
        CardCode::from_static("01048"), // Leo De Luca
        CardCode::from_static("01049"), // Hard Knocks
        CardCode::from_static("01050"), // Elusive
        CardCode::from_static("01051"), // Backstab
        CardCode::from_static("01052"), // Sneak Attack
        CardCode::from_static("01053"), // Opportunist
        CardCode::from_static("01016"), // .45 Automatic
        CardCode::from_static("01017"), // Physical Training
        CardCode::from_static("01018"), // Beat Cop
        CardCode::from_static("01019"), // First Aid
        CardCode::from_static("01020"), // Machete
        CardCode::from_static("01021"), // Guard Dog
        CardCode::from_static("01022"), // Evidence!
        CardCode::from_static("01023"), // Dodge
        CardCode::from_static("01024"), // Dynamite Blast
        CardCode::from_static("01025"), // Vicious Blow
        CardCode::from_static("01086"),
        CardCode::from_static("01086"), // Knife
        CardCode::from_static("01087"),
        CardCode::from_static("01087"), // Flashlight
        CardCode::from_static("01088"),
        CardCode::from_static("01088"), // Emergency Cache
        CardCode::from_static("01089"),
        CardCode::from_static("01089"), // Guts
        CardCode::from_static("01090"),
        CardCode::from_static("01090"), // Perception
    ],
    weakness: CardCode::from_static("01101"), // Mob Enforcer
};

/// Agnes Baker 01004's default deck.
///
/// **Source:** inspired by the 2016 Learn to Play's Investigator Starter Decks,
/// p. 4 (`data/learn-to-play/starter_decks.md`), which gives no Agnes deck: this
/// one applies the book's structure to her classes.
///
/// **Differences:** the whole list is ours, with Haunted 01098 as the fixed
/// weakness.
///
/// **Skills:** Perception 01090 and Overpower 01091, for her two lowest
/// skills, intellect 2 and combat 2.
///
/// **Requirements**, from her card back: *"Deck Size: 30. Deckbuilding
/// Options: Mystic cards (\[mystic\]) level 0-5, Survivor cards (\[survivor\])
/// level 0-2, Neutral cards level 0-5. Deckbuilding Requirements (do not count
/// toward deck size): Heirloom of Hyperborea, Dark Memory, 1 random basic
/// weakness."*
pub const AGNES: DefaultDeck = DefaultDeck {
    investigator: CardCode::from_static("01004"),
    signatures: &[
        CardCode::from_static("01012"), // Heirloom of Hyperborea
        CardCode::from_static("01013"), // Dark Memory
    ],
    cards: &[
        CardCode::from_static("01058"), // Forbidden Knowledge
        CardCode::from_static("01059"), // Holy Rosary
        CardCode::from_static("01060"), // Shrivelling
        CardCode::from_static("01061"), // Scrying
        CardCode::from_static("01062"), // Arcane Studies
        CardCode::from_static("01063"), // Arcane Initiate
        CardCode::from_static("01064"), // Drawn to the Flame
        CardCode::from_static("01065"), // Ward of Protection
        CardCode::from_static("01066"), // Blinding Light
        CardCode::from_static("01067"), // Fearless
        CardCode::from_static("01072"), // Leather Coat
        CardCode::from_static("01073"), // Scavenging
        CardCode::from_static("01074"), // Baseball Bat
        CardCode::from_static("01075"), // Rabbit's Foot
        CardCode::from_static("01076"), // Stray Cat
        CardCode::from_static("01077"), // Dig Deep
        CardCode::from_static("01078"), // Cunning Distraction
        CardCode::from_static("01079"), // "Look what I found!"
        CardCode::from_static("01080"), // Lucky!
        CardCode::from_static("01081"), // Survival Instinct
        CardCode::from_static("01086"),
        CardCode::from_static("01086"), // Knife
        CardCode::from_static("01087"),
        CardCode::from_static("01087"), // Flashlight
        CardCode::from_static("01088"),
        CardCode::from_static("01088"), // Emergency Cache
        CardCode::from_static("01090"),
        CardCode::from_static("01090"), // Perception
        CardCode::from_static("01091"),
        CardCode::from_static("01091"), // Overpower
    ],
    weakness: CardCode::from_static("01098"), // Haunted
};

/// Wendy Adams 01005's default deck.
///
/// **Source:** inspired by the 2016 Learn to Play's Investigator Starter Decks,
/// p. 4 (`data/learn-to-play/starter_decks.md`), whose Wendy deck it is.
///
/// **Differences:** none; Amnesia 01096 is the book's own weakness.
///
/// **Skills:** the book's Overpower 01091, for her lowest skill, combat 1, and
/// Unexpected Courage 01093, whose two wild icons back any test.
///
/// **Requirements**, from her card back: *"Deck Size: 30. Deckbuilding
/// Options: Survivor cards (\[survivor\]) level 0-5, Rogue cards (\[rogue\]) level
/// 0-2, Neutral cards level 0-5. Deckbuilding Requirements (do not count toward
/// deck size): Wendy's Amulet, Abandoned and Alone, 1 random basic weakness."*
pub const WENDY: DefaultDeck = DefaultDeck {
    investigator: CardCode::from_static("01005"),
    signatures: &[
        CardCode::from_static("01014"), // Wendy's Amulet
        CardCode::from_static("01015"), // Abandoned and Alone
    ],
    cards: &[
        CardCode::from_static("01072"), // Leather Coat
        CardCode::from_static("01073"), // Scavenging
        CardCode::from_static("01074"), // Baseball Bat
        CardCode::from_static("01075"), // Rabbit's Foot
        CardCode::from_static("01076"), // Stray Cat
        CardCode::from_static("01077"), // Dig Deep
        CardCode::from_static("01078"), // Cunning Distraction
        CardCode::from_static("01079"), // "Look what I found!"
        CardCode::from_static("01080"), // Lucky!
        CardCode::from_static("01081"), // Survival Instinct
        CardCode::from_static("01044"), // Switchblade
        CardCode::from_static("01045"), // Burglary
        CardCode::from_static("01046"), // Pickpocketing
        CardCode::from_static("01047"), // .41 Derringer
        CardCode::from_static("01048"), // Leo De Luca
        CardCode::from_static("01049"), // Hard Knocks
        CardCode::from_static("01050"), // Elusive
        CardCode::from_static("01051"), // Backstab
        CardCode::from_static("01052"), // Sneak Attack
        CardCode::from_static("01053"), // Opportunist
        CardCode::from_static("01086"),
        CardCode::from_static("01086"), // Knife
        CardCode::from_static("01087"),
        CardCode::from_static("01087"), // Flashlight
        CardCode::from_static("01088"),
        CardCode::from_static("01088"), // Emergency Cache
        CardCode::from_static("01091"),
        CardCode::from_static("01091"), // Overpower
        CardCode::from_static("01093"),
        CardCode::from_static("01093"), // Unexpected Courage
    ],
    weakness: CardCode::from_static("01096"), // Amnesia
};

#[cfg(test)]
mod tests {
    use card_dsl::card_data::Class;

    use super::*;
    use crate::impls::{
        abandoned_and_alone, agnes_baker, amnesia, cover_up, daisy_walker, daisys_tote_bag,
        dark_memory, haunted, heirloom_of_hyperborea, hospital_debts, hypochondria, mob_enforcer,
        on_the_lam, paranoia, psychosis, roland_38_special, roland_banks, silver_twilight_acolyte,
        skids_otoole, stubborn_detective, the_necronomicon, wendy_adams, wendys_amulet,
    };

    /// The pool's codes and their counts, sorted by code.
    fn counts() -> Vec<(CardCode, usize)> {
        let mut counts: Vec<(CardCode, usize)> = Vec::new();
        for code in weakness_pool() {
            match counts.iter_mut().find(|(c, _)| c == code) {
                Some((_, n)) => *n += 1,
                None => counts.push((code.clone(), 1)),
            }
        }
        counts.sort();
        counts
    }

    /// The core set's ten physical basic weaknesses (`pack/core/core.json`'s
    /// `"basicweakness"` cards and their `quantity`): Amnesia 01096 and
    /// Paranoia 01097 two copies each, Haunted 01098, Psychosis 01099,
    /// Hypochondria 01100, Mob Enforcer 01101, Silver Twilight Acolyte 01102
    /// and Stubborn Detective 01103 one each.
    #[test]
    fn the_pool_is_the_core_sets_ten_basic_weaknesses() {
        let expected: Vec<(CardCode, usize)> = vec![
            (amnesia::CODE, 2),
            (paranoia::CODE, 2),
            (haunted::CODE, 1),
            (psychosis::CODE, 1),
            (hypochondria::CODE, 1),
            (mob_enforcer::CODE, 1),
            (silver_twilight_acolyte::CODE, 1),
            (stubborn_detective::CODE, 1),
        ];
        assert_eq!(counts(), expected);
        assert_eq!(weakness_pool().len(), 10);
    }

    /// Random Basic Weakness is the deckbuilder's placeholder, not a
    /// card a player can be dealt.
    #[test]
    fn the_pool_excludes_the_random_basic_weakness_placeholder() {
        assert!(!weakness_pool().contains(&codes::RANDOM_BASIC_WEAKNESS));
    }

    /// Every pool card is implemented. Seating refuses a deck holding one
    /// that isn't, so a draw of it would make Start fail.
    #[test]
    fn every_pool_card_is_playable() {
        let unplayable: Vec<&CardCode> = weakness_pool()
            .iter()
            .filter(|code| !crate::REGISTRY.is_playable(code))
            .collect();
        assert!(
            unplayable.is_empty(),
            "pool cards without an implementation: {unplayable:?}"
        );
    }

    /// The classes a deck's 30 counted cards may come from, by investigator:
    /// the primary and secondary class of each card back's *"Deckbuilding
    /// Options"*, plus Neutral. Hand-written, since nothing reads them from
    /// `back_text`. TODO(#783): read them in the deckbuilding validator.
    fn allowed_classes(investigator: &CardCode) -> [Class; 3] {
        [
            (
                roland_banks::CODE,
                [Class::Guardian, Class::Seeker, Class::Neutral],
            ),
            (
                daisy_walker::CODE,
                [Class::Seeker, Class::Mystic, Class::Neutral],
            ),
            (
                skids_otoole::CODE,
                [Class::Rogue, Class::Guardian, Class::Neutral],
            ),
            (
                agnes_baker::CODE,
                [Class::Mystic, Class::Survivor, Class::Neutral],
            ),
            (
                wendy_adams::CODE,
                [Class::Survivor, Class::Rogue, Class::Neutral],
            ),
        ]
        .into_iter()
        .find_map(|(code, classes)| (code == *investigator).then_some(classes))
        .unwrap_or_else(|| panic!("no default deck expected for {investigator}"))
    }

    /// A player card's level, read off its kind.
    fn level(meta: &CardMetadata) -> Option<u8> {
        match meta.kind {
            CardKind::Asset { xp, .. }
            | CardKind::Event { xp, .. }
            | CardKind::Skill { xp, .. } => xp,
            _ => None,
        }
    }

    fn meta(code: &CardCode) -> &'static CardMetadata {
        crate::REGISTRY
            .metadata_for(code)
            .unwrap_or_else(|| panic!("{code} is not in the corpus"))
    }

    /// The lobby's pool offers the five core investigators, in card order.
    #[test]
    fn there_is_one_default_deck_per_core_investigator_in_pool_order() {
        let investigators: Vec<&CardCode> = DEFAULT_DECKS.iter().map(|d| &d.investigator).collect();
        assert_eq!(
            investigators,
            [
                &roland_banks::CODE,
                &daisy_walker::CODE,
                &skids_otoole::CODE,
                &agnes_baker::CODE,
                &wendy_adams::CODE,
            ]
        );
    }

    /// Each deck's 30 counted cards meet its investigator's card back:
    /// *"Deck Size: 30"*, level 0 only, from the classes its *"Deckbuilding
    /// Options"* name, and `glossary/Deckbuilding.md`'s *"may not include more
    /// than 2 copies (by title) of any given player card."*
    #[test]
    fn each_default_deck_counts_thirty_legal_cards() {
        for deck in DEFAULT_DECKS {
            let who = &deck.investigator;
            assert_eq!(deck.cards.len(), 30, "{who}: deck size");
            let mut titles: Vec<(&str, usize)> = Vec::new();
            for code in deck.cards {
                let meta = meta(code);
                assert_eq!(level(meta), Some(0), "{who}: {code} is not level 0");
                assert!(meta.weakness.is_none(), "{who}: {code} is a weakness");
                let class = meta.class().expect("a player card has a class");
                assert!(
                    allowed_classes(who).contains(&class),
                    "{who}: {code} is {class:?}"
                );
                match titles.iter_mut().find(|(t, _)| *t == meta.name) {
                    Some((_, n)) => *n += 1,
                    None => titles.push((&meta.name, 1)),
                }
            }
            let over: Vec<_> = titles.iter().filter(|(_, n)| *n > 2).collect();
            assert!(over.is_empty(), "{who}: more than 2 copies of {over:?}");
        }
    }

    /// Each deck carries its investigator's signatures, the cards named on its
    /// card back's *"Deckbuilding Requirements"*: exactly one copy each, per
    /// `glossary/Signature_Cards.md`'s *"If no number is specified, that number
    /// is 1."*
    #[test]
    fn each_default_deck_carries_its_printed_signatures_once() {
        let expected = [
            (
                roland_banks::CODE,
                [roland_38_special::CODE, cover_up::CODE],
            ),
            (
                daisy_walker::CODE,
                [daisys_tote_bag::CODE, the_necronomicon::CODE],
            ),
            (skids_otoole::CODE, [on_the_lam::CODE, hospital_debts::CODE]),
            (
                agnes_baker::CODE,
                [heirloom_of_hyperborea::CODE, dark_memory::CODE],
            ),
            (
                wendy_adams::CODE,
                [wendys_amulet::CODE, abandoned_and_alone::CODE],
            ),
        ];
        for (deck, (investigator, signatures)) in DEFAULT_DECKS.iter().zip(expected) {
            assert_eq!(deck.investigator, investigator);
            assert_eq!(deck.signatures, signatures, "{investigator}: signatures");
            let seated = deck.seated(&InvestigatorRecord::default());
            for code in &signatures {
                let copies = seated.deck.iter().filter(|&c| c == code).count();
                assert_eq!(copies, 1, "{investigator}: copies of {code}");
            }
        }
    }

    /// Each fixed weakness is one of the core set's basic weaknesses: a card
    /// the random draw could have dealt.
    #[test]
    fn each_fixed_weakness_is_a_core_basic_weakness() {
        for deck in DEFAULT_DECKS {
            let meta = meta(&deck.weakness);
            assert_eq!(
                meta.weakness,
                Some(WeaknessKind::Basic),
                "{}",
                deck.weakness
            );
            assert!(
                weakness_pool().contains(&deck.weakness),
                "{} is not in the weakness pool",
                deck.weakness
            );
        }
    }

    /// A fixed pick is dealt the fixed weakness, and a random one has it drawn.
    #[test]
    fn a_fixed_pick_is_dealt_the_fixed_weakness_and_a_random_one_a_draw() {
        for deck in DEFAULT_DECKS {
            assert_eq!(
                deck.basic_weakness(WeaknessChoice::Fixed),
                BasicWeakness::Fixed(deck.weakness.clone())
            );
            assert_eq!(
                deck.basic_weakness(WeaknessChoice::Random),
                BasicWeakness::Random
            );
        }
    }

    /// A seated deck is the 30 cards, the two signatures and the basic
    /// weakness its investigator's record keeps, which needn't be the fixed one.
    #[test]
    fn a_seated_deck_holds_the_basic_weakness_the_record_keeps() {
        for deck in DEFAULT_DECKS {
            let record = InvestigatorRecord {
                basic_weaknesses: vec![amnesia::CODE],
                ..InvestigatorRecord::default()
            };
            let seated = deck.seated(&record);
            assert_eq!(seated.investigator, deck.investigator);
            assert_eq!(seated.deck.len(), 30 + 2 + 1, "{}", deck.investigator);
            assert_eq!(seated.deck.last(), Some(&amnesia::CODE));
        }
    }

    /// Seating refuses an unimplemented card, so every card a default deck
    /// holds must be playable.
    #[test]
    fn every_card_a_default_deck_seats_is_playable() {
        for deck in DEFAULT_DECKS {
            let unplayable: Vec<CardCode> = deck
                .roster_entry()
                .deck
                .into_iter()
                .filter(|code| !crate::REGISTRY.is_playable(code))
                .collect();
            assert!(
                unplayable.is_empty(),
                "{}: not playable: {unplayable:?}",
                deck.investigator
            );
        }
    }
}
