//! Stubborn Detective 01103, a basic weakness enemy whose constant ability
//! blanks the text box of each investigator at his location.
//!
//! Runs against `cards::TEST_REGISTRY`, with one probe granter composed in for
//! the granted-ability case.
//!
//! Printed text (`data/arkhamdb-snapshot/pack/core/core.json`), verbatim:
//!
//! ```text
//! Prey - Bearer only.
//! Hunter.
//! While Stubborn Detective is at your location, treat your investigator as if
//! his or her printed text box were blank (except for [[Traits]]).
//! ```
//!
//! Fight 3, evade 2, health 2, damage 1, horror 0.
//!
//! Rulings (`data/arkhamdb-faq/core/01103.md`, <https://arkhamdb.com/card/01103>):
//! *"His static ability affects each investigator in his location (not just
//! the bearer)."* and *"Roland's ability can be used as normal after you
//! defeat this enemy."*
//!
//! `glossary/Blank.md`: *"Text and/or icons gained from another source are not
//! blanked."*
//!
//! Roland Banks 01001 is the investigator under test: *"\[reaction\] After you
//! defeat an enemy: Discover 1 clue at your location. (Limit once per round.)
//! / \[`elder_sign`\] effect: +1 for each clue on your location."*

use std::sync::LazyLock;

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, GrantTarget, InvestigatorTarget, SkillTestKind};
use cards::impls::{emergency_cache, roland_banks, stubborn_detective};
use cards::TEST_REGISTRY;
use game_core::card_registry::CardRegistry;
use game_core::engine::enumerate::{self, TurnAction};
use game_core::engine::{
    modified_value, ModifiedQuantity, ModifierTarget, OptionTarget, ReadContext, Registries,
};
use game_core::event::Event;
use game_core::scenario::ScenarioRegistry;
use game_core::state::{
    AbilityAddress, AbilitySource, ChaosBag, ChaosToken, EnemyId, GameState, GameStateBuilder,
    InvestigatorId, LocationId, Owner, SkillKind,
};
use game_core::test_support::{
    enemy, location, seat, MockRegistry, Printed, Seat, StagedEnemy, TestSession,
};

use game_core::{assert_event, assert_no_event};

// Emergency Cache 01088: filler for the decks, so no draw runs a deck out.

/// A location that grants Roland Banks a one-action activation, so a granted
/// ability can be told from a printed one. A probe of the grant primitive, not
/// a printed card (ADR 0016).
const GRANTS_ROLAND: &str = "GRANTS_ROLAND";

const INV: InvestigatorId = InvestigatorId(1);
const OTHER: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(1);
const THERE: LocationId = LocationId(2);
const C: LocationId = LocationId(3);
const D: LocationId = LocationId(4);
const DETECTIVE: EnemyId = EnemyId(50);
const GHOUL: EnemyId = EnemyId(60);

/// [`cards::TEST_REGISTRY`] with this file's probe granter layered over it.
fn cards() -> &'static CardRegistry {
    static CARDS: LazyLock<&'static CardRegistry> = LazyLock::new(|| {
        MockRegistry::new()
            .with_abilities(GRANTS_ROLAND, || {
                dsl::abilities![dsl::constant(dsl::grant(
                    GrantTarget::Card(roland_banks::CODE),
                    None,
                    dsl::abilities![dsl::activated(
                        1,
                        Vec::new(),
                        dsl::gain_resources(InvestigatorTarget::You, 1),
                    )],
                ))]
            })
            .over(&TEST_REGISTRY)
    });
    *CARDS
}

fn registries() -> Registries {
    Registries {
        cards: cards(),
        scenarios: &ScenarioRegistry::EMPTY,
    }
}

/// The printed Stubborn Detective at `at`, owned by `bearer`, ready. A test
/// that only needs his constant stages him exhausted, so nothing engages him
/// by accident: the constant reads where he is, not whether he is ready.
fn the_detective(at: LocationId, bearer: InvestigatorId) -> StagedEnemy<Printed> {
    enemy(DETECTIVE)
        .as_card(stubborn_detective::CODE)
        .owner(Owner::Investigator(bearer))
        .at(at)
}

