use super::*;
use crate::engine::InputKind;
use crate::state::{ChaosBag, ChaosToken};
use crate::test_support::TestSession;

#[test]
fn modify_with_while_in_play_scope_under_non_constant_trigger_rejects() {
    // WhileInPlay belongs under Trigger::Constant; reaching the
    // evaluator with this combination means the card author
    // wired the ability wrong. Reject loudly.
    let session = at_turn_menu(seat(1)).session().resolve(
        INV,
        &dsl::modify(Stat::Willpower, 1, ModifierScope::WhileInPlay),
    );

    session.expect_rejected();
    session.assert_at_turn_menu(INV);
}

/// Investigator 1 in an Intellect test they started from their turn menu,
/// with a bag of one `0` to draw from, resting at its commit window — what a
/// `ThisSkillTest` modifier needs in order to have an identity to be stamped
/// with.
fn during_test() -> TestSession {
    at_turn_menu(seat(1))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .session()
        .test_skill(INV, SkillKind::Intellect, 2)
}

/// The id of the skill test in flight.
fn test_in_flight(session: &TestSession) -> SkillTestId {
    session
        .state()
        .current_skill_test()
        .expect("a skill test is in flight")
        .id
}

#[test]
fn modify_with_this_skill_test_scope_records_a_row_stamped_with_the_test() {
    let session = during_test();
    let test_id = test_in_flight(&session);
    let events_before = session.events().len();

    let session = session.resolve(
        INV,
        &dsl::modify(Stat::Intellect, 1, ModifierScope::ThisSkillTest),
    );

    assert!(
        session.events()[events_before..].is_empty(),
        "recording doesn't emit an event"
    );
    let recorded = &session.state().recorded_modifiers;
    assert_eq!(recorded.len(), 1);
    let m = &recorded[0];
    assert_eq!(m.investigator, INV);
    assert_eq!(
        m.kind,
        RecordedModifierKind::Delta {
            stat: Stat::Intellect,
            delta: IntExpr::Lit(1),
        },
        "the row stores an expression, not a resolved integer",
    );
    assert_eq!(m.lifetime, Lifetime::SkillTest(test_id));
    assert_eq!(m.source, None, "no source on a bare for_controller ctx");
    assert_eq!(m.origin, None, "nor anything to name the row after");
    assert!(
        matches!(session.prompt().kind, InputKind::PickMultiple(_)),
        "the session is back at the commit window"
    );
    assert_eq!(test_in_flight(&session), test_id, "of the same test");
}

/// Regression for #676: the scope says "for **this** skill test", so with no
/// test in flight there is no identity to stamp — the modifier is refused
/// rather than banked onto whatever test comes next.
#[test]
fn modify_with_this_skill_test_scope_rejects_outside_a_test() {
    let session = at_turn_menu(seat(1)).session();
    let events_before = session.events().len();

    let session = session.resolve(
        INV,
        &dsl::modify(Stat::Intellect, 1, ModifierScope::ThisSkillTest),
    );

    let reason = session.expect_rejected();
    assert!(
        reason.contains("no skill test in flight"),
        "expected a rejection naming the missing test, got {reason:?}",
    );
    assert!(
        session.state().recorded_modifiers.is_empty(),
        "nothing recorded"
    );
    assert_eq!(session.events().len(), events_before);
}

#[test]
fn modify_records_source_when_ctx_has_one() {
    // A source no board card has: the row records whatever the context
    // names.
    let src = CardInstanceId(42);

    let session = during_test().resolve_in(
        EvalContext::for_controller_with_source(INV, AbilitySource::InPlay(src)),
        &dsl::modify(Stat::Combat, 2, ModifierScope::ThisSkillTest),
    );

    assert_eq!(session.state().recorded_modifiers[0].source, Some(src));
}
