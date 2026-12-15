use super::*;
use crate::engine::PromptNature;
use crate::test_support::{TestSession, TEST_REGISTRIES};

const INV: InvestigatorId = InvestigatorId(1);

/// Investigators 1..=`seats`, nowhere in particular, resting at investigator
/// 1's turn menu.
fn turn_with_seats(seats: u32) -> TestSession {
    (1..=seats)
        .fold(
            GameStateBuilder::new().with_registries(TEST_REGISTRIES),
            |builder, n| builder.with_seat(seat(n)),
        )
        .open_turn(INV)
        .session()
}

/// Investigator 1 on [`HERE`], which holds `clues`, resting at their turn menu.
fn turn_at_location_with_clues(clues: u8) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).clues(clues))
        .with_seat(seat(1).at(HERE))
        .open_turn(INV)
        .session()
}

fn resources(session: &TestSession, id: InvestigatorId) -> u8 {
    session.state().investigators[&id].resources
}

/// "Gain 1 resource" or "Gain 3 resources", for investigator "you".
fn gain_one_or_three() -> Effect {
    dsl::choose_one([
        (
            "Gain 1 resource",
            dsl::gain_resources(InvestigatorTarget::You, 1),
        ),
        (
            "Gain 3 resources",
            dsl::gain_resources(InvestigatorTarget::You, 3),
        ),
    ])
}

#[test]
fn choose_one_single_branch_auto_resolves() {
    // 1 legal option ⇒ auto-bind, no input round-trip.
    let session = turn_with_seats(1);
    let before = resources(&session, INV);
    let session = session.resolve(
        INV,
        &dsl::choose_one([(
            "Gain 2 resources",
            dsl::gain_resources(InvestigatorTarget::You, 2),
        )]),
    );
    assert_eq!(resources(&session, INV), before + 2);
    session.assert_at_turn_menu(INV);
}

/// Regression for #664: a dead branch (discover at a 0-clue location) is not
/// offered, leaving one live branch, which auto-resolves rather than prompting.
#[test]
fn choose_one_offers_only_its_live_branches() {
    let session = turn_at_location_with_clues(0);
    let before = resources(&session, INV);
    let session = session.resolve(
        INV,
        &dsl::choose_one([
            (
                "Discover 1 clue",
                dsl::discover_clue(LocationTarget::YourLocation, 1),
            ),
            (
                "Gain 2 resources",
                dsl::gain_resources(InvestigatorTarget::You, 2),
            ),
        ]),
    );
    assert_eq!(
        resources(&session, INV),
        before + 2,
        "the sole live branch resolved",
    );
    session.assert_at_turn_menu(INV);
}

#[test]
fn choose_one_with_every_branch_dead_skips() {
    // Filtered-to-empty is a skip, not a reject — rejecting
    // would unwind whatever already resolved above it (a skill test's draw).
    let session = turn_at_location_with_clues(0).resolve(
        INV,
        &dsl::choose_one([
            (
                "Discover 1 clue",
                dsl::discover_clue(LocationTarget::YourLocation, 1),
            ),
            (
                "Discover 1 clue again",
                dsl::discover_clue(LocationTarget::YourLocation, 1),
            ),
        ]),
    );
    session.assert_at_turn_menu(INV);
    assert!(
        session.finish().events.is_empty(),
        "a skipped choice changes nothing"
    );
}

#[test]
fn choose_one_with_no_branches_still_rejects() {
    // A branchless ChooseOne is a malformed effect, not a board state — the
    // dead-branch skip is for a list the *filter* emptied.
    turn_at_location_with_clues(0).assert_rejects(|s| s.resolve(INV, &Effect::ChooseOne(vec![])));
}

#[test]
fn choose_one_two_branches_asks_before_writing() {
    let session = turn_with_seats(1);
    let before = resources(&session, INV);
    let session = session.resolve(INV, &gain_one_or_three());
    // Asked before any mutation; the branches are the prompt's options.
    assert_eq!(resources(&session, INV), before);
    assert_eq!(session.prompt().nature, PromptNature::Decision);
    assert_eq!(
        session.offered_labels(),
        ["Gain 1 resource", "Gain 3 resources"]
    );
}

