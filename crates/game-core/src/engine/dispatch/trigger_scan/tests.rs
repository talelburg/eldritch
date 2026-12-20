use super::*;
use crate::state::{Assignment, CardInstanceId, DefeatedEnemy, Defeats, EnemyId, LocationId};
use crate::test_support;

fn enemy_attacks(inv: InvestigatorId) -> TimingEvent {
    TimingEvent::EnemyAttacks {
        enemy: EnemyId(1),
        investigator: inv,
    }
}

/// The pattern↔condition pairings, which are **timing-free**:
/// `trigger_matches` takes no timing, so a card pairs with its
/// condition identically in all three cells and the cell filtering happens
/// in the scans. Deleting the `When` whitelist is what makes an
/// `after`-an-enemy-attacks ability declarable at all.
#[test]
fn a_pattern_pairs_with_its_condition_in_every_cell() {
    let inv = InvestigatorId(1);
    let discover = TimingEvent::DiscoverClues {
        investigator: inv,
        location: LocationId(2),
        count: 1,
    };
    // EnemyAttacks ↔ EnemyAttacks — Dodge 01023 (`when`) and any
    // `at`/`after` ability on the same condition.
    assert!(trigger_matches(
        &enemy_attacks(inv),
        &EventPattern::EnemyAttacks {
            attacker: AttackerScope::Any,
            target: TargetScope::Any,
        },
        inv,
    ));
    // DiscoverClues ↔ DiscoverClues — Cover Up 01007.
    assert!(trigger_matches(
        &discover,
        &EventPattern::DiscoverClues,
        inv
    ));
    // A condition still only matches its own pattern.
    assert!(!trigger_matches(
        &enemy_attacks(inv),
        &EventPattern::DiscoverClues,
        inv,
    ));
}

#[test]
fn round_ended_matches_its_own_pattern_board_scoped() {
    let lead = InvestigatorId(1);
    // RoundEnded ↔ RoundEnded — act 01109's group advance.
    // Board-scoped: matches regardless of the candidate's controller.
    assert!(trigger_matches(
        &TimingEvent::RoundEnded,
        &EventPattern::RoundEnded,
        lead,
    ));
    assert!(trigger_matches(
        &TimingEvent::RoundEnded,
        &EventPattern::RoundEnded,
        InvestigatorId(2),
    ));
    // Another condition's pattern still does not match it.
    assert!(!trigger_matches(
        &TimingEvent::RoundEnded,
        &EventPattern::EnemyAttacks {
            attacker: AttackerScope::Any,
            target: TargetScope::Any,
        },
        lead,
    ));
}

/// An [`Assignment`](crate::state::Assignment) giving 1 damage to `inst` —
/// the shape a `DamageDealt` event carries when that card is a soaker.
fn assignment_damaging(inst: CardInstanceId) -> Assignment {
    let mut assignment = Assignment::default();
    assignment.asset_damage.insert(inst, 1);
    assignment
}

/// Direct `trigger_matches` coverage for the `EnemyAttackDamagedSelf` soak
/// pairing (Guard Dog 01021). The instance-level scoping (only an
/// asset the assignment gives damage to fires) is the source's half of the
/// matcher, `scope_matches`, and is exercised end-to-end in
/// `crates/cards/tests/integration/guard_dog_soak.rs` (which names the real registry);
/// what *this* layer owns is the card's narrowing to an enemy
/// **attack**.
#[test]
fn soak_event_matches_only_the_self_soak_pattern() {
    let controller = InvestigatorId(1);
    let soak = TimingEvent::DamageDealt {
        deal: test_support::deal_to_one(
            DamageSource::EnemyAttack { enemy: EnemyId(1) },
            controller,
            assignment_damaging(CardInstanceId(7)),
        ),
    };
    // The soak-self pattern matches the soak event.
    assert!(trigger_matches(
        &soak,
        &EventPattern::EnemyAttackDamagedSelf,
        controller,
    ));
    // …but not the same condition from any other source: Guard Dog retaliates
    // to an enemy *attack*, not to treachery harm, nor to a teammate's failed
    // attack.
    for source in [
        DamageSource::Effect { origin: None },
        DamageSource::EmptyDeck,
        DamageSource::FailedAttack {
            attacker: InvestigatorId(2),
        },
    ] {
        let other_harm = TimingEvent::DamageDealt {
            deal: test_support::deal_to_one(
                source,
                controller,
                assignment_damaging(CardInstanceId(7)),
            ),
        };
        assert!(
            !trigger_matches(
                &other_harm,
                &EventPattern::EnemyAttackDamagedSelf,
                controller,
            ),
            "{other_harm:?}",
        );
    }
    // No other pattern matches the soak event.
    assert!(!trigger_matches(
        &soak,
        &EventPattern::EnemyDefeated {
            by_controller: false,
            code: None,
        },
        controller,
    ));
    // The soak pattern must NOT match a different event (guards the
    // arm ordering — the `=> true` arm is scoped to the soak event).
    let defeat = TimingEvent::EnemyDefeated {
        defeats: Defeats {
            enemies: vec![DefeatedEnemy {
                enemy: EnemyId(1),
                code: CardCode::new("01000"),
            }],
            by: Some(controller),
            ..Defeats::default()
        },
    };
    assert!(!trigger_matches(
        &defeat,
        &EventPattern::EnemyAttackDamagedSelf,
        controller,
    ));
}
