//! A constant's condition, asked by each reader that isn't a modifier: a play
//! ban, both movement blocks. The modified-value query's own tests cover
//! modifiers, grants and the text-box blank, and `cannot_leave_play.rs` the
//! one The Necronomicon 01009 prints.
//!
//! Every probe but one is on *"while a player controls [`SWITCH`]"*, so a test
//! flips it by putting that card in play and changes nothing else. Synthetic
//! cards only (ADR 0016).

use std::sync::LazyLock;

use card_dsl::card_data::CardType;
use card_dsl::dsl::{
    self, Ability, CmpOp, Condition, ConstantEffect, ControlStatus, InvestigatorConstant,
    LocationConstant, Quantity,
};
use game_core::engine::enumerate::{self, TurnAction};
use game_core::engine::Registries;
use game_core::scenario::ScenarioRegistry;
use game_core::state::{
    CardInPlay, CardInstanceId, EnemyId, GameState, GameStateBuilder, InvestigatorId, LocationId,
    Owner,
};
use game_core::test_support::{
    self, enemy, location, seat, MockRegistry, StagedLocation, TEST_ASSET,
};

/// The card whose control turns the other probes on.
const SWITCH: &str = "MOCK-CC-SWITCH";
/// *"You cannot play assets"*, while [`SWITCH`] is controlled.
const PLAY_BAN: &str = "MOCK-CC-PLAY-BAN";
/// A location investigators cannot move into, while [`SWITCH`] is controlled.
const INVESTIGATOR_BLOCK: &str = "MOCK-CC-INV-BLOCK";
/// A location investigators cannot move into, *"while there is a clue at your
/// location"*: a condition that needs a "you".
const NEEDS_YOU_BLOCK: &str = "MOCK-CC-NEEDS-YOU";
/// An attachment enemies cannot move into the location of, while [`SWITCH`] is
/// controlled.
const ENEMY_BLOCK: &str = "MOCK-CC-ENEMY-BLOCK";

const INV: InvestigatorId = InvestigatorId(1);
const HUNTER: EnemyId = EnemyId(7);
const HERE: LocationId = LocationId(10);
const THERE: LocationId = LocationId(11);

/// `effect`, while a player controls [`SWITCH`].
fn while_switched_on(effect: ConstantEffect) -> Vec<Ability> {
    dsl::abilities![
        dsl::constant(effect).with_condition(dsl::control_status(SWITCH, ControlStatus::ByAPlayer))
    ]
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_abilities(PLAY_BAN, || {
                while_switched_on(dsl::controller(InvestigatorConstant::CannotPlay(
                    CardType::Asset,
                )))
            })
            .with_abilities(INVESTIGATOR_BLOCK, || {
                while_switched_on(ConstantEffect::Location(
                    LocationConstant::InvestigatorMovementBlocked,
                ))
            })
            .with_abilities(NEEDS_YOU_BLOCK, || {
                dsl::abilities![dsl::constant(ConstantEffect::Location(
                    LocationConstant::InvestigatorMovementBlocked
                ))
                .with_condition(Condition::Compare {
                    quantity: Quantity::CluesAtControllerLocation,
                    op: CmpOp::Ge,
                    value: 1,
                })]
            })
            .with_abilities(ENEMY_BLOCK, || {
                while_switched_on(ConstantEffect::Location(
                    LocationConstant::EnemyMovementBlocked { exempt: None },
                ))
            })
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// `INV`'s open turn at [`HERE`], which has a clue and connects to `there`,
/// with `in_play` under their control and [`TEST_ASSET`] in hand.
fn board(in_play: &[&str], there: StagedLocation) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(
            seat(1)
                .at(HERE)
                .resources(5)
                .hand([TEST_ASSET])
                .in_play(in_play.iter().copied()),
        )
        .with_location(location(HERE).clues(1).connections([THERE]))
        .with_location(there.connections([HERE]))
        .open_turn(INV)
}

fn can_play_the_asset(in_play: &[&str]) -> bool {
    offers(&board(in_play, location(THERE)).build(), |action| {
        matches!(action, TurnAction::PlayCard { .. })
    })
}

/// Whether `INV`, controlling `in_play`, may move to a location printing
/// `there`.
fn can_move_to(there: &str, in_play: &[&str]) -> bool {
    offers(
        &board(in_play, location(THERE).code(there)).build(),
        |action| matches!(action, TurnAction::Move { destination, .. } if *destination == THERE),
    )
}

fn offers(state: &GameState, wanted: impl Fn(&TurnAction) -> bool) -> bool {
    enumerate::legal_actions(state, registries().cards)
        .iter()
        .any(wanted)
}

/// Where a hunter at [`THERE`]'s only neighbour ends the Enemy phase, hunting
/// `INV` at a location [`ENEMY_BLOCK`] is attached to.
fn hunter_ends_at(in_play: &[&str]) -> LocationId {
    let block = CardInPlay::enter_play(ENEMY_BLOCK.into(), CardInstanceId(900), Owner::Scenario);
    let session = GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).at(HERE).in_play(in_play.iter().copied()))
        .with_location(location(HERE).connections([THERE]).attachments([block]))
        .with_location(location(THERE).connections([HERE]))
        .with_enemy(enemy(HUNTER.0).hunter().at(THERE))
        .open_turn(INV)
        .session()
        .take(&TurnAction::EndTurn);
    test_support::BoardLookup::enemy(session.state(), HUNTER)
        .current_location
        .expect("the hunter is on the map")
}

#[test]
fn a_conditional_play_ban_applies_only_while_its_condition_holds() {
    assert!(can_play_the_asset(&[PLAY_BAN]));
    assert!(!can_play_the_asset(&[PLAY_BAN, SWITCH]));
}

#[test]
fn a_conditional_investigator_block_applies_only_while_its_condition_holds() {
    assert!(can_move_to(INVESTIGATOR_BLOCK, &[]));
    assert!(!can_move_to(INVESTIGATOR_BLOCK, &[SWITCH]));
}

/// A location has no "you", so the clue at the mover's location doesn't turn the
/// block on.
#[test]
fn an_investigator_block_whose_condition_needs_a_you_does_not_apply() {
    assert!(can_move_to(NEEDS_YOU_BLOCK, &[]));
}

#[test]
fn a_conditional_enemy_block_applies_only_while_its_condition_holds() {
    assert_eq!(hunter_ends_at(&[]), HERE);
    assert_eq!(hunter_ends_at(&[SWITCH]), THERE);
}
