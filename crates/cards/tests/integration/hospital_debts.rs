//! Hospital Debts 01011: resources moved onto a card, twice per round, by
//! anyone standing with "Skids".
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01011):
//! > **Revelation** - Put Hospital Debts into play in your threat area.
//! > [fast]: Move 1 resource from your resource pool to Hospital Debts. (Limit
//! > twice per round.)
//! > **Forced** - When the game ends, if Hospital Debts has fewer than 6
//! > resources on it: You earn 2 fewer experience for this scenario.
//!
//! Ruling (<https://arkhamdb.com/card/01011>):
//! > Any investigator at the same location as "Skids" O'Toole with Hospital
//! > Debts in his threat area may trigger the [lighting] to add resources to
//! > Hospital Debts, as per the FAQ [V1.0, section 2.1].
//!
//! The limit is per investigator: `glossary/Limits_and_Maximums.md`, *"Unless
//! stated otherwise, limits are player specific."*, and The Stranger's ruling
//! (<https://arkhamdb.com/card/03047a>): *"Limit once per round is
//! player-specific, so another investigator will trigger the ability even if
//! you have already triggered it this round."*
//!
//! Ruling on the Forced (<https://arkhamdb.com/card/01011>):
//! > If "Skids" is eliminated (by being defeated or taking a **resign** action)
//! > while Hospital Debts is in play, Hospital Debts' **Forced** effect
//! > triggers, as per the FAQ \[V1.0, section 'Rulebook errata', topic
//! > "Elimination"\].

use card_dsl::dsl::EventTiming;
use cards::impls::{attic, dissonant_voices, hospital_debts, parlor};
use cards::{codes, TEST_REGISTRIES};
use game_core::engine::enumerate::{self, TurnAction};
use game_core::engine::OptionTarget;
use game_core::event::Event;
use game_core::state::{
    AbilityAddress, AbilitySource, AdjustmentSource, EarnedExperience, ExperienceLine, GameState,
    GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame, MythosResume, Phase, Status,
};
use game_core::test_support::{self, act, seat, BoardLookup as _, TestSession};
use game_core::{assert_event, assert_event_sequence, assert_no_event};

// Dissonant Voices 01165: *"**Revelation** - Put Dissonant Voices into play in your threat area."*: an
// encounter card drawn with no choice to make.

/// The bearer, standing in for "Skids".
const SKIDS: InvestigatorId = InvestigatorId(1);
/// A second investigator.
const FRIEND: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const THERE: LocationId = LocationId(11);

/// Skids at `HERE` with Hospital Debts in his threat area and 5 resources, and
/// `FRIEND` at `friend_at` with 5 resources; seating Skids then the friend,
/// with `active`'s turn open.
fn board(friend_at: LocationId, active: InvestigatorId) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(test_support::location(HERE))
        .with_location(test_support::location(THERE))
        .with_seat(
            seat(1)
                .at(HERE)
                .actions(3)
                .resources(5)
                .threat_area([hospital_debts::CODE]),
        )
        .with_seat(seat(2).at(friend_at).actions(3).resources(5))
        .open_turn(active)
        .session()
}

/// `investigator` triggering Hospital Debts' `[fast]` ability.
fn trigger(state: &GameState, investigator: InvestigatorId) -> TurnAction {
    TurnAction::ActivateAbility {
        investigator,
        source: AbilitySource::InPlay(state.in_play(SKIDS, hospital_debts::CODE)),
        // Printed index 1: index 0 is the Revelation.
        address: AbilityAddress::Printed(1),
    }
}

/// Take the trigger off `investigator`'s turn menu.
fn pay_in(session: TestSession, investigator: InvestigatorId) -> TestSession {
    // Printed index 1: index 0 is the Revelation.
    session.activate(investigator, hospital_debts::CODE, 1)
}

/// Resources sitting on Hospital Debts.
fn paid(state: &GameState) -> u8 {
    state.investigators[&SKIDS]
        .threat_area
        .iter()
        .find(|c| c.code == hospital_debts::CODE)
        .expect("Hospital Debts is in Skids' threat area")
        .resources
}

