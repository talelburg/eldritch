//! Leo De Luca 01054, the upgraded one, and what he shares with 01048.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01054):
//! > You may take an additional action during your turn.
//!
//! Unique, Ally slot, health 2, sanity 2, cost 5, one `[intellect]` icon.
//!
//! The two versions share a title, which is what uniqueness reads.
//! `glossary/Unique.md`: *"A player cannot bring into play a unique card if a
//! copy of that card (by title) is already in play."*
//!
//! His ruling (<https://arkhamdb.com/card/01054>): *"If Leo De Luca is discarded
//! mid-turn, you do not lose 1 action from your total pool of actions for the
//! turn. If you then play a second copy of the card, you gain a further
//! additional action."*

use card_dsl::card_data::CardCode;
use cards::impls::{beat_cop, leo_de_luca, leo_de_luca_1};
use cards::TEST_REGISTRIES;
use game_core::assert_event;
use game_core::engine;
use game_core::engine::enumerate::{PlaySource, TurnAction};
use game_core::event::Event;
use game_core::state::{
    ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{location, seat, BoardLookup as _, Seat, Share, TestSession};

// Beat Cop 01018: a Guardian Ally, to fill the Ally slot ahead of Leo.

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

const RESOURCE: TurnAction = TurnAction::Resource { investigator: INV };
const PLAY: TurnAction = TurnAction::PlayCard {
    investigator: INV,
    source: PlaySource::Hand(0),
};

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

/// The actions left this turn, standard and additional.
fn actions(session: &TestSession) -> u8 {
    engine::actions_available(session.state(), TEST_REGISTRIES.cards, INV).total()
}

fn in_play(session: &TestSession) -> Vec<CardCode> {
    session.state().investigators[&INV]
        .cards_in_play
        .iter()
        .map(|card| card.code.clone())
        .collect()
}

/// Whether the turn menu offers the first card in hand.
fn play_is_offered(session: &TestSession) -> bool {
    engine::enumerate::legal_actions(session.state(), TEST_REGISTRIES.cards).contains(&PLAY)
}

#[test]
fn he_gives_a_fourth_action() {
    let mut session = board(seat(1).in_play([leo_de_luca_1::CODE]));
    for left in (0..4).rev() {
        session = session.take(&RESOURCE);
        assert_eq!(actions(&session), left);
    }
}

#[test]
fn he_costs_five_and_takes_the_ally_slot() {
    let session = board(
        seat(1)
            .in_play([beat_cop::CODE])
            .hand([leo_de_luca_1::CODE])
            .resources(5),
    )
    .play(INV, leo_de_luca_1::CODE);

    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.resources, 0);
    assert_eq!(in_play(&session), [leo_de_luca_1::CODE]);
    assert_eq!(inv.discard, [beat_cop::CODE]);
    assert_eq!(actions(&session), 3, "two standard and his");
}

/// His 2 health and 2 sanity.
#[test]
fn two_damage_or_two_horror_defeats_him() {
    let damaged = board(seat(1).in_play([leo_de_luca_1::CODE]));
    let leo = damaged.state().card(INV, leo_de_luca_1::CODE);
    let me = damaged.state().investigator_card(INV);
    let damaged = damaged.take_damage(INV, 3).assign([
        (leo.clone(), Share::damage(2)),
        (me.clone(), Share::damage(1)),
    ]);
    assert_eq!(in_play(&damaged), []);
    assert_eq!(damaged.state().investigators[&INV].damage(), 1);

    let horrified = board(seat(1).in_play([leo_de_luca_1::CODE]))
        .take_horror(INV, 3)
        .assign([(leo, Share::horror(2)), (me, Share::horror(1))]);
    assert_eq!(in_play(&horrified), []);
    assert_eq!(horrified.state().investigators[&INV].horror(), 1);
}

/// With either version in play the other is refused, and once that one has
/// left play it can be played and *"you gain a further additional action"*.
#[test]
fn neither_version_can_be_played_until_the_other_has_left_play() {
    for (first, second, cost) in [
        (leo_de_luca::CODE, leo_de_luca_1::CODE, 5),
        (leo_de_luca_1::CODE, leo_de_luca::CODE, 6),
    ] {
        let staged = || {
            board(
                seat(1)
                    .in_play([first.clone()])
                    .hand([second.clone()])
                    .resources(cost),
            )
        };
        let reason = staged().assert_rejects(|s| s.submit_off_menu(&PLAY));
        assert!(reason.contains("is unique"), "{reason}");

        let session = staged();
        let leo = session.state().card(INV, first.clone());
        assert!(!play_is_offered(&session), "{second} beside {first}");

        // The first action uses the first Leo's additional one.
        let session = session.take(&RESOURCE);
        let session = session
            .take_damage(INV, 2)
            .assign([(leo, Share::damage(2))]);
        assert!(play_is_offered(&session), "{second} once {first} has left");
        let session = session.play(INV, second.clone());
        assert_eq!(in_play(&session), [second]);
        assert_eq!(actions(&session), 3, "two standard and the second Leo's");
    }
}

#[test]
fn he_commits_one_intellect_icon() {
    // The stock 3 intellect and his icon against 4.
    let session = board(seat(1).hand([leo_de_luca_1::CODE]))
        .test_skill(INV, SkillKind::Intellect, 4)
        .commit(&[leo_de_luca_1::CODE]);
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 0, .. }
    );
}
