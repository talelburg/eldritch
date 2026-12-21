//! The basic weaknesses Begin campaign deals the investigators' decks.
//!
//! The **weakness pool** is what a random basic weakness is drawn from.
//! [`deal_basic_weaknesses`] deals each investigator theirs once, at Begin
//! campaign, for the campaign record to keep, and every Start seats it with
//! the investigator's imported decklist
//! ([`Decklist::seated`](crate::decklist::Decklist::seated)). See **Basic
//! weakness / weakness pool** in `GLOSSARY.md`.

use std::{error::Error, fmt, iter, sync::OnceLock};

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, WeaknessKind};
use game_core::state::{CampaignRecord, InvestigatorFate};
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

/// The weakness pool holds too few cards for the investigators that need one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolShortfall {
    /// How many investigators need a random basic weakness.
    pub needed: usize,
    /// How many cards the pool holds.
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

/// Deal `investigators` investigators, in order, a random basic weakness each,
/// drawn from `pool`. Begin campaign deals them once, and the campaign record
/// keeps them for every Start.
///
/// The investigators share the pool, as the Official FAQ has it for one
/// collection, and draw without replacement
/// (`data/official-faq/Frequently_Asked_Questions.md` lines 59-61: *"a pool of
/// weaknesses consisting of only the 10 weaknesses in a single copy of the
/// Core Set. This leaves a pool of 8 weaknesses remaining"*).
///
/// `next_index` is the randomness: given a count, at least 1, it returns an
/// index below it.
///
/// # Errors
///
/// [`PoolShortfall`] if more investigators need a weakness than the pool
/// holds.
///
/// # Panics
///
/// If `next_index` returns an index that isn't below the count it was given.
pub fn deal_basic_weaknesses(
    pool: &[CardCode],
    investigators: usize,
    mut next_index: impl FnMut(usize) -> usize,
) -> Result<Vec<CardCode>, PoolShortfall> {
    let mut remaining = pool.to_vec();
    if investigators > remaining.len() {
        return Err(PoolShortfall {
            needed: investigators,
            available: remaining.len(),
        });
    }
    Ok((0..investigators)
        .map(|_| remaining.remove(next_index(remaining.len())))
        .collect())
}

/// The **remaining pool** a game starts with: `pool` less the basic
/// weaknesses `record` keeps for every investigator still
/// [`Alive`](InvestigatorFate::Alive), one copy each.
#[must_use]
pub fn remaining_pool(pool: &[CardCode], record: &CampaignRecord) -> Vec<CardCode> {
    let mut remaining = pool.to_vec();
    let held = record
        .investigators()
        .values()
        .filter(|investigator| investigator.fate == InvestigatorFate::Alive)
        .flat_map(|investigator| &investigator.basic_weaknesses);
    for code in held {
        if let Some(at) = remaining.iter().position(|copy| copy == code) {
            remaining.remove(at);
        }
    }
    remaining
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::impls::{
        amnesia, haunted, hypochondria, mob_enforcer, paranoia, psychosis, silver_twilight_acolyte,
        stubborn_detective,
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
}
