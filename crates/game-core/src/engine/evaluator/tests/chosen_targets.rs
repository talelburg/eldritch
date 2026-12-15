use super::*;
use crate::test_support::{TestSession, TEST_REGISTRIES};

const INV: InvestigatorId = InvestigatorId(1);
/// Location "A".
const A: LocationId = LocationId(1);
/// Location "B".
const B: LocationId = LocationId(2);

/// A board on [`TEST_REGISTRIES`], for a test to stage and then open
/// investigator 1's turn on.
fn board() -> GameStateBuilder {
    GameStateBuilder::new().with_registries(TEST_REGISTRIES)
}

fn resources(session: &TestSession, id: InvestigatorId) -> u8 {
    session.state().investigators[&id].resources
}

#[test]
fn chosen_investigator_single_candidate_auto_binds() {
    // 1 investigator ⇒ auto-bind, no input.
    let session = board().with_seat(seat(1)).open_turn(INV).session();
    let before = resources(&session, INV);
    let session = session.resolve(
        INV,
        &dsl::gain_resources(InvestigatorTarget::chosen_anywhere(), 2),
    );
    assert_eq!(resources(&session, INV), before + 2);
    session.assert_at_turn_menu(INV);
}

#[test]
fn chosen_investigator_two_candidates_asks_then_binds_the_pick() {
    let session = board()
        .with_seat(seat(1))
        .with_seat(seat(2))
        .open_turn(INV)
        .session();
    let before1 = resources(&session, InvestigatorId(1));
    let before2 = resources(&session, InvestigatorId(2));
    let second = session.state().investigators[&InvestigatorId(2)].card_anchor();
    // Two candidates ⇒ ask.
    let session = session.resolve(
        INV,
        &dsl::gain_resources(InvestigatorTarget::chosen_anywhere(), 5),
    );
    assert_eq!(session.prompt().options.len(), 2);
    assert_eq!(
        resources(&session, InvestigatorId(1)),
        before1,
        "asking mutates nothing",
    );

    // Picking the second investigator makes them the one who gains.
    let session = session.pick(second);
    assert_eq!(resources(&session, InvestigatorId(2)), before2 + 5);
    assert_eq!(resources(&session, InvestigatorId(1)), before1);
    session.assert_at_turn_menu(INV);
}

#[test]
fn chosen_at_your_location_auto_binds_the_sole_co_located_investigator() {
    // Investigator 1 (controller) and 2 are in play; only 1 is at the
    // controller's location. `LocationSet::Here` must offer only investigator 1 and
    // auto-bind it (1 candidate ⇒ no ask) — `Anywhere` would see 2 and
    // ask.
    let session = board()
        .with_seat(seat(1).at(A))
        .with_seat(seat(2).at(B))
        .with_location(location(A))
        .with_location(location(B))
        .open_turn(INV)
        .session();
    let before1 = resources(&session, InvestigatorId(1));
    let session = session.resolve(
        INV,
        &dsl::gain_resources(InvestigatorTarget::chosen_at_your_location(), 2),
    );
    assert_eq!(resources(&session, InvestigatorId(1)), before1 + 2);
    // Single co-located candidate auto-binds: no prompt before the menu.
    session.assert_at_turn_menu(INV);
}

#[test]
fn chosen_at_your_location_asks_when_two_are_co_located() {
    let session = board()
        .with_seat(seat(1).at(A))
        .with_seat(seat(2).at(A))
        .with_location(location(A))
        .open_turn(INV)
        .session()
        .resolve(
            INV,
            &dsl::gain_resources(InvestigatorTarget::chosen_at_your_location(), 1),
        );
    let investigators = &session.state().investigators;
    assert_eq!(
        session.offered_targets(),
        [
            Some(investigators[&InvestigatorId(1)].card_anchor()),
            Some(investigators[&InvestigatorId(2)].card_anchor()),
        ],
        "two co-located investigators offered"
    );
}

#[test]
fn chosen_at_your_location_rejects_when_controller_between_locations() {
    // test_investigator defaults to current_location = None.
    board()
        .with_seat(seat(1))
        .open_turn(INV)
        .session()
        .assert_rejects(|s| {
            s.resolve(
                INV,
                &dsl::gain_resources(InvestigatorTarget::chosen_at_your_location(), 1),
            )
        });
}

#[test]
fn deal_damage_to_chosen_enemy_at_your_location_auto_binds_and_damages() {
    let session = board()
        .with_seat(seat(1).at(A))
        .with_location(location(A))
        .with_location(location(B))
        .with_enemy(enemy(100).health(3).at(A))
        .with_enemy(enemy(101).health(3).at(B))
        .open_turn(INV)
        .session()
        .resolve(
            INV,
            &dsl::deal_damage_to_enemy(EnemyTarget::chosen_at_your_location(), 1),
        );
    assert_eq!(
        session.state().enemies[&EnemyId(100)].damage,
        1,
        "co-located enemy damaged"
    );
    assert_eq!(
        session.state().enemies[&EnemyId(101)].damage,
        0,
        "faraway enemy untouched"
    );
    // Sole co-located candidate auto-binds: no prompt before the menu.
    session.assert_at_turn_menu(INV);
}

