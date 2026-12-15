use super::*;
use card_dsl::dsl::{EventPattern, EventTiming};

use crate::engine::enumerate::TurnAction;
use crate::engine::Registries;
use crate::scenario::ScenarioRegistry;
use crate::state::{ChaosBag, ChaosToken};
use crate::test_support::{TestSession, TEST_REGISTRIES};

const INV: InvestigatorId = InvestigatorId(1);
const ENEMY: EnemyId = EnemyId(100);

/// `[reaction]` when its controller would discover clues: gain 1 resource. It
/// exists only to open a `when` window on a discovery; no test takes it.
const WHEN_DISCOVERY_REACTION: &str = "_le_when_discovery_reaction";

/// The test registry, plus [`WHEN_DISCOVERY_REACTION`].
const PROBES: CardRegistry = CardRegistry {
    metadata_for: test_support::metadata_for_test_inv,
    abilities_for: probe_abilities_for,
    ..CardRegistry::EMPTY
};

fn probe_abilities_for(code: &CardCode) -> Option<Vec<Ability>> {
    (code.as_str() == WHEN_DISCOVERY_REACTION).then(|| {
        vec![dsl::reaction_on_event(
            EventPattern::DiscoverClues,
            EventTiming::When,
            dsl::gain_resources(InvestigatorTarget::You, 1),
        )]
    })
}

/// Investigator 1's open turn at [`HERE`], with an enemy engaged with them to
/// fight and a bag that can be drawn from.
fn turn() -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).clues(2))
        .with_seat(seat(1).at(HERE))
        .with_enemy(enemy(ENEMY.0).at(HERE).engaged_with(INV))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}

/// `Effect::Cancel` cancels the condition whose `when` cell is open: resolved
/// while the `when` window on a discovery is offered, the discovery is
/// prevented and the clues stay at the location. The reaction still pending
/// in that window references a condition that is no longer happening, so it is
/// withdrawn with it (Dodge 01023's ruling, at
/// <https://arkhamdb.com/card/01023>: *"If the attacking enemy has a **Forced**
/// ability that says "When attacks" or "After attacks", that ability does not
/// trigger if an attack is Dodged."*) and the session is back at the turn
/// menu the discovery was fired from.
#[test]
fn cancel_effect_cancels_the_condition_in_its_when_cell() {
    let session = GameStateBuilder::new()
        .with_registries(Registries {
            cards: &PROBES,
            scenarios: &ScenarioRegistry::EMPTY,
        })
        .with_location(location(HERE).clues(2))
        .with_seat(seat(1).at(HERE).in_play([WHEN_DISCOVERY_REACTION]))
        .open_turn(INV)
        .session()
        .fire_at(TimingEvent::DiscoverClues {
            investigator: INV,
            location: HERE,
            count: 1,
        });
    assert_eq!(session.timing_cell(), Some(EventTiming::When));
    assert_eq!(session.prompt().options.len(), 1, "the reaction is offered");

    let session = session.resolve(INV, &Effect::Cancel);

    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().locations[&HERE].clues, 2);
    assert_eq!(session.state().investigators[&INV].clues, 0);
    assert_no_event!(session.events(), Event::CluePlaced { .. });
}

/// `Effect::BoostAttackDamage` accumulates onto the in-flight test's
/// `bonus_attack_damage`; repeated applications stack. A no-op with no
/// in-flight test.
#[test]
fn boost_attack_damage_accumulates_on_in_flight_test() {
    // No in-flight test: a clean no-op (no panic, nothing to mutate).
    let session = turn().resolve(INV, &dsl::boost_attack_damage(1));
    session.assert_at_turn_menu(INV);

    let session = session
        .take(&TurnAction::Fight {
            investigator: INV,
            enemy: ENEMY,
        })
        .resolve(INV, &dsl::boost_attack_damage(1))
        .resolve(INV, &dsl::boost_attack_damage(1));

    assert_eq!(
        session
            .state()
            .current_skill_test()
            .unwrap()
            .bonus_attack_damage,
        2,
        "two BoostAttackDamage(1) applications should stack to 2"
    );
}

