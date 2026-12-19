//! Seating a roster resolves investigator stats from the real corpus
//! ([`game_core::card_registry::CardRegistry`]) and takes the deck from the
//! payload.
//!
//! Integration test so it can run against `cards::TEST_REGISTRIES` (per the test layering in
//! `docs/agents/standards.md`). The playable-gate tests run against the
//! production `cards::REGISTRY` instead, since `TEST_REGISTRIES` accepts every
//! code.

use cards::codes;
use cards::impls::{agnes_baker, emergency_cache, holy_rosary, magnifying_glass, roland_banks};
use std::sync::LazyLock;

use card_dsl::card_data::{CardCode, CardMetadata};
use cards::{REGISTRIES, TEST_REGISTRIES};
use game_core::action::RosterEntry;
use game_core::creation::StartRefusal;
use game_core::engine::{self, ApplyResult, EngineOutcome, Registries};
use game_core::state::{InvestigatorId, Skills};
use game_core::test_support::{self, stock_inputs, MockRegistry, TEST_INV, TEST_SCENARIOS};

/// A game started with `roster`, at its first mulligan.
fn started(roster: Vec<RosterEntry>) -> ApplyResult {
    engine::start_game(&stock_inputs(roster), TEST_REGISTRIES).expect("the game starts")
}

/// Start a game with `roster` (lead 0) under `registries` and return why it is
/// refused.
fn refused_roster(roster: &[RosterEntry], registries: Registries) -> String {
    match engine::start_game(&stock_inputs(roster.to_vec()), registries) {
        Err(StartRefusal::Seating(reason)) => reason,
        other => panic!("expected the roster refused, got {other:?}"),
    }
}

#[test]
fn seats_roland_with_corpus_stats_and_payload_deck() {
    let deck = vec![magnifying_glass::CODE, magnifying_glass::CODE];
    let roster = vec![RosterEntry {
        investigator: roland_banks::CODE,
        deck: deck.clone(),
    }];

    let result = started(roster);

    // The game opens at the first investigator's mulligan prompt
    // (AwaitingInput).
    assert!(
        matches!(result.outcome, EngineOutcome::AwaitingInput { .. }),
        "the game opens at the mulligan prompt, got {:?}",
        result.outcome
    );
    let inv = result
        .state
        .investigators
        .get(&InvestigatorId(1))
        .expect("Roland seated at id 1");
    assert_eq!(inv.name, "Roland Banks");
    assert_eq!(
        inv.skills,
        Skills {
            willpower: 3,
            intellect: 3,
            combat: 4,
            agility: 2
        }
    );
    assert_eq!(inv.max_health(TEST_REGISTRIES.cards), 9);
    assert_eq!(inv.max_sanity(TEST_REGISTRIES.cards), 5);
    // Deck + hand together account for the 2 supplied cards (the 5-card
    // opening-hand draw takes only what's available).
    assert_eq!(inv.deck.len() + inv.hand.len(), deck.len());
}

/// Agnes Baker 01004 (`pack/core/core.json`): Willpower 5, Intellect 2,
/// Combat 2, Agility 3; health 6, sanity 8.
#[test]
fn seats_agnes_with_corpus_stats_and_payload_deck() {
    let deck = vec![holy_rosary::CODE, emergency_cache::CODE];
    let roster = vec![RosterEntry {
        investigator: agnes_baker::CODE,
        deck: deck.clone(),
    }];

    let result = started(roster);

    assert!(
        matches!(result.outcome, EngineOutcome::AwaitingInput { .. }),
        "the game opens at the mulligan prompt, got {:?}",
        result.outcome
    );
    let inv = result
        .state
        .investigators
        .get(&InvestigatorId(1))
        .expect("Agnes seated at id 1");
    assert_eq!(inv.name, "Agnes Baker");
    assert_eq!(inv.investigator_card.code, agnes_baker::CODE);
    assert_eq!(
        inv.skills,
        Skills {
            willpower: 5,
            intellect: 2,
            combat: 2,
            agility: 3
        }
    );
    assert_eq!(inv.max_health(TEST_REGISTRIES.cards), 6);
    assert_eq!(inv.max_sanity(TEST_REGISTRIES.cards), 8);
    assert_eq!(inv.deck.len() + inv.hand.len(), deck.len());
}

#[test]
fn rejects_non_investigator_code() {
    // 01030 (Magnifying Glass) is an Asset, not an investigator.
    let roster = vec![RosterEntry {
        investigator: magnifying_glass::CODE,
        deck: vec![],
    }];
    let refusal = refused_roster(&roster, TEST_REGISTRIES);
    assert!(
        refusal.contains("is not a seatable investigator"),
        "{refusal}"
    );
}

#[test]
fn seated_investigator_carries_its_card_code() {
    let roster = vec![RosterEntry {
        investigator: roland_banks::CODE,
        deck: vec![],
    }];
    let result = started(roster);
    let inv = result
        .state
        .investigators
        .get(&InvestigatorId(1))
        .expect("Roland seated at id 1");
    assert_eq!(inv.investigator_card.code, roland_banks::CODE);
}

