//! The four engagement reads, asked of one board: two seats and three enemies,
//! one engaged with each seat and one unengaged at a location. Every read is
//! asked for every (enemy, investigator) pair, and for an enemy id that isn't
//! in state, which answers "not engaged".

use super::*;
use crate::state::{GameStateBuilder, LocationId};
use crate::test_support::{enemy, location, seat};

const HERE: LocationId = LocationId(10);
const A: InvestigatorId = InvestigatorId(1);
const B: InvestigatorId = InvestigatorId(2);
const ENGAGED_WITH_A: EnemyId = EnemyId(1);
const ENGAGED_WITH_B: EnemyId = EnemyId(2);
const UNENGAGED: EnemyId = EnemyId(3);
const UNKNOWN: EnemyId = EnemyId(99);

fn board() -> GameState {
    GameStateBuilder::new()
        .with_location(location(HERE))
        .with_seat(seat(A.0).at(HERE))
        .with_seat(seat(B.0).at(HERE))
        .with_enemy(enemy(ENGAGED_WITH_A.0).at(HERE).engaged_with(A))
        .with_enemy(enemy(ENGAGED_WITH_B.0).at(HERE).engaged_with(B))
        .with_enemy(enemy(UNENGAGED.0).at(HERE))
        .build()
}

fn engaged_ids(state: &GameState, investigator: InvestigatorId) -> Vec<EnemyId> {
    state
        .enemies_engaged_with(investigator)
        .map(|(id, _)| id)
        .collect()
}

#[test]
fn enemies_engaged_with_lists_only_that_investigators_enemies() {
    let state = board();
    assert_eq!(engaged_ids(&state, A), vec![ENGAGED_WITH_A]);
    assert_eq!(engaged_ids(&state, B), vec![ENGAGED_WITH_B]);
}

#[test]
fn enemies_engaged_with_yields_ascending_enemy_ids() {
    // Staged in descending id order, so the order read back is the read's own.
    const LOWER: EnemyId = EnemyId(1);
    const HIGHER: EnemyId = EnemyId(3);
    let state = GameStateBuilder::new()
        .with_location(location(HERE))
        .with_seat(seat(A.0).at(HERE))
        .with_enemy(enemy(HIGHER.0).at(HERE).engaged_with(A))
        .with_enemy(enemy(LOWER.0).at(HERE).engaged_with(A))
        .build();
    assert_eq!(engaged_ids(&state, A), vec![LOWER, HIGHER]);
}

#[test]
fn enemies_engaged_with_an_investigator_engaged_with_nothing_is_empty() {
    let state = GameStateBuilder::new()
        .with_location(location(HERE))
        .with_seat(seat(A.0).at(HERE))
        .with_enemy(enemy(UNENGAGED.0).at(HERE))
        .build();
    assert_eq!(engaged_ids(&state, A), Vec::<EnemyId>::new());
}

#[test]
fn engaged_investigator_names_who_holds_each_enemy() {
    let state = board();
    assert_eq!(state.engaged_investigator(ENGAGED_WITH_A), Some(A));
    assert_eq!(state.engaged_investigator(ENGAGED_WITH_B), Some(B));
    assert_eq!(state.engaged_investigator(UNENGAGED), None);
    assert_eq!(state.engaged_investigator(UNKNOWN), None);
}

#[test]
fn is_engaged_with_holds_only_for_the_engaged_pair() {
    let state = board();
    assert!(state.is_engaged_with(ENGAGED_WITH_A, A));
    assert!(!state.is_engaged_with(ENGAGED_WITH_A, B));
    assert!(!state.is_engaged_with(ENGAGED_WITH_B, A));
    assert!(state.is_engaged_with(ENGAGED_WITH_B, B));
    assert!(!state.is_engaged_with(UNENGAGED, A));
    assert!(!state.is_engaged_with(UNENGAGED, B));
    assert!(!state.is_engaged_with(UNKNOWN, A));
    assert!(!state.is_engaged_with(UNKNOWN, B));
}

#[test]
fn is_engaged_holds_for_an_enemy_engaged_with_anyone() {
    let state = board();
    assert!(state.is_engaged(ENGAGED_WITH_A));
    assert!(state.is_engaged(ENGAGED_WITH_B));
    assert!(!state.is_engaged(UNENGAGED));
    assert!(!state.is_engaged(UNKNOWN));
}

#[test]
fn set_engaged_with_replaces_the_stored_engagement_and_returns_the_old_one() {
    let mut state = board();

    assert_eq!(state.set_engaged_with(ENGAGED_WITH_A, Some(B)), Some(A));
    assert_eq!(state.engaged_investigator(ENGAGED_WITH_A), Some(B));

    assert_eq!(state.set_engaged_with(ENGAGED_WITH_A, None), Some(B));
    assert!(!state.is_engaged(ENGAGED_WITH_A));

    assert_eq!(state.set_engaged_with(UNENGAGED, Some(A)), None);
    assert!(state.is_engaged_with(UNENGAGED, A));
}