/// Whether `investigator`'s turn menu offers the trigger.
fn offered(state: &GameState, investigator: InvestigatorId) -> bool {
    enumerate::legal_actions(state, TEST_REGISTRIES.cards).contains(&trigger(state, investigator))
}

/// Assert `investigator`'s third trigger is refused for the usage limit: not
/// offered, and rejected when submitted anyway.
fn assert_third_refused(session: TestSession, investigator: InvestigatorId) {
    assert!(
        !offered(session.state(), investigator),
        "a third trigger by {investigator:?} must not be offered"
    );
    let action = trigger(session.state(), investigator);
    let reason = session.assert_rejects(|s| s.submit_off_menu(&action));
    assert!(
        reason.contains("usage limit"),
        "refused for the limit, got: {reason}"
    );
}

/// *"Revelation - Put Hospital Debts into play in your threat area."* Drawn at
/// the Mythos encounter draw, it lands in the drawer's threat area with nothing
/// on it, and is not discarded.
#[test]
fn revelation_puts_it_into_the_drawers_threat_area() {
    let drawing = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).at(HERE))
        .with_location(test_support::location(HERE))
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([SKIDS])
        .with_encounter_deck([hospital_debts::CODE])
        .session();
    drawing.assert_at_encounter_draw();

    // Drawing it reveals it. Once in play, its `[fast]` ability is offered at
    // the next player window, which is where the session rests.
    let window = drawing.confirm();
    assert_eq!(
        window.offered_at(&window.state().card(SKIDS, hospital_debts::CODE)),
        1,
        "the zero-action ability is offered in the window as soon as the card is in play"
    );

    let state = window.state();
    assert_eq!(paid(state), 0, "enters with no resources on it");
    assert!(
        !state.encounter_discard.contains(&hospital_debts::CODE),
        "it stays in play rather than being discarded after its revelation"
    );
}

/// *"\[fast\]: Move 1 resource from your resource pool to Hospital Debts."* One
/// resource leaves Skids' pool and sits on the card, for no action — announced
/// as a move, neither a gain nor a payment. The official FAQ sets moving apart
/// from gaining: abilities that *"“move” resources from one card to another or
/// from one card to your resource pool … do not trigger Stylish Coat’s
/// ability"*, which answers only an effect that says "gain".
#[test]
fn triggering_it_moves_one_resource_from_your_pool_onto_it() {
    let session = pay_in(board(HERE, SKIDS), SKIDS);
    session.assert_at_turn_menu(SKIDS);

    let state = session.state();
    assert_eq!(paid(state), 1, "the resource is on Hospital Debts");
    assert_eq!(state.investigators[&SKIDS].resources, 4, "it left the pool");
    assert_eq!(
        state.investigators[&SKIDS].actions_remaining, 3,
        "a [fast] ability costs no action"
    );

    let debts = state.in_play(SKIDS, hospital_debts::CODE);
    assert_event_sequence!(
        session.events(),
        Event::ResourcesMovedToCard {
            investigator: SKIDS,
            instance_id,
            amount: 1,
        } if *instance_id == debts,
    );
    assert_no_event!(session.events(), Event::ResourcesGained { .. });
    assert_no_event!(session.events(), Event::ResourcesPaid { .. });
}

/// *"(Limit twice per round.)"* Two triggers land; the third is refused.
#[test]
fn it_triggers_twice_per_round_and_the_third_is_refused() {
    let session = pay_in(pay_in(board(HERE, SKIDS), SKIDS), SKIDS);
    assert_eq!(paid(session.state()), 2);
    assert_eq!(session.state().investigators[&SKIDS].resources, 3);

    assert_third_refused(session, SKIDS);
}

