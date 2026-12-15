//! "Skids" O'Toole 01003, seated from his printed card: his `[fast]` additional
//! action, its once-per-turn limit, and his `[elder_sign]`.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01003):
//! > [fast] During your turn, spend 2 resources: You may take an additional
//! > action this turn. (Limit once per turn.)
//! > [elder_sign] effect: +2. If you succeed, gain 2 resources.
//!
//! His one ruling (<https://arkhamdb.com/card/01003>) is about Parallel Skids'
//! deckbuilding, and bears on neither ability.
//!
//! The action pool's rules (`glossary/Action.md`, FAQ 1.10): *"the first action
//! he or she takes that is able to qualify as that additional action
//! automatically uses that additional action"*, and *"If an effect causes an
//! investigator to lose one or more actions, that investigator has that many
//! fewer standard actions to take that turn"*.

use cards::impls::{
    ancient_evils, beat_cop, emergency_cache, frozen_in_fear, holy_rosary, overpower, paranoia,
    rise_of_the_ghouls, skids_otoole, unexpected_courage,
};
use cards::{codes, TEST_REGISTRIES};
use game_core::engine::enumerate::{self, TurnAction};
use game_core::engine::{self, ActionsAvailable, EngineOutcome, OptionTarget};
use game_core::event::Event;
use game_core::state::{
    AbilityAddress, AbilitySource, ChaosBag, ChaosToken, CommittedIndex, EnemyId, GameState,
    GameStateBuilder, InvestigatorId, LocationId, Phase,
};
use game_core::test_support::{
    self, enemy, location, seat, AnyKind, BoardLookup as _, Printed, Seat, TestSession,
};

use game_core::{assert_event, assert_event_sequence, assert_no_event};

// `frozen_in_fear::CODE`: *"The first time you perform one of the following actions (move, fight, or
// evade) each round, it costs 1 additional action."*
// `ancient_evils::CODE`: *"Place 1 doom on the current agenda."* The next round's encounter draw.
// `emergency_cache::CODE`: Filler for Upkeep's draw.
// Beat Cop (01018): its `[fast]` ability keeps the Enemy phase's player
// window standing.
// Ghoul Minion (01160), for Beat Cop to have a target.

const INV: InvestigatorId = InvestigatorId(1);
const OTHER: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const THERE: LocationId = LocationId(11);

/// Skids seated from his printed card at `HERE`, with the stock 5 resources.
fn skids() -> Seat<Printed> {
    seat(1).as_card(skids_otoole::CODE).at(HERE)
}

/// `skids`'s open turn at `HERE`, which connects to `THERE`.
fn staged(skids: impl Into<Seat<AnyKind>>) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(skids)
        .with_location(location(HERE).connections([THERE]))
        .with_location(location(THERE).connections([HERE]))
        .open_turn(INV)
}

/// His `[fast]` ability, on his investigator card.
fn buy(state: &GameState) -> TurnAction {
    TurnAction::ActivateAbility {
        investigator: INV,
        source: AbilitySource::InPlay(state.investigators[&INV].investigator_card.instance_id),
        address: AbilityAddress::Printed(0),
    }
}

const RESOURCE: TurnAction = TurnAction::Resource { investigator: INV };

/// The split of actions left this turn, by kind.
fn available(state: &GameState) -> ActionsAvailable {
    engine::actions_available(state, TEST_REGISTRIES.cards, INV)
}

/// The actions he can still take this turn: standard plus additional.
fn actions(state: &GameState) -> u8 {
    available(state).total()
}

fn standard_actions(state: &GameState) -> u8 {
    state.investigators[&INV].actions_remaining
}

fn resources(state: &GameState) -> u8 {
    state.investigators[&INV].resources
}

fn menu(session: &TestSession) -> Vec<TurnAction> {
    enumerate::legal_actions(session.state(), TEST_REGISTRIES.cards)
}

/// Run `NativeCx::lose_actions` for him, as Blinding Light 01066's *"lose 1
/// action this turn"* does.
fn lose(session: TestSession, count: u8) -> TestSession {
    session.edit_state(|state| {
        let (outcome, _) = test_support::run_native(
            state,
            TEST_REGISTRIES.cards,
            |cx, _| {
                cx.lose_actions(INV, count);
                EngineOutcome::Done
            },
            &engine::EvalContext::for_controller(INV),
        );
        assert!(matches!(outcome, EngineOutcome::Done));
    })
}

