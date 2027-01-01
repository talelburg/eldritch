//! End-to-end `Trigger::OnSkillTestResolution` flow with a mock
//! `CardRegistry`: success- and failure-gated result additions, and a result
//! modifier against an addition.
//!
//! Mirrors `activate_ability.rs`.
//!
//! Mock cards exercise the path without depending on a printed card;
//! Deduction 01039 is a corpus consumer.

use std::sync::LazyLock;

use card_dsl::card_data::{CardCode, CardKind, Class, SkillIcons, Slot};
use card_dsl::dsl::{self, InvestigatorTarget, LocationTarget, Stat, TestOutcome};
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{OptionTarget, Registries};
use game_core::event::Event;
use game_core::scenario::ScenarioRegistry;
use game_core::state::{
    ChaosBag, ChaosToken, CommittedIndex, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{self, seat, MockRegistry, TestSession};
use game_core::{assert_event, assert_event_count, assert_no_event};

/// Mock: success-gated `OnSkillTestResolution` → discover 1 clue at
/// the tested location. The Deduction-shape (without kind narrowing,
/// which the trigger doesn't yet support and the consumer card will
/// add via an `If` over a kind condition).
const BONUS_CLUE_SUCCESS: CardCode = CardCode::from_static("MOCK-OSR-S");

/// Mock: failure-gated mirror.
const BONUS_CLUE_FAILURE: CardCode = CardCode::from_static("MOCK-OSR-F");

/// Mock: a constant +1 intellect modifier (passive, not a resolution
/// trigger) PLUS a success-gated `OnSkillTestResolution`. Exercises
/// the inner trigger-filter inside `collect_result_contributions`:
/// the constant ability must NOT fire as a resolution trigger.
const MIXED_TRIGGERS: CardCode = CardCode::from_static("MOCK-OSR-MIXED");

/// Mock: a success-gated result **modifier** gaining 1 resource. Gaining a
/// resource modifies nothing; the effect only makes the step that applies it
/// visible in the event log, and its amount tells it apart from
/// [`ADDITION_SUCCESS`]'s.
const MODIFIER_SUCCESS: CardCode = CardCode::from_static("MOCK-OSR-MOD");

/// Mock: a success-gated result **addition** gaining 2 resources, the
/// counterpart of [`MODIFIER_SUCCESS`].
const ADDITION_SUCCESS: CardCode = CardCode::from_static("MOCK-OSR-ADD");

/// Mock: `If this test fails, take 1 damage.` A failure-gated result
/// **addition** that deals harm, which no printed card in the corpus has.
const HARM_FAILURE: CardCode = CardCode::from_static("MOCK-OSR-HARM");

/// An ally with 2 health, which can soak that damage.
const SOAKER: &str = "MOCK-OSR-SOAKER";

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_abilities(BONUS_CLUE_SUCCESS, || {
                dsl::abilities![dsl::adds_result(
                    TestOutcome::Success,
                    dsl::discover_clue(LocationTarget::TestedLocation, 1),
                )]
            })
            .with_abilities(BONUS_CLUE_FAILURE, || {
                dsl::abilities![dsl::adds_result(
                    TestOutcome::Failure,
                    dsl::discover_clue(LocationTarget::TestedLocation, 1),
                )]
            })
            .with_abilities(MIXED_TRIGGERS, || {
                dsl::abilities![
                    dsl::constant(dsl::controller_gets(Stat::Intellect, 1)),
                    dsl::adds_result(
                        TestOutcome::Success,
                        dsl::discover_clue(LocationTarget::TestedLocation, 1),
                    ),
                ]
            })
            .with_abilities(MODIFIER_SUCCESS, || {
                dsl::abilities![dsl::modifies_result(
                    TestOutcome::Success,
                    dsl::gain_resources(InvestigatorTarget::You, 1),
                )]
            })
            .with_abilities(ADDITION_SUCCESS, || {
                dsl::abilities![dsl::adds_result(
                    TestOutcome::Success,
                    dsl::gain_resources(InvestigatorTarget::You, 2),
                )]
            })
            .with_card(test_support::test_card_metadata(
                HARM_FAILURE,
                "Mock Backlash",
                CardKind::Skill {
                    class: Class::Neutral,
                    xp: None,
                    skill_icons: SkillIcons {
                        wild: 1,
                        ..SkillIcons::default()
                    },
                    deck_limit: 1,
                    commit_limit: None,
                    commit_only_to_own_test: false,
                },
            ))
            .with_abilities(HARM_FAILURE, || {
                dsl::abilities![dsl::adds_result(
                    TestOutcome::Failure,
                    dsl::deal_damage(InvestigatorTarget::You, 1u8),
                )]
            })
            .with_card(test_support::test_card_metadata(
                SOAKER,
                "Mock Ally",
                CardKind::Asset {
                    class: Class::Neutral,
                    cost: Some(0),
                    xp: None,
                    slots: vec![Slot::Ally],
                    health: Some(2),
                    sanity: None,
                    skill_icons: SkillIcons::default(),
                    is_fast: false,
                    deck_limit: 1,
                    uses: None,
                    play_only_during_turn: false,
                },
            ))
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// `INV`'s open turn with `hand` in hand, standing at `HERE` (3 clues), a
/// single-`Numeric(0)` chaos bag (so token-modifier contribution is always 0),
/// and clean pending modifiers.
fn session_with_hand(hand: &[CardCode]) -> TestSession {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).at(HERE).hand(hand.iter().cloned()))
        .with_location(test_support::location(HERE).clues(3))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}

