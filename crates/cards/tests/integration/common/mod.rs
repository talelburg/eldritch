//! Shared helpers for the card integration tests.

use card_dsl::card_data::CardCode;
use card_dsl::dsl;
use cards::impls::attic;
use cards::TEST_REGISTRIES;
use game_core::assert_event;
use game_core::engine::enumerate::TurnAction;
use game_core::event::Event;
use game_core::state::{
    Assignment, ChaosBag, ChaosToken, DealDamageFrame, EnemyId, GameStateBuilder, InvestigatorId,
    LocationId, SkillKind,
};
use game_core::test_support::{enemy, location, seat, StagedEnemy, TestSession};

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
        [share] => share.assignment.clone(),
        several => panic!("the deal hits several investigators: {several:?}"),
    }
}

/// `investigator` loses `n` actions this turn, through the effect Blinding Light
/// 01066 prints (*"… lose 1 action this turn."*).
pub(crate) fn lose(session: TestSession, investigator: InvestigatorId, n: u8) -> TestSession {
    session.resolve(investigator, &dsl::lose_actions(n))
}

/// The enemy `code` prints this `fight` and this `evade`: with a token that
/// changes nothing, the investigator engaged with it succeeds at each action
/// with exactly that skill, and fails with 1 less.
#[track_caller]
pub(crate) fn assert_fight_and_evade(code: &CardCode, fight: i8, evade: i8) {
    let investigator = InvestigatorId(1);
    let foe = EnemyId(1);
    let here = LocationId(10);
    let attempts = [
        (
            SkillKind::Combat,
            fight,
            TurnAction::Fight {
                investigator,
                enemy: foe,
            },
        ),
        (
            SkillKind::Agility,
            evade,
            TurnAction::Evade {
                investigator,
                enemy: foe,
            },
        ),
    ];
    for (skill, printed, action) in attempts {
        let attempt_with = |value: i8| {
            GameStateBuilder::new()
                .with_registries(TEST_REGISTRIES)
                .with_location(location(here))
                .with_seat(seat(1).at(here).skill(skill, value))
                .with_enemy(enemy(foe).as_card(code.clone()).engaged_with(investigator))
                .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
                .open_turn(investigator)
                .session()
                .take(&action)
                .commit(&[])
        };
        let succeeds = attempt_with(printed);
        assert_event!(
            succeeds.events(),
            Event::SkillTestSucceeded { skill: tested, .. } if *tested == skill
        );
        let fails = attempt_with(printed - 1);
        assert_event!(
            fails.events(),
            Event::SkillTestFailed { skill: tested, .. } if *tested == skill
        );
    }
}