/// A 1-health enemy Roland's Fight defeats on a `0` token.
fn a_ghoul() -> StagedEnemy {
    enemy(GHOUL).fight(1).health(1)
}

/// HERE and THERE, connected, two clues on each; a chaos bag of `token`.
fn two_rooms(token: ChaosToken) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE).clues(2).connections([THERE]))
        .with_location(location(THERE).clues(2).connections([HERE]))
        .with_chaos_bag(ChaosBag::new([token]))
}

/// Roland at HERE, engaged with the ghoul, Stubborn Detective at `detective_at`.
fn roland_engaged_with_a_ghoul(detective_at: LocationId) -> GameState {
    two_rooms(ChaosToken::Numeric(0))
        .with_seat(seat(INV.0).as_card(roland_banks::CODE).at(HERE))
        .with_enemy(a_ghoul().engaged_with(INV))
        .with_enemy(the_detective(detective_at, INV).exhausted())
        .open_turn(INV)
        .build()
}

/// `investigator` fights `enemy`, committing nothing.
fn fight(session: TestSession, investigator: InvestigatorId, enemy: EnemyId) -> TestSession {
    session
        .take(&TurnAction::Fight {
            investigator,
            enemy,
        })
        .commit(&[])
}

/// Roland's investigator card, as the target a reaction is offered on.
fn rolands_card(session: &TestSession, roland: InvestigatorId) -> OptionTarget {
    OptionTarget::CardInstance(
        session.state().investigators[&roland]
            .investigator_card
            .instance_id,
    )
}

/// A Willpower (3) test against difficulty 3 on the elder sign, committing
/// nothing. Roland's Willpower is 3, so the margin is whatever his elder sign
/// adds.
fn elder_sign_test(session: TestSession) -> TestSession {
    session.test_skill(INV, SkillKind::Willpower, 3).commit(&[])
}

// ---- the blank -------------------------------------------------------

/// **With the Detective at his location, Roland's reaction is not offered
/// after he defeats a different enemy.** The ghoul is defeated, and the
/// session comes straight back to the turn menu with no clue discovered.
#[test]
fn rolands_reaction_is_not_offered_with_the_detective_at_his_location() {
    let session = fight(
        TestSession::new(roland_engaged_with_a_ghoul(HERE), registries()),
        INV,
        GHOUL,
    );

    assert_event!(
        session.events(),
        Event::EnemyDefeated { enemy, .. } if *enemy == GHOUL
    );
    session.assert_at_turn_menu(INV);
    assert_no_event!(session.events(), Event::CluePlaced { .. });
}

/// The control: with the Detective in the next room, the same fight offers the
/// reaction.
#[test]
fn rolands_reaction_is_offered_with_the_detective_elsewhere() {
    let at_window = fight(
        TestSession::new(roland_engaged_with_a_ghoul(THERE), registries()),
        INV,
        GHOUL,
    );
    let card = rolands_card(&at_window, INV);
    let session = at_window.pick(card);

    assert_event!(
        session.events(),
        Event::CluePlaced { investigator, count: 1 } if *investigator == INV
    );
}

/// **His elder sign contributes nothing while blanked.** Two clues on his
/// location would make it `+2`; the test succeeds by 0.
#[test]
fn rolands_elder_sign_contributes_nothing_with_the_detective_at_his_location() {
    let session = elder_sign_test(
        two_rooms(ChaosToken::ElderSign)
            .with_seat(seat(INV.0).as_card(roland_banks::CODE).at(HERE))
            .with_enemy(the_detective(HERE, INV).exhausted())
            .open_turn(INV)
            .session(),
    );

    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 0, .. }
    );
}

/// Roland at HERE with the Detective, and `there_enemy` waiting at THERE.
fn roland_beside_the_detective(token: ChaosToken, there_enemy: Option<StagedEnemy>) -> TestSession {
    let mut builder = two_rooms(token)
        .with_seat(seat(INV.0).as_card(roland_banks::CODE).at(HERE))
        .with_enemy(the_detective(HERE, INV).exhausted());
    if let Some(enemy) = there_enemy {
        builder = builder.with_enemy(enemy.at(THERE));
    }
    builder.open_turn(INV).session()
}

fn move_to_there(session: TestSession) -> TestSession {
    session.take(&TurnAction::Move {
        investigator: INV,
        destination: THERE,
    })
}

