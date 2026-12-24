//! An enemy drawn from the encounter deck spawns where its printed Spawn
//! instruction says: at a location by name, at any empty location, or engaged
//! with its prey.
//!
//! `glossary/Spawn.md`: *"If an enemy's spawn instruction has multiple valid
//! locations, the investigator spawning that enemy decides among those
//! locations."* and *"If an enemy has no legal location to spawn at […], it
//! does not spawn, and is discarded instead."*
//!
//! The cards, with their text (`data/arkhamdb-snapshot/pack/`):
//!
//! - Acolyte 01169, Wizard of the Order 01170 and Servant of Many Mouths
//!   02224: *"**Spawn** - Any empty location."* Acolyte's one ruling is about
//!   its Forced ability (<https://arkhamdb.com/card/01169>); the others have
//!   none.
//! - "Wolf-Man" Drew 01137: *"**Spawn** - Downtown."* Two locations are named
//!   Downtown, 01130 and 01131, and a setup puts out one of them. His one
//!   ruling is about his Forced ability (<https://arkhamdb.com/card/01137>).
//! - The Masked Hunter 01121b: *"**Spawn** - Engaged with Prey."* and
//!   *"**Prey** - Most clues."* It has no rulings.
//!
//! What an instruction that names a location out of play does is also
//! `enemy_spawn_no_location.rs`'s, and one the engine can't model is
//! `enemy_spawn_unrepresented.rs`'s.

use std::slice;

use card_dsl::card_data::CardCode;
use cards::impls::{acolyte, attic, cellar, downtown_first_bank_of_arkham, wizard_of_the_order};
use cards::{codes, TEST_REGISTRIES};
use game_core::action::InputResponse;
use game_core::engine::{OptionId, OptionTarget, Responder};
use game_core::event::Event;
use game_core::state::{
    Enemy, GameState, GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame, MythosResume,
    Phase, Zone,
};
use game_core::test_support::{location, seat, Seat, TestSession};
use game_core::{assert_event, assert_event_sequence, assert_no_event};

/// The first seat, and so the lead.
const LEAD: InvestigatorId = InvestigatorId(1);
/// The investigator who draws the enemy.
const DRAWER: InvestigatorId = InvestigatorId(2);

/// Where the drawer stands.
const STUDY: LocationId = LocationId(10);
/// Where the lead stands.
const HALLWAY: LocationId = LocationId(11);
const ATTIC: LocationId = LocationId(12);
const CELLAR: LocationId = LocationId(13);
const DOWNTOWN: LocationId = LocationId(14);

/// Mythos step 1.4 with `DRAWER` and then `LEAD` to draw: `enemy`, with a Ghoul
/// Minion under it. `LEAD` is in the Hallway and `DRAWER` in the Study.
fn drawing(enemy: CardCode) -> GameStateBuilder {
    drawing_with(enemy, seat(1), seat(2))
}

/// [`drawing`] with `lead` and `drawer` seated as `LEAD` and `DRAWER`.
fn drawing_with(enemy: CardCode, lead: Seat, drawer: Seat) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(STUDY).as_card(codes::STUDY))
        .with_location(location(HALLWAY).as_card(codes::HALLWAY))
        .with_seat(lead.at(HALLWAY))
        .with_seat(drawer.at(STUDY))
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([DRAWER, LEAD])
        .with_encounter_deck([enemy, codes::GHOUL_MINION])
}

/// The one enemy in play.
#[track_caller]
fn sole_enemy(state: &GameState) -> &Enemy {
    let mut enemies = state.enemies.values();
    let enemy = enemies.next().expect("an enemy spawned");
    assert!(enemies.next().is_none(), "exactly one enemy is in play");
    enemy
}

/// `enemy` was discarded rather than spawned, and the lead is asked for the
/// next draw.
#[track_caller]
fn assert_discarded(session: &TestSession, enemy: &CardCode) {
    session.assert_at_encounter_draw();
    assert_eq!(session.prompt().responder, Responder::Investigator(LEAD));
    assert!(session.state().enemies.is_empty());
    assert_eq!(session.state().encounter_discard, slice::from_ref(enemy));
    assert_event!(
        session.events(),
        Event::CardDiscarded { code, from: Zone::EncounterDeck, .. } if code == enemy
    );
    assert_no_event!(session.events(), Event::EnemySpawned { .. });
}

/// The drawer picks among the empty locations, an unrevealed one included, and
/// the draws go on once the enemy is there.
#[test]
fn an_enemy_printing_any_empty_location_spawns_where_its_drawer_chooses() {
    for (enemy, name) in [
        (acolyte::CODE, "Acolyte"),
        (wizard_of_the_order::CODE, "Wizard of the Order"),
        (codes::SERVANT_OF_MANY_MOUTHS, "Servant of Many Mouths"),
    ] {
        let session = drawing(enemy.clone())
            .with_location(location(ATTIC).as_card(attic::CODE))
            .with_location(location(CELLAR).as_card(cellar::CODE).unrevealed())
            .session()
            .confirm();

        assert_eq!(
            session.prompt().prompt,
            format!("Choose where {name} spawns.")
        );
        assert_eq!(session.prompt().responder, Responder::Investigator(DRAWER));
        assert_eq!(
            session.offered_targets(),
            [
                Some(OptionTarget::Location(ATTIC)),
                Some(OptionTarget::Location(CELLAR))
            ],
            "the Study and the Hallway each hold an investigator",
        );
        assert!(session.state().enemies.is_empty(), "{name} isn't in play");

        let session = session.pick(OptionTarget::Location(CELLAR));
        let spawned = sole_enemy(session.state());
        assert_eq!(spawned.code, enemy);
        assert_eq!(spawned.current_location, Some(CELLAR));
        assert_eq!(session.state().engaged_investigator(spawned.id), None);
        assert_event!(
            session.events(),
            Event::EnemySpawned { code, location: CELLAR, engaged_with: None, .. }
                if *code == enemy
        );
        assert!(session.state().encounter_discard.is_empty());

        // The lead's own draw is next, and nothing of the pause is left over.
        session.assert_at_encounter_draw();
        assert_eq!(session.prompt().responder, Responder::Investigator(LEAD));
        let session = session.confirm();
        assert_eq!(session.state().enemies.len(), 2, "the lead's Ghoul Minion");
    }
}

