//! Integration: Mysterious Chanting 01171 against the real corpus.
//!
//! Printed text (`data/arkhamdb-snapshot/pack/core/core_encounter.json`):
//!
//! > **Revelation** - Place 2 doom on the nearest \[\[Cultist\]\] enemy. If
//! > there are no \[\[Cultist\]\] enemies in play, search the encounter deck and
//! > discard pile for a \[\[Cultist\]\] enemy and draw it. Shuffle the encounter
//! > deck.
//!
//! Ruling (<https://arkhamdb.com/card/01171>): *"You either place 2 doom on an
//! existing **Cultist** enemy, or search for a new **Cultist** enemy of your
//! choice, but not both."*
//!
//! The \[\[Cultist\]\] enemies are Acolyte 01169 and Wizard of the Order 01170,
//! which both spawn at *"Any empty location."*; Ghoul Minion 01160 is an enemy
//! that isn't one, and Ancient Evils 01166 a treachery.

use card_dsl::card_data::CardCode;
use cards::impls::{acolyte, ancient_evils, mysterious_chanting, wizard_of_the_order};
use cards::{codes, TEST_REGISTRIES};
use game_core::engine::{OptionTarget, Responder};
use game_core::event::Event;
use game_core::state::{
    DeckIndex, DiscardIndex, EnemyId, GameStateBuilder, InvestigatorId, LocationId,
    MythosPhaseFrame, MythosResume, Phase,
};
use game_core::test_support::{enemy, location, seat, BoardLookup as _};
use game_core::{assert_event_count, assert_event_sequence, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const LEAD: InvestigatorId = InvestigatorId(2);
/// Where the drawer is. It connects to [`NEXT`], which connects to [`FAR`].
const HERE: LocationId = LocationId(10);
const NEXT: LocationId = LocationId(11);
const FAR: LocationId = LocationId(12);

const NEAR_ACOLYTE: EnemyId = EnemyId(1);
const FAR_ACOLYTE: EnemyId = EnemyId(2);
const GHOUL: EnemyId = EnemyId(3);

/// `INV` at [`HERE`] at Mythos step 1.4, with Mysterious Chanting on top of the
/// encounter deck, over `deck`, top first.
fn drawing_it(deck: &[CardCode]) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).connections([NEXT]))
        .with_location(location(NEXT).connections([HERE, FAR]))
        .with_location(location(FAR).connections([NEXT]))
        .with_seat(seat(1).at(HERE))
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([INV])
        .with_encounter_deck(
            [mysterious_chanting::CODE]
                .into_iter()
                .chain(deck.iter().cloned()),
        )
}

/// A \[\[Ghoul\]\] beside the drawer is nearer than either Acolyte, and takes
/// no doom. The search is skipped, and the deck keeps its order: only a search
/// shuffles it (`glossary/Search.md`: *"If an effect searches an entire deck,
/// the deck must be shuffled upon completion of the search."*).
#[test]
fn with_a_cultist_in_play_the_nearest_takes_two_doom_and_nothing_is_searched() {
    let deck = [
        acolyte::CODE,
        ancient_evils::CODE,
        codes::GHOUL_MINION,
        ancient_evils::CODE,
    ];
    let session = drawing_it(&deck)
        .with_encounter_discard([acolyte::CODE])
        .with_enemy(enemy(GHOUL.0).as_card(codes::GHOUL_MINION).at(HERE))
        .with_enemy(enemy(NEAR_ACOLYTE.0).as_card(acolyte::CODE).at(NEXT))
        .with_enemy(enemy(FAR_ACOLYTE.0).as_card(acolyte::CODE).at(FAR))
        .session()
        .confirm();

    session.assert_at_turn_menu(INV);
    let state = session.state();
    assert_eq!(state.enemy(NEAR_ACOLYTE).in_play.doom, 2);
    assert_eq!(state.enemy(FAR_ACOLYTE).in_play.doom, 0);
    assert_eq!(state.enemy(GHOUL).in_play.doom, 0);
    assert_eq!(state.enemies.len(), 3, "no enemy is drawn");
    assert_no_event!(session.events(), Event::EncounterDeckShuffled);
    assert_eq!(
        Vec::from(state.encounter_deck.clone()),
        deck,
        "the deck keeps its order",
    );
    assert_eq!(
        state.encounter_discard,
        [acolyte::CODE, mysterious_chanting::CODE],
        "the discard pile is not searched either",
    );
}

/// The option for the card `index` cards below the top of the encounter deck.
fn in_the_deck(index: u8) -> OptionTarget {
    OptionTarget::EncounterDeckCard {
        index: DeckIndex(index),
    }
}

/// The option for the card `index` cards above the bottom of the encounter
/// discard pile.
fn in_the_discard(index: u8) -> OptionTarget {
    OptionTarget::EncounterDiscardCard {
        index: DiscardIndex(index),
    }
}

/// The drawer picks, not the lead: the ruling's *"enemy of your choice"*.
#[test]
fn with_no_cultist_in_play_the_drawer_is_offered_each_different_one_once_per_pile() {
    let session = drawing_it(&[
        codes::GHOUL_MINION,
        acolyte::CODE,
        ancient_evils::CODE,
        acolyte::CODE,
        wizard_of_the_order::CODE,
    ])
    .with_encounter_discard([acolyte::CODE, acolyte::CODE, ancient_evils::CODE])
    .with_seat(seat(LEAD.0).at(HERE))
    .with_lead(LEAD)
    .with_enemy(enemy(GHOUL.0).as_card(codes::GHOUL_MINION).at(HERE))
    .session()
    .confirm();

    assert_eq!(
        session.offered_targets(),
        [in_the_deck(1), in_the_deck(4), in_the_discard(1)].map(Some),
    );
    assert_eq!(
        session.offered_labels(),
        ["Acolyte", "Wizard of the Order", "Acolyte"]
    );
    let request = session.prompt();
    assert_eq!(
        request.target,
        Some(OptionTarget::SearchedEncounterDeckAndDiscard)
    );
    assert_eq!(request.responder, Responder::Investigator(INV));
    assert!(!request.skippable, "an eligible card must be taken");
}

