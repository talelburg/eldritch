//! Which cards an in-flight skill test names: its origin card, whose effect
//! started it; its granting card, where that card only gained the ability the
//! effect belongs to; and its target card, the enemy or the location it is made
//! against. Read at the pauses of a real test.
//!
//! The cards are real but for [`GRANTER`] and [`RECIPIENT`], probes composed
//! into `cards::TEST_REGISTRY`, for the granted abilities that pause before
//! their test: the Parlor's Parley provokes no attack and costs no damage.

use std::sync::LazyLock;

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, ControlStatus, Cost, Effect, EventPattern, EventTiming, GrantTarget};
use cards::impls::{
    backstab, cellar, dodge, fearless, flashlight, frozen_in_fear, guard_dog, knife, lita_chantler,
    parlor, rotting_remains, shrivelling,
};
use cards::{codes, TEST_REGISTRY};
use game_core::card_registry::CardRegistry;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{OptionTarget, Registries};
use game_core::scenario::ScenarioRegistry;
use game_core::state::{
    AbilityAddress, AbilitySource, CardInPlay, CardInstanceId, ChaosBag, ChaosToken, EnemyId,
    GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame, MythosResume, Owner, Phase,
    SkillKind, UseKind,
};
use game_core::test_support::{
    enemy, location, seat, uses, AnyKind, MockRegistry, Share, StagedLocation, TestSession,
};

// Backstab 01051: *"**Fight.** This attack uses \[agility\] instead of
// \[combat\]. This attack deals +2 damage."*
// Shrivelling 01060: *"\[action\] Spend 1 charge: **Fight.** This attack uses
// \[willpower\] instead of \[combat\] and deals +1 damage."*
// Fearless 01067: *"If this skill test is successful, heal 1 horror."*
// Knife 01086, whose second ability is *"\[action\] Discard Knife: **Fight.**
// You get +2 \[combat\] for this attack. This attack deals +1 damage."*
// Flashlight 01087: *"\[action\] Spend 1 supply: **Investigate.** Your location
// gets -2 shroud for this investigation."*
// The Cellar 01114: the location every test here is taken at.
// The Parlor 01115: *"While Lita Chantler is not controlled by a player, she
// gains: "\[action\]: **Parley.** Test \[intellect\] (4). If you succeed, take
// control of Lita Chantler.""*
// Lita Chantler 01117, whose own card doesn't print the Parley.
// Ghoul Minion 01160: the enemy attacked, with 2 health.
// Rotting Remains 01163: *"**Revelation** - Test \[willpower\] (3). For each
// point you fail by, take 1 horror."*
// Frozen in Fear 01164: *"**Forced** - At the end of your turn: Test
// \[willpower\] (3). If you succeed, discard Frozen in Fear."*

// Guard Dog 01021, who can be assigned damage in its controller's place.
// Dodge 01023: *"Fast. Play when an enemy attacks an investigator at your
// location. Cancel that attack."*

/// A location that grants [`RECIPIENT`] four abilities while no player controls
/// it, each of which makes an `[intellect]` (4) test: an `[action]` one at
/// [`ACTION`], a `[fast]` one that costs 1 damage at [`HARM_COST`], a `[fast]`
/// one that costs a card in hand at [`DISCARD_COST`], and a forced one at the
/// end of the turn.
const GRANTER: CardCode = CardCode::from_static("_stc_granter");
/// An asset that prints nothing.
const RECIPIENT: CardCode = CardCode::from_static("_stc_recipient");
const ACTION: u8 = 0;
const HARM_COST: u8 = 1;
const DISCARD_COST: u8 = 2;

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const ENEMY: EnemyId = EnemyId(100);
/// The card that gains an ability. A seat cannot place a card at a location, so
/// the builder doesn't mint its id.
const RECIPIENT_INST: CardInstanceId = CardInstanceId(50);

/// An Intellect (4) test.
fn test() -> Effect {
    dsl::skill_test(SkillKind::Intellect, 4, None, None)
}

/// [`cards::TEST_REGISTRY`] with this file's granter layered over it.
fn registries() -> Registries {
    static CARDS: LazyLock<&'static CardRegistry> = LazyLock::new(|| {
        MockRegistry::new()
            .with_abilities(GRANTER, || {
                let one_damage = Cost::TakeHarm {
                    damage: 1,
                    horror: 0,
                };
                dsl::abilities![dsl::constant(dsl::grant(
                    GrantTarget::Card(RECIPIENT),
                    dsl::abilities![
                        dsl::activated(1, vec![], test()),
                        dsl::activated(0, vec![one_damage], test()),
                        dsl::activated(0, vec![Cost::DiscardCardFromHand], test()),
                        dsl::forced_on_event(EventPattern::EndOfTurn, EventTiming::At, test()),
                    ],
                ))
                .with_condition(dsl::control_status(RECIPIENT, ControlStatus::ByNoPlayer))]
            })
            .over(&TEST_REGISTRY)
    });
    Registries {
        cards: *CARDS,
        scenarios: &ScenarioRegistry::EMPTY,
    }
}