/// *"spend 2 resources: You may take an additional action this turn."* A
/// `[fast]` ability costs no action, so he has four.
#[test]
fn spending_two_resources_gives_him_a_fourth_action_for_no_action() {
    let session = staged(skids()).session();
    assert_eq!(actions(session.state()), 3);

    let buy = buy(session.state());
    let session = session.take(&buy);
    session.assert_at_turn_menu(INV);
    assert_eq!(resources(session.state()), 3, "2 resources spent");
    assert_eq!(
        actions(session.state()),
        4,
        "three standard and one additional"
    );
    assert_no_event!(session.events(), Event::ActionsRemainingChanged { .. });
}

/// With his standard actions spent the menu still offers actions, and the
/// fourth is his last.
#[test]
fn the_menu_offers_the_additional_action_once_the_standard_ones_are_spent() {
    let session = staged(skids()).session();
    let buy = buy(session.state());
    let session = session
        .take(&buy)
        .take(&RESOURCE)
        .take(&RESOURCE)
        .take(&RESOURCE);
    assert_eq!(actions(session.state()), 1);
    assert!(
        menu(&session).contains(&RESOURCE),
        "a fourth action is offered"
    );

    let session = session.take(&RESOURCE);
    assert_eq!(actions(session.state()), 0);
    assert_eq!(resources(session.state()), 3 + 4, "four Resource actions");
    assert!(!menu(&session).contains(&RESOURCE), "no fifth action");
}

/// FAQ 1.10: the first action that qualifies uses the additional action, so
/// the standard ones are untouched by it.
#[test]
fn his_next_action_uses_the_additional_action_first() {
    let session = staged(skids()).session();
    let buy = buy(session.state());
    let session = session.take(&buy);
    assert_eq!(
        available(session.state()),
        ActionsAvailable {
            standard: 3,
            unrestricted: 1,
            restricted: vec![],
        }
    );

    let session = session.take(&RESOURCE);
    assert_eq!(
        available(session.state()),
        ActionsAvailable {
            standard: 3,
            unrestricted: 0,
            restricted: vec![],
        },
        "the additional one was used"
    );
    assert_no_event!(session.events(), Event::ActionsRemainingChanged { .. });
}

/// *"(Limit once per turn.)"*
#[test]
fn the_ability_is_not_offered_a_second_time_that_turn() {
    let session = staged(skids()).session();
    let buy = buy(session.state());
    let session = session.take(&buy);
    assert!(resources(session.state()) >= 2, "he could still pay");
    assert!(!menu(&session).contains(&buy), "not offered again");

    let _ = session.assert_rejects(|s| s.submit_off_menu(&buy));
}

/// *"During your turn"*: during another investigator's turn he may not buy it.
#[test]
fn the_ability_is_refused_outside_his_turn() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(skids())
        .with_seat(seat(2).at(HERE))
        .with_location(location(HERE))
        .open_turn(OTHER)
        .session();
    let buy = buy(session.state());
    assert!(!menu(&session).contains(&buy));

    let _ = session.assert_rejects(|s| s.submit_off_menu(&buy));
}

/// *"During your turn"*: the Enemy phase is no one's turn. Beat Cop 01018's
/// `[fast]` ability keeps the phase's player window standing, so the window
/// would offer his if it could.
#[test]
fn the_ability_is_not_offered_in_the_enemy_phase() {
    let paused = staged(
        skids()
            .in_play([beat_cop::CODE])
            .deck([emergency_cache::CODE]),
    )
    .with_enemy(enemy(7).as_card(codes::GHOUL_MINION).engaged_with(INV))
    .session()
    .take(&TurnAction::EndTurn);
    assert_eq!(paused.state().phase, Phase::Enemy);
    let card = paused.state().investigators[&INV].card_anchor();
    assert_eq!(
        paused.offered_at(&card),
        0,
        "the Enemy phase window does not offer it: {:?}",
        paused.prompt(),
    );
}

