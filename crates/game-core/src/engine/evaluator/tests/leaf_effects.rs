use super::*;
use card_dsl::dsl::EventTiming;

use crate::state::{
    EmitEventFrame, TimingMode, TimingPointFrame, TimingPointWindowFrame, TimingSub,
};
use crate::test_support::TEST_REGISTRIES;

/// `Effect::Cancel` flags the condition whose `when` cell is open:
/// stage the frames a coordinator leaves under a `when`-cell window, the fired
/// candidate already taken out of it.
#[test]
fn cancel_effect_flags_the_condition_in_its_when_cell() {
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1))
        .build();
    let discovery = TimingEvent::DiscoverClues {
        investigator: InvestigatorId(1),
        location: LocationId(10),
        count: 1,
    };
    state.continuations.push(EmitEventFrame {
        event: discovery.clone(),
        step: EmitStep::When,
        prevented: false,
    });
    state.continuations.push(TimingPointFrame {
        event: discovery.clone(),
        bucket: EventTiming::When,
        sub: TimingSub::Done,
    });
    state.continuations.push(TimingPointWindowFrame {
        event: discovery,
        bucket: EventTiming::When,
        mode: TimingMode::Reaction,
        candidates: Vec::new(),
        passed: Vec::new(),
    });
    let mut events = Vec::new();
    let outcome = run(
        &mut Cx::for_test(&mut state, &mut events),
        &Effect::Cancel,
        ctx(1),
    );
    assert_eq!(outcome, EngineOutcome::Done);
    assert!(
        state
            .continuations
            .topmost_of::<EmitEventFrame>()
            .expect("the condition is still on the stack")
            .prevented
    );
}

/// `Effect::BoostAttackDamage` accumulates onto the in-flight test's
/// `bonus_attack_damage`; repeated applications stack. A no-op with no
/// in-flight test.
#[test]
fn boost_attack_damage_accumulates_on_in_flight_test() {
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1))
        .build();
    let mut events = Vec::new();

    // No in-flight test: a clean no-op (no panic, nothing to mutate).
    let outcome = run(
        &mut Cx::for_test(&mut state, &mut events),
        &dsl::boost_attack_damage(1),
        ctx(1),
    );
    assert_eq!(outcome, EngineOutcome::Done);

    state
        .continuations
        .push(Continuation::SkillTest(InFlightSkillTest {
            id: SkillTestId(0),
            investigator: InvestigatorId(1),
            skill: SkillKind::Combat,
            kind: SkillTestKind::Fight,
            difficulty_basis: DifficultyBasis::Fixed(3),
            committed: Vec::new(),
            tested_location: None,
            follow_up: SkillTestFollowUp::None,
            on_fail: None,
            on_success: None,
            source: None,
            origin_card: None,
            granting_card: None,
            target_card: None,
            kept_investigator: None,
            continuation: SkillTestStep::AwaitingCommit,
            bonus_attack_damage: 0,
            bonus_clues_discovered: 0,
            resolved: None,
            revealed: None,
            reveal_clause: None,
            discard_after: None,
        }));

    for _ in 0..2 {
        run(
            &mut Cx::for_test(&mut state, &mut events),
            &dsl::boost_attack_damage(1),
            ctx(1),
        );
    }
    assert_eq!(
        state.current_skill_test().unwrap().bonus_attack_damage,
        2,
        "two BoostAttackDamage(1) applications should stack to 2"
    );
}

/// `Effect::DiscoverAdditionalClues` accumulates onto the in-flight test's
/// `bonus_clues_discovered`; repeated applications stack (two copies of
/// Deduction 01039 committed to one investigation). A no-op with no
/// in-flight test.
#[test]
fn discover_additional_clues_accumulates_on_in_flight_test() {
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1))
        .build();
    let mut events = Vec::new();

    // No in-flight test: a clean no-op (no panic, nothing to mutate).
    let outcome = run(
        &mut Cx::for_test(&mut state, &mut events),
        &dsl::discover_additional_clues(1),
        ctx(1),
    );
    assert_eq!(outcome, EngineOutcome::Done);

    state
        .continuations
        .push(Continuation::SkillTest(InFlightSkillTest {
            id: SkillTestId(0),
            investigator: InvestigatorId(1),
            skill: SkillKind::Intellect,
            kind: SkillTestKind::Investigate,
            difficulty_basis: DifficultyBasis::Fixed(3),
            committed: Vec::new(),
            tested_location: None,
            follow_up: SkillTestFollowUp::Investigate,
            on_fail: None,
            on_success: None,
            source: None,
            origin_card: None,
            granting_card: None,
            target_card: None,
            kept_investigator: None,
            continuation: SkillTestStep::AwaitingCommit,
            bonus_attack_damage: 0,
            bonus_clues_discovered: 0,
            resolved: None,
            revealed: None,
            reveal_clause: None,
            discard_after: None,
        }));

    for _ in 0..2 {
        run(
            &mut Cx::for_test(&mut state, &mut events),
            &dsl::discover_additional_clues(1),
            ctx(1),
        );
    }
    assert_eq!(
        state.current_skill_test().unwrap().bonus_clues_discovered,
        2,
        "two DiscoverAdditionalClues(1) applications should stack to 2"
    );
}

