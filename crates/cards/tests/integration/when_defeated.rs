//! *"When … is defeated"* abilities, and who is still there for them.
//!
//! An enemy's defeat is announced while it is in play: its `when` cell is
//! walked, and only then does everyone that moment defeats leave together (ADR
//! 0008). `glossary/Nested_Sequences.md` plays the case, with Goat Spawn 01180's
//! *"**Forced** - When Goat Spawn is defeated: Each investigator at this location
//! takes 1 horror."*: *"Before resolving the Goat Spawn’s defeat, Agnes deals 1
//! damage to the Ghoul Minion engaged with her."*
//!
//! Goat Spawn is not implemented (#1688), so two probe enemies stand in. Each
//! narrows on its own printed code, since no pattern means *this* enemy yet.

use std::sync::LazyLock;

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, EventPattern, EventTiming};
use cards::impls::{agnes_baker, dynamite_blast, guard_dog, roland_banks};
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{OptionTarget, Registries};
use game_core::event::{Event, TraumaKind};
use game_core::state::{
    ChaosBag, ChaosToken, EliminationCause, EnemyId, GameStateBuilder, InvestigatorId, LocationId,
};
use game_core::test_support::{
    self, damage, enemy, location, seat, BoardLookup as _, MockRegistry, Printed, Seat, Share,
    StagedEnemy, TestSession,
};
use game_core::{assert_event_count, assert_event_sequence, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const INV2: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const ELSEWHERE: LocationId = LocationId(11);
/// The probe enemies, 3 health each.
const SPAWN: EnemyId = EnemyId(100);
const OTHER_SPAWN: EnemyId = EnemyId(101);
/// An enemy that outlives every test here, for Agnes's reaction to hit.
const BYSTANDER: EnemyId = EnemyId(102);

const SPAWN_CODE: CardCode = CardCode::from_static("_wd_spawn");
const OTHER_SPAWN_CODE: CardCode = CardCode::from_static("_wd_other_spawn");
const HORROR_HERE: &str = "_wd:horror-here";

/// *"Forced - When this enemy is defeated: Each investigator at this location
/// takes 1 horror."*, on the enemy printed as `this`.
fn horror_when_defeated(this: CardCode) -> Vec<Ability> {
    vec![dsl::forced_on_event(
        EventPattern::EnemyDefeated {
            by_controller: false,
            code: Some(this),
        },
        EventTiming::When,
        dsl::native(HORROR_HERE),
    )]
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_abilities(SPAWN_CODE, || horror_when_defeated(SPAWN_CODE))
            .with_abilities(OTHER_SPAWN_CODE, || horror_when_defeated(OTHER_SPAWN_CODE))
            .with_native_effect(HORROR_HERE, test_support::horror_to_each_at_this_enemy)
            .over(TEST_REGISTRIES.cards),
        scenarios: TEST_REGISTRIES.scenarios,
    });
    *REGISTRIES
}

/// A probe enemy at [`HERE`], engaged with nobody, so a play provokes no
/// attack from it.
fn spawn(id: EnemyId) -> StagedEnemy {
    let code = if id == SPAWN {
        SPAWN_CODE
    } else {
        OTHER_SPAWN_CODE
    };
    enemy(id).code(code).health(3).at(HERE)
}

/// [`HERE`] and [`ELSEWHERE`], in `INV`'s turn, with a bag that makes every
/// test pass or fail on skill alone.
fn board() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE).clues(1))
        .with_location(location(ELSEWHERE))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
}

/// Agnes Baker 01004 (6 health, 8 sanity) at [`HERE`], as `id`.
fn agnes(id: InvestigatorId) -> Seat<Printed> {
    seat(id.0).as_card(agnes_baker::CODE).at(HERE)
}

/// Roland Banks 01001 (9 health, 5 sanity) at [`HERE`], as `id`.
fn roland(id: InvestigatorId) -> Seat<Printed> {
    seat(id.0).as_card(roland_banks::CODE).at(HERE)
}

fn card(s: &TestSession, investigator: InvestigatorId) -> OptionTarget {
    s.state().investigators[&investigator].card_anchor()
}

