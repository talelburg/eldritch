//! The random basic weakness draw: [`decks::complete_decks`] draws one for
//! each deck that needs it, from the core pool less every copy already in a
//! deck, and returns what is left.
//!
//! Rules: `glossary/Deckbuilding.md`, *"Each required random basic weakness is
//! added to a player's deck at the end of the deckbuilding process."* The pool
//! is the Official FAQ's, `Frequently_Asked_Questions.md` lines 59-61.

use std::collections::BTreeSet;

use card_dsl::card_data::CardCode;
use cards::decks::{self, CompletedDecks, PickedDeck, PoolShortfall};
use cards::impls::{
    amnesia, daisy_walker, guts, knife, paranoia, roland_banks, silver_twilight_acolyte,
};
use game_core::action::RosterEntry;
use game_core::test_support::index_source;

/// Enough seeds that a pair of draws from the ten-card pool gives every pair
/// it can: the two Amnesias come up once in 45.
const SEEDS: u64 = 1_000;

fn picked(investigator: CardCode, deck: &[CardCode], needs_weakness: bool) -> PickedDeck {
    PickedDeck {
        investigator,
        deck: deck.to_vec(),
        needs_weakness,
    }
}

fn complete(picked: Vec<PickedDeck>, seed: u64) -> Result<CompletedDecks, PoolShortfall> {
    decks::complete_decks(decks::weakness_pool(), picked, index_source(seed))
}

fn copies(cards: &[CardCode], code: &CardCode) -> usize {
    cards.iter().filter(|card| *card == code).count()
}

/// Roland holds the pool's only Silver Twilight Acolyte 01102, so Daisy can't
/// draw it, and eight of the ten cards are left.
#[test]
fn a_draw_never_copies_a_fixed_weakness_the_pool_holds_once() {
    for seed in 0..SEEDS {
        let completed = complete(
            vec![
                picked(
                    roland_banks::CODE,
                    &[guts::CODE, silver_twilight_acolyte::CODE],
                    false,
                ),
                picked(daisy_walker::CODE, &[knife::CODE], true),
            ],
            seed,
        )
        .expect("the pool holds a weakness for Daisy");

        let [roland, daisy] = &completed.roster[..] else {
            panic!("seed {seed}: two decks go in and {completed:?} came out");
        };
        assert_eq!(
            *roland,
            RosterEntry {
                investigator: roland_banks::CODE,
                deck: vec![guts::CODE, silver_twilight_acolyte::CODE],
            },
            "seed {seed}: a deck that needs nothing is unchanged"
        );
        assert_eq!(daisy.investigator, daisy_walker::CODE);
        let [kept, drawn] = &daisy.deck[..] else {
            panic!(
                "seed {seed}: Daisy draws one weakness, got {:?}",
                daisy.deck
            );
        };
        assert_eq!(*kept, knife::CODE, "seed {seed}");
        assert_ne!(*drawn, silver_twilight_acolyte::CODE, "seed {seed}");
        assert_eq!(completed.remaining_pool.len(), 8, "seed {seed}");
        // Every copy is in a deck or still in the pool.
        let mut all = completed.remaining_pool.clone();
        all.extend([silver_twilight_acolyte::CODE, drawn.clone()]);
        all.sort();
        let mut pool = decks::weakness_pool().to_vec();
        pool.sort();
        assert_eq!(all, pool, "seed {seed}");
    }
}

/// The box holds two copies each of Amnesia 01096 and Paranoia 01097, and one
/// of every other weakness.
#[test]
fn two_draws_repeat_only_the_weaknesses_the_pool_holds_twice() {
    let mut repeated: BTreeSet<CardCode> = BTreeSet::new();
    for seed in 0..SEEDS {
        let completed = complete(
            vec![
                picked(roland_banks::CODE, &[], true),
                picked(daisy_walker::CODE, &[], true),
            ],
            seed,
        )
        .expect("the pool holds two weaknesses");

        let [roland, daisy] = &completed.roster[..] else {
            panic!("seed {seed}: two decks go in and {completed:?} came out");
        };
        assert_eq!(roland.deck.len(), 1, "seed {seed}");
        assert_eq!(daisy.deck.len(), 1, "seed {seed}");
        if roland.deck == daisy.deck {
            repeated.insert(roland.deck[0].clone());
        }
    }
    assert_eq!(
        repeated,
        BTreeSet::from([amnesia::CODE, paranoia::CODE]),
        "the weaknesses both investigators drew"
    );
}

/// Only the copy that is in a deck leaves the pool: Amnesia 01096's second one
/// can still be drawn.
#[test]
fn a_fixed_copy_leaves_the_pools_other_copy_in_it() {
    let amnesia_fixed = picked(roland_banks::CODE, &[amnesia::CODE], false);

    let completed = complete(vec![amnesia_fixed], 0).expect("nothing is drawn");

    assert_eq!(completed.remaining_pool.len(), 9);
    assert_eq!(copies(&completed.remaining_pool, &amnesia::CODE), 1);
}

/// The copies already in a deck count against the pool: one card is in it, and
/// it is Roland's.
#[test]
fn a_pool_with_too_few_cards_left_is_a_shortfall() {
    let result = decks::complete_decks(
        &[paranoia::CODE],
        vec![
            picked(roland_banks::CODE, &[paranoia::CODE], false),
            picked(daisy_walker::CODE, &[], true),
        ],
        index_source(0),
    );

    assert_eq!(
        result,
        Err(PoolShortfall {
            needed: 1,
            available: 0
        })
    );
}