/// The search ends, shuffle included, before the enemy it found is drawn.
#[test]
fn an_enemy_picked_from_the_deck_is_drawn_after_the_shuffle_and_spawns_by_its_own_instruction() {
    let session = drawing_it(&[ancient_evils::CODE, acolyte::CODE, codes::GHOUL_MINION])
        .with_encounter_discard([acolyte::CODE])
        .session()
        .confirm()
        .pick(in_the_deck(1))
        .pick(OptionTarget::Location(FAR));

    session.assert_at_turn_menu(INV);
    let state = session.state();
    let spawned = state.sole_enemy();
    assert_eq!(spawned.code, acolyte::CODE);
    assert_eq!(spawned.current_location, Some(FAR));
    assert_eq!(spawned.in_play.doom, 1, "its own doom, and none of the 2");
    let mut deck = Vec::from(state.encounter_deck.clone());
    deck.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    assert_eq!(deck, [codes::GHOUL_MINION, ancient_evils::CODE]);
    assert_eq!(
        state.encounter_discard,
        [acolyte::CODE, mysterious_chanting::CODE],
        "the discarded Acolyte stays where it is",
    );
}

#[test]
fn an_enemy_picked_from_the_discard_pile_leaves_the_deck_whole_and_the_deck_is_shuffled() {
    let session = drawing_it(&[acolyte::CODE, codes::GHOUL_MINION])
        .with_encounter_discard([ancient_evils::CODE, acolyte::CODE, codes::GHOUL_MINION])
        .session()
        .confirm()
        .pick(in_the_discard(1));

    assert_event_sequence!(
        session.events(),
        Event::EncounterDeckShuffled,
        Event::CardRevealed { investigator: INV, code, .. } if *code == acolyte::CODE,
    );
    let session = session.pick(OptionTarget::Location(NEXT));
    session.assert_at_turn_menu(INV);
    let state = session.state();
    assert_eq!(state.sole_enemy().code, acolyte::CODE);
    assert_eq!(state.encounter_deck.len(), 2);
    assert!(state.encounter_deck.contains(&acolyte::CODE));
    assert_eq!(
        state.encounter_discard,
        [
            ancient_evils::CODE,
            codes::GHOUL_MINION,
            mysterious_chanting::CODE
        ],
    );
}

/// As the server plays, the lone Cultist is asked about too, and once picked
/// it is shown before it spawns.
#[test]
fn in_interactive_play_the_enemy_found_waits_for_its_drawer_to_resolve_it() {
    let paused = drawing_it(&[ancient_evils::CODE, acolyte::CODE, codes::GHOUL_MINION])
        .with_interactive_acknowledge(true)
        .session()
        .confirm()
        .pick(OptionTarget::DrawnEncounterCard)
        .pick(in_the_deck(1));

    assert_event_sequence!(
        paused.events(),
        Event::EncounterDeckShuffled,
        Event::CardRevealed { investigator: INV, code, .. } if *code == acolyte::CODE,
    );
    let request = paused.prompt();
    assert_eq!(request.prompt, "Resolve Acolyte.");
    assert_eq!(paused.offered_at(&OptionTarget::DrawnEncounterCard), 1);
    assert_eq!(request.responder, Responder::Investigator(INV));
    assert!(paused.state().enemies.is_empty());

    let session = paused
        .pick(OptionTarget::DrawnEncounterCard)
        .pick(OptionTarget::Location(NEXT));
    assert_eq!(session.state().sole_enemy().current_location, Some(NEXT));
}

#[test]
fn with_no_cultist_in_either_pile_nothing_is_drawn_and_the_deck_is_still_shuffled() {
    let session = drawing_it(&[codes::GHOUL_MINION, ancient_evils::CODE])
        .with_encounter_discard([codes::GHOUL_MINION])
        .session()
        .confirm();

    session.assert_at_turn_menu(INV);
    assert_event_count!(session.events(), 1, Event::EncounterDeckShuffled);
    assert_event_count!(session.events(), 1, Event::CardRevealed { .. });
    let state = session.state();
    assert!(state.enemies.is_empty());
    assert_eq!(state.encounter_deck.len(), 2);
    assert_eq!(
        state.encounter_discard,
        [codes::GHOUL_MINION, mysterious_chanting::CODE],
    );
}

/// The search is not a draw from the top, so an empty deck is not refilled
/// from the discard pile it looks through.
#[test]
fn with_the_deck_empty_the_discard_pile_is_searched_alone() {
    let session = drawing_it(&[])
        .with_encounter_discard([ancient_evils::CODE, acolyte::CODE])
        .session()
        .confirm()
        .pick(OptionTarget::Location(NEXT));

    let state = session.state();
    assert_eq!(state.sole_enemy().code, acolyte::CODE);
    assert!(state.encounter_deck.is_empty());
    assert_eq!(
        state.encounter_discard,
        [ancient_evils::CODE, mysterious_chanting::CODE],
    );
}
