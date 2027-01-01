use super::*;
use crate::assert_event_sequence;
use crate::engine::enumerate::TurnAction;

/// The ways [`at_commit_window_of`] starts a skill test: the kinds of test
/// these tests read, each started the way play starts it.
#[derive(Clone, Copy)]
enum Started {
    /// The Investigate action.
    Investigate,
    /// The Fight action, against [`ENEMY`].
    Fight,
    /// A plain Willpower test.
    Plain,
}

impl Started {
    /// The kind of skill test this start makes.
    fn kind(self) -> SkillTestKind {
        match self {
            Self::Investigate => SkillTestKind::Investigate,
            Self::Fight => SkillTestKind::Fight,
            Self::Plain => SkillTestKind::Plain,
        }
    }
}

/// The session resting at the commit window of a skill test started as
/// `start` says. Every one snapshots the performer's location as the tested
/// location.
fn at_commit_window_of(start: Started) -> TestSession {
    let session = turn_at_two_clues();
    let session = match start {
        Started::Investigate => session.take(&TurnAction::Investigate { investigator: INV }),
        Started::Fight => session.take(&TurnAction::Fight {
            investigator: INV,
            enemy: ENEMY,
        }),
        Started::Plain => session.test_skill(INV, SkillKind::Willpower, 2),
    };
    assert_eq!(test_in_flight(&session).kind, start.kind());
    session
}

#[test]
fn if_skill_test_kind_runs_then_branch_when_kind_matches() {
    let effect = dsl::if_(
        Condition::SkillTestKind(SkillTestKind::Investigate),
        dsl::discover_clue(LocationTarget::TestedLocation, 1),
    );

    let session = at_commit_window_of(Started::Investigate).resolve(INV, &effect);

    assert_eq!(session.state().locations[&HERE].clues, 1);
    assert_eq!(session.state().investigators[&INV].clues, 1);
}

#[test]
fn if_skill_test_kind_skips_then_branch_when_kind_differs() {
    let session = at_commit_window_of(Started::Plain);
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
    let session = at_commit_window_of(Started::Fight);
    let resources_before = resources(&session, INV);
    let effect = dsl::if_else(
        Condition::SkillTestKind(SkillTestKind::Investigate),
        dsl::discover_clue(LocationTarget::TestedLocation, 1),
        dsl::gain_resources(InvestigatorTarget::You, 2),
    );

    let session = session.resolve(INV, &effect);

    // Else branch ran: location untouched, resources +2.
    assert_eq!(session.state().locations[&HERE].clues, 2);
    assert_eq!(resources(&session, INV), resources_before + 2,);
}

/// With no skill test happening, "during an investigation" doesn't hold, so
/// the `if_` takes neither branch rather than refusing the effect.
#[test]
fn if_skill_test_kind_does_nothing_without_in_flight_test() {
    let session = turn_at_two_clues();
    let before = session.events().len();
    let effect = dsl::if_(
        Condition::SkillTestKind(SkillTestKind::Investigate),
        dsl::discover_clue(LocationTarget::TestedLocation, 1),
    );

    let session = session.resolve(INV, &effect);

    assert_eq!(session.rejection(), None);
    assert_eq!(session.state().locations[&HERE].clues, 2);
    assert_eq!(session.state().investigators[&INV].clues, 0);
    assert_eq!(&session.events()[before..], &[]);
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
        Event::CluesDiscovered { .. },
    );
    assert_eq!(resources(&session, INV), 7); // 5 default + 2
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
