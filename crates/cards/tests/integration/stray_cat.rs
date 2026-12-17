//! Stray Cat 01076 end-to-end against the real corpus.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01076):
//!
//! > [fast] Discard Stray Cat: Automatically evade a non-[[Elite]] enemy at
//! > your location.
//!
//! Rulings (<https://arkhamdb.com/card/01076>), in part:
//!
//! > You can use Stray Cat to evade an enemy that you're not engaged with.
//!
//! > […] if an ability automatically evades 1 or more enemies, no skill test is
//! > made for the evasion attempt whatsoever. Consequentially, because no skill
//! > test is made, it is not considered a “successful” evasion.
//!
//! Pickpocketing 01046's ruling (<https://arkhamdb.com/card/01046>) says an
//! automatic evasion still triggers it: *"the auto-evade effect from Breaking
//! and Entering can trigger the reaction on Pickpocketing (0)."*
//!
//! Runs against `cards::TEST_REGISTRIES`.

use cards::impls::{guts, pickpocketing, stray_cat};
use cards::{codes, TEST_REGISTRIES};
use game_core::engine::enumerate::{self, TurnAction};
use game_core::engine::OptionTarget;
use game_core::event::Event;
use game_core::state::{
    AbilityAddress, AbilitySource, CardCode, DiscardPile, EnemyId, GameStateBuilder,
    InvestigatorId, LocationId, Zone,
};
use game_core::test_support::{
    enemy, location, seat, BoardLookup as _, Printed, Seat, StagedEnemy, TestSession,
};
use game_core::{assert_event, assert_event_sequence, assert_no_event};

// Ghoul Priest (01116): *Humanoid. Monster. Ghoul. Elite.*
// Ghoul Minion (01160): *Humanoid. Monster. Ghoul.*, not Elite.
// Guts 01089: deck filler, the card Pickpocketing draws.

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const ELSEWHERE: LocationId = LocationId(11);
const MINION: EnemyId = EnemyId(100);
const PRIEST: EnemyId = EnemyId(101);

/// Investigator 1 at `HERE` with Stray Cat in play.
fn survivor() -> Seat {
    seat(1).at(HERE).in_play([stray_cat::CODE])
}

/// `seat`'s board on investigator 1's open turn, with `enemies` placed
/// unengaged where each says.
fn board(seat: Seat, enemies: Vec<StagedEnemy<Printed>>) -> TestSession {
    let mut builder = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_location(location(ELSEWHERE))
        .with_seat(seat);
    for e in enemies {
        builder = builder.with_enemy(e);
    }
    builder.open_turn(INV).session()
}

/// Stray Cat's `[fast]` discard-to-evade ability, its only one.
fn activate(session: &TestSession) -> TurnAction {
    TurnAction::ActivateAbility {
        investigator: INV,
        source: AbilitySource::InPlay(session.state().in_play(INV, stray_cat::CODE)),
        address: AbilityAddress::Printed(0),
    }
}

#[test]
fn it_evades_an_unengaged_non_elite_enemy_at_your_location() {
    let s = board(
        survivor(),
        vec![enemy(MINION).as_card(codes::GHOUL_MINION).at(HERE)],
    );
    let action = activate(&s);
    let actions_before = s.state().investigators[&INV].actions_remaining;
    let s = s.take(&action);

    s.assert_at_turn_menu(INV);
    assert_eq!(
        s.state().investigators[&INV].actions_remaining,
        actions_before,
        "[fast]: no action",
    );
    let minion = &s.state().enemies[&MINION];
    assert!(minion.exhausted, "the evaded enemy is exhausted");
    assert_eq!(s.state().engaged_investigator(minion.id), None);
    assert_event!(
        s.events(),
        Event::EnemyEvaded { enemy, investigator } if *enemy == MINION && *investigator == INV
    );
    assert_event!(
        s.events(),
        Event::CardDiscarded {
            from: Zone::InPlay,
            to: DiscardPile::Investigator(INV),
            ..
        }
    );
    assert_eq!(
        s.state().investigators[&INV].discard,
        [CardCode::new(stray_cat::CODE)],
        "Stray Cat paid its own discard",
    );
}