/// **Once Roland moves away, his reaction works again.** The ghoul waiting in
/// the next room engages him as he enters, and defeating it offers the
/// reaction.
#[test]
fn once_roland_moves_away_his_reaction_is_offered_again() {
    let moved = move_to_there(roland_beside_the_detective(
        ChaosToken::Numeric(0),
        Some(a_ghoul()),
    ));
    assert_eq!(moved.state().engaged_investigator(GHOUL), Some(INV));

    let at_window = fight(moved, INV, GHOUL);
    let card = rolands_card(&at_window, INV);
    let session = at_window.pick(card);

    assert_event!(
        session.events(),
        Event::CluePlaced { investigator, count: 1 } if *investigator == INV
    );
}

/// **Once Roland moves away, his elder sign works again**: `+2` for the two
/// clues on his new location.
#[test]
fn once_roland_moves_away_his_elder_sign_works_again() {
    let session = elder_sign_test(move_to_there(roland_beside_the_detective(
        ChaosToken::ElderSign,
        None,
    )));

    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 2, .. }
    );
}

/// **A second investigator at the Detective's location is blanked too**, not
/// just his bearer (the ruling). The bearer is in the next room; Roland, at
/// the Detective's location, defeats a ghoul and is not offered his reaction.
#[test]
fn a_second_investigator_at_his_location_is_blanked_too() {
    let state = two_rooms(ChaosToken::Numeric(0))
        .with_seat(seat(INV.0).at(THERE).deck([emergency_cache::CODE]))
        .with_seat(seat(OTHER.0).as_card(roland_banks::CODE).at(HERE))
        .with_enemy(a_ghoul().engaged_with(OTHER))
        .with_enemy(the_detective(HERE, INV).exhausted())
        .open_turn(OTHER)
        .build();

    let session = fight(TestSession::new(state, registries()), OTHER, GHOUL);

    assert_event!(
        session.events(),
        Event::EnemyDefeated { enemy, .. } if *enemy == GHOUL
    );
    session.assert_at_turn_menu(OTHER);
    assert_no_event!(session.events(), Event::CluePlaced { .. });
}

/// **A granted ability on a blanked investigator still works.** HERE grants
/// Roland a one-action "gain 1 resource"; with the Detective beside him it is
/// still on the menu and still resolves.
#[test]
fn a_granted_ability_on_a_blanked_investigator_still_works() {
    let session = GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE).code(GRANTS_ROLAND).connections([THERE]))
        .with_seat(seat(INV.0).as_card(roland_banks::CODE).at(HERE))
        .with_enemy(the_detective(HERE, INV).exhausted())
        .open_turn(INV)
        .session();
    let activation = TurnAction::ActivateAbility {
        investigator: INV,
        source: AbilitySource::InPlay(
            session.state().investigators[&INV]
                .investigator_card
                .instance_id,
        ),
        address: AbilityAddress::Granted {
            granter: CardCode::new(GRANTS_ROLAND),
            ability: 0,
            sub: 0,
        },
    };
    assert!(enumerate::legal_actions(session.state(), cards()).contains(&activation));
    let before = session.state().investigators[&INV].resources;

    let session = session.take(&activation);

    assert_eq!(session.state().investigators[&INV].resources, before + 1);
}

/// **Skills, health, sanity and traits read unchanged while blanked.** They are
/// not text-box content the blank reaches: Roland's printed Combat 4,
/// Willpower 3, health 9 and sanity 5 read as printed beside the Detective, and
/// his traits are still *"Agency. Detective."*.
#[test]
fn skills_health_sanity_and_traits_read_unchanged_while_blanked() {
    let state = roland_engaged_with_a_ghoul(HERE);
    let read = |quantity| {
        modified_value(
            &state,
            cards(),
            ModifierTarget::Investigator(INV),
            quantity,
            ReadContext::DuringTest(SkillTestKind::Plain),
        )
        .total()
    };

    assert_eq!(read(ModifiedQuantity::Skill(SkillKind::Combat)), 4);
    assert_eq!(read(ModifiedQuantity::Skill(SkillKind::Willpower)), 3);
    assert_eq!(read(ModifiedQuantity::MaxHealth), 9);
    assert_eq!(read(ModifiedQuantity::MaxSanity), 5);
    let card = &state.investigators[&INV].investigator_card.code;
    assert_eq!(
        cards()
            .metadata_for(card)
            .expect("Roland in the corpus")
            .traits,
        vec!["Agency".to_owned(), "Detective".to_owned()]
    );
}

