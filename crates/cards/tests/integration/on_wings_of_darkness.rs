//! End-to-end tests for On Wings of Darkness (01173).
//!
//! Printed text (`data/arkhamdb-snapshot/pack/core/core_encounter.json`):
//!
//! > **Revelation** - Test \[agility\] (4). If you fail, take 1 horror and 1
//! > damage. Then, disengage with each non-\[\[Nightgaunt\]\] enemy engaged with
//! > you and move to a \[\[Central\]\] location.
//!
//! Rulings (<https://arkhamdb.com/card/01173>):
//!
//! > - If you pass the test, nothing happens.
//! > - If you fail the test, you take 1 damage and 1 horror, then move to
//! >   Rivertown.

use cards::codes;
use cards::impls::on_wings_of_darkness;
use cards::TEST_REGISTRIES;
use game_core::engine::OptionTarget;
use game_core::event::Event;
use game_core::state::{
    ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame,
    MythosResume, Phase, SkillKind, Status,
};
use game_core::test_support::{enemy, location, seat, BoardLookup as _, Seat, TestSession};
use game_core::{assert_event_sequence, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const INV2: InvestigatorId = InvestigatorId(2);
/// No Central location, and it connects to nothing.
const HERE: LocationId = LocationId(10);
const RIVERTOWN: LocationId = LocationId(11);
/// Another location that is not Central.
const DOWNTOWN: LocationId = LocationId(12);
const GHOUL: EnemyId = EnemyId(100);
const NIGHTGAUNT: EnemyId = EnemyId(101);

/// Mythos step 1.4, with `inv` about to draw On Wings of Darkness, and
/// Rivertown and a Downtown in play, both unrevealed. The bag holds only a 0.
fn board(inv: Seat) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_location(location(RIVERTOWN).as_card(codes::RIVERTOWN).unrevealed())
        .with_location(
            location(DOWNTOWN)
                .as_card(codes::DOWNTOWN_ARKHAM_ASYLUM)
                .unrevealed(),
        )
        .with_seat(inv)
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([INV])
        .with_encounter_deck([on_wings_of_darkness::CODE])
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
}

/// Investigator 1 with `agility`, and 0 in every other skill.
fn only_agility(agility: i8) -> Seat {
    seat(1)
        .skill(SkillKind::Willpower, 0)
        .skill(SkillKind::Intellect, 0)
        .skill(SkillKind::Combat, 0)
        .skill(SkillKind::Agility, agility)
}

/// Draw the card and take its test, committing nothing.
fn reveal(board: GameStateBuilder) -> TestSession {
    board.session().confirm().commit(&[])
}

fn standing_at(session: &TestSession) -> Option<LocationId> {
    session.state().investigators[&INV].current_location
}

/// The damage and horror on investigator 1.
fn harm(session: &TestSession) -> (u8, u8) {
    let inv = &session.state().investigators[&INV];
    (inv.damage(), inv.horror())
}

#[test]
fn failing_harms_you_and_carries_you_off_with_only_the_nightgaunt() {
    let session = reveal(
        board(only_agility(3).at(HERE))
            .with_enemy(enemy(GHOUL).engaged_with(INV))
            .with_enemy(
                enemy(NIGHTGAUNT)
                    .as_card(codes::HUNTING_NIGHTGAUNT)
                    .engaged_with(INV),
            ),
    );

    session.assert_at_turn_menu(INV);
    assert_eq!(harm(&session), (1, 1));
    // The one Central location in play, connecting or not.
    assert_eq!(standing_at(&session), Some(RIVERTOWN));
    assert!(session.state().location(RIVERTOWN).revealed);

    let ghoul = session.state().enemy(GHOUL);
    assert_eq!(ghoul.current_location, Some(HERE));
    assert_eq!(session.state().engaged_investigator(GHOUL), None);
    let nightgaunt = session.state().enemy(NIGHTGAUNT);
    assert_eq!(nightgaunt.current_location, Some(RIVERTOWN));
    assert_eq!(session.state().engaged_investigator(NIGHTGAUNT), Some(INV));

    assert_event_sequence!(
        session.events(),
        Event::HorrorPlacedOnInvestigator { amount: 1, .. },
        Event::EnemyDisengaged { enemy: GHOUL, .. },
        Event::InvestigatorMoved { to: RIVERTOWN, .. },
    );
    assert_eq!(
        session.state().encounter_discard,
        [on_wings_of_darkness::CODE]
    );
}

