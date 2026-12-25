//! Baseball Bat 01074 end-to-end against the real corpus.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01074):
//!
//! > [action]: <b>Fight.</b> You get +2 [combat] for this attack. This attack
//! > deals +1 damage. If a [skull] or [auto_fail] symbol is revealed during
//! > this attack, discard Baseball Bat after the attack resolves.
//!
//! Slot `Hand x2`. Ruling (<https://arkhamdb.com/card/01074>):
//!
//! > The *"If a symbol is revealed..."* effect triggers during Step 3 of the
//! > Skill Test Timing.
//!
//! The ruling's second paragraph — a token cancelled in its entirety never
//! triggers the clause — is Wendy Adams 01005's to test.
//!
//! Runs against `cards::TEST_REGISTRIES`, whose scenario registry is empty, so
//! the scenario symbols initiate no chaos symbol effect of their own and every
//! symbol modifies the test by `+0`.
//!
//! Machete 01020 is the other single-`Hand` asset: *"\[action\]: <b>Fight.</b>
//! You get +1 \[combat\] for this attack. …"*

use cards::impls::{baseball_bat, machete};
use cards::TEST_REGISTRIES;
use game_core::event::Event;
use game_core::state::{
    ChaosBag, ChaosToken, DiscardPile, EnemyId, GameState, GameStateBuilder, InvestigatorId,
    LocationId, SkillKind, Zone,
};
use game_core::test_support::{self, seat, TestSession};
use game_core::{assert_event, assert_event_sequence, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const ENEMY: EnemyId = EnemyId(100);

/// Board: the Bat in play under the active investigator at combat `combat`,
/// engaged with a fight-3, health-3 enemy, and a chaos bag holding only
/// `token`.
fn board(combat: i8, token: ChaosToken) -> GameState {
    let enemy = test_support::enemy(ENEMY).fight(3).health(3);

    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .at(HERE)
                .skill(SkillKind::Combat, combat)
                .in_play([baseball_bat::CODE]),
        )
        .with_location(test_support::location(HERE))
        .with_enemy(enemy.engaged_with(INV))
        .open_turn(INV)
        .with_chaos_bag(ChaosBag::new([token]))
        .build()
}

/// Swing the Bat, committing nothing, and come back to the turn menu.
fn swing(combat: i8, token: ChaosToken) -> TestSession {
    let session = TestSession::new(board(combat, token), TEST_REGISTRIES)
        .activate(INV, baseball_bat::CODE, 0)
        .commit(&[]);
    session.assert_at_turn_menu(INV);
    session
}

fn bat_in_play(state: &GameState) -> bool {
    state.investigators[&INV]
        .cards_in_play
        .iter()
        .any(|c| c.code == baseball_bat::CODE)
}

#[test]
fn the_attack_gets_two_combat_and_deals_one_extra_damage() {
    // Combat 1 + 2 = 3 against fight 3 succeeds by 0 (combat 1 alone would not),
    // and the hit deals 1 + 1 = 2.
    let session = swing(1, ChaosToken::Numeric(0));
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 0, .. }
    );
    assert_event!(session.events(), Event::EnemyDamaged { amount: 2, .. });
    assert_eq!(session.state().enemies[&ENEMY].damage, 2);
    assert_eq!(
        session.state().investigators[&INV].actions_remaining,
        2,
        "1 of 3 actions spent"
    );
}

#[test]
fn a_skull_discards_the_bat_after_the_attack_resolves() {
    // Combat 3 + 2 = 5 succeeds through a `+0` skull, so the attack's damage
    // lands — and the Bat is discarded after it, once the test is over.
    let session = swing(3, ChaosToken::Skull);
    assert_event_sequence!(
        session.events(),
        Event::ChaosTokenRevealed {
            token: ChaosToken::Skull,
            ..
        },
        Event::EnemyDamaged { amount: 2, .. },
        Event::SkillTestEnded { .. },
        Event::CardDiscarded { code, from: Zone::InPlay, to: DiscardPile::Investigator(INV) }
            if *code == baseball_bat::CODE,
    );
    assert!(!bat_in_play(session.state()));
    assert_eq!(
        session.state().investigators[&INV].discard,
        vec![baseball_bat::CODE]
    );
}

#[test]
fn an_auto_fail_discards_the_bat_after_the_failed_attack() {
    let session = swing(3, ChaosToken::AutoFail);
    assert_event_sequence!(
        session.events(),
        Event::SkillTestFailed { .. },
        Event::SkillTestEnded { .. },
        Event::CardDiscarded { code, .. } if *code == baseball_bat::CODE,
    );
    assert_no_event!(session.events(), Event::EnemyDamaged { .. });
    assert!(!bat_in_play(session.state()));
}

/// Retaliate is part of the attack's test (*"after applying all results for that
/// skill test"*, `glossary/Retaliate.md`), so the Bat goes after it.
#[test]
fn the_bat_is_discarded_after_a_retaliate() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).at(HERE).in_play([baseball_bat::CODE]))
        .with_location(test_support::location(HERE))
        .with_enemy(
            test_support::enemy(ENEMY)
                .retaliate()
                .attack_damage(1)
                .engaged_with(INV),
        )
        .open_turn(INV)
        .with_chaos_bag(ChaosBag::new([ChaosToken::AutoFail]))
        .session()
        .activate(INV, baseball_bat::CODE, 0)
        .commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_event_sequence!(
        session.events(),
        Event::SkillTestFailed { .. },
        Event::DamagePlacedOnInvestigator { .. },
        Event::SkillTestEnded { .. },
        Event::CardDiscarded { code, .. } if *code == baseball_bat::CODE,
    );
}

#[test]
fn any_other_token_leaves_the_bat_in_play() {
    for token in [
        ChaosToken::Numeric(0),
        ChaosToken::Numeric(-2),
        ChaosToken::Cultist,
        ChaosToken::Tablet,
        ChaosToken::ElderThing,
        ChaosToken::ElderSign,
    ] {
        let session = swing(3, token);
        assert_no_event!(session.events(), Event::CardDiscarded { .. });
        assert!(
            bat_in_play(session.state()),
            "{token:?} leaves the Bat in play"
        );
    }
}

#[test]
fn the_bat_takes_both_hand_slots() {
    // Machete fills one `Hand` slot; playing the Bat needs both, so Machete
    // is discarded to make room without a choice (it is the only candidate).
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .at(HERE)
                .resources(20)
                .in_play([machete::CODE])
                .hand([baseball_bat::CODE]),
        )
        .with_location(test_support::location(HERE))
        .open_turn(INV)
        .session()
        .play(INV, baseball_bat::CODE);
    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&INV];
    assert!(bat_in_play(session.state()));
    assert_eq!(inv.discard, vec![machete::CODE]);
}