/// `Effect::DrawCards` moves `count` cards deck→hand for the resolved
/// target and emits `CardsDrawn`; `count == 0` is a no-op.
#[test]
fn draw_cards_effect_draws_for_target() {
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).deck(["d1", "d2", "d3"]))
        .build();
    let mut events = Vec::new();

    let outcome = run(
        &mut Cx::for_test(&mut state, &mut events),
        &dsl::draw_cards(InvestigatorTarget::You, 2u8),
        ctx(1),
    );

    assert_eq!(outcome, EngineOutcome::Done);
    let inv_after = &state.investigators[&InvestigatorId(1)];
    assert_eq!(inv_after.hand.len(), 2, "two cards moved into hand");
    assert_eq!(inv_after.deck.len(), 1, "two cards left the deck");
    assert_event!(events, Event::CardsDrawn { count: 2, .. });

    // count == 0 → clean no-op (no further draw, no event).
    let mut events0 = Vec::new();
    run(
        &mut Cx::for_test(&mut state, &mut events0),
        &dsl::draw_cards(InvestigatorTarget::You, 0u8),
        ctx(1),
    );
    assert_eq!(state.investigators[&InvestigatorId(1)].hand.len(), 2);
    assert!(events0.is_empty());
}

#[test]
fn attach_self_to_location_rejects_with_no_pending_event() {
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1))
        .build();
    let mut events = Vec::new();
    let outcome = run(
        &mut Cx::for_test(&mut state, &mut events),
        &Effect::AttachSelfToLocation,
        ctx(1),
    );
    assert!(matches!(outcome, EngineOutcome::Rejected { .. }));
}

#[test]
fn put_into_threat_area_with_clues_seeds_the_placed_instance() {
    let id = InvestigatorId(1);
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1))
        .build();
    let mut events = Vec::new();
    let mut cx = Cx::for_test(&mut state, &mut events);
    let outcome = run(
        &mut cx,
        &dsl::put_into_threat_area_with_clues("01007", 3),
        EvalContext::for_revelation(id, Owner::Investigator(id)),
    );
    assert!(matches!(outcome, EngineOutcome::Done));
    let placed = state.investigators[&id]
        .threat_area
        .iter()
        .find(|c| c.code.as_str() == "01007")
        .expect("Cover Up placed in threat area");
    assert_eq!(placed.clues, 3, "Cover Up enters with 3 clues");
}

/// The card a Revelation puts into play is the revealed card, so it takes the
/// revealed card's owner — whichever deck it was revealed from.
#[test]
fn put_into_threat_area_records_the_revealed_cards_owner() {
    for owner in [Owner::Investigator(InvestigatorId(1)), Owner::EncounterDeck] {
        let mut state = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_seat(seat(1))
            .build();
        let mut events = Vec::new();
        let mut cx = Cx::for_test(&mut state, &mut events);
        let outcome = run(
            &mut cx,
            &dsl::put_into_threat_area("01164"),
            EvalContext::for_revelation(InvestigatorId(1), owner),
        );
        assert!(matches!(outcome, EngineOutcome::Done));
        assert_eq!(
            state.investigators[&InvestigatorId(1)].threat_area[0].owner,
            owner
        );
    }
}

/// Outside a Revelation nothing says who owns the card, and an owner is never
/// guessed: the effect rejects rather than minting an ownerless instance.
#[test]
fn put_into_threat_area_outside_a_revelation_rejects() {
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1))
        .build();
    let mut events = Vec::new();
    let outcome = run(
        &mut Cx::for_test(&mut state, &mut events),
        &dsl::put_into_threat_area("01164"),
        EvalContext::for_controller(InvestigatorId(1)),
    );
    assert!(matches!(outcome, EngineOutcome::Rejected { .. }));
    assert!(state.investigators[&InvestigatorId(1)]
        .threat_area
        .is_empty());
}

/// `Effect::Disengage` disengages the enemy from the effect's controller only:
/// an enemy engaged with someone else stays engaged with them (Elusive 01050's
/// *"Disengage from each enemy engaged with you"* is the controller's).
#[test]
fn disengage_leaves_an_enemy_engaged_with_another_investigator_engaged() {
    let enemy = enemy(100).at(HERE);
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE))
        .with_seat(seat(2).at(HERE))
        .with_enemy(enemy.engaged_with(InvestigatorId(2)))
        .build();
    let mut events = Vec::new();
    let mut bound = ctx(1);
    bound.set_each(EachBinding::Enemy(EnemyId(100)));

    let outcome = run(
        &mut Cx::for_test(&mut state, &mut events),
        &dsl::disengage(EnemyTarget::Each),
        bound,
    );

    assert_eq!(outcome, EngineOutcome::Done);
    assert_eq!(
        state.enemies[&EnemyId(100)].engaged_with,
        Some(InvestigatorId(2)),
        "still engaged with investigator 2",
    );
    assert_no_event!(events, Event::EnemyDisengaged { .. });
}