/// The disengaged enemy is still ready, so it engages whoever stays with it.
#[test]
fn the_enemy_left_behind_engages_another_investigator_there() {
    let session = reveal(
        board(only_agility(3).at(HERE))
            .with_seat(seat(2).at(HERE))
            .with_enemy(enemy(GHOUL).engaged_with(INV)),
    );
    assert_eq!(standing_at(&session), Some(RIVERTOWN));
    assert_eq!(session.state().engaged_investigator(GHOUL), Some(INV2));
}

/// `glossary/Move.md`: *"it cannot move to its same (current) placement"*, and
/// Downtown isn't Central.
#[test]
fn failing_at_the_only_central_location_you_stay_and_the_enemy_engages_you_again() {
    let session =
        reveal(board(only_agility(3).at(RIVERTOWN)).with_enemy(enemy(GHOUL).engaged_with(INV)));

    session.assert_at_turn_menu(INV);
    assert_eq!(harm(&session), (1, 1));
    assert_eq!(standing_at(&session), Some(RIVERTOWN));
    assert_no_event!(session.events(), Event::InvestigatorMoved { .. });
    assert_event_sequence!(
        session.events(),
        Event::EnemyDisengaged { enemy: GHOUL, .. },
        Event::EnemyEngaged {
            enemy: GHOUL,
            investigator: INV
        },
    );
    assert_eq!(session.state().engaged_investigator(GHOUL), Some(INV));
}

#[test]
fn passing_agility_4_does_nothing() {
    let session =
        reveal(board(only_agility(4).at(HERE)).with_enemy(enemy(GHOUL).engaged_with(INV)));

    session.assert_at_turn_menu(INV);
    assert_eq!(harm(&session), (0, 0));
    assert_eq!(standing_at(&session), Some(HERE));
    assert_eq!(session.state().engaged_investigator(GHOUL), Some(INV));
    assert_no_event!(session.events(), Event::EnemyDisengaged { .. });
    assert_eq!(
        session.state().encounter_discard,
        [on_wings_of_darkness::CODE]
    );
}

/// `glossary/Campaign_Play.md`: *"If an investigator is defeated by
/// simultaneously taking damage equal to his or her health and horror equal to
/// his or her sanity, he or she chooses which type of trauma to suffer."* The
/// choice is asked only if the two land together. The defeated investigator then
/// has nowhere to move from.
#[test]
fn the_damage_and_horror_are_one_deal_and_a_defeated_investigator_does_not_move() {
    let stock = &board(seat(1).at(HERE)).build().investigators[&INV];
    let nearly = only_agility(3).at(HERE).harm(
        stock.max_health(TEST_REGISTRIES.cards) - 1,
        stock.max_sanity(TEST_REGISTRIES.cards) - 1,
    );
    let session = reveal(board(nearly).with_seat(seat(2).at(HERE)));
    let card = session.state().investigator_card(INV);
    assert_eq!(session.offered_at(&card), 2, "a trauma of either kind");

    let session = session.pick_nth(0);
    session.assert_at_turn_menu(INV2);
    assert_eq!(session.state().investigators[&INV].status, Status::Defeated);
    assert_no_event!(session.events(), Event::InvestigatorMoved { .. });
}

/// Two Central locations in play ask which.
#[test]
fn with_two_central_locations_you_choose() {
    const OTHER: LocationId = LocationId(13);
    let session = reveal(
        board(only_agility(3).at(HERE)).with_location(location(OTHER).as_card(codes::RIVERTOWN)),
    );
    assert_eq!(
        session.offered_targets(),
        [RIVERTOWN, OTHER].map(|id| Some(OptionTarget::Location(id)))
    );
    let session = session.pick(OptionTarget::Location(OTHER));
    session.assert_at_turn_menu(INV);
    assert_eq!(standing_at(&session), Some(OTHER));
}
