//! Bulletproof Vest 01094 end-to-end against the real corpus.
//!
//! No printed text: the card is its metadata
//! (`data/arkhamdb-snapshot/pack/core/core.json`: `"slot": "Body"`,
//! `"health": 4`, cost 2, one `[combat]` and one `[wild]` icon), and it has no
//! rulings (`data/arkhamdb-faq/no-rulings.txt`).

use cards::impls::{bulletproof_vest, leather_coat};
use cards::TEST_REGISTRIES;
use game_core::event::Event;
use game_core::state::{
    ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{location, seat, BoardLookup as _, Seat, Share, TestSession};
use game_core::{assert_event, assert_no_event};

// Leather Coat 01072: another Body asset, to fill the slot first.

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

/// `investigator`'s turn at `HERE`.
fn board(investigator: Seat) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(investigator.at(HERE))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}

#[test]
fn it_costs_two_and_takes_the_body_slot() {
    let session = board(
        seat(1)
            .in_play([leather_coat::CODE])
            .hand([bulletproof_vest::CODE])
            .resources(5),
    )
    .play(INV, bulletproof_vest::CODE);

    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.resources, 3);
    assert_eq!(inv.cards_in_play.len(), 1, "one Body slot");
    assert_eq!(inv.cards_in_play[0].code, bulletproof_vest::CODE);
    assert_eq!(inv.discard, [leather_coat::CODE]);
}

#[test]
fn it_soaks_three_damage_and_stays_in_play() {
    let session = board(seat(1).in_play([bulletproof_vest::CODE]));
    let card = session.state().card(INV, bulletproof_vest::CODE);

    let session = session
        .take_damage(INV, 3)
        .assign([(card, Share::damage(3))]);

    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.damage(), 0);
    assert_eq!(inv.cards_in_play.len(), 1);
}

#[test]
fn it_soaks_a_fourth_damage_and_is_discarded() {
    let session = board(seat(1).in_play([bulletproof_vest::CODE]));
    let card = session.state().card(INV, bulletproof_vest::CODE);
    let me = session.state().investigator_card(INV);

    let session = session
        .take_damage(INV, 5)
        .assign([(card, Share::damage(4)), (me, Share::damage(1))]);

    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.damage(), 1);
    assert!(inv.cards_in_play.is_empty());
    assert_eq!(inv.discard, [bulletproof_vest::CODE]);
}

#[test]
fn it_soaks_no_horror() {
    let session = board(seat(1).in_play([bulletproof_vest::CODE]));
    let card = session.state().card(INV, bulletproof_vest::CODE);

    let session = session.take_horror(INV, 1);

    assert_eq!(session.offered_at(&card), 0);
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.horror(), 1);
    assert_eq!(inv.cards_in_play.len(), 1);
    assert_no_event!(session.events(), Event::CardDiscarded { .. });
}

/// Its `[combat]` and `[wild]` icons both count on a combat test, and only the
/// `[wild]` on another.
#[test]
fn it_commits_its_two_icons() {
    for (skill, margin) in [(SkillKind::Combat, 2), (SkillKind::Agility, 1)] {
        // The stock 3 in every skill, against 3.
        let session = board(seat(1).hand([bulletproof_vest::CODE]))
            .test_skill(INV, skill, 3)
            .commit(&[bulletproof_vest::CODE]);
        assert_event!(
            session.events(),
            Event::SkillTestSucceeded { margin: m, .. } if *m == margin
        );
    }
}