#[test]
fn no_skill_test_is_made_for_the_evasion() {
    let s = board(
        survivor(),
        vec![enemy(MINION).as_card(codes::GHOUL_MINION).at(HERE)],
    );
    let action = activate(&s);
    let s = s.take(&action);

    assert_event!(s.events(), Event::EnemyEvaded { .. });
    assert_no_event!(s.events(), Event::SkillTestStarted { .. });
    assert_no_event!(s.events(), Event::SkillTestSucceeded { .. });
}

#[test]
fn it_evades_an_enemy_engaged_with_you_and_breaks_the_engagement() {
    let s = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(survivor())
        .with_enemy(
            enemy(MINION)
                .as_card(codes::GHOUL_MINION)
                .at(HERE)
                .engaged_with(INV),
        )
        .open_turn(INV)
        .session();
    let action = activate(&s);
    let s = s.take(&action);

    let minion = &s.state().enemies[&MINION];
    assert_eq!(
        s.state().engaged_investigator(minion.id),
        None,
        "the engagement is broken"
    );
    assert!(minion.exhausted);
    assert_event_sequence!(
        s.events(),
        Event::EnemyEvaded { enemy, .. } if *enemy == MINION,
        Event::EnemyDisengaged { .. },
        Event::EnemyExhausted { enemy } if *enemy == MINION,
    );
}

#[test]
fn it_cannot_target_an_elite_enemy() {
    let s = board(
        survivor(),
        vec![enemy(PRIEST).as_card(codes::GHOUL_PRIEST).at(HERE)],
    );
    let action = activate(&s);
    assert!(
        !enumerate::legal_actions(s.state(), TEST_REGISTRIES.cards).contains(&action),
        "not offered with only an Elite enemy at your location",
    );

    // The target check runs before the discard is paid: nothing moves.
    s.assert_rejects(|s| s.submit_off_menu(&action));
}

#[test]
fn beside_an_elite_enemy_the_non_elite_one_is_the_only_target() {
    let s = board(
        survivor(),
        vec![
            enemy(MINION).as_card(codes::GHOUL_MINION).at(HERE),
            enemy(PRIEST).as_card(codes::GHOUL_PRIEST).at(HERE),
        ],
    );
    let action = activate(&s);
    // A lone candidate is evaded with no prompt.
    let s = s.take(&action);

    s.assert_at_turn_menu(INV);
    assert!(s.state().enemies[&MINION].exhausted);
    assert!(
        !s.state().enemies[&PRIEST].exhausted,
        "the Elite is untouched"
    );
}

#[test]
fn an_enemy_at_another_location_is_not_a_target() {
    let s = board(
        survivor(),
        vec![enemy(MINION).as_card(codes::GHOUL_MINION).at(ELSEWHERE)],
    );
    let action = activate(&s);
    assert!(!enumerate::legal_actions(s.state(), TEST_REGISTRIES.cards).contains(&action));
}

#[test]
fn two_non_elite_enemies_ask_which_to_evade() {
    const SECOND: EnemyId = EnemyId(102);
    let s = board(
        survivor(),
        vec![
            enemy(MINION).as_card(codes::GHOUL_MINION).at(HERE),
            enemy(SECOND).as_card(codes::GHOUL_MINION).at(HERE),
        ],
    );
    let action = activate(&s);
    let s = s.take(&action).pick(OptionTarget::Enemy(SECOND));

    s.assert_at_turn_menu(INV);
    assert!(s.state().enemies[&SECOND].exhausted);
    assert!(!s.state().enemies[&MINION].exhausted);
}

#[test]
fn pickpocketing_reacts_to_the_automatic_evasion() {
    let s = board(
        survivor().in_play([pickpocketing::CODE]).deck([guts::CODE]),
        vec![enemy(MINION).as_card(codes::GHOUL_MINION).at(HERE)],
    );
    let action = activate(&s);
    let s = s.take(&action);

    let pickpocketing = s.state().card(INV, pickpocketing::CODE);
    assert_eq!(s.offered_at(&pickpocketing), 1, "offered after the evasion");
    let s = s.pick(pickpocketing);
    s.assert_at_turn_menu(INV);
    assert_eq!(
        s.state().investigators[&INV].hand,
        [CardCode::new(guts::CODE)]
    );
}