/// `INV` fights [`SPAWN`], which dies of it.
fn fight(s: TestSession) -> TestSession {
    s.take(&TurnAction::Fight {
        investigator: INV,
        enemy: SPAWN,
    })
    .commit(&[])
}

/// Check that `enemies` are in play at their limit, and that nothing has been
/// defeated.
#[track_caller]
fn assert_waiting_to_be_defeated(s: &TestSession, enemies: &[EnemyId]) {
    for &id in enemies {
        let enemy = s.state().enemy(id);
        assert_eq!(enemy.damage, enemy.max_health, "{enemy:?}");
    }
    assert_no_event!(s.events(), Event::EnemyDefeated { .. });
    assert_no_event!(s.events(), Event::InvestigatorEliminated { .. });
}

#[test]
fn a_fought_enemys_when_defeated_horror_resolves_before_it_leaves_play() {
    let s = fight(
        board()
            .with_seat(roland(INV))
            .with_seat(agnes(INV2))
            .with_enemy(spawn(SPAWN).damage(2))
            .with_enemy(enemy(BYSTANDER).health(5).at(HERE))
            .session(),
    );

    // Agnes reacts to the horror while the enemy is still there.
    assert_eq!(s.offered_at(&card(&s, INV2)), 1, "{:?}", s.prompt());
    let horror = |id| s.state().investigators[&id].horror();
    assert_eq!((horror(INV), horror(INV2)), (1, 1));
    assert_waiting_to_be_defeated(&s, &[SPAWN]);

    let agnes = card(&s, INV2);
    let s = s.pick(agnes).pick(OptionTarget::Enemy(BYSTANDER));
    assert_event_sequence!(
        s.events(),
        Event::EnemyDamaged {
            enemy: BYSTANDER,
            ..
        },
        Event::EnemyDefeated { enemy: SPAWN, .. },
    );
    // Then Roland's "After you defeat an enemy".
    assert_eq!(s.offered_at(&card(&s, INV)), 1, "{:?}", s.prompt());
    assert!(!s.state().enemies.contains_key(&SPAWN));
}

/// The Rules Reference's example: an attack of opportunity damages Roland's
/// Guard Dog 01021, whose *"\[reaction\] When an enemy attack deals damage to
/// Guard Dog: Deal 1 damage to the attacking enemy."* kills the attacker.
/// *"Before resolving the damage dealt to the Guard Dog, 1 horror is dealt to
/// each investigator at the location"*.
#[test]
fn an_enemy_a_guard_dog_kills_deals_its_horror_before_it_leaves_play() {
    let s = board()
        .with_seat(roland(INV).in_play([guard_dog::CODE]))
        .with_seat(agnes(INV2))
        .with_enemy(
            enemy(SPAWN)
                .code(SPAWN_CODE)
                .health(3)
                .damage(2)
                .attack_damage(1)
                .engaged_with(INV),
        )
        .with_enemy(enemy(BYSTANDER).health(5).at(HERE))
        .session();
    let dog = s.state().card(INV, guard_dog::CODE);
    let (me, agnes) = (card(&s, INV), card(&s, INV2));

    let s = s
        .take(&TurnAction::Resource { investigator: INV })
        .assign([(dog.clone(), Share::damage(1))])
        .pick(dog.clone())
        // Roland keeps the horror off the dog, which has 1 sanity.
        .assign([(me.clone(), Share::horror(1))]);
    assert_eq!(s.offered_at(&agnes), 1, "{:?}", s.prompt());
    assert_waiting_to_be_defeated(&s, &[SPAWN]);

    let s = s.pick(agnes).pick(OptionTarget::Enemy(BYSTANDER));
    assert_eq!(s.offered_at(&me), 1, "{:?}", s.prompt());
    let on_the_dog = |s: &TestSession| {
        let dog = s.state().card_in_play(INV, guard_dog::CODE);
        dog.accumulated_damage
    };
    assert_eq!(on_the_dog(&s), 0, "the deal it reacted to still waits");

    let s = s.pick(me);
    s.assert_at_turn_menu(INV);
    assert_eq!(on_the_dog(&s), 1);
}

