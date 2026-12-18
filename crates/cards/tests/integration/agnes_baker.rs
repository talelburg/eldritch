//! Agnes Baker 01004, seated from her printed card: her `[reaction]` on horror
//! **placed on** her investigator card, its once-per-phase limit, and her
//! `[elder_sign]`.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01004):
//! > [reaction] After 1 or more horror is placed on Agnes Baker: Deal 1 damage
//! > to an enemy at your location. (Limit once per phase.)
//! > [elder_sign] effect: +1 for each horror on Agnes Baker.
//!
//! Ruling (<https://arkhamdb.com/card/01004>):
//! > [reaction] You cannot use Agnes' ability if you assign horror to an asset.
//!
//! Holy Rosary 01059 is the soaker (*"You get +1 \[willpower\]."*, sanity 2).
//!
//! Abandoned and Alone 01015 places horror on her as one aspect of an effect:
//! *"**Revelation** - Take 2 direct horror and remove all cards in your discard
//! pile from the game."* Psychosis 01099 reacts to the same horror:
//! *"**Forced** - After you take 1 or more horror: Take 1 direct damage."*

use crate::common::{self, attacker};
use cards::impls::{
    abandoned_and_alone, agnes_baker, emergency_cache, guard_dog, guts, holy_rosary, psychosis,
};
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::OptionTarget;
use game_core::event::Event;
use game_core::state::{
    Assignment, ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId, LocationId, Phase,
    SkillKind,
};
use game_core::test_support::{
    self, seat, AnyKind, BoardLookup as _, Printed, Seat, Share, TestSession,
};
use game_core::{assert_event, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
/// A second investigator, at the same location.
const OTHER: InvestigatorId = InvestigatorId(2);
/// The enemy every test here stages: 3 health and an attack of 1 horror and
/// no damage, so its attack is itself a horror placement and it survives
/// Agnes's 1 damage.
const ENEMY: EnemyId = EnemyId(100);
const HERE: LocationId = LocationId(10);
const THERE: LocationId = LocationId(11);

/// Agnes seated from her printed card at `HERE`.
fn agnes() -> Seat<Printed> {
    seat(1).as_card(agnes_baker::CODE).at(HERE)
}

/// `agnes`'s turn at `HERE`, with a second location, `THERE`, and no enemy.
fn staged(agnes: impl Into<Seat<AnyKind>>) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(agnes)
        .with_location(test_support::location(HERE))
        .with_location(test_support::location(THERE))
        .open_turn(INV)
}

/// `agnes` at her turn menu with the [`ENEMY`] engaged with her (so it is at
/// her location).
fn board(agnes: impl Into<Seat<AnyKind>>) -> TestSession {
    staged(agnes)
        .with_enemy(attacker(ENEMY, 0, 1).health(3).engaged_with(INV))
        .session()
}

/// Agnes's investigator card, the anchor her reaction is offered on.
fn agnes_card(session: &TestSession) -> OptionTarget {
    session.state().investigators[&INV].card_anchor()
}

fn enemy_damage(session: &TestSession) -> u8 {
    session.state().enemies[&ENEMY].damage
}

#[test]
fn horror_placed_on_agnes_offers_her_reaction_which_damages_the_enemy() {
    let session = board(agnes()).take_horror(INV, 1);
    let card = agnes_card(&session);
    assert_eq!(session.offered_at(&card), 1, "her reaction is offered");

    let session = session.pick(card);
    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().investigators[&INV].horror(), 1);
    assert_eq!(enemy_damage(&session), 1, "1 damage dealt to the enemy");
    assert_event!(
        session.events(),
        Event::EnemyDamaged { enemy, amount: 1, .. } if *enemy == ENEMY
    );
}