#[test]
fn deal_damage_to_chosen_enemy_asks_when_two_are_co_located() {
    let session = board()
        .with_seat(seat(1).at(A))
        .with_location(location(A))
        .with_enemy(enemy(100).at(A))
        .with_enemy(enemy(101).at(A))
        .open_turn(INV)
        .session()
        .resolve(
            INV,
            &dsl::deal_damage_to_enemy(EnemyTarget::chosen_at_your_location(), 1),
        );
    assert_eq!(
        session.offered_targets(),
        [
            Some(OptionTarget::Enemy(EnemyId(100))),
            Some(OptionTarget::Enemy(EnemyId(101))),
        ],
        "two co-located enemies offered"
    );
}

/// Investigator 1 at [`A`] alongside a ready enemy (100) and an exhausted one
/// (101), each with room to take damage, resting at their turn menu.
fn turn_with_ready_and_exhausted_enemy_here() -> TestSession {
    board()
        .with_seat(seat(1).at(A))
        .with_location(location(A))
        .with_enemy(enemy(100).health(3).at(A))
        .with_enemy(enemy(101).health(3).at(A).exhausted())
        .open_turn(INV)
        .session()
}

/// "Deal 1 damage to an enemy at your location", narrowed by `exhausted`.
fn damage_chosen_enemy_here_with(exhausted: Option<bool>) -> Effect {
    dsl::deal_damage_to_enemy(
        EnemyTarget::Chosen(Choose {
            scope: EnemyScope {
                at: LocationSet::Here,
                exhausted,
                exempt: None,
            },
        }),
        1,
    )
}

#[test]
fn exhausted_scope_offers_only_the_exhausted_enemy() {
    let session = turn_with_ready_and_exhausted_enemy_here()
        .resolve(INV, &damage_chosen_enemy_here_with(Some(true)));
    // The sole exhausted enemy auto-binds; the ready one is not a candidate.
    session.assert_at_turn_menu(INV);
    assert_eq!(
        session.state().enemies[&EnemyId(101)].damage,
        1,
        "exhausted enemy hit"
    );
    assert_eq!(
        session.state().enemies[&EnemyId(100)].damage,
        0,
        "ready enemy untouched"
    );
}

#[test]
fn ready_scope_offers_only_the_ready_enemy() {
    let session = turn_with_ready_and_exhausted_enemy_here()
        .resolve(INV, &damage_chosen_enemy_here_with(Some(false)));
    // The sole ready enemy auto-binds; the exhausted one is not a candidate.
    session.assert_at_turn_menu(INV);
    assert_eq!(
        session.state().enemies[&EnemyId(100)].damage,
        1,
        "ready enemy hit"
    );
    assert_eq!(
        session.state().enemies[&EnemyId(101)].damage,
        0,
        "exhausted enemy untouched"
    );
}

#[test]
fn unfiltered_scope_offers_ready_and_exhausted_enemies_alike() {
    let session = turn_with_ready_and_exhausted_enemy_here()
        .resolve(INV, &damage_chosen_enemy_here_with(None));
    assert_eq!(
        session.offered_targets(),
        [
            Some(OptionTarget::Enemy(EnemyId(100))),
            Some(OptionTarget::Enemy(EnemyId(101))),
        ],
        "both enemies offered"
    );
}

#[test]
fn deal_damage_to_chosen_enemy_rejects_when_none_co_located() {
    board()
        .with_seat(seat(1).at(A))
        .with_location(location(A))
        .open_turn(INV)
        .session()
        .assert_rejects(|s| {
            s.resolve(
                INV,
                &dsl::deal_damage_to_enemy(EnemyTarget::chosen_at_your_location(), 1),
            )
        });
}

#[test]
fn heal_target_chosen_at_your_location_auto_binds() {
    let session = board()
        .with_seat(seat(1).at(A).harm(2, 0))
        .with_seat(seat(2).at(B))
        .with_location(location(A))
        .with_location(location(B))
        .open_turn(INV)
        .session()
        .resolve(
            INV,
            &dsl::heal(
                HarmKind::Damage,
                InvestigatorTarget::chosen_at_your_location(),
                1,
            ),
        );
    assert_eq!(
        session.state().investigators[&InvestigatorId(1)].damage(),
        1,
        "sole co-located target healed"
    );
    session.assert_at_turn_menu(INV);
}

#[test]
fn heal_target_chosen_asks_when_two_are_co_located() {
    // Both carry damage: RR "Target" makes an investigator with
    // nothing to heal an ineligible target, so an ask needs two
    // *eligible* candidates, not merely two co-located ones.
    let session = board()
        .with_seat(seat(1).at(A).harm(2, 0))
        .with_seat(seat(2).at(A).harm(2, 0))
        .with_location(location(A))
        .open_turn(INV)
        .session()
        .resolve(
            INV,
            &dsl::heal(
                HarmKind::Damage,
                InvestigatorTarget::chosen_at_your_location(),
                1,
            ),
        );
    let investigators = &session.state().investigators;
    assert_eq!(
        session.offered_targets(),
        [
            Some(investigators[&InvestigatorId(1)].card_anchor()),
            Some(investigators[&InvestigatorId(2)].card_anchor()),
        ],
        "two co-located heal targets offered"
    );
}
