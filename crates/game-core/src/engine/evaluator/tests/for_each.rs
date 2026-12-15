//! `Effect::ForEach`: the walking frame.
//!
//! The body runs once per target, in player order, with the target bound as
//! `InvestigatorTarget::Each`.

use card_dsl::dsl::InvestigatorTargetSet;

use super::*;
use crate::test_support::TestSession;

/// Investigators 1, 2 and 3 seated in `order`, all at [`HERE`], with
/// `resigned` among them no longer playing, at investigator 1's turn menu.
/// The lead is the first of `order`, so player order is `order`.
fn three_at_here(order: [u32; 3], resigned: Option<u32>) -> TestSession {
    order
        .iter()
        .fold(
            GameStateBuilder::new()
                .with_registries(TEST_REGISTRIES)
                .with_location(location(HERE)),
            |builder, &id| {
                let seat = seat(id).at(HERE);
                let seat = if resigned == Some(id) {
                    seat.status(Status::Resigned)
                } else {
                    seat
                };
                builder.with_seat(seat)
            },
        )
        .open_turn(INV)
        .session()
}

/// Who gained resources, in the order the events landed.
fn gainers(events: &[Event]) -> Vec<InvestigatorId> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::ResourcesGained { investigator, .. } => Some(*investigator),
            _ => None,
        })
        .collect()
}

/// Each investigator in play gains 1 resource.
fn each_gains_one() -> Effect {
    dsl::for_each(
        InvestigatorTargetSet::All,
        dsl::gain_resources(InvestigatorTarget::Each, 1),
    )
}

/// The body runs once per investigator, **in player order** rather than id
/// order, each time naming the iterated investigator through `Each` — while
/// `You` stays the controller.
#[test]
fn for_each_runs_the_body_once_per_investigator_in_player_order() {
    let session = three_at_here([3, 1, 2], None).resolve(INV, &each_gains_one());

    assert_eq!(
        gainers(session.events()),
        vec![InvestigatorId(3), InvestigatorId(1), InvestigatorId(2)],
    );
    // The walk is over, so the turn menu it was resolved above is back.
    session.assert_at_turn_menu(INV);
}

/// An investigator who is no longer `Active` when the walk starts is not in
/// its set.
#[test]
fn for_each_leaves_out_an_investigator_who_has_resigned() {
    let session = three_at_here([1, 2, 3], Some(2)).resolve(INV, &each_gains_one());

    assert_eq!(
        gainers(session.events()),
        vec![InvestigatorId(1), InvestigatorId(3)]
    );
}

/// `Each` names nobody outside a `ForEach` body, so resolving it there is a
/// rejection rather than a silent fallback to the controller.
#[test]
fn each_outside_a_for_each_body_rejects() {
    let session = three_at_here([1, 2, 3], None)
        .resolve(INV, &dsl::gain_resources(InvestigatorTarget::Each, 1));

    session.expect_rejected();
}
