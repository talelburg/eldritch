use super::*;
use crate::test_support::TEST_REGISTRIES;

const INV: InvestigatorId = InvestigatorId(1);

/// Investigator 1 seated, at their turn menu.
fn at_turn_menu() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1))
        .open_turn(INV)
}

/// Investigator 1 seated, with the Mythos phase's encounter draw waiting on
/// them: a prompt with no active investigator.
fn at_encounter_draw() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1))
        .with_mythos_draw_remaining([INV])
}

#[test]
fn gain_resources_increments_target_wallet_and_emits_event() {
    let session = at_turn_menu().session();
    let resources_before = session.state().investigators[&INV].resources;

    let session = session.resolve(INV, &dsl::gain_resources(InvestigatorTarget::You, 3));

    assert_eq!(
        session.state().investigators[&INV].resources,
        resources_before + 3
    );
    assert_event!(
        session.events(),
        Event::ResourcesGained { investigator, amount: 3 } if *investigator == INV
    );
    session.assert_at_turn_menu(INV);
}

#[test]
fn gain_resources_zero_amount_is_a_silent_noop() {
    // Symmetric with discover_clue_on_empty_location_is_a_silent_noop:
    // a zero-amount gain isn't a state change. Crucially, it also
    // skips target resolution, so an `Active` target with no
    // active investigator doesn't reject for amount=0.
    let session = at_encounter_draw().session();
    let resources_before = session.state().investigators[&INV].resources;
    let events_before = session.events().len();

    let session = session.resolve(INV, &dsl::gain_resources(InvestigatorTarget::Active, 0));

    assert_eq!(session.rejection(), None);
    assert_eq!(
        session.state().investigators[&INV].resources,
        resources_before
    );
    assert!(session.events()[events_before..].is_empty());
    session.assert_at_encounter_draw();
}

#[test]
fn gain_resources_active_target_rejects_without_active_investigator() {
    // No active investigator during the Mythos phase's encounter draw, so
    // InvestigatorTarget::Active should fail to resolve.
    let session = at_encounter_draw()
        .session()
        .resolve(INV, &dsl::gain_resources(InvestigatorTarget::Active, 1));

    session.expect_rejected();
    session.assert_at_encounter_draw();
}
