//! Blinding Light 01069, the upgraded one, end-to-end against the real corpus.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01069):
//!
//! > <b>Evade.</b> This evasion attempt uses \[willpower\] instead of
//! > \[agility\]. If you succeed, deal 2 damage to the enemy just evaded. If a
//! > \[skull\], \[cultist\], \[tablet\], \[elder_thing\], or \[auto_fail\]
//! > symbol is revealed during this evasion attempt, lose 1 action this turn
//! > and take 1 horror.
//!
//! Ruling (<https://arkhamdb.com/card/01069>):
//!
//! > The *"If a symbol is revealed..."* effect triggers during Step 3 of the
//! > Skill Test Timing.
//!
//! Runs against `cards::TEST_REGISTRIES`, whose scenario registry is empty, so
//! the four scenario symbols initiate no chaos symbol effect of their own: any
//! action lost or horror taken is Blinding Light's.
//!
//! Agnes Baker 01004: *"\[reaction\] After 1 or more horror is placed on Agnes
//! Baker: Deal 1 damage to an enemy at your location. (Limit once per phase.)"*
//! Holy Rosary 01059 soaks 2 horror.

use card_dsl::dsl::{self, EnemyTarget};
use cards::impls::{agnes_baker, blinding_light_2, holy_rosary};
use cards::TEST_REGISTRIES;
use game_core::engine::OptionTarget;
use game_core::event::Event;
use game_core::state::{
    ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{
    enemy, location, seat, AnyKind, BoardLookup as _, Seat, Share, TestSession,
};
use game_core::{assert_event, assert_event_sequence, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const ENEMY: EnemyId = EnemyId(100);
const OTHER: EnemyId = EnemyId(101);

const LISTED: [ChaosToken; 5] = [
    ChaosToken::Skull,
    ChaosToken::Cultist,
    ChaosToken::Tablet,
    ChaosToken::ElderThing,
    ChaosToken::AutoFail,
];

/// Blinding Light in hand, at willpower 5 and agility 1 with 3 actions. Against
/// evade 3 the two skills land on opposite sides, so the test's outcome says
/// which one the evasion used.
fn caster() -> Seat {
    seat(1)
        .at(HERE)
        .skill(SkillKind::Willpower, 5)
        .skill(SkillKind::Agility, 1)
        .hand([blinding_light_2::CODE])
        .resources(2)
        .actions(3)
}

/// `investigator`'s turn, a chaos bag holding only `token`, and an engaged
/// enemy per `(id, evade, health)`.
fn board(
    investigator: impl Into<Seat<AnyKind>>,
    token: ChaosToken,
    engaged: &[(EnemyId, i8, u8)],
) -> TestSession {
    let mut builder = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(investigator)
        .with_location(location(HERE))
        .open_turn(INV)
        .with_chaos_bag(ChaosBag::new([token]));
    for &(id, evade, health) in engaged {
        builder = builder.with_enemy(enemy(id).evade(evade).health(health).engaged_with(INV));
    }
    builder.session()
}

/// The [`caster`] plays it against one engaged health-3 enemy of evade `evade`.
fn play_against(evade: i8, token: ChaosToken) -> TestSession {
    let session = board(caster(), token, &[(ENEMY, evade, 3)])
        .play(INV, blinding_light_2::CODE)
        .commit(&[]);
    session.assert_at_turn_menu(INV);
    session
}

fn play(token: ChaosToken) -> TestSession {
    play_against(3, token)
}

fn actions(session: &TestSession) -> u8 {
    session.state().investigators[&INV].actions_remaining
}

fn horror(session: &TestSession) -> u8 {
    session.state().investigators[&INV].horror()
}

#[test]
fn it_costs_one_evades_with_willpower_and_deals_two_damage() {
    let session = play(ChaosToken::Numeric(0));
    assert_event!(
        session.events(),
        Event::SkillTestStarted {
            skill: SkillKind::Willpower,
            ..
        }
    );
    // The damage lands once the evasion has broken the engagement.
    assert_event_sequence!(
        session.events(),
        Event::EnemyDisengaged { .. },
        Event::EnemyDamaged { enemy, amount: 2, .. } if *enemy == ENEMY,
    );
    let state = session.state();
    assert!(state.enemies[&ENEMY].exhausted);
    assert_eq!(state.engaged_investigator(ENEMY), None);
    assert_eq!(state.enemies[&ENEMY].damage, 2);
    assert_eq!(state.investigators[&INV].resources, 1);
    assert_eq!(actions(&session), 2, "the play is the one action spent");
    assert_eq!(state.investigators[&INV].discard, [blinding_light_2::CODE]);
}

#[test]
fn the_damage_defeats_an_enemy_of_two_health() {
    let session = board(caster(), ChaosToken::Numeric(0), &[(ENEMY, 3, 2)])
        .play(INV, blinding_light_2::CODE)
        .commit(&[]);
    session.assert_at_turn_menu(INV);
    assert!(session.state().enemies.is_empty());
}

#[test]
fn only_the_enemy_evaded_is_damaged() {
    let session = board(
        caster(),
        ChaosToken::Numeric(0),
        &[(ENEMY, 3, 3), (OTHER, 3, 3)],
    )
    .play(INV, blinding_light_2::CODE)
    .pick(OptionTarget::Enemy(OTHER))
    .commit(&[]);
    session.assert_at_turn_menu(INV);
    let state = session.state();
    assert_eq!(state.enemies[&OTHER].damage, 2);
    assert_eq!(state.engaged_investigator(OTHER), None);
    assert_eq!(state.enemies[&ENEMY].damage, 0);
    assert_eq!(state.engaged_investigator(ENEMY), Some(INV));
}

#[test]
fn a_failed_evasion_deals_no_damage() {
    let session = play(ChaosToken::Numeric(-3));
    assert_event!(session.events(), Event::SkillTestFailed { .. });
    assert_no_event!(session.events(), Event::EnemyDamaged { .. });
    assert_eq!(session.state().engaged_investigator(ENEMY), Some(INV));
}

/// *"lose 1 action this turn and take 1 horror"*, in that order, at Step 3 of
/// Skill Test Timing: after the token is revealed and before the result is
/// determined. Evade 7 fails the test whatever the symbol.
#[test]
fn each_listed_symbol_costs_an_action_then_a_horror_before_a_failure() {
    for token in LISTED {
        let session = play_against(7, token);
        assert_eq!(actions(&session), 1, "{token:?}: 1 played, 1 lost");
        assert_eq!(horror(&session), 1, "{token:?}");
        assert_event_sequence!(
            session.events(),
            Event::ChaosTokenRevealed { token: t, .. } if *t == token,
            Event::ActionsRemainingChanged { new_count: 1, .. },
            Event::HorrorPlacedOnInvestigator { amount: 1, .. },
            Event::SkillTestFailed { .. },
        );
    }
}

/// The same symbols on an evasion that succeeds, `[auto_fail]` aside: the cost
/// is paid all the same, and the damage still lands.
#[test]
fn each_listed_symbol_costs_an_action_then_a_horror_before_a_success() {
    for token in LISTED {
        if token == ChaosToken::AutoFail {
            continue;
        }
        let session = play(token);
        assert_eq!(actions(&session), 1, "{token:?}: 1 played, 1 lost");
        assert_eq!(horror(&session), 1, "{token:?}");
        assert_eq!(session.state().enemies[&ENEMY].damage, 2, "{token:?}");
        assert_event_sequence!(
            session.events(),
            Event::ActionsRemainingChanged { new_count: 1, .. },
            Event::HorrorPlacedOnInvestigator { amount: 1, .. },
            Event::SkillTestSucceeded { .. },
        );
    }
}

#[test]
fn any_other_token_costs_neither() {
    for token in [ChaosToken::Numeric(0), ChaosToken::ElderSign] {
        let session = play(token);
        assert_eq!(actions(&session), 2, "{token:?}");
        assert_eq!(horror(&session), 0, "{token:?}");
    }
}

/// The horror is assigned like any other, in the middle of the test, which then
/// goes on.
#[test]
fn the_horror_can_be_assigned_to_an_asset() {
    let session = board(
        caster().in_play([holy_rosary::CODE]),
        ChaosToken::Skull,
        &[(ENEMY, 3, 3)],
    );
    let rosary = session.state().card(INV, holy_rosary::CODE);
    let session = session.play(INV, blinding_light_2::CODE).commit(&[]);
    assert_eq!(session.state().enemies[&ENEMY].damage, 0, "not yet evaded");

    let session = session.assign([(rosary, Share::horror(1))]);
    session.assert_at_turn_menu(INV);
    assert_eq!(horror(&session), 0);
    assert_eq!(
        session
            .state()
            .card_in_play(INV, holy_rosary::CODE)
            .accumulated_horror,
        1
    );
    assert_eq!(session.state().enemies[&ENEMY].damage, 2);
}

/// Agnes at her turn menu, engaged with an enemy of evade 3 and `health`, plays
/// Blinding Light, reveals a `[skull]` and uses her reaction to its horror.
fn agnes_reacts_against(health: u8) -> TestSession {
    let agnes = seat(1)
        .as_card(agnes_baker::CODE)
        .at(HERE)
        .hand([blinding_light_2::CODE])
        .resources(2)
        .actions(3);
    let session = board(agnes, ChaosToken::Skull, &[(ENEMY, 3, health)]);
    let card = session.state().investigator_card(INV);
    let session = session.play(INV, blinding_light_2::CODE).commit(&[]);
    assert_eq!(session.offered_at(&card), 1, "her reaction, mid-test");
    assert_eq!(session.state().enemies[&ENEMY].damage, 0, "not yet evaded");
    session.pick(card)
}

#[test]
fn agnes_reacts_to_the_horror_and_the_evasion_goes_on() {
    let session = agnes_reacts_against(4);
    session.assert_at_turn_menu(INV);
    let state = session.state();
    assert_eq!(state.enemies[&ENEMY].damage, 3, "her 1 and its 2");
    assert_eq!(state.engaged_investigator(ENEMY), None);
}

/// The enemy she is evading leaves play before the result is determined, so
/// there is nothing left to evade or damage, and her turn goes on.
#[test]
fn agnes_defeating_the_enemy_she_is_evading_returns_to_her_turn() {
    let session = agnes_reacts_against(1);
    session.assert_at_turn_menu(INV);
    assert!(session.state().enemies.is_empty());
    assert_no_event!(session.events(), Event::SkillTestSucceeded { .. });
    assert_no_event!(session.events(), Event::SkillTestFailed { .. });
    assert_eq!(actions(&session), 1, "1 played, 1 lost");
    assert_eq!(horror(&session), 1);
    assert_eq!(
        session.state().investigators[&INV].discard,
        [blinding_light_2::CODE]
    );
}

#[test]
fn it_commits_a_willpower_and_an_agility_icon() {
    for skill in [SkillKind::Willpower, SkillKind::Agility] {
        // The stock 3 and its one matching icon against 4.
        let session = board(
            seat(1).at(HERE).hand([blinding_light_2::CODE]),
            ChaosToken::Numeric(0),
            &[],
        )
        .test_skill(INV, skill, 4)
        .commit(&[blinding_light_2::CODE]);
        assert_event!(
            session.events(),
            Event::SkillTestSucceeded { margin: 0, .. }
        );
    }
}

/// With no evade test in flight no enemy has just been evaded, so damaging it
/// is refused rather than guessed at.
#[test]
fn damaging_the_enemy_just_evaded_is_rejected_outside_an_evade_test() {
    let reason = board(caster(), ChaosToken::Numeric(0), &[(ENEMY, 3, 3)])
        .assert_rejects(|s| s.resolve(INV, &dsl::deal_damage_to_enemy(EnemyTarget::JustEvaded, 2)));
    assert!(reason.contains("no evade test"), "{reason}");
}