/// Abandoned and Alone's horror is placed on her and taken by her, and both
/// "after" cells wait until the Revelation has resolved in full
/// (`glossary/Effects.md`: *"All aspects of an effect have timing priority over
/// all "after..." triggering conditions that might arise as a consequence of
/// that effect."*). They then open in the order their conditions reached them:
/// the placement, nested in the taking, first. So her reaction is offered once
/// the discard pile is gone and before Psychosis deals its damage.
#[test]
fn her_reaction_to_abandoned_and_alone_waits_for_the_revelation_and_precedes_psychosis() {
    let session = staged(
        agnes()
            .actions(3)
            .threat_area([psychosis::CODE])
            .discard([guts::CODE])
            .deck([abandoned_and_alone::CODE, guts::CODE]),
    )
    .with_enemy(attacker(ENEMY, 0, 1).health(3).at(HERE))
    .session()
    .take(&TurnAction::Draw { investigator: INV });

    let card = agnes_card(&session);
    assert_eq!(session.offered_at(&card), 1, "her reaction is offered");
    assert_event!(
        session.events(),
        Event::DiscardPileRemovedFromGame { investigator, .. } if *investigator == INV
    );
    assert_eq!(
        session.state().investigators[&INV].damage(),
        0,
        "Psychosis waits"
    );

    let session = session.pick(card);
    session.assert_at_turn_menu(INV);
    assert_eq!(enemy_damage(&session), 1);
    assert_eq!(
        session.state().investigators[&INV].damage(),
        1,
        "then Psychosis"
    );
}

/// *"You cannot use Agnes' ability if you assign horror to an asset."*
#[test]
fn horror_fully_soaked_by_holy_rosary_does_not_offer_her_reaction() {
    let session = board(agnes().in_play([holy_rosary::CODE])).take_horror(INV, 1);
    let rosary = session.state().card(INV, holy_rosary::CODE);
    let session = session.assign([(rosary, Share::horror(1))]);

    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().investigators[&INV].horror(), 0);
    assert_eq!(enemy_damage(&session), 0, "no reaction, no damage");
}

/// Horror split between Agnes and the Rosary still places 1 on her.
#[test]
fn horror_partly_soaked_still_offers_her_reaction() {
    let session = board(agnes().in_play([holy_rosary::CODE])).take_horror(INV, 2);
    let rosary = session.state().card(INV, holy_rosary::CODE);
    let me = agnes_card(&session);
    let session = session.assign([(rosary, Share::horror(1)), (me, Share::horror(1))]);

    let card = agnes_card(&session);
    assert_eq!(session.offered_at(&card), 1);
    let session = session.pick(card);
    session.assert_at_turn_menu(INV);
    assert_eq!(enemy_damage(&session), 1);
}

#[test]
fn no_enemy_at_her_location_means_no_offer() {
    let session = staged(agnes())
        .with_enemy(attacker(ENEMY, 0, 1).health(3).at(THERE))
        .session()
        .take_horror(INV, 1);

    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().investigators[&INV].horror(), 1);
    assert_eq!(enemy_damage(&session), 0);
}

/// *"(Limit once per phase.)"* — `glossary/Limits_and_Maximums.md`: *"Each
/// instance of an ability with such a limit may be initiated X times during
/// the designated period."* A second placement in the Investigation phase is
/// not offered; the enemy's horror attack in the Enemy phase of the same round
/// is.
#[test]
fn once_per_phase_refuses_a_second_fire_but_allows_a_later_phase_of_the_round() {
    // A deck to draw from at Upkeep, so the deck-out horror does not place a
    // fourth horror there.
    let session =
        board(agnes().deck([emergency_cache::CODE, emergency_cache::CODE])).take_horror(INV, 1);
    let card = agnes_card(&session);
    let session = session.pick(card.clone());
    assert_eq!(enemy_damage(&session), 1);
    let round = session.state().round;

    // Same phase: the placement lands, the reaction is not offered.
    let session = session.take_horror(INV, 1);
    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().investigators[&INV].horror(), 2);
    assert_eq!(enemy_damage(&session), 1, "second fire refused");

    // End the turn: the Enemy phase of the same round, where the engaged
    // enemy's attack places 1 horror on her.
    let session = session.take(&TurnAction::EndTurn);
    assert_eq!(session.state().round, round, "still the same round");
    assert_eq!(session.offered_at(&card), 1, "offered again in a new phase");
    assert_eq!(session.state().phase, Phase::Enemy);
    let session = session.pick(card);
    assert_eq!(session.state().investigators[&INV].horror(), 3);
    assert_eq!(
        enemy_damage(&session),
        2,
        "fired once more in the Enemy phase"
    );
}

