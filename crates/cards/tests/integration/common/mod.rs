//! Shared helpers for the card integration tests.

use card_dsl::dsl;
use cards::impls::{attic, blinding_light};
use cards::TEST_REGISTRIES;
use game_core::state::{Assignment, DealDamageFrame, EnemyId, InvestigatorId, LocationId};
use game_core::test_support::{enemy, location, StagedEnemy, TestSession};

// The Attic 01113: *"**Forced** - After you enter the Attic: Take 1 horror."*

/// Put the Attic 01113 into play on `session`'s board, revealed and connected
/// both ways to each of `connected_to`, and return the session with the id it
/// was given.
pub(crate) fn with_attic(
    session: TestSession,
    connected_to: &[LocationId],
) -> (TestSession, LocationId) {
    let mut attic = None;
    let session = session.edit_state(|state| {
        let id = state.location_ids.mint();
        state.place(
            location(id)
                .as_card(attic::CODE)
                .connections(connected_to.to_vec()),
            TEST_REGISTRIES,
        );
        // The way back: each location already on the board gains the Attic.
        for other in connected_to {
            state
                .locations
                .get_mut(other)
                .expect("a connected location is in play")
                .connections
                .push(id);
        }
        attic = Some(id);
    });
    (session, attic.expect("minted"))
}

/// A stock enemy `id` whose attack deals `damage` damage and `horror` horror:
/// the attacker a test about being attacked stages. Set its health with
/// `.health(n)`, and engage it with `.engaged_with(inv)`, which places it at
/// that investigator's location.
pub(crate) fn attacker(id: impl Into<EnemyId>, damage: u8, horror: u8) -> StagedEnemy {
    enemy(id).attack_damage(damage).attack_horror(horror)
}

/// What is assigned in the topmost deal in progress, and not yet placed. The
/// deal is to one investigator.
#[track_caller]
pub(crate) fn assigned(session: &TestSession) -> Assignment {
    let frame = session
        .state()
        .continuations
        .topmost_of::<DealDamageFrame>();
    let deal = &frame.expect("a deal is in progress").deal;
    match deal.investigators.as_slice() {
        [] => Assignment::default(),
        [(_, assignment)] => assignment.clone(),
        several => panic!("the deal hits several investigators: {several:?}"),
    }
}

/// `investigator` loses `n` actions this turn, as `n` separate Blinding Light
/// 01066 losses (*"… lose 1 action this turn."*): its own native, resolved
/// through the session `n` times.
pub(crate) fn lose(session: TestSession, investigator: InvestigatorId, n: u8) -> TestSession {
    let loss = dsl::native(blinding_light::LOSE_ACTION);
    (0..n).fold(session, |session, _| session.resolve(investigator, &loss))
}