#[test]
fn choose_one_resolves_the_pick() {
    // Picking branch 1 runs the +3 branch.
    let session = turn_with_seats(1);
    let before = resources(&session, INV);
    let session = session.resolve(INV, &gain_one_or_three()).pick_nth(1);
    assert_eq!(resources(&session, INV), before + 3);
    session.assert_at_turn_menu(INV);
}

#[test]
fn choice_after_earlier_seq_step_no_longer_rejects() {
    // Seq[ GainResources(+1), ChooseOne[ +1, +3 ] ] — a choice *after* a
    // mutating Seq step. The frame model suspends on the choice (the +1
    // already applied) and resumes without double-applying the first step.
    let session = turn_with_seats(1);
    let before = resources(&session, INV);
    let effect = Effect::Seq(vec![
        dsl::gain_resources(InvestigatorTarget::You, 1),
        gain_one_or_three(),
    ]);
    let session = session.resolve(INV, &effect);
    assert_eq!(
        session.offered_labels(),
        ["Gain 1 resource", "Gain 3 resources"],
        "a choice after an earlier Seq step asks, not rejects",
    );
    assert_eq!(
        resources(&session, INV),
        before + 1,
        "the earlier Seq step applied exactly once before the ask",
    );
    let session = session.pick_nth(1);
    assert_eq!(
        resources(&session, INV),
        before + 1 + 3,
        "the pick runs the chosen branch with no double-apply of the first step",
    );
    session.assert_at_turn_menu(INV);
}

#[test]
fn choose_one_then_chosen_target_asks_twice_and_resolves_both_picks() {
    // Two asks in one effect (the First Aid shape): a ChooseOne branch pick,
    // then the chosen branch's `*::Chosen` target pick. The parent ChooseOne
    // pop leaves the branch's grounding to ask independently.
    let session = turn_with_seats(2);
    let before1 = resources(&session, InvestigatorId(1));
    let before2 = resources(&session, InvestigatorId(2));
    let first = session.state().investigators[&InvestigatorId(1)].card_anchor();
    let second = session.state().investigators[&InvestigatorId(2)].card_anchor();
    let effect = dsl::choose_one([
        (
            "Gain 1 resource",
            dsl::gain_resources(InvestigatorTarget::chosen_anywhere(), 1),
        ),
        (
            "Gain 9 resources",
            dsl::gain_resources(InvestigatorTarget::chosen_anywhere(), 9),
        ),
    ]);

    // Asks the branch choice; the +9 branch then asks its target.
    let session = session.resolve(INV, &effect).pick_nth(1);
    assert_eq!(
        session.offered_targets(),
        [Some(first), Some(second.clone())],
        "the second ask offers the investigators",
    );

    let session = session.pick(second);
    assert_eq!(resources(&session, InvestigatorId(2)), before2 + 9);
    assert_eq!(resources(&session, InvestigatorId(1)), before1);
    session.assert_at_turn_menu(INV);
}

/// A state saved while an effect waits on a `ChooseOne` pick loads back
/// unchanged, and the loaded copy resumes the pick to the end of the effect:
/// everything on the stack mid-effect, its effect-base marker included, is
/// plain serialized data.
#[test]
fn a_state_suspended_on_a_choose_one_round_trips_through_json_and_resumes() {
    let session = turn_with_seats(1);
    let before = resources(&session, INV);
    let session = session.resolve(INV, &gain_one_or_three());

    let json = serde_json::to_string(session.state()).expect("serialize");
    let loaded: GameState = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(
        &loaded,
        session.state(),
        "the suspended state loads back unchanged"
    );

    let loaded = TestSession::new(loaded, TEST_REGISTRIES);
    assert_eq!(
        loaded.offered_labels(),
        ["Gain 1 resource", "Gain 3 resources"],
        "the loaded copy asks the same choice",
    );
    let loaded = loaded.pick_nth(1);
    assert_eq!(resources(&loaded, INV), before + 3);
    loaded.assert_at_turn_menu(INV);
}