/// `Effect::DiscoverAdditionalClues` accumulates onto the in-flight test's
/// `bonus_clues_discovered`; repeated applications stack (two copies of
/// Deduction 01039 committed to one investigation). A no-op with no
/// in-flight test.
#[test]
fn discover_additional_clues_accumulates_on_in_flight_test() {
    // No in-flight test: a clean no-op (no panic, nothing to mutate).
    let session = turn().resolve(INV, &dsl::discover_additional_clues(1));
    session.assert_at_turn_menu(INV);

    let session = session
        .take(&TurnAction::Investigate { investigator: INV })
        .resolve(INV, &dsl::discover_additional_clues(1))
        .resolve(INV, &dsl::discover_additional_clues(1));

    assert_eq!(
        session
            .state()
            .current_skill_test()
            .unwrap()
            .bonus_clues_discovered,
        2,
        "two DiscoverAdditionalClues(1) applications should stack to 2"
    );
}

/// `Effect::DrawCards` moves `count` cards deck→hand for the resolved
/// target and emits `CardsDrawn`; `count == 0` is a no-op.
#[test]
fn draw_cards_effect_draws_for_target() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).deck(["d1", "d2", "d3"]))
        .open_turn(INV)
        .session()
        .resolve(INV, &dsl::draw_cards(InvestigatorTarget::You, 2u8));

    session.assert_at_turn_menu(INV);
    let inv_after = &session.state().investigators[&INV];
    assert_eq!(inv_after.hand.len(), 2, "two cards moved into hand");
    assert_eq!(inv_after.deck.len(), 1, "two cards left the deck");
    assert_event!(session.events(), Event::CardsDrawn { count: 2, .. });

    // count == 0 → clean no-op (no further draw, no event).
    let result = session
        .resolve(INV, &dsl::draw_cards(InvestigatorTarget::You, 0u8))
        .finish();
    assert_eq!(result.state.investigators[&INV].hand.len(), 2);
    assert!(result.events.is_empty(), "{:?}", result.events);
}

#[test]
fn attach_self_to_location_rejects_with_no_pending_event() {
    turn().assert_rejects(|s| s.resolve(INV, &Effect::AttachSelfToLocation));
}

#[test]
fn put_into_threat_area_with_clues_seeds_the_placed_instance() {
    let session = turn().resolve_in(
        EvalContext::for_revelation(INV, Owner::Investigator(INV)),
        &dsl::put_into_threat_area_with_clues("01007", 3),
    );

    session.assert_at_turn_menu(INV);
    let placed = session.state().investigators[&INV]
        .threat_area
        .iter()
        .find(|c| c.code.as_str() == "01007")
        .expect("Cover Up placed in threat area");
    assert_eq!(placed.clues, 3, "Cover Up enters with 3 clues");
}

/// The card a Revelation puts into play is the revealed card, so it takes the
/// revealed card's owner — whichever deck it was revealed from.
#[test]
fn put_into_threat_area_records_the_revealed_cards_owner() {
    for owner in [Owner::Investigator(INV), Owner::EncounterDeck] {
        let session = turn().resolve_in(
            EvalContext::for_revelation(INV, owner),
            &dsl::put_into_threat_area("01164"),
        );

        session.assert_at_turn_menu(INV);
        assert_eq!(
            session.state().investigators[&INV].threat_area[0].owner,
            owner
        );
    }
}

/// Outside a Revelation nothing says who owns the card, and an owner is never
/// guessed: the effect rejects rather than minting an ownerless instance.
#[test]
fn put_into_threat_area_outside_a_revelation_rejects() {
    // `assert_rejects` holds the state byte-identical: the threat area stays
    // empty.
    turn().assert_rejects(|s| s.resolve(INV, &dsl::put_into_threat_area("01164")));
}

/// `Effect::Disengage` disengages the enemy from the effect's controller only:
/// an enemy engaged with someone else stays engaged with them (Elusive 01050's
/// *"Disengage from each enemy engaged with you"* is the controller's).
#[test]
fn disengage_leaves_an_enemy_engaged_with_another_investigator_engaged() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE))
        .with_seat(seat(2).at(HERE))
        .with_enemy(enemy(ENEMY.0).at(HERE).engaged_with(InvestigatorId(2)))
        .open_turn(INV)
        .session();
    let mut bound = ctx(1);
    bound.set_each(EachBinding::Enemy(ENEMY));

    let session = session.resolve_in(bound, &dsl::disengage(EnemyTarget::Each));

    session.assert_at_turn_menu(INV);
    assert_eq!(
        session.state().enemies[&ENEMY].engaged_with,
        Some(InvestigatorId(2)),
        "still engaged with investigator 2",
    );
    assert_no_event!(session.events(), Event::EnemyDisengaged { .. });
}
