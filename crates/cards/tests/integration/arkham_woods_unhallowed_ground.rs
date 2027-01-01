//! End-to-end tests for Arkham Woods: Unhallowed Ground (01150), and for its
//! test waiting when it is entered during another.
//!
//! Printed text (`data/arkhamdb-snapshot/pack/core/core_encounter.json`):
//!
//! > **Forced** - After you enter this location: Test \[willpower\] (4). If you
//! > fail, take 1 horror and 1 damage.
//!
//! `glossary/Nested_Skill_Tests.md`: *"If during the resolution of a skill test
//! another skill test would initiate, instead the second skill test does not
//! initiate until the first skill test has finished resolving. If the first
//! skill test was part of an action, the second skill test does not initiate
//! until that action has finished resolving."*

use card_dsl::dsl::EventTiming;
use cards::impls::{arkham_woods_unhallowed_ground, elusive, frozen_in_fear, survival_instinct};
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{OptionTarget, PromptNature};
use game_core::event::{Event, SkillTestWait};
use game_core::state::{
    ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{enemy, location, seat, BoardLookup as _, Seat, TestSession};
use game_core::{assert_event, assert_event_sequence, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const INV2: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const WOODS: LocationId = LocationId(11);
const GHOUL: EnemyId = EnemyId(100);

/// Survival Instinct's "may move", taken.
const MOVE: usize = 0;

/// `inv` at `HERE`, which has a clue, shroud 2 and a connection to the revealed
/// Woods, at their open turn, with `INV2` seated beside them. The bag holds
/// only `token`.
fn board(inv: Seat, token: ChaosToken) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).shroud(2).clues(1).connections([WOODS]))
        .with_location(
            location(WOODS)
                .as_card(arkham_woods_unhallowed_ground::CODE)
                .connections([HERE]),
        )
        .with_seat(inv.at(HERE))
        .with_seat(seat(2).at(HERE))
        .with_chaos_bag(ChaosBag::new([token]))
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

fn walk_in(session: TestSession) -> TestSession {
    let arrived = session.take(&TurnAction::Move {
        investigator: INV,
        destination: WOODS,
    });
    // The Forced ability is clicked on arrival.
    assert_eq!(arrived.timing_cell(), Some(EventTiming::After));
    arrived.confirm()
}

/// The damage and horror on investigator 1.
fn harm(session: &TestSession) -> (u8, u8) {
    let inv = &session.state().investigators[&INV];
    (inv.damage(), inv.horror())
}

fn stands_at_the_woods(session: &TestSession) -> bool {
    session.state().investigators[&INV].current_location == Some(WOODS)
}

// ---- the printed card ------------------------------------------

#[test]
fn moving_in_tests_willpower_4_at_once_and_meeting_it_costs_nothing() {
    let session = walk_in(board(only_willpower(4), ChaosToken::Numeric(0)).session());
    assert!(stands_at_the_woods(&session));
    assert_event!(
        session.events(),
        Event::SkillTestStarted {
            investigator: INV,
            skill: SkillKind::Willpower,
            difficulty: 4,
        }
    );
    assert_no_event!(session.events(), Event::SkillTestWaiting { .. });

    let session = session.commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_eq!(harm(&session), (0, 0));
}

/// Two investigators started the scenario, so it is revealed with 2 clues.
#[test]
fn it_has_shroud_4_and_a_clue_per_investigator() {
    let unrevealed = location(WOODS)
        .as_card(arkham_woods_unhallowed_ground::CODE)
        .unrevealed();
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).connections([WOODS]))
        .with_location(unrevealed)
        .with_seat(only_willpower(4).at(HERE))
        .with_seat(seat(2).at(HERE))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session();
    let session = walk_in(session).commit(&[]);
    assert_eq!(session.state().location(WOODS).clues, 2);

    let session = session.take(&TurnAction::Investigate { investigator: INV });
    assert_event!(
        session.events(),
        Event::SkillTestStarted {
            skill: SkillKind::Intellect,
            difficulty: 4,
            ..
        }
    );
}

/// The harm doesn't grow with the margin: 3 - 2 fails by 3.
#[test]
fn failing_deals_1_damage_and_1_horror_to_the_one_who_entered() {
    for token in [ChaosToken::Numeric(0), ChaosToken::Numeric(-2)] {
        let session = walk_in(board(seat(1), token).session()).commit(&[]);
        session.assert_at_turn_menu(INV);
        assert_eq!(harm(&session), (1, 1), "drawing {token:?}");
        let other = &session.state().investigators[&INV2];
        assert_eq!((other.damage(), other.horror()), (0, 0));
    }
}

