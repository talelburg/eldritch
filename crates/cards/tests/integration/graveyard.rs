//! End-to-end tests for the Graveyard (01133).
//!
//! Printed text (`data/arkhamdb-snapshot/pack/core/core_encounter.json`):
//!
//! > **Forced** - After you enter the Graveyard: Test \[willpower\] (3). If you
//! > fail, you must either take 2 horror or move to Rivertown.
//!
//! Rulings (<https://arkhamdb.com/card/01133>):
//!
//! > - If there are any ready enemies in the Graveyard when you move there, they
//! >   will engage you even before the **Forced** ability resolves. So if you
//! >   fail the test and choose to move to Rivertown, they will move with you.
//! > - If a card effect instructs you to move, you do not need to spend an
//! >   action, and it doesn't provoke attacks of opportunity.

use card_dsl::dsl::EventTiming;
use cards::codes;
use cards::impls::{elusive, graveyard, survival_instinct};
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{OptionTarget, PromptNature};
use game_core::event::{Event, SkillTestWait};
use game_core::state::{
    ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{
    self, act, enemy, location, seat, BoardLookup as _, Seat, TestSession,
};
use game_core::{assert_event, assert_event_sequence, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
/// Where the tests start. It connects to the Graveyard.
const HERE: LocationId = LocationId(10);
const GRAVEYARD: LocationId = LocationId(11);
/// Connects to nothing: the Graveyard names it, wherever it is.
const RIVERTOWN: LocationId = LocationId(12);
const GHOUL: EnemyId = EnemyId(100);

/// The Graveyard's choice, in printed order.
const TAKE_HORROR: usize = 0;
const MOVE_TO_RIVERTOWN: usize = 1;

/// `inv` at `HERE` at their open turn, with the Graveyard and Rivertown both
/// unrevealed. The bag holds only a 0.
fn board(inv: Seat) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).connections([GRAVEYARD]))
        .with_location(location(GRAVEYARD).as_card(graveyard::CODE).unrevealed())
        .with_location(location(RIVERTOWN).as_card(codes::RIVERTOWN).unrevealed())
        .with_seat(inv.at(HERE))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
}

/// Investigator 1 with `willpower`, and 0 in every other skill.
fn only_willpower(willpower: i8) -> Seat {
    seat(1)
        .skill(SkillKind::Willpower, willpower)
        .skill(SkillKind::Intellect, 0)
        .skill(SkillKind::Combat, 0)
        .skill(SkillKind::Agility, 0)
}

/// Walk in, and click the Forced ability, which rests at its commit window.
fn walk_in(session: TestSession) -> TestSession {
    let arrived = session.take(&TurnAction::Move {
        investigator: INV,
        destination: GRAVEYARD,
    });
    assert_eq!(arrived.timing_cell(), Some(EventTiming::After));
    arrived.confirm()
}

fn standing_at(session: &TestSession) -> Option<LocationId> {
    session.state().investigators[&INV].current_location
}

fn horror(session: &TestSession) -> u8 {
    session.state().investigators[&INV].horror()
}

#[test]
fn passing_willpower_3_does_nothing() {
    let session = walk_in(board(only_willpower(3)).session()).commit(&[]);

    session.assert_at_turn_menu(INV);
    assert_eq!(standing_at(&session), Some(GRAVEYARD));
    assert_eq!(horror(&session), 0);
}

#[test]
fn failing_offers_2_horror_or_the_move() {
    let failed = || walk_in(board(only_willpower(2)).session()).commit(&[]);
    let session = failed();
    assert_eq!(session.prompt().nature, PromptNature::Decision);
    assert!(!session.prompt().skippable, "\"you must\"");
    assert_eq!(
        session.offered_labels(),
        ["Take 2 horror", "Move to Rivertown"]
    );

    let stayed = session.pick_nth(TAKE_HORROR);
    stayed.assert_at_turn_menu(INV);
    assert_eq!(horror(&stayed), 2);
    assert_eq!(standing_at(&stayed), Some(GRAVEYARD));

    let moved = failed().pick_nth(MOVE_TO_RIVERTOWN);
    moved.assert_at_turn_menu(INV);
    assert_eq!(horror(&moved), 0);
    assert_eq!(standing_at(&moved), Some(RIVERTOWN));
    assert!(moved.state().location(RIVERTOWN).revealed);
}

/// Interactive play stops at every acknowledgement on the way, but the one
/// Rivertown is never asked about.
#[test]
fn interactive_play_moves_to_rivertown_with_no_further_prompt() {
    let session = board(only_willpower(2))
        .with_interactive_acknowledge(true)
        .session()
        .take(&TurnAction::Move {
            investigator: INV,
            destination: GRAVEYARD,
        })
        .pick(OptionTarget::Location(GRAVEYARD))
        .confirm()
        .commit(&[])
        .confirm();
    assert_eq!(
        session.offered_labels(),
        ["Take 2 horror", "Move to Rivertown"]
    );

    let session = session.pick_nth(MOVE_TO_RIVERTOWN);
    session.assert_at_turn_menu(INV);
    assert_eq!(standing_at(&session), Some(RIVERTOWN));
}