/// An attack deals Agnes 1 damage and 1 horror, and she assigns the damage to
/// her Guard Dog 01021. The dog's *"When an enemy attack deals damage to Guard
/// Dog"* comes before the placement, so the deal's frame still holds the
/// assignment. Her own *"After 1 or more horror is placed"* comes after it, so
/// the frame holds nothing, while the attack's deal is still in progress.
#[test]
fn a_deal_holds_its_assignment_until_the_placement_and_nothing_after_it() {
    let session = staged(agnes().in_play([guard_dog::CODE]))
        .with_enemy(attacker(ENEMY, 1, 1).health(3).engaged_with(INV))
        .session()
        .take(&TurnAction::EndTurn);
    let dog = session.state().card(INV, guard_dog::CODE);
    let dogs_id = session.state().in_play(INV, guard_dog::CODE);
    let me = agnes_card(&session);
    let session = session.assign([
        (dog.clone(), Share::damage(1)),
        (me.clone(), Share::horror(1)),
    ]);

    assert_eq!(session.offered_at(&dog), 1, "the dog's reaction is offered");
    assert_eq!(
        common::assigned(&session),
        Assignment {
            investigator_horror: 1,
            asset_damage: [(dogs_id, 1)].into(),
            ..Assignment::default()
        }
    );
    assert_eq!(session.state().investigators[&INV].horror(), 0);

    let session = session.pick(dog);
    assert_eq!(session.offered_at(&me), 1, "Agnes's reaction is offered");
    assert_eq!(session.state().investigators[&INV].horror(), 1, "placed");
    assert_eq!(common::assigned(&session), Assignment::default());
}

/// *"\[elder_sign\] effect: +1 for each horror on Agnes Baker."* Willpower 5 vs
/// difficulty 5 with N horror on her succeeds by N.
#[test]
fn elder_sign_adds_one_per_horror_on_her() {
    for horror in [0_u8, 2] {
        let session = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_seat(agnes().harm(0, horror))
            .with_location(test_support::location(HERE))
            .with_chaos_bag(ChaosBag::new([ChaosToken::ElderSign]))
            .open_turn(INV)
            .session()
            .test_skill(INV, SkillKind::Willpower, 5)
            .commit(&[]);
        session.assert_at_turn_menu(INV);
        assert_event!(
            session.events(),
            Event::SkillTestSucceeded { margin, .. } if i16::from(*margin) == i16::from(horror)
        );
        assert_no_event!(session.events(), Event::SkillTestFailed { .. });
    }
}

/// *"(Limit once per phase.)"*, not once per turn: the next investigator's turn
/// is in the same Investigation phase, and horror placed on her there is not
/// offered.
#[test]
fn once_per_phase_refuses_a_second_fire_in_another_investigators_turn() {
    let session = staged(agnes())
        .with_seat(seat(2).at(HERE))
        .with_enemy(attacker(ENEMY, 0, 1).health(3).engaged_with(INV))
        .session()
        .take_horror(INV, 1);
    let card = agnes_card(&session);
    let session = session.pick(card).take(&TurnAction::EndTurn);
    session.assert_at_turn_menu(OTHER);
    assert_eq!(enemy_damage(&session), 1);

    let session = session.take_horror(INV, 1);
    session.assert_at_turn_menu(OTHER);
    assert_eq!(session.state().investigators[&INV].horror(), 2);
    assert_eq!(enemy_damage(&session), 1, "second fire refused");
}