/// `glossary/Campaign_Play.md`: *"If an investigator is defeated by
/// simultaneously taking damage equal to his or her health and horror equal to
/// his or her sanity, he or she chooses which type of trauma to suffer."* The
/// choice is asked only if the damage and the horror land together.
#[test]
fn the_damage_and_the_horror_are_dealt_together() {
    let stock = &board(seat(1), ChaosToken::Numeric(0)).build().investigators[&INV];
    let nearly = seat(1).harm(
        stock.max_health(TEST_REGISTRIES.cards) - 1,
        stock.max_sanity(TEST_REGISTRIES.cards) - 1,
    );
    let session = walk_in(board(nearly, ChaosToken::Numeric(0)).session()).commit(&[]);
    assert_eq!(session.prompt().nature, PromptNature::Decision);
    let card = session.state().investigator_card(INV);
    assert_eq!(session.offered_at(&card), 2, "a trauma of either kind");
}

// ---- entered during another test -------------------------------

/// Investigator 1 evades the Ghoul (agility 3 + 1 icon against evade 2) and
/// moves to the Woods, up to the Woods' own commit window.
fn evade_into_the_woods(willpower: i8) -> TestSession {
    board(
        seat(1)
            .skill(SkillKind::Willpower, willpower)
            .hand([survival_instinct::CODE]),
        ChaosToken::Numeric(0),
    )
    .with_enemy(enemy(GHOUL).evade(2).engaged_with(INV))
    .session()
    .take(&TurnAction::Evade {
        investigator: INV,
        enemy: GHOUL,
    })
    .commit(&[survival_instinct::CODE])
    .pick_nth(MOVE)
    .confirm()
}

#[test]
fn survival_instinct_into_the_woods_finishes_the_evasion_and_then_tests() {
    for (willpower, dealt) in [(4, (0, 0)), (3, (1, 1))] {
        let session = evade_into_the_woods(willpower);
        assert!(stands_at_the_woods(&session));
        assert!(session.state().enemies[&GHOUL].exhausted, "evaded");
        assert_eq!(harm(&session), (0, 0), "nothing is dealt before the test");
        assert_event_sequence!(
            session.events(),
            Event::InvestigatorMoved { to: WOODS, .. },
            Event::SkillTestWaiting {
                investigator: INV,
                code: Some(code),
                until: SkillTestWait::Action,
            } if *code == arkham_woods_unhallowed_ground::CODE,
            Event::SkillTestEnded { .. },
            Event::SkillTestStarted { skill: SkillKind::Willpower, difficulty: 4, .. },
        );

        let session = session.commit(&[]);
        session.assert_at_turn_menu(INV);
        assert_eq!(harm(&session), dealt, "willpower {willpower}");
    }
}

/// Elusive is played in the investigation's first player window. The clue is
/// the investigated location's, discovered before the Woods' test starts.
#[test]
fn elusive_into_the_woods_finishes_the_investigation_first() {
    let session = board(
        seat(1).hand([elusive::CODE]).resources(2),
        ChaosToken::Numeric(0),
    )
    .session()
    .take(&TurnAction::Investigate { investigator: INV });
    let session = play_elusive(session).commit(&[]);
    assert_eq!(session.state().investigators[&INV].clues, 1);
    assert_event_sequence!(
        session.events(),
        Event::SkillTestStarted {
            skill: SkillKind::Intellect,
            ..
        },
        Event::SkillTestWaiting {
            until: SkillTestWait::Action,
            ..
        },
        Event::CluesDiscovered {
            investigator: INV,
            ..
        },
        Event::SkillTestEnded { .. },
        Event::SkillTestStarted {
            skill: SkillKind::Willpower,
            ..
        },
    );

    let session = session.commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_eq!(harm(&session), (1, 1));
}

/// Play Elusive from the player window `session` rests at. The Woods is the
/// one location it can reach, and its Forced ability is clicked on arrival.
fn play_elusive(session: TestSession) -> TestSession {
    let session = session
        .pick(OptionTarget::HandCard {
            investigator: INV,
            hand_index: 0,
        })
        .confirm();
    assert!(stands_at_the_woods(&session));
    session
}

/// Frozen in Fear's end-of-turn test is part of no action, so the Woods' test
/// starts as soon as it ends, and the turn waits for both.
#[test]
fn elusive_into_the_woods_during_frozen_in_fears_test_runs_before_the_turn_passes_on() {
    let session = board(
        seat(1)
            .hand([elusive::CODE])
            .resources(2)
            .threat_area([frozen_in_fear::CODE]),
        ChaosToken::Numeric(0),
    )
    .session()
    .take(&TurnAction::EndTurn);
    let session = play_elusive(session).commit(&[]);
    assert_eq!(session.state().active_investigator, Some(INV));
    assert!(
        session.state().investigators[&INV].threat_area.is_empty(),
        "willpower 3 against 3 discards Frozen in Fear",
    );
    assert_event_sequence!(
        session.events(),
        Event::SkillTestWaiting {
            until: SkillTestWait::Test,
            ..
        },
        Event::SkillTestEnded { .. },
        Event::SkillTestStarted {
            skill: SkillKind::Willpower,
            difficulty: 4,
            ..
        },
    );

    let session = session.commit(&[]);
    session.assert_at_turn_menu(INV2);
    assert_eq!(harm(&session), (1, 1));
}
