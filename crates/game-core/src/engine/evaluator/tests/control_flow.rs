use super::*;
use crate::assert_event_sequence;
use crate::engine::enumerate::TurnAction;
use crate::state::{ChaosBag, ChaosToken};
use crate::test_support::{TestSession, TEST_REGISTRIES};

const INV: InvestigatorId = InvestigatorId(1);
const ENEMY: EnemyId = EnemyId(100);

/// Investigator 1's open turn at [`HERE`], which holds 2 clues, with an enemy
/// engaged with them to fight and a bag that can be drawn from.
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

/// The session resting at the commit window of a skill test of `kind`,
/// started the way play starts it: Investigate, Fight, or a plain test. Every
/// one snapshots the performer's location as the tested location.
fn at_commit_window_of(kind: SkillTestKind) -> TestSession {
    let session = turn_at_two_clues();
    let session = match kind {
        SkillTestKind::Investigate => session.take(&TurnAction::Investigate { investigator: INV }),
        SkillTestKind::Fight => session.take(&TurnAction::Fight {
            investigator: INV,
            enemy: ENEMY,
        }),
        SkillTestKind::Plain => session.test_skill(INV, SkillKind::Willpower, 2),
        SkillTestKind::Evade => unreachable!("no test here starts an Evade test"),
    };
    assert_eq!(session.state().current_skill_test().unwrap().kind, kind);
    session
}

#[test]
fn if_skill_test_kind_runs_then_branch_when_kind_matches() {
    let effect = dsl::if_(
        Condition::SkillTestKind(SkillTestKind::Investigate),
        dsl::discover_clue(LocationTarget::TestedLocation, 1),
    );

    let session = at_commit_window_of(SkillTestKind::Investigate).resolve(INV, &effect);

    assert_eq!(session.state().locations[&HERE].clues, 1);
    assert_eq!(session.state().investigators[&INV].clues, 1);
}

#[test]
fn if_skill_test_kind_skips_then_branch_when_kind_differs() {
    let session = at_commit_window_of(SkillTestKind::Plain);
    let before = session.events().len();
    let effect = dsl::if_(
        Condition::SkillTestKind(SkillTestKind::Investigate),
        dsl::discover_clue(LocationTarget::TestedLocation, 1),
    );

    let session = session.resolve(INV, &effect);

    // No-op: location clues unchanged, no events emitted.
    assert_eq!(session.state().locations[&HERE].clues, 2);
    assert_eq!(session.state().investigators[&INV].clues, 0);
    assert_eq!(&session.events()[before..], &[]);
}

#[test]
fn if_skill_test_kind_runs_else_branch_when_present_and_kind_differs() {
    let session = at_commit_window_of(SkillTestKind::Fight);
    let resources_before = session.state().investigators[&INV].resources;
    let effect = dsl::if_else(
        Condition::SkillTestKind(SkillTestKind::Investigate),
        dsl::discover_clue(LocationTarget::TestedLocation, 1),
        dsl::gain_resources(InvestigatorTarget::You, 2),
    );

    let session = session.resolve(INV, &effect);

    // Else branch ran: location untouched, resources +2.
    assert_eq!(session.state().locations[&HERE].clues, 2);
    assert_eq!(
        session.state().investigators[&INV].resources,
        resources_before + 2,
    );
}

#[test]
fn if_skill_test_kind_rejects_without_in_flight_test() {
    let effect = dsl::if_(
        Condition::SkillTestKind(SkillTestKind::Investigate),
        dsl::discover_clue(LocationTarget::TestedLocation, 1),
    );

    turn_at_two_clues().assert_rejects(|s| s.resolve(INV, &effect));
}

#[test]
fn seq_runs_effects_in_order_then_done() {
    let session = turn_at_two_clues().resolve(
        INV,
        &dsl::seq([
            dsl::gain_resources(InvestigatorTarget::You, 2),
            dsl::discover_clue(LocationTarget::YourLocation, 1),
        ]),
    );

    session.assert_at_turn_menu(INV);
    assert_event_sequence!(
        session.events(),
        Event::ResourcesGained { .. },
        Event::CluePlaced { .. },
    );
    assert_eq!(session.state().investigators[&INV].resources, 7); // 5 default + 2
    assert_eq!(session.state().investigators[&INV].clues, 1);
}

/// A `Seq` whose first step rejects rejects the whole effect: the step after
/// it never lands. "Each investigator" outside a for-each names no one, so it
/// rejects anywhere.
#[test]
fn seq_with_a_rejecting_step_rejects_with_nothing_applied() {
    turn_at_two_clues().assert_rejects(|s| {
        s.resolve(
            INV,
            &dsl::seq([
                dsl::gain_resources(InvestigatorTarget::Each, 1), // rejects
                dsl::discover_clue(LocationTarget::YourLocation, 1), // never lands
            ]),
        )
    });
}