/// The ruling: *"Any investigator at the same location as "Skids" O'Toole with
/// Hospital Debts in his threat area may trigger the [lighting]"*. "Your
/// resource pool" is the triggering investigator's, so the friend pays it.
#[test]
fn a_colocated_investigator_triggers_it_from_their_own_pool() {
    let session = pay_in(board(HERE, FRIEND), FRIEND);
    session.assert_at_turn_menu(FRIEND);

    let state = session.state();
    assert_eq!(paid(state), 1, "the resource is on Skids' Hospital Debts");
    assert_eq!(
        state.investigators[&FRIEND].resources, 4,
        "the friend paid it"
    );
    assert_eq!(
        state.investigators[&SKIDS].resources, 5,
        "Skids paid nothing"
    );
}

/// An investigator somewhere else cannot reach Skids' threat area.
#[test]
fn an_investigator_at_another_location_cannot_trigger_it() {
    let session = board(THERE, FRIEND);
    assert!(
        !offered(session.state(), FRIEND),
        "Hospital Debts must not be offered to an investigator at another location"
    );
    let action = trigger(session.state(), FRIEND);
    session.assert_rejects(|s| s.submit_off_menu(&action));
}

/// With an empty pool there is no resource to move, so the ability cannot
/// change the game state and is not offered.
#[test]
fn it_is_not_offered_with_an_empty_resource_pool() {
    let session = board(HERE, SKIDS).edit_state(|state| {
        state.investigators.get_mut(&SKIDS).unwrap().resources = 0;
    });
    assert!(
        !offered(session.state(), SKIDS),
        "nothing to move, so nothing to offer"
    );
}

/// The limit is player-specific (The Stranger's ruling, above): after Skids has
/// used both of his this round, the friend still gets two of their own — and
/// then theirs are spent too.
#[test]
fn each_investigator_gets_their_own_two_triggers_per_round() {
    let skids_done = pay_in(pay_in(board(HERE, SKIDS), SKIDS), SKIDS);
    let round = skids_done.state().round;
    // Skids' third is refused for the limit before his turn ends.
    assert!(
        !offered(skids_done.state(), SKIDS),
        "Skids' third trigger must not be offered"
    );

    // The friend's turn opens with a fast window offering it; they pass it, to
    // take it from their turn menu instead.
    let friends_turn = skids_done.take(&TurnAction::EndTurn).skip();
    friends_turn.assert_at_turn_menu(FRIEND);
    assert_eq!(friends_turn.state().round, round, "still the same round");
    assert!(
        offered(friends_turn.state(), FRIEND),
        "Skids' two triggers do not count against the friend's limit"
    );

    let friend_done = pay_in(pay_in(friends_turn, FRIEND), FRIEND);
    assert_eq!(paid(friend_done.state()), 4, "two from each");
    assert_eq!(friend_done.state().investigators[&FRIEND].resources, 3);

    assert_third_refused(friend_done, FRIEND);
}

/// *"(Limit twice per round.)"*, not per phase: Skids uses both in his turn, and
/// the Enemy phase of the same round offers it to the friend alone.
#[test]
fn both_triggers_spent_in_one_phase_leave_none_in_the_next() {
    let skids_done = pay_in(pay_in(board(HERE, SKIDS), SKIDS), SKIDS);
    let round = skids_done.state().round;

    let friends_turn = skids_done.take(&TurnAction::EndTurn).skip();
    friends_turn.assert_at_turn_menu(FRIEND);
    let enemy_phase = friends_turn.take(&TurnAction::EndTurn);

    assert_eq!(enemy_phase.state().phase, Phase::Enemy);
    assert_eq!(enemy_phase.state().round, round, "still the same round");
    assert_eq!(
        enemy_phase.offered_to(),
        [Some(FRIEND)],
        "{:?}",
        enemy_phase.prompt()
    );
}

/// *"(Limit twice per round.)"*: a new round brings two more. The friend is
/// elsewhere, so no window opens before the next round's encounter draws.
#[test]
fn the_next_round_offers_it_again() {
    let spent = pay_in(pay_in(board(THERE, SKIDS), SKIDS), SKIDS).edit_state(|state| {
        state.encounter_deck = [dissonant_voices::CODE, dissonant_voices::CODE].into();
    });
    let round = spent.state().round;

    let session = spent.take(&TurnAction::EndTurn).take(&TurnAction::EndTurn);
    session.assert_at_encounter_draw();
    let window = session.confirm().confirm();
    assert_eq!(window.state().round, round + 1);
    assert_eq!(
        window.offered_at(&window.state().card(SKIDS, hospital_debts::CODE)),
        1,
        "{:?}",
        window.prompt()
    );
}

