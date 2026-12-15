use super::*;

#[test]
fn heal_reduces_horror_saturating_and_emits_event() {
    let session = at_turn_menu(seat(1).harm(0, 1)).session().resolve(
        INV,
        // heal 2 from a 1-horror investigator → saturates to 0, amount 1.
        &dsl::heal(HarmKind::Horror, InvestigatorTarget::You, 2),
    );

    assert_eq!(session.state().investigators[&INV].horror(), 0);
    assert_event!(
        session.events(),
        Event::Healed {
            investigator: INV,
            kind: HarmKind::Horror,
            amount: 1,
        }
    );
    session.assert_at_turn_menu(INV);
}

#[test]
fn deal_damage_adds_damage_and_emits_event() {
    let session = at_turn_menu(seat(1))
        .session()
        .resolve(INV, &dsl::deal_damage(InvestigatorTarget::You, 2u8));

    assert_eq!(session.state().investigators[&INV].damage(), 2);
    assert_event!(
        session.events(),
        Event::DamagePlacedOnInvestigator { investigator, amount: 2 } if *investigator == INV
    );
    session.assert_at_turn_menu(INV);
}

#[test]
fn deal_horror_adds_horror_and_emits_event() {
    let session = at_turn_menu(seat(1))
        .session()
        .resolve(INV, &dsl::deal_horror(InvestigatorTarget::You, 1u8));

    assert_eq!(session.state().investigators[&INV].horror(), 1);
    assert_event!(
        session.events(),
        Event::HorrorPlacedOnInvestigator { investigator, amount: 1 } if *investigator == INV
    );
    session.assert_at_turn_menu(INV);
}

#[test]
fn deal_damage_at_max_health_defeats_investigator() {
    // Apply damage that exactly reaches max_health (8 from TEST_INV) via
    // Effect::Deal and assert the investigator is Defeated and
    // InvestigatorEliminated is emitted. Pre-load 5 accumulated_damage so
    // 5 + 3 = 8 = defeated with a 3-damage deal.
    let session = at_turn_menu(seat(1).harm(5, 0))
        .session()
        .resolve(INV, &dsl::deal_damage(InvestigatorTarget::You, 3u8));

    assert_eq!(session.state().investigators[&INV].status, Status::Defeated);
    assert_event!(
        session.events(),
        Event::InvestigatorEliminated { investigator, .. } if *investigator == INV
    );
    // The sole investigator is eliminated, so the scenario ends: game over.
    assert_eq!(session.finish().outcome, EngineOutcome::Done);
}

#[test]
fn deal_amount_can_be_a_count_of_failure_margin() {
    // Build a Deal whose amount is the failure margin; fail-by 2 → 2 damage.
    let effect = dsl::deal_damage(
        InvestigatorTarget::You,
        IntExpr::Count(Quantity::SkillTestFailedBy),
    );
    let mut eval_ctx = EvalContext::for_controller(INV);
    eval_ctx.set_failed_by(2);

    let session = at_turn_menu(seat(1))
        .session()
        .resolve_in(eval_ctx, &effect);

    assert_eq!(session.state().investigators[&INV].damage(), 2);
    // Deal evaluates the IntExpr once and applies the result in a single hit;
    // fail-by 2 → amount 2 → one DamagePlacedOnInvestigator event with amount 2.
    assert_event!(session.events(), Event::DamagePlacedOnInvestigator { investigator, amount: 2 } if *investigator == INV);
    session.assert_at_turn_menu(INV);
}