/// Why starting a game with Roland 01001 and `deck` is refused under
/// [`REGISTRIES`].
fn refused_reason(deck: &[CardCode]) -> String {
    for code in [
        codes::UNIMPLEMENTED_SHOTGUN,
        codes::UNIMPLEMENTED_HOT_STREAK,
    ] {
        assert!(
            !cards::REGISTRY.is_playable(&code),
            "{code} is implemented now; pick another unimplemented card"
        );
    }
    let roster = vec![RosterEntry {
        investigator: roland_banks::CODE,
        deck: deck.to_vec(),
    }];
    refused_roster(&roster, REGISTRIES)
}

#[test]
fn refuses_a_deck_with_an_unimplemented_card_and_names_it() {
    let reason = refused_reason(&[magnifying_glass::CODE, codes::UNIMPLEMENTED_SHOTGUN]);
    assert!(
        reason.contains(codes::UNIMPLEMENTED_SHOTGUN.as_str()),
        "reason names {}: {reason}",
        codes::UNIMPLEMENTED_SHOTGUN
    );
}

#[test]
fn refuses_a_deck_with_two_unimplemented_cards_and_names_both() {
    let reason = refused_reason(&[
        codes::UNIMPLEMENTED_SHOTGUN,
        magnifying_glass::CODE,
        codes::UNIMPLEMENTED_HOT_STREAK,
        codes::UNIMPLEMENTED_SHOTGUN,
    ]);
    assert!(
        reason.contains(codes::UNIMPLEMENTED_SHOTGUN.as_str()),
        "reason names {}: {reason}",
        codes::UNIMPLEMENTED_SHOTGUN
    );
    assert!(
        reason.contains(codes::UNIMPLEMENTED_HOT_STREAK.as_str()),
        "reason names {}: {reason}",
        codes::UNIMPLEMENTED_HOT_STREAK
    );
    assert_eq!(
        reason
            .matches(codes::UNIMPLEMENTED_SHOTGUN.as_str())
            .count(),
        1,
        "a repeated code is named once: {reason}"
    );
}

/// A code that is deliberately no card.
const UNKNOWN_CODE: &str = "99999";

#[test]
fn rejects_unknown_code() {
    let roster = vec![RosterEntry {
        investigator: CardCode::new(UNKNOWN_CODE),
        deck: vec![],
    }];
    let refusal = refused_roster(&roster, TEST_REGISTRIES);
    assert!(refusal.contains(UNKNOWN_CODE), "{refusal}");
}

/// One roster entry per `(investigator, deck)` pick.
fn roster_of(picks: &[(CardCode, &[CardCode])]) -> Vec<RosterEntry> {
    picks
        .iter()
        .map(|(investigator, deck)| RosterEntry {
            investigator: investigator.clone(),
            deck: deck.to_vec(),
        })
        .collect()
}

/// Appendix III step 1: *"Each player chooses a different investigator"*.
/// One code named twice is one investigator chosen twice.
#[test]
fn rejects_the_same_investigator_code_twice() {
    let roster = roster_of(&[(TEST_INV.into(), &[]), (TEST_INV.into(), &[])]);
    let reason = refused_roster(&roster, TEST_REGISTRIES);
    assert!(reason.contains(TEST_INV), "reason names the code: {reason}");
}

/// Two synthetic printings of one investigator: distinct codes, one name.
const PRINTING_A: CardCode = CardCode::from_static("_TEST_TWIN_A");
const PRINTING_B: CardCode = CardCode::from_static("_TEST_TWIN_B");

/// The binary's one mock: [`PRINTING_A`] and [`PRINTING_B`], both named
/// "Twin Investigator". The corpus has no two investigator codes sharing a
/// name, so the case needs synthetic cards.
fn twin_printings() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| {
        let printing = |code| CardMetadata {
            name: "Twin Investigator".to_owned(),
            ..test_support::test_investigator_card(code)
        };
        Registries {
            cards: MockRegistry::new()
                .with_card(printing(PRINTING_A))
                .with_card(printing(PRINTING_B))
                .build(),
            scenarios: &TEST_SCENARIOS,
        }
    });
    *REGISTRIES
}

/// Two printings of one investigator are one investigator to the players:
/// picking both is choosing the same investigator twice.
#[test]
fn rejects_two_printings_of_the_same_investigator() {
    let roster = roster_of(&[(PRINTING_A, &[]), (PRINTING_B, &[])]);
    let reason = refused_roster(&roster, twin_printings());
    assert!(
        reason.contains(PRINTING_A.as_str()) && reason.contains(PRINTING_B.as_str()),
        "reason names both codes: {reason}"
    );
}

/// A roster with a repeated investigator *and* an unimplemented card reports
/// the repeat: an identity fault comes before the roster's implementation gaps.
///
/// Under the production [`REGISTRIES`], which gates playability, so the
/// investigator is a printed one: Roland Banks 01001.
#[test]
fn reports_a_repeated_investigator_before_an_unimplemented_card() {
    assert!(
        !cards::REGISTRY.is_playable(&codes::UNIMPLEMENTED_SHOTGUN),
        "{} is implemented now",
        codes::UNIMPLEMENTED_SHOTGUN
    );
    let roster = roster_of(&[
        (roland_banks::CODE, &[codes::UNIMPLEMENTED_SHOTGUN]),
        (roland_banks::CODE, &[]),
    ]);
    let reason = refused_roster(&roster, REGISTRIES);
    assert!(
        reason.contains(roland_banks::CODE.as_str())
            && !reason.contains(codes::UNIMPLEMENTED_SHOTGUN.as_str()),
        "reason names the repeat, not the card: {reason}"
    );
}