/// Run an Intellect plain skill test against `difficulty` from `INV`'s turn
/// with `hand` in hand, committing `commit`. The session comes back to the
/// turn menu.
fn skill_test_with_commits(hand: &[CardCode], difficulty: i8, commit: &[CardCode]) -> TestSession {
    session_with_hand(hand)
        .test_skill(INV, SkillKind::Intellect, difficulty)
        .commit(commit)
}

#[test]
fn success_gated_resolution_fires_on_a_passing_test() {
    // Base 3 + 0 (token) + 0 (mock has no icons) = 3 vs difficulty 2:
    // passes by 1. Committed BONUS_CLUE_SUCCESS triggers a 1-clue
    // discover at the tested location.
    let session = skill_test_with_commits(&[BONUS_CLUE_SUCCESS], 2, &[BONUS_CLUE_SUCCESS]);

    session.assert_at_turn_menu(INV);
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { investigator, skill: SkillKind::Intellect, .. }
            if *investigator == INV
    );
    // OnSkillTestResolution-driven discover lands at the tested
    // location. (Action follow-up is `None` for a bare
    // plain skill test — only the OnResolution effect runs.)
    assert_eq!(session.state().locations[&HERE].clues, 2);
    assert_eq!(session.state().investigators[&INV].clues, 1);
    assert_event!(
        session.events(),
        Event::CluesDiscovered { investigator, count: 1 } if *investigator == INV
    );
}

#[test]
fn success_gated_resolution_does_not_fire_on_a_failing_test() {
    // Difficulty 99: base 3 + 0 = 3, total 3 << 99, fails by 96.
    // Even though BONUS_CLUE_SUCCESS is committed, its trigger is
    // gated on Success — no fire.
    let session = skill_test_with_commits(&[BONUS_CLUE_SUCCESS], 99, &[BONUS_CLUE_SUCCESS]);

    session.assert_at_turn_menu(INV);
    assert_event!(
        session.events(),
        Event::SkillTestFailed { investigator, skill: SkillKind::Intellect, .. }
            if *investigator == INV
    );
    assert_eq!(
        session.state().locations[&HERE].clues,
        3,
        "no clue discovered"
    );
    assert_eq!(session.state().investigators[&INV].clues, 0);
    assert_no_event!(session.events(), Event::CluesDiscovered { .. });
}

#[test]
fn failure_gated_resolution_fires_on_a_failing_test() {
    let session = skill_test_with_commits(&[BONUS_CLUE_FAILURE], 99, &[BONUS_CLUE_FAILURE]);

    session.assert_at_turn_menu(INV);
    assert_event!(
        session.events(),
        Event::SkillTestFailed { investigator, skill: SkillKind::Intellect, .. }
            if *investigator == INV
    );
    assert_eq!(session.state().locations[&HERE].clues, 2);
    assert_eq!(session.state().investigators[&INV].clues, 1);
}