/// Once his turn is ending the ability is not offered: the action it buys would
/// be forfeited at once (FAQ 1.31, `glossary/Action.md`: *"Any unused actions
/// are forfeited at the end of an investigator's turn"*). Frozen in Fear
/// 01164's *"**Forced** - At the end of your turn: Test \[willpower\] (3)."*
/// opens a skill test there, whose player windows his `[fast]` would otherwise
/// keep standing.
#[test]
fn the_ability_is_not_offered_once_his_turn_is_ending() {
    let session = staged(skids().threat_area([frozen_in_fear::CODE]))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .session()
        .take(&TurnAction::EndTurn);
    assert!(
        session.state().current_skill_test().is_some(),
        "the end-of-turn test is in flight: {:?}",
        session.prompt(),
    );
    let card = session.state().investigators[&INV].card_anchor();
    assert_eq!(
        session.offered_at(&card),
        0,
        "not offered in the end-of-turn window: {:?}",
        session.prompt(),
    );
}

/// FAQ 1.10: *"the investigator’s three standard actions are the ones that are
/// "lost" first"*. One action lost after the grant leaves him three, one of
/// them the additional one; losing more takes that one last.
#[test]
fn losing_actions_takes_the_standard_ones_first() {
    let session = staged(skids()).session();
    let buy = buy(session.state());
    let session = lose(session.take(&buy), 1);
    assert_eq!(actions(session.state()), 3);
    assert_eq!(
        standard_actions(session.state()),
        2,
        "a standard action lost"
    );

    let session = lose(session, 2);
    assert_eq!(actions(session.state()), 1, "the additional action is left");
    assert_eq!(standard_actions(session.state()), 0);

    let session = lose(session, 1);
    assert_eq!(actions(session.state()), 0);
}

/// An action costing two (a Move under Frozen in Fear) can be paid with his
/// last standard action and the additional one.
#[test]
fn an_action_costing_two_spends_the_additional_action_and_a_standard_one() {
    // His `[fast]` ability keeps the turn's player window open after each
    // action (step 2.2.1): pass it.
    let session = staged(skids().threat_area([frozen_in_fear::CODE]))
        .session()
        .take(&RESOURCE)
        .skip()
        .take(&RESOURCE)
        .skip();
    assert_eq!(actions(session.state()), 1);
    let move_there = TurnAction::Move {
        investigator: INV,
        destination: THERE,
    };
    assert!(
        !menu(&session).contains(&move_there),
        "one action can't pay two"
    );

    let buy = buy(session.state());
    let session = session.take(&buy);
    assert!(menu(&session).contains(&move_there), "two actions can");
    let session = session.take(&move_there);
    assert_eq!(
        session.state().investigators[&INV].current_location,
        Some(THERE)
    );
    assert_eq!(actions(session.state()), 0);
}

/// FAQ 1.31 (`glossary/Action.md`): *"Any unused actions are forfeited at the
/// end of an investigator's turn"*. An unused grant does not carry into his
/// next turn, and his next turn is a new period for the once-per-turn limit.
#[test]
fn an_unused_additional_action_is_gone_at_the_end_of_his_turn() {
    let session = staged(skids().deck([emergency_cache::CODE]))
        .with_agenda_deck([rise_of_the_ghouls::CODE])
        .with_encounter_deck([ancient_evils::CODE])
        .session();
    let round = session.state().round;
    let buy = buy(session.state());
    let session = session.take(&buy);
    assert_eq!(actions(session.state()), 4);

    let session = session.take(&TurnAction::EndTurn);
    session.assert_at_encounter_draw();
    // The next round: his turn begins (Appendix II step 2.2) with a player
    // window.
    let session = session.confirm();
    assert_eq!(session.state().phase, Phase::Investigation);
    assert_eq!(session.state().round, round + 1);
    assert_eq!(session.state().active_investigator, Some(INV));
    assert_eq!(
        actions(session.state()),
        3,
        "the unused grant was forfeited"
    );

    // The window is already his turn, so the ability is offered there, a new
    // period for the limit, and what it buys counts.
    let card = session.state().investigators[&INV].card_anchor();
    assert_eq!(
        session.offered_at(&card),
        1,
        "offered again on his next turn"
    );
    let session = session.pick(card);
    session.assert_at_turn_menu(INV);
    assert_eq!(actions(session.state()), 4);
}

/// Skids investigating with only the elder sign in the bag: intellect 3, +2.
fn investigate_on_the_elder_sign(shroud: u8) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(skids())
        .with_location(location(HERE).shroud(shroud).clues(1))
        .with_chaos_bag(ChaosBag::new([ChaosToken::ElderSign]))
        .open_turn(INV)
        .session()
        .take(&TurnAction::Investigate { investigator: INV })
        // His `[fast]` ability keeps the test's player windows open, and the
        // turn's player window after the action (step 2.2.1): pass them.
        .skip()
        .commit(&[])
        .skip()
        .skip()
}