// ---- Forced: 2 fewer experience below 6 resources ---------------------

/// `active`'s turn at the Parlor, whose `[action]` is Resign. Skids stands there
/// with `paid` resources on Hospital Debts. Unless he is alone, `FRIEND` is
/// beside him with the clue that advances the only act, which ends the
/// scenario. The victory display holds Ghoul Priest 01116 (Victory 2) and Attic
/// 01113 (Victory 1). The two are different investigators, because the campaign
/// record keeps experience by investigator.
fn ending_board(paid: u8, active: InvestigatorId, alone: bool) -> GameState {
    let board = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(test_support::location(HERE).as_card(parlor::CODE))
        .with_seat(
            seat(1)
                .as_card(test_support::test_inv(1))
                .at(HERE)
                .threat_area([hospital_debts::CODE]),
        );
    let board = if alone {
        board
    } else {
        board.with_seat(
            seat(2)
                .as_card(test_support::test_inv(2))
                .at(HERE)
                .clues(1)
                .resources(5),
        )
    };
    let mut state = board
        .open_turn(active)
        .with_act_deck([act(test_support::terminal_code(1), 1)])
        .build();
    state.victory_display = vec![codes::GHOUL_PRIEST, attic::CODE];
    state.investigators.get_mut(&SKIDS).unwrap().threat_area[0].resources = paid;
    state
}

/// [`ending_board`] on `FRIEND`'s turn, ended by them in interactive mode: the
/// session rests where play stops once the act's own reverse is acknowledged.
fn end_interactively(paid: u8) -> TestSession {
    let mut state = ending_board(paid, FRIEND, false);
    state.interactive_acknowledge = true;
    end_scenario(TestSession::new(state, TEST_REGISTRIES)).pick(OptionTarget::Act)
}

/// Take `FRIEND`'s turn-menu advance of the only act, which ends the scenario.
fn end_scenario(session: TestSession) -> TestSession {
    session.take(&TurnAction::AdvanceAct {
        investigator: FRIEND,
    })
}

/// The line Hospital Debts costs.
fn penalty() -> ExperienceLine {
    ExperienceLine::Adjustment {
        source: AdjustmentSource::Card(hospital_debts::CODE),
        amount: -2,
    }
}

/// The victory display's two cards, as every investigator earns them.
fn victory_lines() -> Vec<ExperienceLine> {
    vec![
        ExperienceLine::VictoryCard {
            code: codes::GHOUL_PRIEST,
            victory: 2,
        },
        ExperienceLine::VictoryCard {
            code: attic::CODE,
            victory: 1,
        },
    ]
}

/// Assert the scenario result holds exactly `lines` for `investigator`, and that
/// it and their campaign record both total `total`.
#[track_caller]
fn assert_earned(
    state: &GameState,
    investigator: InvestigatorId,
    lines: Vec<ExperienceLine>,
    total: u32,
) {
    assert_eq!(
        state.scenario_result().experience().get(&investigator),
        Some(&EarnedExperience { lines, total }),
        "{investigator:?}'s line in the scenario result"
    );
    let code = &state.investigators[&investigator].investigator_card.code;
    assert_eq!(
        state.campaign_record().investigators()[code].experience_earned,
        total,
        "{investigator:?}'s experience in the campaign record"
    );
}

/// [`victory_lines`], then [`penalty`]: what an unpaid Hospital Debts leaves.
fn penalised_lines() -> Vec<ExperienceLine> {
    [victory_lines(), vec![penalty()]].concat()
}