#[test]
fn failure_gated_resolution_does_not_fire_on_a_passing_test() {
    let session = skill_test_with_commits(&[BONUS_CLUE_FAILURE], 2, &[BONUS_CLUE_FAILURE]);

    session.assert_at_turn_menu(INV);
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { investigator, skill: SkillKind::Intellect, .. }
            if *investigator == INV
    );
    assert_eq!(session.state().locations[&HERE].clues, 3);
    assert_eq!(session.state().investigators[&INV].clues, 0);
    assert_no_event!(session.events(), Event::CluesDiscovered { .. });
}

#[test]
fn uncommitted_resolution_triggered_card_does_not_fire() {
    // BONUS_CLUE_SUCCESS in hand but not committed → no fire.
    let session = skill_test_with_commits(&[BONUS_CLUE_SUCCESS], 2, &[]);

    session.assert_at_turn_menu(INV);
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { investigator, .. } if *investigator == INV
    );
    assert_eq!(session.state().locations[&HERE].clues, 3);
    assert_no_event!(session.events(), Event::CluesDiscovered { .. });
    // The uncommitted card stays in hand.
    assert_eq!(
        session.state().investigators[&INV].hand,
        vec![BONUS_CLUE_SUCCESS]
    );
}

#[test]
fn two_committed_success_triggers_both_fire() {
    // Two copies of the same trigger in hand, both committed: both
    // fire, discovering 2 clues total (1 each). Two results are pending, so
    // the performer orders them (RR ST.7): the first copy first.
    let session = skill_test_with_commits(
        &[BONUS_CLUE_SUCCESS, BONUS_CLUE_SUCCESS],
        2,
        &[BONUS_CLUE_SUCCESS, BONUS_CLUE_SUCCESS],
    )
    .pick(OptionTarget::CommittedCard {
        index: CommittedIndex(0),
    });

    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().locations[&HERE].clues, 1);
    assert_eq!(session.state().investigators[&INV].clues, 2);
    assert_event_count!(session.events(), 2, Event::CluesDiscovered { .. });
}

#[test]
fn mixed_triggers_card_only_fires_the_resolution_ability() {
    // A card carrying a constant modifier AND an OnSkillTestResolution
    // ability: only the resolution ability should fire from the
    // fire-loop. The constant modifier is already a passive
    // contribution (would be queried via `constant_skill_modifier`
    // if the card were in play, but it's in hand here so doesn't
    // contribute to the test total either — the test just confirms
    // the trigger-filter inside `collect_result_contributions` skips
    // non-matching trigger variants on the same card).
    let session = skill_test_with_commits(&[MIXED_TRIGGERS], 2, &[MIXED_TRIGGERS]);

    session.assert_at_turn_menu(INV);
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { investigator, .. } if *investigator == INV
    );
    // Exactly one bonus clue from the OnSkillTestResolution ability;
    // the constant modifier doesn't emit anything.
    assert_eq!(session.state().locations[&HERE].clues, 2);
    assert_eq!(session.state().investigators[&INV].clues, 1);
    assert_event_count!(session.events(), 1, Event::CluesDiscovered { .. });
}

