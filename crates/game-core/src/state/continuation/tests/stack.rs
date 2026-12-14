//! The continuation stack by itself, without `apply`: what it answers and
//! what it refuses.

use super::*;
use crate::state::continuation::tests::profile::every_variant_rows;
use crate::test_support;

// --- Wire format -----------------------------------------------------------

/// Every frame variant (and value-level split), serialised as a plain frame
/// array. Captured once and never regenerated: a change to it is a
/// wire-format change.
const WIRE_FIXTURE: &str = include_str!("fixtures/stack_wire.json");

/// The stack reads today's wire format into exactly the frames that produced
/// it, and writes them back byte for byte: a plain array of externally tagged
/// frames, as the `web` client expects.
#[test]
fn the_stack_round_trips_the_pre_928_wire_format() {
    let stack: ContinuationStack =
        serde_json::from_str(WIRE_FIXTURE).expect("fixture deserializes");
    let expected: Vec<Continuation> = every_variant_rows().into_iter().map(|(f, _)| f).collect();
    assert!(
        stack.iter().eq(expected.iter()),
        "fixture frames differ from the every-variant table"
    );
    let fixture: serde_json::Value = serde_json::from_str(WIRE_FIXTURE).expect("fixture is JSON");
    assert_eq!(serde_json::to_value(&stack).expect("serialize"), fixture);
    // Byte-identical, not just equal as JSON values: the fixture was written by
    // the same pretty printer, so only its trailing newline is normalised.
    assert_eq!(
        serde_json::to_string_pretty(&stack).expect("serialize"),
        WIRE_FIXTURE.trim_end()
    );
}

// --- Fixtures ---------------------------------------------------------------

fn skill_test(id: u32) -> InFlightSkillTest {
    test_support::test_skill_test(
        SkillTestId(id),
        InvestigatorId(1),
        SkillKind::Willpower,
        SkillTestKind::Plain,
        3,
    )
}

fn anchor() -> Continuation {
    Continuation::UpkeepPhase(UpkeepPhaseFrame {
        resume: UpkeepResume::Begins,
    })
}

fn effect() -> EffectFrame {
    EffectFrame::Leaf {
        effect: Box::new(Effect::Seq(vec![])),
        ctx: EvalContext::for_controller(InvestigatorId(1)),
        prompt: None,
    }
}

fn hand_size_discard() -> HandSizeDiscard {
    HandSizeDiscard {
        remaining: vec![InvestigatorId(1)],
    }
}

fn mulligan() -> Continuation {
    Continuation::Mulligan(MulliganFrame {
        remaining: vec![InvestigatorId(1)],
    })
}

// --- Push-time checks -------------------------------------------------------

#[test]
fn a_pushed_payload_becomes_the_top_frame() {
    let mut stack = ContinuationStack::new();
    stack.push(hand_size_discard());
    assert_eq!(
        stack.top(),
        Some(&Continuation::HandSizeDiscard(hand_size_discard()))
    );
}

#[test]
fn an_anchor_may_be_pushed_over_frames_that_are_not_queued_abilities() {
    let mut stack = ContinuationStack::new();
    stack.push(mulligan());
    stack.push(anchor());
    assert_eq!(stack.top(), Some(&anchor()));
}

/// ADR 0003: the Ghoul-movement bug class, caught at the push that buries the
/// ability rather than phases later.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "would bury a queued ability frame")]
fn pushing_an_anchor_over_a_queued_ability_is_refused() {
    let mut stack = ContinuationStack::new();
    stack.push(anchor());
    stack.push(effect());
    stack.push(anchor());
}

/// The check covers the whole stack, not only the frame directly beneath.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "would bury a queued ability frame")]
fn pushing_an_anchor_over_a_deeply_buried_queued_ability_is_refused() {
    let mut stack = ContinuationStack::new();
    stack.push(effect());
    stack.push(hand_size_discard());
    stack.push(anchor());
}

/// The marker at the bottom of an effect is owed work exactly as the effect's
/// own frames are: an anchor may not bury it.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "would bury a queued ability frame")]
fn pushing_an_anchor_over_an_effect_base_is_refused() {
    let mut stack = ContinuationStack::new();
    stack.push(anchor());
    stack.push(EffectBaseFrame { parked: Vec::new() });
    stack.push(anchor());
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "a second skill test")]
fn pushing_a_second_skill_test_is_refused() {
    let mut stack = ContinuationStack::new();
    stack.push(skill_test(0));
    stack.push(effect());
    stack.push(skill_test(1));
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "only `insert_ending_at_bottom` may create one")]
fn pushing_an_ending_frame_is_refused() {
    let mut stack = ContinuationStack::new();
    stack.push(ScenarioEndFrame {
        step: ScenarioEndStep::EmitGameEnd,
    });
}

// --- The bottom insertion ---------------------------------------------------

