//! The basic weakness deal at Begin campaign: [`weakness_pool::deal_basic_weaknesses`]
//! gives each investigator one, drawn from the core pool less every copy
//! already dealt; and
//! [`weakness_pool::remaining_pool`] is what living investigators leave of the pool.
//!
//! Rules: `glossary/Deckbuilding.md`, *"Each required random basic weakness is
//! added to a player's deck at the end of the deckbuilding process."* The pool
//! is the Official FAQ's, `Frequently_Asked_Questions.md` lines 59-61.

use std::collections::BTreeSet;

use card_dsl::card_data::CardCode;
use cards::impls::{amnesia, daisy_walker, paranoia, roland_banks, silver_twilight_acolyte};
use cards::weakness_pool::{self, PoolShortfall};
use game_core::state::{
    CampaignRecord, ChaosBag, Difficulty, InvestigatorFate, InvestigatorRecord,
};
use game_core::test_support::index_source;

/// Enough seeds that a pair of draws from the ten-card pool gives every pair
/// it can: the two Amnesias come up once in 45.
const SEEDS: u64 = 1_000;

fn deal(investigators: usize, seed: u64) -> Result<Vec<CardCode>, PoolShortfall> {
    weakness_pool::deal_basic_weaknesses(
        weakness_pool::weakness_pool(),
        investigators,
        index_source(seed),
    )
}

fn copies(cards: &[CardCode], code: &CardCode) -> usize {
    cards.iter().filter(|card| *card == code).count()
}

/// The box holds two copies each of Amnesia 01096 and Paranoia 01097, and one
/// of every other weakness.
#[test]
fn two_draws_repeat_only_the_weaknesses_the_pool_holds_twice() {
    let mut repeated: BTreeSet<CardCode> = BTreeSet::new();
    for seed in 0..SEEDS {
        let dealt = deal(2, seed).expect("the pool holds two weaknesses");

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

/// One card is in the pool, and two investigators need one.
#[test]
fn a_pool_with_too_few_cards_is_a_shortfall() {
    let result = weakness_pool::deal_basic_weaknesses(&[paranoia::CODE], 2, index_source(0));

    assert_eq!(
        result,
        Err(PoolShortfall {
            needed: 2,
            available: 1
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

    let remaining = weakness_pool::remaining_pool(weakness_pool::weakness_pool(), &record);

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

    let remaining = weakness_pool::remaining_pool(weakness_pool::weakness_pool(), &record);

    assert_eq!(remaining.len(), 9);
    assert_eq!(copies(&remaining, &silver_twilight_acolyte::CODE), 1);
}