/// `here`, and a bag whose only token is a 0.
fn board_at(here: impl Into<StagedLocation<AnyKind>>) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(here)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
}

/// The cellar, and a bag whose only token is a 0.
fn board() -> GameStateBuilder {
    board_at(location(HERE).as_card(cellar::CODE))
}

/// `granter` with the card `recipient` in play there, under nobody's control:
/// Lita's place in the Parlor.
fn granting_to<K>(granter: StagedLocation<K>, recipient: &CardCode) -> StagedLocation<K> {
    granter.cards_at_location([CardInPlay::enter_play(
        recipient.clone(),
        RECIPIENT_INST,
        Owner::Scenario,
    )])
}

/// Use the ability that the grant `ability` of the card `granter` lists at
/// `sub`, on the card that gained it.
fn use_granted(granter: &CardCode, ability: u8, sub: u8) -> TurnAction {
    TurnAction::ActivateAbility {
        investigator: INV,
        source: AbilitySource::InPlay(RECIPIENT_INST),
        address: AbilityAddress::Granted {
            granter: granter.clone(),
            ability,
            sub,
        },
    }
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
                .hand([backstab::CODE, fearless::CODE, fearless::CODE])
                .in_play([(shrivelling::CODE, uses(UseKind::Charges, 4))])
                .in_play([(flashlight::CODE, uses(UseKind::Supplies, 3))])
                .in_play([knife::CODE]),
        )
        .with_enemy(enemy(ENEMY).as_card(codes::GHOUL_MINION).engaged_with(INV))
        .open_turn(INV)
        .session()
}

/// The codes the in-flight test names: its origin card, its granting card and
/// its target card.
#[track_caller]
fn named(session: &TestSession) -> [Option<&CardCode>; 3] {
    let test = session
        .state()
        .current_skill_test()
        .expect("a test is in flight");
    [&test.origin_card, &test.granting_card, &test.target_card].map(Option::as_ref)
}

/// The in-flight test names `origin` and `target`, and no granting card.
#[track_caller]
fn assert_names(session: &TestSession, origin: Option<&CardCode>, target: Option<&CardCode>) {
    assert_eq!(
        named(session),
        [origin, None, target],
        "the origin card, the granting card and the target card"
    );
}

/// The in-flight test names `origin`, which gained the ability from `granter`.
#[track_caller]
fn assert_names_granted(session: &TestSession, origin: &CardCode, granter: &CardCode) {
    assert_eq!(
        named(session),
        [Some(origin), Some(granter), None],
        "the origin card, the granting card and the target card"
    );
}

/// A Revelation's test names the revealed card, which is in no zone.
#[test]
fn rotting_remains_test_names_it_and_no_target() {
    let session = board()
        .with_seat(seat(1).at(HERE))
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([INV])
        .with_encounter_deck([rotting_remains::CODE])
        .session()
        .confirm();

    assert_names(&session, Some(&rotting_remains::CODE), None);
}

/// A forced ability's test names the card that printed it.
#[test]
fn frozen_in_fears_end_of_turn_test_names_it() {
    let session = board()
        .with_seat(seat(1).at(HERE).threat_area([frozen_in_fear::CODE]))
        .open_turn(INV)
        .session()
        .take(&TurnAction::EndTurn);

    assert_names(&session, Some(&frozen_in_fear::CODE), None);
}

/// Shrivelling prints its own ability, so no card granted it.
#[test]
fn shrivellings_attack_names_it_and_the_enemy() {
    let session = armed().activate(INV, shrivelling::CODE, 0);

    assert_names(
        &session,
        Some(&shrivelling::CODE),
        Some(&codes::GHOUL_MINION),
    );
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
        assert_names(&armed().take(&action), None, Some(&codes::GHOUL_MINION));
    }
}

#[test]
fn flashlights_investigation_names_it_and_the_location() {
    let session = armed().activate(INV, flashlight::CODE, 0);

    assert_names(&session, Some(&flashlight::CODE), Some(&cellar::CODE));
}

#[test]
fn a_basic_investigation_names_only_the_location() {
    let session = armed().take(&TurnAction::Investigate { investigator: INV });

    assert_names(&session, None, Some(&cellar::CODE));
}

