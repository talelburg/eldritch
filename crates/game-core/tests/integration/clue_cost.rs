//! `Cost::Clues`: an ability that costs clues is offered only to an investigator
//! who can spend them, and takes them when it is used.

use std::sync::LazyLock;

use card_dsl::dsl::{self, Cost, InvestigatorTarget};
use game_core::assert_event;
use game_core::engine::enumerate::{self, TurnAction};
use game_core::engine::Registries;
use game_core::event::Event;
use game_core::scenario::ScenarioRegistry;
use game_core::state::{
    AbilityAddress, AbilitySource, GameState, GameStateBuilder, InvestigatorId,
};
use game_core::test_support::{seat, BoardLookup as _, MockRegistry, TestSession};

/// Probe: *"\[action\] Spend 2 clues: Gain 1 resource."*
const INFORMANT: &str = "_clue_cost_informant";

const INV: InvestigatorId = InvestigatorId(1);

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_abilities(INFORMANT, || {
                dsl::abilities![dsl::activated(
                    1,
                    vec![Cost::Clues(2)],
                    dsl::gain_resources(InvestigatorTarget::You, 1),
                )]
            })
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// Investigator 1's turn, holding `clues`, with the informant in play beside
/// another investigator who has plenty.
fn turn_holding(clues: u8) -> GameState {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(
            seat(1)
                .clues(clues)
                .resources(0)
                .actions(3)
                .in_play([INFORMANT]),
        )
        .with_seat(seat(2).clues(5))
        .open_turn(INV)
        .build()
}

fn activation(state: &GameState) -> TurnAction {
    TurnAction::ActivateAbility {
        investigator: INV,
        source: AbilitySource::InPlay(state.in_play(INV, INFORMANT)),
        address: AbilityAddress::Printed(0),
    }
}

#[test]
fn it_is_not_offered_without_the_clues() {
    let state = turn_holding(1);
    let action = activation(&state);
    assert!(!enumerate::legal_actions(&state, registries().cards).contains(&action));
    TestSession::new(state, registries()).assert_rejects(|s| s.submit_off_menu(&action));
}

#[test]
fn using_it_spends_the_clues() {
    let session = TestSession::new(turn_holding(3), registries()).activate(INV, INFORMANT, 0);
    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&INV];
    assert_eq!((inv.clues, inv.resources), (1, 1));
    assert_eq!(inv.actions_remaining, 2);
    assert_event!(
        session.events(),
        Event::CluesSpent {
            investigator: INV,
            count: 2
        }
    );
}
