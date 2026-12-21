//! The basic weakness deal at Begin campaign: [`decks::deal_basic_weaknesses`]
//! gives each investigator one, a fixed one as it is and a random one drawn
//! from the core pool less every copy already dealt; and
//! [`decks::remaining_pool`] is what living investigators leave of the pool.
//!
//! Rules: `glossary/Deckbuilding.md`, *"Each required random basic weakness is
//! added to a player's deck at the end of the deckbuilding process."* The pool
//! is the Official FAQ's, `Frequently_Asked_Questions.md` lines 59-61.

use std::collections::BTreeSet;

use card_dsl::card_data::CardCode;
use cards::decks::{self, BasicWeakness, PoolShortfall};
use cards::impls::{amnesia, daisy_walker, paranoia, roland_banks, silver_twilight_acolyte};
use game_core::state::{
    CampaignRecord, ChaosBag, Difficulty, InvestigatorFate, InvestigatorRecord,
};
use game_core::test_support::index_source;

/// Enough seeds that a pair of draws from the ten-card pool gives every pair
/// it can: the two Amnesias come up once in 45.
const SEEDS: u64 = 1_000;

fn deal(picks: &[BasicWeakness], seed: u64) -> Result<Vec<CardCode>, PoolShortfall> {
    decks::deal_basic_weaknesses(decks::weakness_pool(), picks, index_source(seed))
}

fn copies(cards: &[CardCode], code: &CardCode) -> usize {
    cards.iter().filter(|card| *card == code).count()
}

/// Roland holds the pool's only Silver Twilight Acolyte 01102 as his fixed
/// weakness, so Daisy, drawing after him or before him, can't draw it.
#[test]
fn a_draw_never_copies_a_fixed_weakness_the_pool_holds_once() {
    for seed in 0..SEEDS {
        for fixed_first in [true, false] {
            let fixed = BasicWeakness::Fixed(silver_twilight_acolyte::CODE);
            let picks = if fixed_first {
                [fixed, BasicWeakness::Random]
            } else {
                [BasicWeakness::Random, fixed]
            };

            let dealt = deal(&picks, seed).expect("the pool holds a weakness for Daisy");

            let (roland, daisy) = if fixed_first {
                (&dealt[0], &dealt[1])
            } else {
                (&dealt[1], &dealt[0])
            };
            assert_eq!(dealt.len(), 2, "seed {seed}");
            assert_eq!(*roland, silver_twilight_acolyte::CODE, "seed {seed}");
            assert_ne!(*daisy, silver_twilight_acolyte::CODE, "seed {seed}");
        }
    }
}

/// The box holds two copies each of Amnesia 01096 and Paranoia 01097, and one
/// of every other weakness.
#[test]
fn two_draws_repeat_only_the_weaknesses_the_pool_holds_twice() {
    let mut repeated: BTreeSet<CardCode> = BTreeSet::new();
    for seed in 0..SEEDS {
        let dealt = deal(&[BasicWeakness::Random, BasicWeakness::Random], seed)
            .expect("the pool holds two weaknesses");

        let [roland, daisy] = &dealt[..] else {
            panic!("seed {seed}: two picks go in and {dealt:?} came out");
        };
        if roland == daisy {
            repeated.insert(roland.clone());
        }
    }
    assert_eq!(
        repeated,
        BTreeSet::from([amnesia::CODE, paranoia::CODE]),
        "the weaknesses both investigators drew"
    );
}

/// A fixed weakness counts against the pool: one card is in it, and it is
/// Roland's.
#[test]
fn a_pool_with_too_few_cards_left_is_a_shortfall() {
    let result = decks::deal_basic_weaknesses(
        &[paranoia::CODE],
        &[BasicWeakness::Fixed(paranoia::CODE), BasicWeakness::Random],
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

fn record_with(investigators: [(CardCode, Vec<CardCode>, InvestigatorFate); 2]) -> CampaignRecord {
    investigators.into_iter().fold(
        CampaignRecord::new(Difficulty::Standard, ChaosBag::new([])),
        |record, (code, basic_weaknesses, fate)| {
            record.with_investigator(
                code,
                InvestigatorRecord {
                    basic_weaknesses,
                    fate,
                    ..InvestigatorRecord::default()
                },
            )
        },
    )
}

/// Only the copy an investigator holds leaves the pool: Amnesia 01096's
/// second one stays in it.
#[test]
fn the_remaining_pool_is_the_pool_less_what_living_investigators_hold() {
    let record = record_with([
        (
            roland_banks::CODE,
            vec![amnesia::CODE],
            InvestigatorFate::Alive,
        ),
        (
            daisy_walker::CODE,
            vec![silver_twilight_acolyte::CODE],
            InvestigatorFate::Alive,
        ),
    ]);

    let remaining = decks::remaining_pool(decks::weakness_pool(), &record);

    assert_eq!(remaining.len(), 8);
    assert_eq!(copies(&remaining, &amnesia::CODE), 1);
    assert_eq!(copies(&remaining, &silver_twilight_acolyte::CODE), 0);
}

/// A killed investigator's weakness is back in the pool.
#[test]
fn a_killed_investigators_weakness_is_back_in_the_remaining_pool() {
    let record = record_with([
        (
            roland_banks::CODE,
            vec![amnesia::CODE],
            InvestigatorFate::Alive,
        ),
        (
            daisy_walker::CODE,
            vec![silver_twilight_acolyte::CODE],
            InvestigatorFate::Killed,
        ),
    ]);

    let remaining = decks::remaining_pool(decks::weakness_pool(), &record);

    assert_eq!(remaining.len(), 9);
    assert_eq!(copies(&remaining, &silver_twilight_acolyte::CODE), 1);
}