/// Knife's discard is a cost, so it has left play when its test starts.
#[test]
fn a_knife_discarded_to_attack_is_named() {
    let session = armed().activate(INV, knife::CODE, 1);

    assert_eq!(
        session.state().investigators[&INV].discard,
        [knife::CODE],
        "the Knife has left play"
    );
    assert_names(&session, Some(&knife::CODE), Some(&codes::GHOUL_MINION));
}

/// An event has no place in play, and its test names it all the same.
#[test]
fn backstab_played_from_hand_is_named() {
    let session = armed().play(INV, backstab::CODE);

    assert_names(&session, Some(&backstab::CODE), Some(&codes::GHOUL_MINION));
}

/// Shrivelling's 2 damage defeats the Ghoul Minion, and two Fearless leave
/// their results to order: the enemy is gone, and the test still names it.
#[test]
fn a_defeated_enemy_is_still_named_while_results_are_ordered() {
    let session = armed()
        .activate(INV, shrivelling::CODE, 0)
        .commit(&[fearless::CODE, fearless::CODE]);

    assert_eq!(
        session.prompt().prompt,
        "Choose which result of the skill test to apply next."
    );
    assert!(
        !session.state().enemies.contains_key(&ENEMY),
        "the enemy has left play"
    );
    assert_names(
        &session,
        Some(&shrivelling::CODE),
        Some(&codes::GHOUL_MINION),
    );
}

/// The Parley is Lita's, who gains it, and the Parlor is named beside her as the
/// card that prints it.
#[test]
fn litas_parley_names_her_and_the_parlor_that_grants_it() {
    let session = board_at(granting_to(
        location(HERE).as_card(parlor::CODE),
        &lita_chantler::CODE,
    ))
    .with_seat(seat(1).at(HERE))
    .open_turn(INV)
    .session()
    .take(&use_granted(&parlor::CODE, 1, 0));

    assert_names_granted(&session, &lita_chantler::CODE, &parlor::CODE);
}

/// [`RECIPIENT`] in play at [`GRANTER`], on the turn of an investigator who is
/// engaged with an enemy, holds Dodge and Fearless and controls a Guard Dog.
fn granted() -> TestSession {
    board_at(granting_to(location(HERE).code(GRANTER), &RECIPIENT))
        .with_seat(
            seat(1)
                .at(HERE)
                .resources(3)
                .hand([dodge::CODE, fearless::CODE])
                .in_play([guard_dog::CODE]),
        )
        .with_enemy(enemy(ENEMY).attack_damage(1).engaged_with(INV))
        .open_turn(INV)
        .session()
}

/// The activation waits while Dodge is offered against the attack of
/// opportunity, and the test it then starts still names the granting card.
#[test]
fn a_granted_ability_that_paused_for_an_attack_of_opportunity_names_its_granter() {
    let session = granted().take(&use_granted(&GRANTER, 0, ACTION));
    assert!(
        session.state().current_skill_test().is_none(),
        "the attack comes before the test"
    );
    let dodge = OptionTarget::HandCardByCode {
        investigator: INV,
        code: dodge::CODE,
    };
    let session = session.pick(dodge);

    assert_names_granted(&session, &RECIPIENT, &GRANTER);
}

/// The damage cost waits to be assigned between the investigator and Guard Dog,
/// and the test that follows still names the granting card.
#[test]
fn a_granted_ability_that_paused_for_its_damage_cost_names_its_granter() {
    let session = granted().take(&use_granted(&GRANTER, 0, HARM_COST));
    assert!(
        session.state().current_skill_test().is_none(),
        "the damage comes before the test"
    );
    let me = session.state().investigators[&INV].card_anchor();
    let session = session.assign([(me, Share::damage(1))]);

    assert_names_granted(&session, &RECIPIENT, &GRANTER);
}

/// The hand-discard cost waits for the card to be chosen, and the test that
/// follows still names the granting card.
#[test]
fn a_granted_ability_that_paused_for_its_discard_cost_names_its_granter() {
    let session = granted().take(&use_granted(&GRANTER, 0, DISCARD_COST));
    assert!(
        session.state().current_skill_test().is_none(),
        "the discard comes before the test"
    );
    let session = session.pick(OptionTarget::HandCard {
        investigator: INV,
        hand_index: 1,
    });

    assert_names_granted(&session, &RECIPIENT, &GRANTER);
}

/// A granted forced ability is the recipient's too, and its test names the
/// granting card.
#[test]
fn a_granted_forced_abilitys_test_names_its_granter() {
    let session = granted().take(&TurnAction::EndTurn);

    assert_names_granted(&session, &RECIPIENT, &GRANTER);
}