/// The first ruling. It comes ready, so an attack of opportunity would have
/// hurt; the second ruling says there is none.
#[test]
fn an_enemy_that_engaged_you_on_entering_moves_to_rivertown_with_you() {
    let session = walk_in(
        board(only_willpower(2))
            .with_enemy(enemy(GHOUL).attack_damage(1).at(GRAVEYARD))
            .session(),
    );
    assert_eq!(session.state().engaged_investigator(GHOUL), Some(INV));

    let session = session.commit(&[]).pick_nth(MOVE_TO_RIVERTOWN);
    session.assert_at_turn_menu(INV);
    assert_eq!(standing_at(&session), Some(RIVERTOWN));
    assert_eq!(
        session.state().enemy(GHOUL).current_location,
        Some(RIVERTOWN)
    );
    assert_eq!(session.state().engaged_investigator(GHOUL), Some(INV));
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.damage(), 0, "no attack of opportunity");
    assert_eq!(inv.actions_remaining, 2, "only the walk in cost an action");
}

/// `glossary/Nested_Skill_Tests.md`: *"If the first skill test was part of an
/// action, the second skill test does not initiate until that action has
/// finished resolving."*
#[test]
fn entered_through_survival_instinct_the_test_waits_for_the_evasion_to_finish() {
    let evader = seat(1)
        .skill(SkillKind::Willpower, 2)
        .hand([survival_instinct::CODE]);
    let session = board(evader)
        .with_enemy(enemy(GHOUL).evade(2).engaged_with(INV))
        .session()
        .take(&TurnAction::Evade {
            investigator: INV,
            enemy: GHOUL,
        })
        .commit(&[survival_instinct::CODE])
        // Survival Instinct's "may move", taken.
        .pick_nth(0)
        .confirm();
    assert_eq!(standing_at(&session), Some(GRAVEYARD));
    assert_event_sequence!(
        session.events(),
        Event::SkillTestWaiting {
            until: SkillTestWait::Action,
            ..
        },
        Event::SkillTestEnded { .. },
        Event::SkillTestStarted {
            skill: SkillKind::Willpower,
            difficulty: 3,
            ..
        },
    );

    let session = session.commit(&[]).pick_nth(MOVE_TO_RIVERTOWN);
    session.assert_at_turn_menu(INV);
    assert_eq!(standing_at(&session), Some(RIVERTOWN));
}

/// The Graveyard's test waits out an investigation there was no leaving, so a
/// second Elusive can take you to Rivertown before it starts. `glossary/Must.md`:
/// *"the investigator is compelled to choose an option that has the potential to
/// change the game state."*
#[test]
fn already_at_rivertown_the_move_is_not_offered() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).shroud(0))
        .with_location(location(GRAVEYARD).as_card(graveyard::CODE))
        .with_location(location(RIVERTOWN).as_card(codes::RIVERTOWN))
        .with_seat(
            seat(1)
                .at(HERE)
                .skill(SkillKind::Willpower, 2)
                .hand([elusive::CODE, elusive::CODE])
                .resources(4),
        )
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
        .take(&TurnAction::Investigate { investigator: INV });
    let elusive_in_hand = OptionTarget::HandCard {
        investigator: INV,
        hand_index: 0,
    };
    let session = session
        .pick(elusive_in_hand.clone())
        .pick(OptionTarget::Location(GRAVEYARD))
        .confirm()
        .pick(elusive_in_hand)
        .pick(OptionTarget::Location(RIVERTOWN))
        .commit(&[]);
    assert_eq!(standing_at(&session), Some(RIVERTOWN));

    let session = session.commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_eq!(horror(&session), 2, "the only option left");
    assert_eq!(standing_at(&session), Some(RIVERTOWN));
}

/// Two investigators started the scenario, so it is revealed with 4 clues.
#[test]
fn it_has_shroud_1_and_2_clues_per_investigator() {
    let session = walk_in(
        board(only_willpower(3))
            .with_seat(seat(2).at(HERE))
            .session(),
    );
    assert_eq!(session.state().location(GRAVEYARD).clues, 4);

    let session = session
        .commit(&[])
        .take(&TurnAction::Investigate { investigator: INV });
    assert_event!(
        session.events(),
        Event::SkillTestStarted {
            skill: SkillKind::Intellect,
            difficulty: 1,
            ..
        }
    );
}

#[test]
fn cleared_it_is_worth_1_victory_point() {
    let won = |clues| {
        GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_location(location(GRAVEYARD).as_card(graveyard::CODE).clues(clues))
            .with_seat(seat(1).at(GRAVEYARD).clues(1))
            .with_act_deck([act(test_support::terminal_code(1), 1)])
            .open_turn(INV)
            .session()
            .take(&TurnAction::AdvanceAct { investigator: INV })
            .finish()
    };
    assert_event!(
        won(0).events,
        Event::EnteredVictoryDisplay { code, victory: 1 } if *code == graveyard::CODE
    );
    assert_no_event!(won(1).events, Event::EnteredVictoryDisplay { .. });
}
