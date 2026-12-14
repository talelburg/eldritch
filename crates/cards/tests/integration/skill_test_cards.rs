//! Which cards an in-flight skill test names: its origin card, whose effect
//! started it; its granting card, where that card only gained the ability the
//! effect belongs to; and its target card, the enemy or the location it is made
//! against. Read at the pauses of a real test.
//!
//! The cards are real but for [`GRANTER`] and [`RECIPIENT`], probes composed
//! into `cards::TEST_REGISTRY`: the Parlor's Parley is the one printed granted
//! ability that starts a test, and it provokes no attack and costs no damage.

use card_dsl::dsl::{self, Ability, ControlStatus, Cost, EventPattern, EventTiming, GrantTarget};
use cards::TEST_REGISTRY;
use game_core::card_registry::CardRegistry;
use game_core::engine::enumerate::{PlaySource, TurnAction};
use game_core::engine::{OptionTarget, Registries};
use game_core::scenario::ScenarioRegistry;
use game_core::state::{
    AbilityAddress, AbilitySource, CardCode, CardInPlay, CardInstanceId, ChaosBag, ChaosToken,
    EnemyId, GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame, MythosResume, Owner,
    Phase, SkillKind, UseKind,
};
use game_core::test_support::{
    enemy, location, seat, uses, AnyKind, BoardLookup as _, Share, StagedLocation, TestSession,
};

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
/// The Parlor 01115: *"While Lita Chantler is not controlled by a player, she
/// gains: "\[action\]: **Parley.** Test \[intellect\] (4). If you succeed, take
/// control of Lita Chantler.""*
const PARLOR: &str = "01115";
/// Lita Chantler 01117, whose own card doesn't print the Parley.
const LITA: &str = "01117";
/// The enemy attacked, with 2 health.
const GHOUL_MINION: &str = "01160";
/// Rotting Remains 01163: *"**Revelation** - Test \[willpower\] (3). For each
/// point you fail by, take 1 horror."*
const ROTTING_REMAINS: &str = "01163";
/// Frozen in Fear 01164: *"**Forced** - At the end of your turn: Test
/// \[willpower\] (3). If you succeed, discard Frozen in Fear."*
const FROZEN_IN_FEAR: &str = "01164";

/// Guard Dog 01021, who can be assigned damage in its controller's place.
const GUARD_DOG: &str = "01021";
/// Dodge 01023: *"Fast. Play when an enemy attacks an investigator at your
/// location. Cancel that attack."*
const DODGE: &str = "01023";
/// A location that grants [`RECIPIENT`] four abilities while no player controls
/// it, each of which makes an `[intellect]` (4) test: an `[action]` one at
/// [`ACTION`], a `[fast]` one that costs 1 damage at [`HARM_COST`], a `[fast]`
/// one that costs a card in hand at [`DISCARD_COST`], and a forced one at the
/// end of the turn.
const GRANTER: &str = "_stc_granter";
/// An asset that prints nothing.
const RECIPIENT: &str = "_stc_recipient";
const ACTION: u8 = 0;
const HARM_COST: u8 = 1;
const DISCARD_COST: u8 = 2;

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const ENEMY: EnemyId = EnemyId(100);
/// The card that gains an ability. A seat cannot place a card at a location, so
/// the builder doesn't mint its id.
const RECIPIENT_INST: CardInstanceId = CardInstanceId(50);

fn abilities_for(code: &CardCode) -> Option<Vec<Ability>> {
    let test = || dsl::skill_test(SkillKind::Intellect, 4, None, None);
    let one_damage = Cost::TakeHarm {
        damage: 1,
        horror: 0,
    };
    match code.as_str() {
        GRANTER => Some(vec![dsl::constant(dsl::grant(
            GrantTarget::Card(RECIPIENT.to_owned()),
            Some(dsl::control_status(RECIPIENT, ControlStatus::ByNoPlayer)),
            vec![
                dsl::activated(1, vec![], test()),
                dsl::activated(0, vec![one_damage], test()),
                dsl::activated(0, vec![Cost::DiscardCardFromHand], test()),
                dsl::forced_on_event(EventPattern::EndOfTurn, EventTiming::At, test()),
            ],
        ))]),
        _ => (TEST_REGISTRY.abilities_for)(code),
    }
}

const REGISTRIES: Registries = Registries {
    cards: &CardRegistry {
        abilities_for,
        ..TEST_REGISTRY
    },
    scenarios: &ScenarioRegistry::EMPTY,
};

/// `here`, and a bag whose only token is a 0.
fn board_at(here: impl Into<StagedLocation<AnyKind>>) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(REGISTRIES)
        .with_location(here)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
}

/// The cellar, and a bag whose only token is a 0.
fn board() -> GameStateBuilder {
    board_at(location(HERE).as_card(CELLAR))
}

