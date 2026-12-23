//! Downtown (First Bank of Arkham) 01130, played on the real corpus: *"\[action\]:
//! Gain 3 resources. (Limit once per game.)"*

use cards::impls::downtown_first_bank_of_arkham as first_bank;
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::{self, TurnAction};
use game_core::state::{
    AbilityAddress, AbilitySource, GameStateBuilder, InvestigatorId, LocationId,
};
use game_core::test_support::{self, location, seat, TestSession};

const A: InvestigatorId = InvestigatorId(1);
const B: InvestigatorId = InvestigatorId(2);

const BANK: LocationId = LocationId(1);
const STREET: LocationId = LocationId(2);

/// Both investigators at the bank, on the first's turn with 4 actions, and one
/// encounter card each for the next round's draws.
fn at_the_bank() -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(A.0).at(BANK).resources(0).actions(4))
        .with_seat(seat(B.0).at(BANK).resources(0))
        .with_location(
            location(BANK)
                .as_card(first_bank::CODE)
                .connections([STREET]),
        )
        .with_location(location(STREET).connections([BANK]))
        .with_encounter_deck([test_support::TEST_TREACHERY; 2])
        .open_turn(A)
        .session()
}

fn withdraw(investigator: InvestigatorId) -> TurnAction {
    TurnAction::ActivateAbility {
        investigator,
        source: AbilitySource::Location(BANK),
        address: AbilityAddress::Printed(0),
    }
}

fn offered(session: &TestSession, investigator: InvestigatorId) -> bool {
    enumerate::legal_actions(session.state(), TEST_REGISTRIES.cards)
        .contains(&withdraw(investigator))
}

#[test]
fn it_costs_an_action_and_gains_three_resources() {
    let session = at_the_bank().take(&withdraw(A));
    session.assert_at_turn_menu(A);
    let investigator = &session.state().investigators[&A];
    assert_eq!(investigator.resources, 3);
    assert_eq!(investigator.actions_remaining, 3);
}

/// The location never leaves play, so walking away and back, or a new round,
/// gives nothing back.
#[test]
fn it_is_used_once_per_game() {
    let session = at_the_bank().take(&withdraw(A));
    assert!(!offered(&session, A), "used");

    let session = session
        .take(&TurnAction::Move {
            investigator: A,
            destination: STREET,
        })
        .take(&TurnAction::Move {
            investigator: A,
            destination: BANK,
        });
    session.assert_at_turn_menu(A);
    assert!(!offered(&session, A), "still used on coming back");

    let session = session
        .take(&TurnAction::EndTurn)
        .take(&TurnAction::EndTurn);
    session.assert_at_encounter_draw();
    let session = session.confirm().confirm().choose_turn(A);
    session.assert_at_turn_menu(A);
    assert!(!offered(&session, A), "still used in the next round");
}

/// *"Unless stated otherwise, limits are player specific."*
/// (`glossary/Limits_and_Maximums.md`)
#[test]
fn each_investigator_has_their_own_use() {
    let session = at_the_bank().take(&withdraw(A)).take(&TurnAction::EndTurn);
    session.assert_at_turn_menu(B);
    let session = session.take(&withdraw(B));
    assert_eq!(session.state().investigators[&B].resources, 3);
    assert!(!offered(&session, B));
}