/// *"**Forced** - When the game ends, if Hospital Debts has fewer than 6
/// resources on it: You earn 2 fewer experience for this scenario."* With 5 it
/// is shown to the player, and then costs Skids 2 and the friend nothing.
#[test]
fn ending_with_five_resources_on_it_costs_its_bearer_two_experience() {
    let paused = end_interactively(5);

    let debts = paused.state().card(SKIDS, hospital_debts::CODE);
    assert_eq!(paused.offered_at(&debts), 1, "{:?}", paused.prompt());
    // *"**When** the game ends"*: no board shows the cell.
    assert_eq!(paused.timing_cell(), Some(EventTiming::When));

    let result = paused.pick(debts).finish();
    assert_event!(result.events, Event::ScenarioResolved { .. });
    assert_earned(&result.state, SKIDS, penalised_lines(), 1);
    assert_earned(&result.state, FRIEND, victory_lines(), 3);
}

/// With 6 it isn't *"fewer than 6"*, so nothing is asked and nothing is lost.
#[test]
fn ending_with_six_resources_on_it_costs_nothing_and_asks_nothing() {
    // `finish` panics at an unanswered prompt, so an acknowledge would stop it.
    let result = end_interactively(6).finish();

    assert_event!(result.events, Event::ScenarioResolved { .. });
    assert_earned(&result.state, SKIDS, victory_lines(), 3);
}

/// Skids takes the Parlor 01115's Resign.
fn resign(session: TestSession) -> TestSession {
    session.take(&TurnAction::ActivateAbility {
        investigator: SKIDS,
        source: AbilitySource::Location(HERE),
        address: AbilityAddress::Printed(0),
    })
}

/// Skids is defeated by damage: the test investigator has 8 health.
fn be_defeated(session: TestSession) -> TestSession {
    session.take_damage(SKIDS, 8)
}

/// The ruling: the Forced triggers when Skids is eliminated, by being defeated
/// or by resigning. The scenario goes on, the line waits, and the count at its
/// end takes the penalty once.
#[test]
fn leaving_early_with_it_unpaid_costs_its_bearer_two_experience() {
    type Leave = fn(TestSession) -> TestSession;
    for (leave, status) in [
        (resign as Leave, Status::Resigned),
        (be_defeated as Leave, Status::Defeated),
    ] {
        let left = leave(TestSession::new(
            ending_board(5, SKIDS, false),
            TEST_REGISTRIES,
        ));
        assert_eq!(left.state().investigators[&SKIDS].status, status);
        // Not counted yet, and only Skids has a line.
        assert_earned(left.state(), SKIDS, vec![penalty()], 0);
        assert_eq!(
            left.state().scenario_result().experience().len(),
            1,
            "{status:?}"
        );

        // The friend advances the act in the Fast window that opens next.
        let result = left.pick(OptionTarget::Act).finish();
        assert_earned(&result.state, SKIDS, penalised_lines(), 1);
        assert_earned(&result.state, FRIEND, victory_lines(), 3);
    }
}

/// An elimination that also ends the scenario triggers it once: elimination's
/// step 0 takes the weakness out of the game before the scenario's end looks.
#[test]
fn an_elimination_that_ends_the_scenario_costs_two_experience_once() {
    let result = resign(TestSession::new(
        ending_board(5, SKIDS, true),
        TEST_REGISTRIES,
    ))
    .finish();

    assert_event!(result.events, Event::ScenarioResolved { .. });
    assert_earned(&result.state, SKIDS, penalised_lines(), 1);
}

/// *"**You** earn 2 fewer"*: `glossary/You_Your.md` makes "you" the
/// investigator whose threat area holds the card, so a friend who moved a
/// resource onto it loses nothing.
#[test]
fn the_penalty_stays_the_bearers_after_a_friend_pays_towards_it() {
    let paid_in = pay_in(
        TestSession::new(ending_board(4, FRIEND, false), TEST_REGISTRIES),
        FRIEND,
    );
    assert_eq!(paid(paid_in.state()), 5);

    let result = end_scenario(paid_in).finish();
    assert_earned(&result.state, SKIDS, penalised_lines(), 1);
    assert_earned(&result.state, FRIEND, victory_lines(), 3);
}