/// One blast kills both probes. The lead orders their two abilities, and
/// neither enemy has left play while either resolves.
#[test]
fn neither_of_two_blasted_enemies_has_left_play_while_the_others_ability_resolves() {
    let s = board()
        .with_seat(agnes(INV).hand([dynamite_blast::CODE]))
        .with_enemy(spawn(SPAWN))
        .with_enemy(spawn(OTHER_SPAWN))
        .with_enemy(enemy(BYSTANDER).health(9).at(HERE))
        .session()
        .play(INV, dynamite_blast::CODE)
        .pick(OptionTarget::Enemy(OTHER_SPAWN));
    let me = card(&s, INV);
    assert_eq!(s.offered_at(&me), 1, "{:?}", s.prompt());
    assert_waiting_to_be_defeated(&s, &[SPAWN, OTHER_SPAWN]);

    // "Limit once per phase", so passing keeps it for the second horror.
    let s = s.skip().pick(OptionTarget::Enemy(SPAWN));
    assert_eq!(s.offered_at(&me), 1, "{:?}", s.prompt());
    assert_eq!(s.state().investigators[&INV].horror(), 2);
    assert_waiting_to_be_defeated(&s, &[SPAWN, OTHER_SPAWN]);

    let s = s.skip();
    s.assert_at_turn_menu(INV);
    assert_event_count!(s.events(), 2, Event::EnemyDefeated { .. });
}

/// Agnes's reaction may hit the dying enemy itself. It is defeated once.
#[test]
fn an_enemy_damaged_again_while_its_defeat_is_pending_is_defeated_once() {
    let s = board()
        .with_seat(agnes(INV).hand([dynamite_blast::CODE]))
        .with_enemy(spawn(SPAWN))
        .with_enemy(enemy(BYSTANDER).health(9).at(HERE))
        .session()
        .play(INV, dynamite_blast::CODE);
    let me = card(&s, INV);
    let s = s.pick(me).pick(OptionTarget::Enemy(SPAWN));

    s.assert_at_turn_menu(INV);
    assert_event_count!(s.events(), 1, Event::EnemyDefeated { .. });
    assert_event_count!(s.events(), 1, Event::HorrorPlacedOnInvestigator { .. });
    assert!(!s.state().enemies.contains_key(&SPAWN));
}

/// The blast brings Agnes to her health and the enemy's horror then brings her
/// to her sanity. She is still there to take it and to react to it. She is
/// defeated once, with the enemy, by the damage: `glossary/Defeat.md`, *"an
/// investigator that is defeated by taking damage equal to his or her health
/// suffers 1 physical trauma."*
#[test]
fn agnes_at_her_limit_reacts_to_the_horror_and_is_then_defeated_by_the_blast() {
    let s = board()
        .with_seat(agnes(INV).hand([dynamite_blast::CODE]).harm(3, 7))
        .with_seat(seat(2).at(ELSEWHERE))
        .with_enemy(spawn(SPAWN))
        .with_enemy(enemy(BYSTANDER).health(9).at(HERE))
        .session()
        .play(INV, dynamite_blast::CODE);

    let me = card(&s, INV);
    assert_eq!(s.offered_at(&me), 1, "{:?}", s.prompt());
    let on = &s.state().investigators[&INV];
    assert_eq!((on.damage(), on.horror()), (6, 8));
    assert_waiting_to_be_defeated(&s, &[SPAWN]);

    let s = s.pick(me).pick(OptionTarget::Enemy(BYSTANDER));
    s.assert_at_turn_menu(INV2);
    assert_event_sequence!(
        s.events(),
        Event::EnemyDamaged {
            enemy: BYSTANDER,
            amount: 1,
            ..
        },
        Event::EnemyDefeated { enemy: SPAWN, .. },
        Event::InvestigatorEliminated {
            investigator: INV,
            cause: EliminationCause::Damage
        },
        Event::TraumaSuffered {
            investigator: INV,
            kind: TraumaKind::Physical,
            amount: 1
        },
    );
    assert_event_count!(s.events(), 1, Event::InvestigatorEliminated { .. });
    assert_event_count!(s.events(), 1, Event::TraumaSuffered { .. });
}

