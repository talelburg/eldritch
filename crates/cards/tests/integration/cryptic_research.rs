//! Cryptic Research 01043 end-to-end against the real corpus.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01043):
//!
//! > Fast. Play only during your turn.
//! > Choose an investigator at your location. That investigator draws 3 cards.
//!
//! Cost 0, no icons, and no rulings (`data/arkhamdb-faq/no-rulings.txt`).
//!
//! What each order of Amnesia 01096 and Abandoned and Alone 01015 does to the
//! board is `drawn_weakness_order.rs`'s.

use card_dsl::card_data::CardCode;
use cards::impls::{
    abandoned_and_alone, amnesia, cryptic_research, guts, holy_rosary, leather_coat,
    magnifying_glass, overpower,
};
use cards::TEST_REGISTRIES;
use game_core::assert_no_event;
use game_core::engine::enumerate::{PlaySource, TurnAction};
use game_core::engine::{OptionTarget, Responder};
use game_core::event::Event;
use game_core::state::{
    FastWindowKind, GameStateBuilder, InvestigationPhaseFrame, InvestigationResume, InvestigatorId,
    LocationId, Phase, PhaseStep,
};
use game_core::test_support::{location, seat, BoardLookup as _, Seat, TestSession};

const INV: InvestigatorId = InvestigatorId(1);
const TEAMMATE: InvestigatorId = InvestigatorId(2);
const ELSEWHERE_INV: InvestigatorId = InvestigatorId(3);
const HERE: LocationId = LocationId(10);
const ELSEWHERE: LocationId = LocationId(11);

/// Four cards, so a draw of 3 leaves the last.
const DECK: [CardCode; 4] = [
    guts::CODE,
    overpower::CODE,
    holy_rosary::CODE,
    leather_coat::CODE,
];

fn researcher() -> Seat {
    seat(1)
        .at(HERE)
        .actions(3)
        .resources(0)
        .hand([cryptic_research::CODE])
        .deck(DECK)
}

/// The [`researcher`]'s turn, with `teammate` seated second and a third
/// investigator at another location.
fn board(teammate: Seat) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_location(location(ELSEWHERE))
        .with_seat(researcher())
        .with_seat(teammate)
        .with_seat(seat(3).at(ELSEWHERE).deck(DECK))
        .open_turn(INV)
        .session()
}

fn hand(session: &TestSession, investigator: InvestigatorId) -> &[CardCode] {
    &session.state().investigators[&investigator].hand
}

#[test]
fn it_offers_each_investigator_at_your_location_and_no_other() {
    let session = board(seat(2).at(HERE).deck(DECK)).play(INV, cryptic_research::CODE);
    assert_eq!(
        session.offered_targets(),
        [INV, TEAMMATE].map(|id| Some(session.state().investigator_card(id)))
    );
}

#[test]
fn the_chosen_teammate_draws_three_and_no_action_is_spent() {
    let session = board(seat(2).at(HERE).deck(DECK));
    let teammate = session.state().investigator_card(TEAMMATE);
    let session = session.play(INV, cryptic_research::CODE).pick(teammate);

    session.assert_at_turn_menu(INV);
    assert_eq!(hand(&session, TEAMMATE), &DECK[..3]);
    assert_eq!(hand(&session, INV), []);
    assert_eq!(hand(&session, ELSEWHERE_INV), []);
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.actions_remaining, 3);
    assert_eq!(inv.discard, [cryptic_research::CODE]);
}

#[test]
fn you_may_choose_yourself() {
    let session = board(seat(2).at(HERE).deck(DECK));
    let me = session.state().investigator_card(INV);
    let session = session.play(INV, cryptic_research::CODE).pick(me);

    session.assert_at_turn_menu(INV);
    assert_eq!(hand(&session, INV), &DECK[..3]);
    assert_eq!(hand(&session, TEAMMATE), []);
}

/// All 3 cards are drawn before a weakness among them resolves, and the
/// investigator who drew them chooses which weakness goes first.
#[test]
fn a_teammate_who_draws_two_weaknesses_is_asked_for_their_order() {
    let session = board(seat(2).at(HERE).deck([
        amnesia::CODE,
        guts::CODE,
        abandoned_and_alone::CODE,
        leather_coat::CODE,
    ]));
    let teammate = session.state().investigator_card(TEAMMATE);
    let session = session.play(INV, cryptic_research::CODE).pick(teammate);

    assert_eq!(
        session.prompt().responder,
        Responder::Investigator(TEAMMATE)
    );
    assert_eq!(
        session.offered_targets(),
        [0, 2].map(|hand_index| Some(OptionTarget::HandCard {
            investigator: TEAMMATE,
            hand_index,
        }))
    );
    assert_eq!(hand(&session, TEAMMATE).len(), 3, "all three are drawn");
    assert_no_event!(session.events(), Event::CardRevealed { .. });
}

/// *"Play only during your turn."* In a window of a teammate's turn that offers
/// that teammate a Fast asset, Cryptic Research is neither offered to its holder
/// nor playable.
#[test]
fn it_is_not_offered_during_another_investigators_turn() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE).hand([magnifying_glass::CODE]).resources(5))
        .with_seat(
            seat(2)
                .at(HERE)
                .hand([cryptic_research::CODE])
                .resources(5)
                .deck(DECK),
        )
        .with_phase(Phase::Investigation)
        .with_active_investigator(INV)
        .with_phase_anchor(InvestigationPhaseFrame::at(InvestigationResume::TurnBegins))
        .with_open_window(FastWindowKind::Phase(PhaseStep::TurnPlayerWindow))
        .session();
    assert_eq!(
        session.offered_targets(),
        [Some(OptionTarget::HandCard {
            investigator: INV,
            hand_index: 0,
        })],
        "only the turn player's Magnifying Glass"
    );
    session.assert_rejects(|s| {
        s.submit_off_menu(&TurnAction::PlayCard {
            investigator: TEAMMATE,
            source: PlaySource::Hand(0),
        })
    });
}
