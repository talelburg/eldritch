//! Every card the weakness pool can deal resolves when its bearer draws it.
//!
//! A game under the production [`cards::REGISTRIES`] seats Roland with each of
//! the pool's eight titles in turn, and the Draw action brings it into play.
//!
//! `glossary/Weakness.md`: *"When an investigator draws a weakness with an
//! encounter cardtype (for example, an enemy or a treachery weakness), resolve
//! that card as if it were just drawn from the encounter deck."*
//!
//! The pool's eight titles, printed text from
//! `data/arkhamdb-snapshot/pack/core/core.json`:
//!
//! - Amnesia 01096: *"**Revelation** - Choose and discard all but 1 card from
//!   your hand."*
//! - Paranoia 01097: *"**Revelation** - Discard all your resources."*
//! - Haunted 01098, Psychosis 01099, Hypochondria 01100: *"**Revelation** - Add
//!   \[the card\] to your threat area."*
//! - Mob Enforcer 01101, Silver Twilight Acolyte 01102, Stubborn Detective
//!   01103: enemies with *"**Prey** - Bearer only. Hunter."* and no Spawn
//!   instruction, so `glossary/Spawn.md`: *"If the enemy does not have a "Spawn
//!   –" instruction, the investigator drawing the enemy spawns it engaged with
//!   him/her, unless it is aloof."*
//!
//! Each card's own file pins what its effect does; this one pins that the
//! pool holds nothing the draw path leaves stranded in hand.

use std::collections::BTreeSet;
use std::slice;

use card_dsl::card_data::CardCode;
use cards::impls::{
    amnesia, guts, haunted, hypochondria, mob_enforcer, paranoia, psychosis, roland_banks,
    silver_twilight_acolyte, stubborn_detective, unexpected_courage,
};
use cards::{codes, weakness_pool, REGISTRIES};
use game_core::action::RosterEntry;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::OptionTarget;
use game_core::state::{GameState, GameStateBuilder, InvestigatorId, LocationId, Owner};
use game_core::test_support::{location, seat_roster, TestSession};

// The Study 01111, the starting location.

const STUDY_ID: LocationId = LocationId(10);
/// Four skills to fill out the deck: Guts 01089 and Unexpected Courage 01093,
/// two each. With the weakness that is five cards, so the opening hand
/// draws every one of them, sets the weakness aside (setup step 8), and the
/// mulligan's close shuffles it back as the deck's only card.
const DECK: [CardCode; 4] = [
    guts::CODE,
    guts::CODE,
    unexpected_courage::CODE,
    unexpected_courage::CODE,
];

const THREAT_AREA_WEAKNESSES: [CardCode; 3] = [haunted::CODE, psychosis::CODE, hypochondria::CODE];
const ENEMY_WEAKNESSES: [CardCode; 3] = [
    mob_enforcer::CODE,
    silver_twilight_acolyte::CODE,
    stubborn_detective::CODE,
];

const BEARER: InvestigatorId = InvestigatorId(1);

fn board() -> GameState {
    GameStateBuilder::new()
        .with_registries(REGISTRIES)
        .with_location(location(STUDY_ID).as_card(codes::STUDY).unrevealed())
        .build()
}

/// Roland seated with the basic weakness `code`, the mulligan kept, at his turn
/// menu with the weakness alone in his deck.
fn seated(code: &CardCode) -> TestSession {
    let roster = [RosterEntry {
        investigator: roland_banks::CODE,
        deck: DECK.iter().chain([code]).cloned().collect(),
    }];
    let session = seat_roster(board(), Some(STUDY_ID), &roster, REGISTRIES, None);
    session.assert_at_turn_menu(BEARER);
    assert_eq!(
        session.state().investigators[&BEARER].deck,
        slice::from_ref(code),
        "the weakness alone is left"
    );
    session
}

/// Draw the weakness `code` and answer the one prompt a pool card raises here:
/// Amnesia's choice of the hand card to keep.
fn draw(session: TestSession, code: &CardCode) -> TestSession {
    let session = session.take(&TurnAction::Draw {
        investigator: BEARER,
    });
    if *code == amnesia::CODE {
        session.pick(OptionTarget::HandCard {
            investigator: BEARER,
            hand_index: 0,
        })
    } else {
        session
    }
}

/// `code` has resolved: it left the hand for where its card text puts it.
fn assert_resolved(session: &TestSession, code: &CardCode) {
    session.assert_at_turn_menu(BEARER);
    let state = session.state();
    let inv = &state.investigators[&BEARER];
    assert!(!inv.hand.contains(code), "{code} left the hand");
    if *code == amnesia::CODE {
        // Kept one of the four skills and discarded the other three, then
        // Amnesia itself.
        assert_eq!(inv.hand.len(), 1, "Amnesia keeps one card");
        assert_eq!(inv.discard.len(), 4, "three skills and Amnesia");
        assert_eq!(inv.discard.last(), Some(code), "{code}");
    } else if *code == paranoia::CODE {
        assert_eq!(inv.discard, vec![code.clone()], "{code}");
    } else if THREAT_AREA_WEAKNESSES.contains(code) {
        let placed = inv
            .threat_area
            .iter()
            .find(|c| &c.code == code)
            .unwrap_or_else(|| panic!("{code} is in the threat area"));
        assert_eq!(placed.owner, Owner::Investigator(BEARER));
    } else if ENEMY_WEAKNESSES.contains(code) {
        let enemy = state
            .enemies
            .values()
            .find(|e| &e.code == code)
            .unwrap_or_else(|| panic!("{code} is in play"));
        assert_eq!(state.engaged_investigator(enemy.id), Some(BEARER), "{code}");
        assert_eq!(enemy.owner, Owner::Investigator(BEARER), "{code}");
    } else {
        panic!("{code} is not one of the pool's eight titles");
    }
}

#[test]
fn every_pool_card_resolves_when_its_bearer_draws_it() {
    let titles: BTreeSet<&CardCode> = weakness_pool::weakness_pool().iter().collect();
    for code in titles {
        assert_resolved(&draw(seated(code), code), code);
    }
}