#[test]
fn the_ending_frame_is_inserted_beneath_everything_under_way() {
    let mut stack = ContinuationStack::new();
    stack.push(anchor());
    stack.push(skill_test(0));
    stack.insert_ending_at_bottom();
    assert_eq!(
        stack,
        vec![
            Continuation::ScenarioEnd(ScenarioEndFrame {
                step: ScenarioEndStep::EmitGameEnd,
            }),
            anchor(),
            Continuation::SkillTest(skill_test(0)),
        ]
    );
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "a second ending frame")]
fn a_second_ending_frame_is_refused() {
    let mut stack = ContinuationStack::new();
    stack.insert_ending_at_bottom();
    stack.insert_ending_at_bottom();
}

// --- Typed accessors --------------------------------------------------------

#[test]
fn top_mut_edits_the_top_frame_in_place() {
    let mut stack = ContinuationStack::new();
    stack.push(anchor());
    stack.push(hand_size_discard());
    stack.top_mut::<HandSizeDiscard>().remaining.clear();
    assert_eq!(
        stack.top(),
        Some(&Continuation::HandSizeDiscard(HandSizeDiscard {
            remaining: vec![]
        }))
    );
}

#[test]
#[should_panic(expected = "expected a SkillTest frame on top, found HandSizeDiscard")]
fn top_mut_of_the_wrong_kind_panics() {
    let mut stack = ContinuationStack::new();
    stack.push(hand_size_discard());
    stack.top_mut::<InFlightSkillTest>();
}

#[test]
#[should_panic(expected = "expected a SkillTest frame on top, found an empty stack")]
fn top_mut_of_an_empty_stack_panics() {
    ContinuationStack::new().top_mut::<InFlightSkillTest>();
}

#[test]
fn pop_expect_returns_the_top_payload_and_exposes_the_frame_beneath() {
    let mut stack = ContinuationStack::new();
    stack.push(anchor());
    stack.push(skill_test(0));
    assert_eq!(stack.pop_expect::<InFlightSkillTest>(), skill_test(0));
    assert_eq!(stack.top(), Some(&anchor()));
}

#[test]
#[should_panic(expected = "expected a Effect frame on top, found UpkeepPhase")]
fn pop_expect_of_the_wrong_kind_panics() {
    let mut stack = ContinuationStack::new();
    stack.push(anchor());
    stack.pop_expect::<EffectFrame>();
}

#[test]
fn top_of_reads_the_top_frame_only_when_it_is_the_named_kind() {
    let mut stack = ContinuationStack::new();
    assert_eq!(stack.top_of::<HandSizeDiscard>(), None);
    stack.push(hand_size_discard());
    stack.push(skill_test(0));
    assert_eq!(stack.top_of::<InFlightSkillTest>(), Some(&skill_test(0)));
    assert_eq!(stack.top_of::<HandSizeDiscard>(), None);
}

#[test]
fn top_expect_borrows_the_top_frame_of_the_named_kind() {
    let mut stack = ContinuationStack::new();
    stack.push(hand_size_discard());
    stack.push(skill_test(0));
    assert_eq!(stack.top_expect::<InFlightSkillTest>(), &skill_test(0));
}

#[test]
#[should_panic(expected = "expected a SkillTest frame on top, found HandSizeDiscard")]
fn top_expect_of_the_wrong_kind_panics() {
    let mut stack = ContinuationStack::new();
    stack.push(hand_size_discard());
    stack.top_expect::<InFlightSkillTest>();
}

#[test]
fn topmost_of_finds_a_buried_frame_of_the_named_kind() {
    let mut stack = ContinuationStack::new();
    stack.push(anchor());
    stack.push(skill_test(0));
    stack.push(effect());
    assert_eq!(
        stack.topmost_of::<InFlightSkillTest>(),
        Some(&skill_test(0))
    );
    assert_eq!(stack.topmost_of::<HandSizeDiscard>(), None);
}

#[test]
fn remove_topmost_takes_a_buried_frame_and_keeps_the_rest_in_order() {
    let mut stack = ContinuationStack::new();
    stack.push(anchor());
    stack.push(skill_test(0));
    stack.push(effect());
    assert_eq!(
        stack.remove_topmost::<InFlightSkillTest>(),
        Some(skill_test(0))
    );
    assert_eq!(stack, vec![anchor(), Continuation::Effect(effect())]);
    assert_eq!(stack.remove_topmost::<InFlightSkillTest>(), None);
}

// --- The unchecked constructor ----------------------------------------------

#[test]
fn the_unchecked_constructor_builds_stacks_the_checks_would_refuse() {
    let frames = vec![
        Continuation::Effect(effect()),
        anchor(),
        Continuation::SkillTest(skill_test(0)),
        Continuation::SkillTest(skill_test(1)),
        Continuation::ScenarioEnd(ScenarioEndFrame {
            step: ScenarioEndStep::EmitGameEnd,
        }),
    ];
    let stack = test_support::from_frames_unchecked(frames.clone());
    assert_eq!(stack, frames);
}

// --- The limbo sweep --------------------------------------------------------

const MINE: InvestigatorId = InvestigatorId(1);
const OTHER: InvestigatorId = InvestigatorId(2);

fn limbo_card() -> CardCode {
    CardCode::new("_limbo")
}