/// **Roland's reaction is offered after he defeats the Detective himself** (the
/// ruling). The Detective has left play before the after-window is scanned, so
/// nothing blanks Roland by then. He is engaged with Roland and one damage from
/// defeat.
#[test]
fn rolands_reaction_is_offered_after_he_defeats_the_detective() {
    let state = two_rooms(ChaosToken::Numeric(0))
        .with_seat(seat(INV.0).as_card(roland_banks::CODE).at(HERE))
        .with_enemy(the_detective(HERE, INV).damage(1).engaged_with(INV))
        .open_turn(INV)
        .build();

    let at_window = fight(TestSession::new(state, registries()), INV, DETECTIVE);
    assert_event!(
        at_window.events(),
        Event::EnemyDefeated { enemy, .. } if *enemy == DETECTIVE
    );
    let card = rolands_card(&at_window, INV);
    let session = at_window.pick(card);

    assert_event!(
        session.events(),
        Event::CluePlaced { investigator, count: 1 } if *investigator == INV
    );
}

// ---- bearer only -----------------------------------------------------

/// **Drawn by its bearer, it spawns engaged with them.** It prints no Spawn
/// instruction, so `glossary/Spawn.md`: *"If the enemy does not have a "Spawn
/// –" instruction, the investigator drawing the enemy spawns it engaged with
/// him/her, unless it is aloof."*
#[test]
fn drawn_by_its_bearer_it_spawns_engaged_with_them() {
    let session = GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE))
        .with_seat(
            seat(INV.0)
                .at(HERE)
                .deck([stubborn_detective::CODE, emergency_cache::CODE]),
        )
        .open_turn(INV)
        .session()
        .take(&TurnAction::Draw { investigator: INV });

    session.assert_at_turn_menu(INV);
    let mut found = session
        .state()
        .enemies
        .values()
        .filter(|e| e.code == stubborn_detective::CODE);
    let detective = found.next().expect("Stubborn Detective is in play");
    assert!(found.next().is_none(), "one Stubborn Detective");
    assert_eq!(detective.current_location, Some(HERE));
    assert_eq!(
        session.state().engaged_investigator(detective.id),
        Some(INV)
    );
    assert_eq!(detective.owner, Owner::Investigator(INV));
}

/// The line `HERE - THERE - C - D`, the Detective ready at THERE beside the
/// other investigator, his bearer two steps away at D. The other investigator
/// has the round's last turn open, the bearer having taken theirs.
fn hunting(bearer: Seat, other: Seat) -> TestSession {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE).connections([THERE]))
        .with_location(location(THERE).connections([HERE, C]))
        .with_location(location(C).connections([THERE, D]))
        .with_location(location(D).connections([C]))
        .with_seat(
            bearer
                .at(D)
                .deck([emergency_cache::CODE, emergency_cache::CODE]),
        )
        .with_seat(
            other
                .at(THERE)
                .deck([emergency_cache::CODE, emergency_cache::CODE]),
        )
        .with_enemy(the_detective(THERE, INV))
        .turns_taken([INV])
        .open_turn(OTHER)
        .session()
}

/// **It hunts only its bearer.** In the Enemy phase it ignores the
/// investigator beside it, steps toward its farther bearer, and engages no
/// one.
#[test]
fn in_the_enemy_phase_it_hunts_only_its_bearer() {
    let session = hunting(seat(INV.0), seat(OTHER.0)).take(&TurnAction::EndTurn);

    assert_event!(
        session.events(),
        Event::EnemyMoved { enemy, to } if *enemy == DETECTIVE && *to == C
    );
    assert_no_event!(session.events(), Event::EnemyEngaged { .. });
    let detective = &session.state().enemies[&DETECTIVE];
    assert_eq!(detective.current_location, Some(C));
    assert_eq!(session.state().engaged_investigator(detective.id), None);
}
