use card_dsl::card_data::CardMetadata;
use card_dsl::dsl::{self, Ability, Choose, SkillTestKind};

use super::*;
use crate::state::{
    CardInPlay, ChaosBag, ChaosToken, GameStateBuilder, RecordedModifierKind, SkillKind,
    SkillTestId, Status,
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
mod conditions_and_quantities;
mod control_flow;
mod deal_and_heal;
mod discard_self;
mod discover_clue;
mod effect_base;
mod eval_context;
mod for_each;
mod gain_resources;
mod leaf_effects;
mod modify;
mod place_doom;
mod search_deck;

fn ctx(id: u32) -> EvalContext {
    EvalContext::for_controller(InvestigatorId(id))
}

/// The location the investigator stands at.
const HERE: LocationId = LocationId(10);

/// A state with investigator 1 standing on [`HERE`], which holds `clues`.
fn state_with_clues_at_location(clues: u8) -> GameState {
    let loc = location(HERE).clues(clues);
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(loc)
        .with_seat(seat(1).at(HERE))
        .build()
}

/// Investigator 1 with `codes` in play, in order.
fn state_with_cards_in_play(codes: &[&str]) -> (GameState, InvestigatorId) {
    let id = InvestigatorId(1);
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(id.0).in_play(codes.iter().copied()))
        .build();
    (state, id)
}

/// The investigator the session-driven tests resolve effects as.
const INV: InvestigatorId = InvestigatorId(1);

/// [`INV`], seated as `seat` says, at their turn menu: the rest a
/// session-driven test resolves an effect from.
fn at_turn_menu(seat: test_support::Seat) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat)
        .open_turn(INV)
}

/// The enemy the session-driven tests stage beside [`INV`].
const ENEMY: EnemyId = EnemyId(100);

/// Investigator `id`'s resources.
fn resources(session: &TestSession, id: InvestigatorId) -> u8 {
    session.state().investigators[&id].resources
}

/// Investigator 1's open turn at [`HERE`], which holds `clues`.
fn turn_with_clues_here(clues: u8) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).clues(clues))
        .with_seat(seat(1).at(HERE))
        .open_turn(INV)
        .session()
}

/// Investigator 1's open turn at [`HERE`], which holds 2 clues, with
/// [`ENEMY`] engaged with them to fight and a bag that can be drawn from.
fn turn_at_two_clues() -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).clues(2))
        .with_seat(seat(1).at(HERE))
        .with_enemy(enemy(ENEMY.0).at(HERE).engaged_with(INV))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}