/// `MINE`'s non-fast card play, parked over its attacks of opportunity.
fn parked_play(card: Option<CardCode>) -> Continuation {
    Continuation::ActionResolution(ActionResolutionFrame {
        investigator: MINE,
        resume: ActionResume::PlayCard { card },
    })
}

/// `MINE`'s card play, beneath its effect.
fn play_from_hand(card: Option<CardCode>) -> Continuation {
    Continuation::PlayFromHand(PlayFromHandFrame {
        investigator: MINE,
        card,
    })
}

/// `MINE`'s make-room prompt for an asset they are taking control of.
fn slot_discard(card: Option<CardInPlay>) -> Continuation {
    Continuation::SlotDiscard(SlotDiscardFrame {
        investigator: MINE,
        card,
        entry: AssetEntry::ControlTaken,
    })
}

/// An asset the scenario owns, as it owns Lita Chantler 01117.
fn scenario_asset() -> CardInPlay {
    CardInPlay::enter_play(limbo_card(), CardInstanceId(1), Owner::Scenario)
}

/// A resolving encounter card.
fn encounter_card(card: Option<CardCode>, owner: Owner) -> Continuation {
    Continuation::EncounterCard(EncounterCardFrame {
        card,
        owner,
        disposition: EncounterDisposition::Discard,
        revelation_resolved: false,
    })
}

#[test]
fn taking_limbo_cards_empties_a_play_parked_on_an_action_resolution() {
    let mut frame = parked_play(Some(limbo_card()));
    assert_eq!(
        frame.take_limbo_cards(MINE),
        vec![(limbo_card(), Owner::Investigator(MINE))]
    );
    assert_eq!(frame, parked_play(None));
}

#[test]
fn taking_limbo_cards_empties_a_play_from_hand() {
    let mut frame = play_from_hand(Some(limbo_card()));
    assert_eq!(
        frame.take_limbo_cards(MINE),
        vec![(limbo_card(), Owner::Investigator(MINE))]
    );
    assert_eq!(frame, play_from_hand(None));
}

/// The owner is the one the instance records, not the investigator taking
/// control of it.
#[test]
fn taking_limbo_cards_returns_a_slot_discards_asset_with_its_recorded_owner() {
    let mut frame = slot_discard(Some(scenario_asset()));
    assert_eq!(
        frame.take_limbo_cards(MINE),
        vec![(limbo_card(), Owner::Scenario)]
    );
    assert_eq!(frame, slot_discard(None));
}

#[test]
fn taking_limbo_cards_leaves_another_investigators_play_on_its_frame() {
    for before in [
        parked_play(Some(limbo_card())),
        play_from_hand(Some(limbo_card())),
        slot_discard(Some(scenario_asset())),
    ] {
        let mut frame = before.clone();
        assert_eq!(frame.take_limbo_cards(OTHER), vec![], "{before:?}");
        assert_eq!(frame, before);
    }
}

#[test]
fn taking_limbo_cards_takes_a_resolving_weakness_its_bearer_owns() {
    let owner = Owner::Investigator(MINE);
    let mut frame = encounter_card(Some(limbo_card()), owner);
    assert_eq!(frame.take_limbo_cards(MINE), vec![(limbo_card(), owner)]);
    assert_eq!(frame, encounter_card(None, owner));
}

/// The frame's own disposal files it, to the encounter discard.
#[test]
fn taking_limbo_cards_leaves_an_encounter_decks_card_on_its_frame() {
    let before = encounter_card(Some(limbo_card()), Owner::EncounterDeck);
    let mut frame = before.clone();
    assert_eq!(frame.take_limbo_cards(MINE), vec![]);
    assert_eq!(frame, before);
}

/// Elimination takes only the eliminated investigator's own committed cards,
/// whoever's test they sit on, and leaves every other committer's card on the
/// test for its teardown to discard.
#[test]
fn taking_limbo_cards_takes_only_the_named_committers_cards() {
    let (performer, helper) = (MINE, OTHER);
    let mine_a = CommittedCard::new(CardCode::new("_mine_a"), performer);
    let theirs = CommittedCard::new(CardCode::new("_theirs"), helper);
    let mine_b = CommittedCard::new(CardCode::new("_mine_b"), performer);
    let test_holding = |committed| {
        Continuation::SkillTest(InFlightSkillTest {
            committed,
            ..skill_test(0)
        })
    };
    let mut frame = test_holding(vec![mine_a.clone(), theirs.clone(), mine_b.clone()]);

    assert_eq!(
        frame.take_limbo_cards(helper),
        vec![(theirs.code, Owner::Investigator(helper))],
        "a helper's own card is taken off the performer's test",
    );
    assert_eq!(frame, test_holding(vec![mine_a.clone(), mine_b.clone()]));
    assert_eq!(
        frame.take_limbo_cards(performer),
        vec![
            (mine_a.code, Owner::Investigator(performer)),
            (mine_b.code, Owner::Investigator(performer)),
        ],
    );
    assert_eq!(frame, test_holding(vec![]));
}
