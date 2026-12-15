//! An encounter card drawn with `interactive_acknowledge` on pauses on a
//! one-option "Resolve" pick before anything on it happens, so the drawer sees
//! what they drew.
//!
//! With the flag off, the draw resolves straight through.
//!
//! Where the pause falls, `Appendix_II_Timing_and_Gameplay.md` step 1.4: after
//! *"1. Draw the card from the encounter deck."* and the peril check, and
//! before *"3. Resolve the revelation ability on the drawn card."*
//!
//! The cards, with their text (`data/arkhamdb-snapshot/pack/core/`):
//! - Ancient Evils 01166: *"**Revelation** - Place 1 doom on the current
//!   agenda. This effect can cause the current agenda to advance."*
//! - Ghoul Minion 01160, an enemy with no text.
//! - Rotting Remains 01163: *"**Revelation** - Test \[willpower\] (3). For each
//!   point you fail by, take 1 horror."*
//! - Ward of Protection 01065: *"Fast. Play when you draw a non-weakness
//!   treachery card. Cancel that card's revelation effect. Then, take 1
//!   horror."*
//! - Drawn to the Flame 01064: *"Draw the top card of the encounter deck. Then,
//!   discover 2 clues at your location."*
//! - Rise of the Ghouls 01106's reverse: *"Shuffle the encounter discard pile
//!   into the encounter deck. Discard cards from the top of the encounter deck
//!   until a \[\[Ghoul\]\] enemy is discarded. The lead investigator draws that
//!   enemy."*
//! - Cover Up 01007, a weakness: *"**Revelation** - Put Cover Up into play in
//!   your threat area, with 3 clues on it. …"*
//!
//! Runs against `cards::TEST_REGISTRIES`.

use cards::codes;
use cards::impls::{
    ancient_evils, cover_up, drawn_to_the_flame, rise_of_the_ghouls, rotting_remains,
    theyre_getting_out, ward_of_protection, whats_going_on,
};
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::{PlaySource, TurnAction};
use game_core::engine::{OptionTarget, Responder};
use game_core::state::{
    CardCode, GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame, MythosResume, Phase,
};
use game_core::test_support::{location, seat, BoardLookup as _, Seat, TestSession};

// Rise of the Ghouls 01106: The Gathering's second agenda, whose reverse draws a Ghoul.
// What's Going On?! 01105: The Gathering's first agenda, where Ancient Evils' doom lands.

const INV: InvestigatorId = InvestigatorId(1);
const INV2: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);

/// `seats` at Mythos step 1.4, each drawing in turn from `encounter`, top
/// first, with `interactive_acknowledge` as given.
fn mythos_draw(seats: Vec<Seat>, encounter: &[&str], interactive: bool) -> TestSession {
    let ids: Vec<InvestigatorId> = [INV, INV2].into_iter().take(seats.len()).collect();
    let state = seats
        .into_iter()
        .fold(
            GameStateBuilder::new().with_registries(TEST_REGISTRIES),
            GameStateBuilder::with_seat,
        )
        .with_location(location(HERE))
        .with_seating(ids.clone())
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining(ids)
        .with_agenda_deck([whats_going_on::CODE])
        .with_encounter_deck(encounter.iter().copied())
        .with_interactive_acknowledge(interactive)
        .build();
    TestSession::new(state, TEST_REGISTRIES)
}

/// `session` rests at the pause on the card named `card`: the one-option
/// "Resolve" pick, anchored to the drawn card and answered by `drawer`.
#[track_caller]
fn assert_paused_on(session: &TestSession, card: &str, drawer: InvestigatorId) {
    let request = session.prompt();
    assert_eq!(request.prompt, format!("Resolve {card}."));
    assert_eq!(session.offered_labels(), ["Resolve"]);
    assert_eq!(session.offered_at(&OptionTarget::DrawnEncounterCard), 1);
    assert_eq!(request.responder, Responder::Investigator(drawer));
}

#[test]
fn ancient_evils_places_its_doom_only_once_the_drawer_resolves_it() {
    let paused = mythos_draw(vec![seat(1).at(HERE)], &[ancient_evils::CODE], true).confirm();
    assert_paused_on(&paused, "Ancient Evils", INV);
    assert_eq!(paused.state().agenda_doom, 0);
    assert!(
        paused.state().encounter_deck.is_empty(),
        "the card is drawn"
    );

    let session = paused.pick(OptionTarget::DrawnEncounterCard);
    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().agenda_doom, 1);
}

#[test]
fn with_interactive_acknowledge_off_the_draw_resolves_straight_through() {
    let session = mythos_draw(vec![seat(1).at(HERE)], &[ancient_evils::CODE], false).confirm();
    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().agenda_doom, 1);
}