/// `granter` with the card `recipient` in play there, under nobody's control:
/// Lita's place in the Parlor.
fn granting_to<K>(granter: StagedLocation<K>, recipient: &str) -> StagedLocation<K> {
    granter.cards_at_location([CardInPlay::enter_play(
        CardCode::new(recipient),
        RECIPIENT_INST,
        Owner::Scenario,
    )])
}

/// Use the ability that the grant `ability` of the card `granter` lists at
/// `sub`, on the card that gained it.
fn use_granted(granter: &str, ability: u8, sub: u8) -> TurnAction {
    TurnAction::ActivateAbility {
        investigator: INV,
        source: AbilitySource::InPlay(RECIPIENT_INST),
        address: AbilityAddress::Granted {
            granter: CardCode::new(granter),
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

/// The codes the in-flight test names: its origin card, its granting card and
/// its target card.
#[track_caller]
fn named(session: &TestSession) -> [Option<&str>; 3] {
    let test = session
        .state()
        .current_skill_test()
        .expect("a test is in flight");
    [&test.origin_card, &test.granting_card, &test.target_card]
        .map(|card| card.as_ref().map(CardCode::as_str))
}

/// The in-flight test names `origin` and `target`, and no granting card.
#[track_caller]
fn assert_names(session: &TestSession, origin: Option<&str>, target: Option<&str>) {
    assert_eq!(
        named(session),
        [origin, None, target],
        "the origin card, the granting card and the target card"
    );
}

/// The in-flight test names `origin`, which gained the ability from `granter`.
#[track_caller]
fn assert_names_granted(session: &TestSession, origin: &str, granter: &str) {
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

/// Shrivelling prints its own ability, so no card granted it.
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

/// The Parley is Lita's, who gains it, and the Parlor is named beside her as the
/// card that prints it.
#[test]
fn litas_parley_names_her_and_the_parlor_that_grants_it() {
    let session = board_at(granting_to(location(HERE).as_card(PARLOR), LITA))
        .with_seat(seat(1).at(HERE))
        .open_turn(INV)
        .session()
        .take(&use_granted(PARLOR, 1, 0));

    assert_names_granted(&session, LITA, PARLOR);
}

/// [`RECIPIENT`] in play at [`GRANTER`], on the turn of an investigator who is
/// engaged with an enemy, holds Dodge and Fearless and controls a Guard Dog.
fn granted() -> TestSession {
    board_at(granting_to(location(HERE).code(GRANTER), RECIPIENT))
        .with_seat(
            seat(1)
                .at(HERE)
                .resources(3)
                .hand([DODGE, FEARLESS])
                .in_play([GUARD_DOG]),
        )
        .with_enemy(enemy(ENEMY).attack_damage(1).engaged_with(INV))
        .open_turn(INV)
        .session()
}

/// The activation waits while Dodge is offered against the attack of
/// opportunity, and the test it then starts still names the granting card.
#[test]
fn a_granted_ability_that_paused_for_an_attack_of_opportunity_names_its_granter() {
    let session = granted().take(&use_granted(GRANTER, 0, ACTION));
    assert!(
        session.state().current_skill_test().is_none(),
        "the attack comes before the test"
    );
    let dodge = OptionTarget::HandCardByCode {
        investigator: INV,
        code: CardCode::new(DODGE),
    };
    let session = session.pick(dodge);

    assert_names_granted(&session, RECIPIENT, GRANTER);
}

/// The damage cost waits to be assigned between the investigator and Guard Dog,
/// and the test that follows still names the granting card.
#[test]
fn a_granted_ability_that_paused_for_its_damage_cost_names_its_granter() {
    let session = granted().take(&use_granted(GRANTER, 0, HARM_COST));
    assert!(
        session.state().current_skill_test().is_none(),
        "the damage comes before the test"
    );
    let me = session.state().investigators[&INV].card_anchor();
    let session = session.assign([(me, Share::damage(1))]);

    assert_names_granted(&session, RECIPIENT, GRANTER);
}

/// The hand-discard cost waits for the card to be chosen, and the test that
/// follows still names the granting card.
#[test]
fn a_granted_ability_that_paused_for_its_discard_cost_names_its_granter() {
    let session = granted().take(&use_granted(GRANTER, 0, DISCARD_COST));
    assert!(
        session.state().current_skill_test().is_none(),
        "the discard comes before the test"
    );
    let session = session.pick(OptionTarget::HandCard {
        investigator: INV,
        hand_index: 1,
    });

    assert_names_granted(&session, RECIPIENT, GRANTER);
}

/// A granted forced ability is the recipient's too, and its test names the
/// granting card.
#[test]
fn a_granted_forced_abilitys_test_names_its_granter() {
    let session = granted().take(&TurnAction::EndTurn);

    assert_names_granted(&session, RECIPIENT, GRANTER);
}