/// *"+2. If you succeed, gain 2 resources."* Intellect 3 + 2 against shroud 5
/// succeeds by 0 (without the +2 it would fail), and the resources come after
/// the investigation's own clue.
#[test]
fn the_elder_sign_adds_two_and_on_success_gains_two_resources_after_the_clue() {
    let session = investigate_on_the_elder_sign(5);
    session.assert_at_turn_menu(INV);
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 0, .. }
    );
    assert_event_sequence!(
        session.events(),
        Event::CluePlaced { investigator, count: 1 } if *investigator == INV,
        Event::ResourcesGained { investigator, amount: 2 } if *investigator == INV,
    );
    assert_eq!(resources(session.state()), 5 + 2);
}

/// *"If you succeed"*: a failed test gains nothing.
#[test]
fn the_elder_sign_gains_nothing_when_the_test_fails() {
    let session = investigate_on_the_elder_sign(6);
    session.assert_at_turn_menu(INV);
    assert_event!(session.events(), Event::SkillTestFailed { by: 1, .. });
    assert_no_event!(session.events(), Event::ResourcesGained { .. });
    assert_eq!(resources(session.state()), 5);
}

/// Skids ending his turn with Frozen in Fear 01164 in his threat area, on the
/// elder sign: *"**Forced** - At the end of your turn: Test \[willpower\] (3).
/// If you succeed, discard Frozen in Fear."* Willpower 2 + 2 succeeds, so two
/// ST.7 results are pending, Frozen in Fear's discard and the elder sign's 2
/// resources, and RR ST.7 gives him the order: *"If there are multiple results
/// to be applied during this step, the investigator performing the test
/// applies those results in the order of his or her choice."* Returns the
/// session at that prompt.
fn ending_his_turn_frozen_in_fear_on_the_elder_sign() -> TestSession {
    staged(skids().threat_area([frozen_in_fear::CODE]))
        .with_chaos_bag(ChaosBag::new([ChaosToken::ElderSign]))
        .session()
        .take(&TurnAction::EndTurn)
        .commit(&[])
}

/// The card result's option anchors to Frozen in Fear in his threat area, and
/// the elder sign's to his investigator card, which prints it.
#[test]
fn the_elder_signs_result_is_offered_on_his_card_beside_frozen_in_fears() {
    let session = ending_his_turn_frozen_in_fear_on_the_elder_sign();
    let state = session.state();
    let frozen = state.card(INV, frozen_in_fear::CODE);
    let card = state.investigators[&INV].card_anchor();
    assert_eq!(
        session.offered_targets(),
        [Some(frozen), Some(card)],
        "{:?}",
        session.prompt()
    );
}

/// Either order resolves both: Frozen in Fear is discarded and he gains 2.
#[test]
fn both_orders_discard_frozen_in_fear_and_gain_two() {
    for elder_sign_first in [false, true] {
        let session = ending_his_turn_frozen_in_fear_on_the_elder_sign();
        let first = if elder_sign_first {
            session.state().investigators[&INV].card_anchor()
        } else {
            session.state().card(INV, frozen_in_fear::CODE)
        };
        let session = session.pick(first);
        assert!(
            !session.state().investigators[&INV]
                .threat_area
                .iter()
                .any(|c| c.code.as_str() == frozen_in_fear::CODE),
            "Frozen in Fear is discarded (elder sign first: {elder_sign_first})",
        );
        assert_event!(
            session.events(),
            Event::ResourcesGained { investigator, amount: 2 } if *investigator == INV
        );
    }
}

// Overpower 01091: *"Max 1 committed per skill test. If this test is
// successful, draw 1 card."*
// Paranoia 01097: *"**Revelation** - Discard all your resources."*
// Holy Rosary 01059, deck filler under Paranoia.
// Unexpected Courage 01093: *"Max 1 committed per skill test."* Two wild
// icons and no result of its own.

const ENEMY: EnemyId = EnemyId(5);

