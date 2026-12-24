//! An encounter card drawn with `interactive_acknowledge` on, a treachery or
//! enemy weakness from a player's deck included, pauses on a one-option
//! "Resolve" pick before anything on it happens, so the drawer sees what they
//! drew.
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
//! - Mob Enforcer 01101, an enemy weakness with no Revelation.
//! - The Necronomicon 01009, an asset weakness: *"**Revelation** - Put The
//!   Necronomicon into play in your threat area, with 3 horror on it. …"*
//! - Old Book of Lore 01031: *"… That investigator searches the top 3 cards of
//!   his or her deck for a card, draws it, and shuffles the remaining cards into
//!   his or her deck."*
//!
//! Runs against `cards::TEST_REGISTRIES`.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, InvestigatorTarget};
use cards::codes;
use cards::impls::{
    ancient_evils, cover_up, drawn_to_the_flame, mob_enforcer, old_book_of_lore,
    rise_of_the_ghouls, rotting_remains, the_necronomicon, theyre_getting_out, ward_of_protection,
    whats_going_on,
};
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{OptionTarget, Responder};
use game_core::state::{
    DeckIndex, GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame, MythosResume, Phase,
};
use game_core::test_support::{location, seat, BoardLookup as _, Seat, TestSession};

// Rise of the Ghouls 01106: The Gathering's second agenda, whose reverse draws a Ghoul.
// What's Going On?! 01105: The Gathering's first agenda, where Ancient Evils' doom lands.

const INV: InvestigatorId = InvestigatorId(1);
const INV2: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);

/// `seats` at Mythos step 1.4, each drawing in turn from `encounter`, top
/// first, with `interactive_acknowledge` as given.
fn mythos_draw(seats: Vec<Seat>, encounter: &[CardCode], interactive: bool) -> TestSession {
    let ids: Vec<InvestigatorId> = [INV, INV2].into_iter().take(seats.len()).collect();
    let state = seats
        .into_iter()
        .fold(
            GameStateBuilder::new().with_registries(TEST_REGISTRIES),
            GameStateBuilder::with_seat,
        )
        .with_location(location(HERE))
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining(ids)
        .with_agenda_deck([whats_going_on::CODE])
        .with_encounter_deck(encounter.iter().cloned())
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
    assert_eq!(paused.state().agenda_doom(), 0);
    assert!(
        paused.state().encounter_deck.is_empty(),
        "the card is drawn"
    );

    let session = paused.pick(OptionTarget::DrawnEncounterCard);
    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().agenda_doom(), 1);
}

#[test]
fn with_interactive_acknowledge_off_the_draw_resolves_straight_through() {
    let session = mythos_draw(vec![seat(1).at(HERE)], &[ancient_evils::CODE], false).confirm();
    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().agenda_doom(), 1);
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
        .map(|enemy| {
            (
                enemy.code.clone(),
                session.state().engaged_investigator(enemy.id),
            )
        })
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
        code: ward_of_protection::CODE,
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
    let paused = TestSession::new(state, TEST_REGISTRIES).play(INV, drawn_to_the_flame::CODE);
    assert_paused_on(&paused, "Ancient Evils", INV);
    assert_eq!(paused.state().agenda_doom(), 0);
    assert_eq!(paused.state().investigators[&INV].clues, 0);

    let session = paused.pick(OptionTarget::DrawnEncounterCard);
    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().agenda_doom(), 1);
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

/// `INV`'s open turn with `code` on top of their deck, and
/// `interactive_acknowledge` on.
fn about_to_draw(code: CardCode) -> TestSession {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE).deck([code]))
        .open_turn(INV)
        .with_interactive_acknowledge(true)
        .build();
    TestSession::new(state, TEST_REGISTRIES)
}

/// `glossary/Weakness.md`: *"When an investigator draws a weakness with an
/// encounter cardtype (for example, an enemy or a treachery weakness), resolve
/// that card as if it were just drawn from the encounter deck."*
#[test]
fn a_treachery_weakness_drawn_from_a_player_deck_pauses() {
    let paused = about_to_draw(cover_up::CODE).take(&TurnAction::Draw { investigator: INV });
    assert_paused_on(&paused, "Cover Up", INV);
    assert!(paused.state().investigators[&INV].threat_area.is_empty());

    let session = paused.pick(OptionTarget::DrawnEncounterCard);
    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().card_in_play(INV, cover_up::CODE).clues, 3);
}

#[test]
fn an_enemy_weakness_drawn_from_a_player_deck_pauses() {
    let paused = about_to_draw(mob_enforcer::CODE).take(&TurnAction::Draw { investigator: INV });
    assert_paused_on(&paused, "Mob Enforcer", INV);
    assert!(paused.state().enemies.is_empty());

    let session = paused.pick(OptionTarget::DrawnEncounterCard);
    assert_eq!(session.state().sole_enemy().code, mob_enforcer::CODE);
}

/// `INV2` draws on `INV`'s turn, and answers for their own weakness.
#[test]
fn a_weakness_drawn_on_anothers_turn_is_resolved_by_its_drawer() {
    let paused = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE))
        .with_seat(seat(2).at(HERE).deck([cover_up::CODE]))
        .open_turn(INV)
        .with_interactive_acknowledge(true)
        .session()
        .resolve(INV2, &dsl::draw_cards(InvestigatorTarget::You, 1_u8));
    assert_paused_on(&paused, "Cover Up", INV2);
}

/// Old Book of Lore's searcher *"draws"* the card it finds, so a weakness found
/// is shown like any other drawn one.
#[test]
fn a_treachery_weakness_found_by_a_search_pauses() {
    let asked = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(
            seat(1)
                .at(HERE)
                .in_play([old_book_of_lore::CODE])
                .deck([cover_up::CODE]),
        )
        .open_turn(INV)
        .with_interactive_acknowledge(true)
        .session()
        .activate(INV, old_book_of_lore::CODE, 0);
    let searcher = asked.state().investigators[&INV].card_anchor();
    let paused = asked.pick(searcher).pick(OptionTarget::DeckCard {
        investigator: INV,
        index: DeckIndex(0),
    });
    assert_paused_on(&paused, "Cover Up", INV);
}

/// `glossary/Weakness.md`: *"When an investigator draws a weakness with a
/// player cardtype (for example, an asset, an event, or a skill weakness),
/// resolve any Revelation effects on the card, and add it to that investigator's
/// hand."* It is not drawn as an encounter card, so it doesn't pause.
#[test]
fn the_necronomicon_drawn_from_a_player_deck_does_not_pause() {
    let session =
        about_to_draw(the_necronomicon::CODE).take(&TurnAction::Draw { investigator: INV });
    session.assert_at_turn_menu(INV);
    let book = session.state().card_in_play(INV, the_necronomicon::CODE);
    assert_eq!(book.accumulated_horror, 3);
}
