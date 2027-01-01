use card_dsl::card_data::CardMetadata;
use card_dsl::dsl::{self, Choose, SkillTestKind};

use super::*;
use crate::state::{
    CardInPlay, ChaosBag, ChaosToken, GameStateBuilder, InFlightSkillTest, RecordedModifierKind,
    SkillKind, SkillTestId, Status,
};
use crate::test_support::{
    agenda, enemy, location, objective_act, seat, BoardLookup as _, TestSession, TEST_REGISTRIES,
};
use crate::{assert_event, assert_no_event, test_support};

mod act_progress;
mod action_restrictions;
mod can_change_state;
mod choose_one;
mod chosen_targets;
mod clues;
mod conditions_and_quantities;
mod control_flow;
mod deal_and_heal;
mod discard_self;
mod discover_clue;
mod effect_base;
mod eval_context;
mod for_each;
mod gain_resources;
mod heal_enemy;
mod leaf_effects;
mod modify;
mod move_to_location;
mod place_doom;
mod search_deck;
mod this_enemy;
mod victory_display;

/// The investigator the tests resolve effects as, and evaluate them for.
const INV: InvestigatorId = InvestigatorId(1);

/// An evaluation context with [`INV`] as its controller ("you") and nothing
/// else bound.
fn ctx() -> EvalContext {
    EvalContext::for_controller(INV)
}

/// The location the investigator stands at.
const HERE: LocationId = LocationId(10);

/// The enemy the session-driven tests stage beside [`INV`].
const ENEMY: EnemyId = EnemyId(100);

/// A board on [`TEST_REGISTRIES`] with nothing staged yet, for a test to
/// stage its own investigators, locations and enemies on.
fn bare_board() -> GameStateBuilder {
    GameStateBuilder::new().with_registries(TEST_REGISTRIES)
}

/// [`INV`] standing on [`HERE`], which holds `clues`.
fn clues_here(clues: u8) -> GameStateBuilder {
    bare_board()
        .with_location(location(HERE).clues(clues))
        .with_seat(seat(1).at(HERE))
}

/// A state with [`INV`] standing on [`HERE`], which holds `clues`.
fn state_with_clues_at_location(clues: u8) -> GameState {
    clues_here(clues).build()
}

/// [`INV`] with `codes` in play, in order.
fn state_with_cards_in_play(codes: &[&str]) -> GameState {
    bare_board()
        .with_seat(seat(1).in_play(codes.iter().copied()))
        .build()
}

/// [`INV`], seated as `seat` says, at their turn menu: the rest a
/// session-driven test resolves an effect from.
fn at_turn_menu(seat: test_support::Seat) -> GameStateBuilder {
    bare_board().with_seat(seat).open_turn(INV)
}

/// Investigator `id`'s resources.
fn resources(session: &TestSession, id: InvestigatorId) -> u8 {
    session.state().investigators[&id].resources
}

/// The skill test in flight.
///
/// # Panics
///
/// Panics if no skill test is in flight.
fn test_in_flight(session: &TestSession) -> &InFlightSkillTest {
    session
        .state()
        .current_skill_test()
        .expect("a skill test is in flight")
}

/// [`INV`]'s open turn at [`HERE`], which holds `clues`.
fn turn_with_clues_here(clues: u8) -> TestSession {
    clues_here(clues).open_turn(INV).session()
}

/// [`INV`]'s open turn at [`HERE`], which holds 2 clues, with [`ENEMY`]
/// engaged with them to fight and a bag that can be drawn from.
fn turn_at_two_clues() -> TestSession {
    clues_here(2)
        .with_enemy(enemy(ENEMY.0).at(HERE).engaged_with(INV))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}