/// The first attacker of the Enemy phase: 1 horror, so its attack fires her
/// reaction.
const FIRST: EnemyId = EnemyId(101);
/// An attacker still waiting when her reaction defeats it: 1 health.
const DOOMED: EnemyId = EnemyId(102);

/// Agnes at her turn menu, engaged with [`FIRST`], [`DOOMED`] and `others`
/// (each an attack of nothing), with a deck for Upkeep to draw from.
fn engaged_by(others: &[EnemyId]) -> TestSession {
    others
        .iter()
        .fold(
            staged(agnes().deck([emergency_cache::CODE, emergency_cache::CODE]))
                .with_enemy(attacker(FIRST, 0, 1).health(3).engaged_with(INV))
                .with_enemy(attacker(DOOMED, 0, 0).health(1).engaged_with(INV)),
            |board, id| board.with_enemy(attacker(*id, 0, 0).health(3).engaged_with(INV)),
        )
        .session()
}

/// End the turn, have [`FIRST`] attack, and fire her reaction at [`DOOMED`],
/// which is defeated while still waiting to attack.
fn first_attack_defeats_doomed(session: TestSession) -> TestSession {
    let session = session
        .take(&TurnAction::EndTurn)
        .pick(OptionTarget::Enemy(FIRST));
    let card = agnes_card(&session);
    let session = session.pick(card).pick(OptionTarget::Enemy(DOOMED));
    assert_event!(
        session.events(),
        Event::EnemyDefeated { enemy, .. } if *enemy == DOOMED
    );
    session
}

/// Appendix II 3.3: *"Each ready, engaged enemy makes an attack against the
/// investigator to which it is engaged."* An attacker defeated partway through
/// the loop is no longer engaged, so with it gone and no one else waiting, the
/// loop ends.
#[test]
fn a_waiting_attacker_her_reaction_defeats_makes_no_attack() {
    let session = engaged_by(&[]);
    let session = first_attack_defeats_doomed(session);

    assert_eq!(session.state().phase, Phase::Mythos, "the round ran on");
    assert_event!(
        session.events(),
        Event::EnemyExhausted { enemy } if *enemy == FIRST
    );
    assert_no_event!(
        session.events(),
        Event::EnemyExhausted { enemy } if *enemy == DOOMED
    );
}

/// Two more attackers, each an attack of nothing.
const THIRD: EnemyId = EnemyId(103);
const FOURTH: EnemyId = EnemyId(104);

/// With one attacker left after the defeat, it attacks without an order pick
/// naming the defeated one.
#[test]
fn the_one_attacker_left_after_her_reaction_attacks_without_an_order_pick() {
    let session = first_attack_defeats_doomed(engaged_by(&[THIRD]));

    assert_eq!(session.state().phase, Phase::Mythos, "the round ran on");
    assert_event!(
        session.events(),
        Event::EnemyExhausted { enemy } if *enemy == THIRD
    );
}

/// Appendix II 3.3: *"If an investigator is engaged with multiple enemies,
/// resolve their attacks in the order of the attacked investigator's
/// choosing."* The order pick offers the attackers still waiting, and the one
/// her reaction defeated is not among them.
#[test]
fn the_order_pick_after_her_reaction_offers_only_the_attackers_left() {
    let session = first_attack_defeats_doomed(engaged_by(&[THIRD, FOURTH]));

    let anchors: Vec<_> = session
        .prompt()
        .options
        .iter()
        .map(|option| option.target.clone())
        .collect();
    assert_eq!(
        anchors,
        [
            Some(OptionTarget::Enemy(THIRD)),
            Some(OptionTarget::Enemy(FOURTH))
        ]
    );
}