/// Skids, with his stock 5 resources, fighting an enemy engaged with him with
/// `committed` committed from his hand, on the elder sign, and Paranoia on top
/// of his deck. With Overpower among them, combat 3 + Overpower's 2 icons + 2
/// succeeds against fight 3, so two ST.7 results are pending once the attack's
/// damage lands: the elder sign's *"If you succeed, gain 2 resources."* and
/// Overpower's draw. RR ST.7: *"If there are multiple results to be applied
/// during this step, the investigator performing the test applies those
/// results in the order of his or her choice."* Returns the session at that
/// prompt.
fn fighting_on_the_elder_sign(committed: &[&str]) -> TestSession {
    staged(skids().hand(committed.iter().copied()).deck([
        paranoia::CODE,
        holy_rosary::CODE,
        holy_rosary::CODE,
    ]))
    .with_enemy(enemy(ENEMY).fight(3).health(3).at(HERE).engaged_with(INV))
    .with_chaos_bag(ChaosBag::new([ChaosToken::ElderSign]))
    .session()
    .take(&TurnAction::Fight {
        investigator: INV,
        enemy: ENEMY,
    })
    // His `[fast]` ability keeps the test's player windows open: pass them.
    .skip()
    .commit(committed)
    .skip()
}

/// The attack's damage lands before he is asked, and the prompt offers the
/// elder sign's result on his investigator card and Overpower's on the
/// committed card.
#[test]
fn overpower_and_the_elder_sign_are_offered_after_the_attacks_damage() {
    let session = fighting_on_the_elder_sign(&[overpower::CODE]);
    assert_eq!(session.state().enemies[&ENEMY].damage, 1);
    assert_eq!(resources(session.state()), 5, "nothing is applied yet");
    assert_eq!(
        session.offered_targets(),
        [
            Some(session.state().investigators[&INV].card_anchor()),
            Some(OptionTarget::CommittedCard {
                index: CommittedIndex(0)
            }),
        ],
        "{:?}",
        session.prompt()
    );
}

/// Drawing first, Paranoia discards the 5 he has, and the elder sign's 2 then
/// apply with no further prompt: he ends at 2.
#[test]
fn drawing_paranoia_before_the_elder_sign_keeps_its_two_resources() {
    let session =
        fighting_on_the_elder_sign(&[overpower::CODE]).pick(OptionTarget::CommittedCard {
            index: CommittedIndex(0),
        });
    // His 2 resources pay for his `[fast]` ability, so the turn's player window
    // after the Fight (step 2.2.1) offers it: pass.
    let session = session.skip();
    session.assert_at_turn_menu(INV);
    assert_event_sequence!(
        session.events(),
        Event::ResourcesDiscarded { investigator, amount: 5 } if *investigator == INV,
        Event::ResourcesGained { investigator, amount: 2 } if *investigator == INV,
    );
    assert_eq!(resources(session.state()), 2);
}

/// Gaining first, he has 7 when Overpower's draw applies with no further
/// prompt, and Paranoia discards them all: he ends at 0.
#[test]
fn gaining_the_elder_signs_resources_before_drawing_paranoia_loses_them() {
    let session = fighting_on_the_elder_sign(&[overpower::CODE]);
    let card = session.state().investigators[&INV].card_anchor();
    let session = session.pick(card);
    session.assert_at_turn_menu(INV);
    assert_event_sequence!(
        session.events(),
        Event::ResourcesGained { investigator, amount: 2 } if *investigator == INV,
        Event::ResourcesDiscarded { investigator, amount: 7 } if *investigator == INV,
    );
    assert_eq!(resources(session.state()), 0);
}

/// With Unexpected Courage committed ahead of Overpower, Overpower's draw is
/// the first result addition but the second committed card, and its option
/// anchors to its place in the committed list. Picking it draws Paranoia
/// before the elder sign's 2 resources: he ends at 2.
#[test]
fn an_addition_behind_a_card_with_none_anchors_to_its_committed_place() {
    let session = fighting_on_the_elder_sign(&[unexpected_courage::CODE, overpower::CODE]);
    let overpower = OptionTarget::CommittedCard {
        index: CommittedIndex(1),
    };
    assert_eq!(
        session.offered_targets(),
        [
            Some(session.state().investigators[&INV].card_anchor()),
            Some(overpower.clone()),
        ],
        "{:?}",
        session.prompt()
    );
    // His 2 resources pay for his `[fast]` ability, so the turn's player window
    // after the Fight (step 2.2.1) offers it: pass.
    let session = session.pick(overpower).skip();
    session.assert_at_turn_menu(INV);
    assert_event_sequence!(
        session.events(),
        Event::ResourcesDiscarded { investigator, amount: 5 } if *investigator == INV,
        Event::ResourcesGained { investigator, amount: 2 } if *investigator == INV,
    );
    assert_eq!(resources(session.state()), 2);
}