/// The fight's kill brings nobody to their limit. The horror brings Agnes to
/// hers, so she is defeated by it, in its own moment.
#[test]
fn an_investigator_only_the_horror_defeats_is_out_before_the_enemy_is() {
    let s = fight(
        board()
            .with_seat(roland(INV))
            .with_seat(seat(2).at(HERE).harm(0, 7))
            .with_enemy(spawn(SPAWN).damage(2))
            .session(),
    );

    assert_event_sequence!(
        s.events(),
        Event::InvestigatorEliminated {
            investigator: INV2,
            cause: EliminationCause::Horror
        },
        Event::TraumaSuffered {
            investigator: INV2,
            kind: TraumaKind::Mental,
            amount: 1
        },
        Event::EnemyDefeated { enemy: SPAWN, .. },
    );
    assert_event_count!(s.events(), 1, Event::InvestigatorEliminated { .. });
    assert_event_count!(s.events(), 1, Event::TraumaSuffered { .. });
}

/// Agnes blasts herself and a probe enemy, giving her Guard Dog (3 health, 1
/// sanity), which holds 2 damage, the third, and herself the rest. Then the
/// enemy's horror is hers to assign.
fn blast_agnes_and_her_dog(already_on_her: u8) -> TestSession {
    let s = board()
        .with_seat(
            agnes(INV)
                .hand([dynamite_blast::CODE])
                .harm(already_on_her, 0)
                .in_play([(guard_dog::CODE, damage(2))]),
        )
        .with_seat(seat(2).at(ELSEWHERE))
        .with_enemy(spawn(SPAWN))
        .session()
        .play(INV, dynamite_blast::CODE);
    let (dog, me) = (s.state().card(INV, guard_dog::CODE), card(&s, INV));
    let s = s.assign([(dog, Share::damage(1)), (me, Share::damage(2))]);
    assert_waiting_to_be_defeated(&s, &[SPAWN]);
    s
}

/// A Guard Dog at its health is still there to take the horror, and leaves play
/// with everyone else the blast defeats: with Agnes, out of the game
/// (`glossary/Elimination.md`: *"The cards he or she controls in play … are
/// removed from the game."*).
#[test]
fn a_dog_at_its_limit_soaks_the_horror_and_leaves_the_game_with_agnes() {
    let s = blast_agnes_and_her_dog(4);
    let dog = s.state().card(INV, guard_dog::CODE);
    let s = s.assign([(dog, Share::horror(1))]);

    s.assert_at_turn_menu(INV2);
    assert_event_sequence!(
        s.events(),
        Event::EnemyDefeated { enemy: SPAWN, .. },
        Event::InvestigatorEliminated { investigator: INV, .. },
        Event::CardRemovedFromGame { code, .. } if *code == guard_dog::CODE,
    );
    let agnes = &s.state().investigators[&INV];
    assert_eq!(agnes.horror(), 0);
    assert!(agnes.removed_from_game.contains(&guard_dog::CODE));
    assert_no_event!(s.events(), Event::CardDiscarded { code, .. } if *code == guard_dog::CODE);
}

/// The same with Agnes short of her limit: the dog goes to her discard pile,
/// once, after the enemy.
#[test]
fn a_dog_at_its_limit_soaks_the_horror_and_is_then_discarded() {
    let s = blast_agnes_and_her_dog(0);
    let dog = s.state().card(INV, guard_dog::CODE);
    let s = s.assign([(dog, Share::horror(1))]);

    s.assert_at_turn_menu(INV);
    assert_event_sequence!(
        s.events(),
        Event::EnemyDefeated { enemy: SPAWN, .. },
        Event::CardDiscarded { code, .. } if *code == guard_dog::CODE,
    );
    let agnes = &s.state().investigators[&INV];
    assert_eq!((agnes.damage(), agnes.horror()), (2, 0));
    assert_eq!(agnes.discard, [guard_dog::CODE, dynamite_blast::CODE]);
}
