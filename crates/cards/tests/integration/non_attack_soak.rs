//! Non-attack damage/horror from card and treachery effects is distributed
//! **interactively** across controlled soakers and self.
//!
//! The multi-point case (Grasping Hands deals `Count(SkillTestFailedBy)`
//! damage) is one `Deal { amount: N }`, whose `DealDamage` frame suspends for
//! the assignment and resumes without losing a point. Driven through the real
//! `apply` revelation path.

use card_dsl::card_data::CardCode;
use cards::impls::{beat_cop, grasping_hands, guard_dog, rotting_remains};
use cards::TEST_REGISTRIES;
use game_core::state::{
    ChaosToken, GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame, MythosResume, Phase,
};
use game_core::test_support::{location, seat, BoardLookup as _, Share, TestSession};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(20);

/// Mythos step 1.4 with investigator 1 at a location to draw, controlling
/// `soaker`, with `treachery` on top of the encounter deck and one rigged
/// chaos token.
fn board_with_soaker(treachery: CardCode, soaker: CardCode, token: ChaosToken) -> TestSession {
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE).in_play([soaker]))
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([INV])
        .with_encounter_deck([treachery])
        .build();
    state.chaos_bag.tokens = vec![token];
    TestSession::new(state, TEST_REGISTRIES)
}

/// Draw the top encounter card for investigator 1 and commit no cards at the
/// revelation skill test, so the session rests at the failure's deal.
fn reveal(session: TestSession) -> TestSession {
    session.confirm().commit(&[])
}

fn soaker_damage(session: &TestSession, soaker: &CardCode) -> u8 {
    let id = session.state().in_play(INV, soaker.clone());
    session.state().investigators[&INV]
        .cards_in_play
        .iter()
        .find(|c| c.instance_id == id)
        .expect("soaker in play")
        .accumulated_damage
}

#[test]
fn grasping_hands_distributes_both_points_onto_guard_dog() {
    // Agility 3 + Numeric(-2) = 1 vs difficulty 3 → fail by 2 → 2 damage, dealt
    // as a single Deal { amount: 2 }, which suspends at its DealDamage frame's
    // Distribute step. The player assigns both to Guard Dog, and neither point
    // is lost across the suspension.
    let session = reveal(board_with_soaker(
        grasping_hands::CODE,
        guard_dog::CODE,
        ChaosToken::Numeric(-2),
    ));
    let dog = session.state().card(INV, guard_dog::CODE);
    let session = session.assign([(dog, Share::damage(2))]);
    // Both points distributed; no soak reaction window for treachery harm, so
    // the Mythos phase ends and the next turn opens.
    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.damage(), 0, "investigator took none (both soaked)");
    assert_eq!(
        soaker_damage(&session, &guard_dog::CODE),
        2,
        "2 damage soaked onto Guard Dog"
    );
}

#[test]
fn grasping_hands_player_splits_across_soaker_and_self() {
    // Same 2-damage fail, but the player soaks one point onto Guard Dog and
    // takes the other themselves; the split proves the distribution is the
    // player's choice, not an automatic soak.
    let session = reveal(board_with_soaker(
        grasping_hands::CODE,
        guard_dog::CODE,
        ChaosToken::Numeric(-2),
    ));
    let dog = session.state().card(INV, guard_dog::CODE);
    let me = session.state().investigator_card(INV);
    let session = session.assign([(dog, Share::damage(1)), (me, Share::damage(1))]);
    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.damage(), 1, "one point taken by the investigator");
    assert_eq!(
        soaker_damage(&session, &guard_dog::CODE),
        1,
        "one point soaked onto Guard Dog"
    );
}

#[test]
fn rotting_remains_horror_distributes_onto_beat_cop() {
    // Willpower 3 + Numeric(-1) = 2 vs difficulty 3 → fail by 1 → 1 horror. Beat
    // Cop (sanity 2) is eligible, so the point is contested, and the player
    // assigns it to Beat Cop.
    let session = reveal(board_with_soaker(
        rotting_remains::CODE,
        beat_cop::CODE,
        ChaosToken::Numeric(-1),
    ));
    let cop = session.state().card(INV, beat_cop::CODE);
    let session = session.assign([(cop, Share::horror(1))]);
    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.horror(), 0, "horror soaked, investigator took none");
    let cop = session.state().in_play(INV, beat_cop::CODE);
    assert_eq!(
        inv.cards_in_play
            .iter()
            .find(|c| c.instance_id == cop)
            .map(|c| c.accumulated_horror),
        Some(1),
        "1 horror soaked onto Beat Cop",
    );
}
