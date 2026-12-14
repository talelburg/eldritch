//! Which cards an in-flight skill test names: its origin card, whose effect
//! started it, and its target card, the enemy or the location it is made
//! against. Read at the pauses of a real test.

use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::{PlaySource, TurnAction};
use game_core::state::{
    AbilityAddress, AbilitySource, CardCode, ChaosBag, ChaosToken, EnemyId, GameStateBuilder,
    InvestigatorId, LocationId, MythosPhaseFrame, MythosResume, Phase, SkillKind, UseKind,
};
use game_core::test_support::{enemy, location, seat, uses, BoardLookup as _, TestSession};

/// Backstab 01051: *"**Fight.** This attack uses \[agility\] instead of
/// \[combat\]. This attack deals +2 damage."*
const BACKSTAB: &str = "01051";
/// Shrivelling 01060: *"\[action\] Spend 1 charge: **Fight.** This attack uses
/// \[willpower\] instead of \[combat\] and deals +1 damage."*
const SHRIVELLING: &str = "01060";
/// Fearless 01067: *"If this skill test is successful, heal 1 horror."*
const FEARLESS: &str = "01067";
/// Knife 01086, whose second ability is *"\[action\] Discard Knife: **Fight.**
/// You get +2 \[combat\] for this attack. This attack deals +1 damage."*
const KNIFE: &str = "01086";
/// Flashlight 01087: *"\[action\] Spend 1 supply: **Investigate.** Your location
/// gets -2 shroud for this investigation."*
const FLASHLIGHT: &str = "01087";
/// The location every test here is taken at.
const CELLAR: &str = "01114";
/// The enemy attacked, with 2 health.
const GHOUL_MINION: &str = "01160";
/// Rotting Remains 01163: *"**Revelation** - Test \[willpower\] (3). For each
/// point you fail by, take 1 horror."*
const ROTTING_REMAINS: &str = "01163";
/// Frozen in Fear 01164: *"**Forced** - At the end of your turn: Test
/// \[willpower\] (3). If you succeed, discard Frozen in Fear."*
const FROZEN_IN_FEAR: &str = "01164";

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const ENEMY: EnemyId = EnemyId(100);

/// The cellar, and a bag whose only token is a 0.
fn board() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).as_card(CELLAR))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
}

/// The investigator's turn, engaged with a Ghoul Minion, with every card here
/// that starts a test in play or in hand.
fn armed() -> TestSession {
    board()
        .with_seat(
            seat(1)
                .at(HERE)
                .skill(SkillKind::Willpower, 5)
                .harm(0, 2)
                .resources(3)
                .hand([BACKSTAB, FEARLESS, FEARLESS])
                .in_play([(SHRIVELLING, uses(UseKind::Charges, 4))])
                .in_play([(FLASHLIGHT, uses(UseKind::Supplies, 3))])
                .in_play([KNIFE]),
        )
        .with_enemy(enemy(ENEMY).as_card(GHOUL_MINION).engaged_with(INV))
        .open_turn(INV)
        .session()
}

/// Use printed ability `index` of the card `code` in play.
fn use_ability(session: TestSession, code: &str, index: u8) -> TestSession {
    let source = AbilitySource::InPlay(session.state().in_play(INV, code));
    session.take(&TurnAction::ActivateAbility {
        investigator: INV,
        source,
        address: AbilityAddress::Printed(index),
    })
}

/// The in-flight test names `origin` and `target`.
#[track_caller]
fn assert_names(session: &TestSession, origin: Option<&str>, target: Option<&str>) {
    let test = session
        .state()
        .current_skill_test()
        .expect("a test is in flight");
    let code = |card: &Option<CardCode>| card.as_ref().map(|code| code.as_str().to_owned());
    assert_eq!(
        (code(&test.origin_card), code(&test.target_card)),
        (origin.map(str::to_owned), target.map(str::to_owned)),
        "the origin card and the target card"
    );
}

/// A Revelation's test names the revealed card, which is in no zone.
#[test]
fn rotting_remains_test_names_it_and_no_target() {
    let session = board()
        .with_seat(seat(1).at(HERE))
        .with_seating([INV])
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([INV])
        .with_encounter_deck([ROTTING_REMAINS])
        .session()
        .confirm();

    assert_names(&session, Some(ROTTING_REMAINS), None);
}

/// A forced ability's test names the card that printed it.
#[test]
fn frozen_in_fears_end_of_turn_test_names_it() {
    let session = board()
        .with_seat(seat(1).at(HERE).threat_area([FROZEN_IN_FEAR]))
        .with_seating([INV])
        .open_turn(INV)
        .session()
        .take(&TurnAction::EndTurn);

    assert_names(&session, Some(FROZEN_IN_FEAR), None);
}

#[test]
fn shrivellings_attack_names_it_and_the_enemy() {
    let session = use_ability(armed(), SHRIVELLING, 0);

    assert_names(&session, Some(SHRIVELLING), Some(GHOUL_MINION));
}

/// No card starts a basic action's test, so it names only what it is made
/// against.
#[test]
fn a_basic_fight_or_evade_names_only_the_enemy() {
    for action in [
        TurnAction::Fight {
            investigator: INV,
            enemy: ENEMY,
        },
        TurnAction::Evade {
            investigator: INV,
            enemy: ENEMY,
        },
    ] {
        assert_names(&armed().take(&action), None, Some(GHOUL_MINION));
    }
}

#[test]
fn flashlights_investigation_names_it_and_the_location() {
    let session = use_ability(armed(), FLASHLIGHT, 0);

    assert_names(&session, Some(FLASHLIGHT), Some(CELLAR));
}

#[test]
fn a_basic_investigation_names_only_the_location() {
    let session = armed().take(&TurnAction::Investigate { investigator: INV });

    assert_names(&session, None, Some(CELLAR));
}

/// Knife's discard is a cost, so it has left play when its test starts.
#[test]
fn a_knife_discarded_to_attack_is_named() {
    let session = use_ability(armed(), KNIFE, 1);

    assert_eq!(
        session.state().investigators[&INV].discard,
        [CardCode::new(KNIFE)],
        "the Knife has left play"
    );
    assert_names(&session, Some(KNIFE), Some(GHOUL_MINION));
}

/// An event has no place in play, and its test names it all the same.
#[test]
fn backstab_played_from_hand_is_named() {
    let session = armed().take(&TurnAction::PlayCard {
        investigator: INV,
        source: PlaySource::Hand(0),
    });

    assert_names(&session, Some(BACKSTAB), Some(GHOUL_MINION));
}

/// Shrivelling's 2 damage defeats the Ghoul Minion, and two Fearless leave
/// their results to order: the enemy is gone, and the test still names it.
#[test]
fn a_defeated_enemy_is_still_named_while_results_are_ordered() {
    let session = use_ability(armed(), SHRIVELLING, 0).commit(&[FEARLESS, FEARLESS]);

    assert_eq!(
        session.prompt().prompt,
        "Choose which result of the skill test to apply next."
    );
    assert!(
        !session.state().enemies.contains_key(&ENEMY),
        "the enemy has left play"
    );
    assert_names(&session, Some(SHRIVELLING), Some(GHOUL_MINION));
}