#[test]
fn ghoul_minion_spawns_only_once_the_drawer_resolves_it() {
    let paused = mythos_draw(vec![seat(1).at(HERE)], &[codes::GHOUL_MINION], true).confirm();
    assert_paused_on(&paused, "Ghoul Minion", INV);
    assert!(paused.state().enemies.is_empty());

    let session = paused.pick(OptionTarget::DrawnEncounterCard);
    let spawned: Vec<_> = session
        .state()
        .enemies
        .values()
        .map(|enemy| (enemy.code.as_str(), enemy.engaged_with))
        .collect();
    assert_eq!(spawned, [(codes::GHOUL_MINION, Some(INV))]);
}

/// Each investigator answers for the card they drew, one pause per card.
#[test]
fn each_drawer_resolves_their_own_card() {
    let seats = vec![seat(1).at(HERE), seat(2).at(HERE)];
    let first = mythos_draw(seats, &[ancient_evils::CODE, codes::GHOUL_MINION], true).confirm();
    assert_paused_on(&first, "Ancient Evils", INV);

    let second = first.pick(OptionTarget::DrawnEncounterCard).confirm();
    assert_paused_on(&second, "Ghoul Minion", INV2);
}

#[test]
fn rotting_remains_is_shown_before_ward_of_protection_is_offered() {
    let ward = OptionTarget::HandCardByCode {
        investigator: INV,
        code: CardCode::new(ward_of_protection::CODE),
    };
    let seats = vec![seat(1)
        .at(HERE)
        .hand([ward_of_protection::CODE])
        .resources(5)];
    let paused = mythos_draw(seats, &[rotting_remains::CODE], true).confirm();
    assert_paused_on(&paused, "Rotting Remains", INV);
    assert_eq!(paused.offered_at(&ward), 0);

    let offered = paused.pick(OptionTarget::DrawnEncounterCard);
    assert_eq!(offered.offered_at(&ward), 1);
    assert!(
        offered.state().current_skill_test().is_none(),
        "the revelation waits on Ward"
    );
}

#[test]
fn the_card_drawn_to_the_flame_draws_is_shown_before_any_clue_is_discovered() {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).clues(3))
        .with_seat(seat(1).at(HERE).hand([drawn_to_the_flame::CODE]))
        .open_turn(INV)
        .with_agenda_deck([whats_going_on::CODE])
        .with_encounter_deck([ancient_evils::CODE])
        .with_interactive_acknowledge(true)
        .build();
    let paused = TestSession::new(state, TEST_REGISTRIES).take(&TurnAction::PlayCard {
        investigator: INV,
        source: PlaySource::Hand(0),
    });
    assert_paused_on(&paused, "Ancient Evils", INV);
    assert_eq!(paused.state().agenda_doom, 0);
    assert_eq!(paused.state().investigators[&INV].clues, 0);

    let session = paused.pick(OptionTarget::DrawnEncounterCard);
    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().agenda_doom, 1);
    assert_eq!(session.state().investigators[&INV].clues, 2);
}

/// The round ends one doom short of Rise of the Ghouls' threshold of 7, so the
/// next Mythos phase's doom advances it.
#[test]
fn the_ghoul_rise_of_the_ghouls_draws_is_shown_to_the_lead_before_it_spawns() {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE))
        .with_seating([INV])
        .ending_upkeep_phase()
        .with_agenda_deck([rise_of_the_ghouls::CODE, theyre_getting_out::CODE])
        .with_agenda_doom(6)
        .with_encounter_deck([codes::GHOUL_MINION])
        .with_interactive_acknowledge(true)
        .build();
    // Flip the agenda, then resolve its reverse.
    let paused = TestSession::new(state, TEST_REGISTRIES)
        .pick(OptionTarget::Agenda)
        .pick(OptionTarget::Agenda);
    assert_paused_on(&paused, "Ghoul Minion", INV);
    assert!(paused.state().enemies.is_empty());

    let session = paused.pick(OptionTarget::DrawnEncounterCard);
    session.assert_at_encounter_draw();
    assert_eq!(session.state().enemies.len(), 1);
}

#[test]
fn a_weakness_drawn_from_a_player_deck_does_not_pause() {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE).deck([cover_up::CODE]))
        .open_turn(INV)
        .with_interactive_acknowledge(true)
        .build();
    let session =
        TestSession::new(state, TEST_REGISTRIES).take(&TurnAction::Draw { investigator: INV });
    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().card_in_play(INV, cover_up::CODE).clues, 3);
}