#[test]
fn investigate_canonical_event_order_with_on_resolution() {
    // Investigate (action follow-up = `Investigate`) plus a committed
    // BONUS_CLUE_SUCCESS. Verify the event order:
    //   SkillTestSucceeded
    //     → CluesDiscovered (action follow-up's 1 clue)
    //     → LocationCluesChanged (after follow-up)
    //     → CluesDiscovered (OnSkillTestResolution's bonus clue)
    //     → LocationCluesChanged (after bonus)
    //     → CardDiscarded (committed card)
    //     → SkillTestEnded
    //
    // The two CluesDiscovered events distinguish their source by ordering
    // alone (both name the same investigator + count = 1), so this
    // pin is essential as the spec for downstream listeners.
    let session = session_with_hand(&[BONUS_CLUE_SUCCESS])
        .take(&TurnAction::Investigate { investigator: INV })
        .commit(&[BONUS_CLUE_SUCCESS]);

    session.assert_at_turn_menu(INV);
    assert_eq!(
        session.state().locations[&HERE].clues,
        1,
        "lost 2 clues total"
    );
    assert_eq!(session.state().investigators[&INV].clues, 2);

    // Find the indices of the milestone events to assert their order.
    let mut succeeded_idx: Option<usize> = None;
    let mut clue_indices: Vec<usize> = Vec::new();
    let mut location_clue_indices: Vec<usize> = Vec::new();
    let mut discarded_idx: Option<usize> = None;
    let mut ended_idx: Option<usize> = None;
    for (i, ev) in session.events().iter().enumerate() {
        match ev {
            Event::SkillTestSucceeded { .. } => succeeded_idx = Some(i),
            Event::CluesDiscovered { .. } => clue_indices.push(i),
            Event::LocationCluesChanged { .. } => location_clue_indices.push(i),
            Event::CardDiscarded { .. } => discarded_idx = Some(i),
            Event::SkillTestEnded { .. } => ended_idx = Some(i),
            _ => {}
        }
    }
    let succeeded = succeeded_idx.expect("expected SkillTestSucceeded");
    let discarded = discarded_idx.expect("expected CardDiscarded");
    let ended = ended_idx.expect("expected SkillTestEnded");
    assert_eq!(
        clue_indices.len(),
        2,
        "two CluesDiscovered (follow-up + bonus)"
    );
    assert_eq!(
        location_clue_indices.len(),
        2,
        "two LocationCluesChanged (one per clue)"
    );

    assert!(succeeded < clue_indices[0]);
    assert!(clue_indices[0] < clue_indices[1]);
    assert!(clue_indices[1] < discarded);
    assert!(discarded < ended);
    // First LocationCluesChanged sits between the two CluesDiscovered;
    // second sits between the second CluesDiscovered and CardDiscarded.
    assert!(clue_indices[0] < location_clue_indices[0]);
    assert!(location_clue_indices[0] < clue_indices[1]);
    assert!(clue_indices[1] < location_clue_indices[1]);
    assert!(location_clue_indices[1] < discarded);
}

#[test]
fn a_modifier_applies_before_the_follow_up_and_an_addition_after_it() {
    // Investigate with both mocks committed, the addition first so committed
    // order can't explain the result. Base 3 + 0 (token) vs shroud 2: passes.
    // ST.7's "contribute additional consequences, or modify existing
    // consequences": the modifier is in place before the follow-up's
    // discovery, and the addition applies after it.
    let session = session_with_hand(&[ADDITION_SUCCESS, MODIFIER_SUCCESS])
        .take(&TurnAction::Investigate { investigator: INV })
        .commit(&[ADDITION_SUCCESS, MODIFIER_SUCCESS]);

    session.assert_at_turn_menu(INV);
    let events = session.events();
    let gained_at = |amount: u8| {
        events
            .iter()
            .position(|ev| matches!(ev, Event::ResourcesGained { amount: a, .. } if *a == amount))
            .unwrap_or_else(|| panic!("expected a gain of {amount}: {events:#?}"))
    };
    let modifier = gained_at(1);
    let addition = gained_at(2);
    let discovery = events
        .iter()
        .position(|ev| matches!(ev, Event::CluesDiscovered { .. }))
        .expect("the follow-up discovers a clue");
    assert!(
        modifier < discovery && discovery < addition,
        "modifier (1) before the discovery, addition (2) after: {events:#?}"
    );
}

#[test]
fn a_success_gated_modifier_does_not_apply_on_a_failing_test() {
    // Difficulty 99: base 3 + 0 = 3, fails by 96. The modifier is gated on
    // Success by its trigger, so it applies nothing.
    let session = skill_test_with_commits(&[MODIFIER_SUCCESS], 99, &[MODIFIER_SUCCESS]);

    session.assert_at_turn_menu(INV);
    assert_event!(session.events(), Event::SkillTestFailed { .. });
    assert_no_event!(session.events(), Event::ResourcesGained { .. });
}

/// Harm a committed card's added result deals is named after that card.
#[test]
fn an_added_results_harm_names_the_committed_card() {
    let session = GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).at(HERE).hand([HARM_FAILURE]).in_play([SOAKER]))
        .with_location(test_support::location(HERE))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
        .test_skill(INV, SkillKind::Intellect, 9)
        .commit(&[HARM_FAILURE]);
    assert_eq!(session.prompt().prompt, "Mock Backlash: assign 1 damage");
}