#[test]
fn only_the_drawer_answers_where_an_enemy_spawns() {
    let session = drawing(acolyte::CODE)
        .with_location(location(ATTIC).as_card(attic::CODE))
        .with_location(location(CELLAR).as_card(cellar::CODE))
        .session()
        .confirm();

    session.assert_rejects(|s| s.answer_as(LEAD, InputResponse::PickSingle(OptionId(0))));
}

/// One empty location is no choice, in interactive play too: the only prompts
/// are the pause on the drawn card and, once it has spawned, Acolyte's own
/// Forced ability.
#[test]
fn a_lone_empty_location_is_taken_without_a_prompt() {
    for interactive in [false, true] {
        let mut session = drawing(acolyte::CODE)
            .with_location(location(ATTIC).as_card(attic::CODE))
            .with_interactive_acknowledge(interactive)
            .session()
            .confirm();
        if interactive {
            session = session.pick(OptionTarget::DrawnEncounterCard);
            let spawned = sole_enemy(session.state()).id;
            session = session.pick(OptionTarget::Enemy(spawned));
        }

        session.assert_at_encounter_draw();
        assert_eq!(
            sole_enemy(session.state()).current_location,
            Some(ATTIC),
            "interactive: {interactive}"
        );
    }
}

#[test]
fn an_enemy_with_no_empty_location_to_spawn_at_is_discarded() {
    let session = drawing(acolyte::CODE).session().confirm();
    assert_discarded(&session, &acolyte::CODE);
}

/// Drew spawns at the Downtown in play, whichever of the two it is.
#[test]
fn wolf_man_drew_spawns_at_whichever_downtown_is_in_play() {
    for downtown in [
        downtown_first_bank_of_arkham::CODE,
        codes::DOWNTOWN_ARKHAM_ASYLUM,
    ] {
        let session = drawing(codes::WOLF_MAN_DREW)
            .with_location(location(DOWNTOWN).as_card(downtown.clone()))
            .session()
            .confirm();

        session.assert_at_encounter_draw();
        assert_eq!(
            sole_enemy(session.state()).current_location,
            Some(DOWNTOWN),
            "{downtown}"
        );
    }
}

#[test]
fn wolf_man_drew_is_discarded_with_no_downtown_in_play() {
    let session = drawing(codes::WOLF_MAN_DREW).session().confirm();
    assert_discarded(&session, &codes::WOLF_MAN_DREW);
}

/// The Masked Hunter goes to the investigator with the most clues, wherever
/// they are and whoever drew it.
#[test]
fn the_masked_hunter_spawns_engaged_with_the_investigator_with_the_most_clues() {
    let session = drawing_with(codes::THE_MASKED_HUNTER, seat(1).clues(2), seat(2).clues(1))
        .session()
        .confirm();

    session.assert_at_encounter_draw();
    let hunter = sole_enemy(session.state());
    assert_eq!(hunter.current_location, Some(HALLWAY));
    assert_eq!(session.state().engaged_investigator(hunter.id), Some(LEAD));
    assert_event_sequence!(
        session.events(),
        Event::EnemySpawned { code, location: HALLWAY, engaged_with: Some(LEAD), .. }
            if *code == codes::THE_MASKED_HUNTER,
        Event::EnemyEngaged { investigator: LEAD, .. },
    );
}

/// `glossary/Prey.md`: *"if multiple investigators are tied in meeting these
/// instructions, the lead investigator may decide among them"*. Nobody having a
/// clue is a tie at zero.
#[test]
fn the_lead_settles_a_tie_for_the_masked_hunters_prey() {
    for clues in [0, 2] {
        let session = drawing_with(
            codes::THE_MASKED_HUNTER,
            seat(1).clues(clues),
            seat(2).clues(clues),
        )
        .session()
        .confirm();

        session.assert_lead_asked_between(LEAD, &[LEAD, DRAWER]);
        assert_eq!(
            session.prompt().prompt,
            "The lead investigator chooses whom The Masked Hunter spawns engaged with."
        );
        assert!(session.state().enemies.is_empty(), "it isn't in play yet");

        let drawer = session.state().investigators[&DRAWER].card_anchor();
        let session = session.pick(drawer);
        session.assert_at_encounter_draw();
        let hunter = sole_enemy(session.state());
        assert_eq!(hunter.current_location, Some(STUDY));
        assert_eq!(
            session.state().engaged_investigator(hunter.id),
            Some(DRAWER)
        );
    }
}
