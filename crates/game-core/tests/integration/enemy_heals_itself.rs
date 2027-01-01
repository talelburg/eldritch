//! A Forced ability that heals the enemy it is on, at the end of the round.
//!
//! `glossary/Ability.md`: *"If a forced ability does not have the potential to
//! change the game state, the ability does not initiate."*

use std::sync::LazyLock;

use card_dsl::dsl::{self, EnemyTarget, EventPattern, EventTiming};
use game_core::engine::{OptionTarget, Registries};
use game_core::event::Event;
use game_core::scenario::ScenarioRegistry;
use game_core::state::{EnemyId, GameStateBuilder, LocationId, Phase};
use game_core::test_support::{enemy, location, seat, BoardLookup as _, MockRegistry, TestSession};
use game_core::{assert_event, assert_no_event};

const HERE: LocationId = LocationId(10);
const FOE: EnemyId = EnemyId(5);

/// An enemy that heals 2 damage from itself at the end of the round.
const HEALER: &str = "_ehi_healer";

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_abilities(HEALER, || {
                dsl::abilities![dsl::forced_on_event(
                    EventPattern::RoundEnded,
                    EventTiming::At,
                    dsl::heal_enemy(EnemyTarget::ThisEnemy, 2),
                )]
            })
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// The round ends with `damage` on the healer. In interactive play a Forced
/// ability that initiates waits for its "Resolve".
fn round_end_with(damage: u8) -> TestSession {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE))
        .with_enemy(enemy(FOE).code(HEALER).health(5).damage(damage).at(HERE))
        .with_interactive_acknowledge(true)
        .ending_upkeep_phase()
        .session()
}

#[test]
fn a_damaged_enemy_heals_itself() {
    let waiting = round_end_with(3);
    assert_eq!(waiting.offered_targets(), [Some(OptionTarget::Enemy(FOE))]);

    let session = waiting.pick(OptionTarget::Enemy(FOE));
    assert_eq!(session.state().enemy(FOE).damage, 1);
    assert_event!(
        session.events(),
        Event::EnemyHealed {
            enemy: FOE,
            amount: 2,
            new_damage: 1
        }
    );
}

#[test]
fn an_undamaged_enemys_heal_does_not_initiate() {
    let session = round_end_with(0);
    assert_eq!(session.state().phase, Phase::Mythos, "nothing was asked");
    assert_no_event!(session.events(), Event::EnemyHealed { .. });
}
