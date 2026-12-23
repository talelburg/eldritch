//! The zero, one and many cases of each spawn shape, and the choice among many.
//! A card's own shape, drawn through the whole loop, is
//! `crates/cards/tests/integration/spawn_instructions.rs`'s.

use card_dsl::card_data::{HealthValue, PreyDirection, PreyMeasure};

use super::*;
use crate::state::{Continuation, GameStateBuilder};
use crate::test_support::{enemy, location, seat, TEST_REGISTRIES};
use crate::{assert_event, assert_no_event};

const DRAWER: InvestigatorId = InvestigatorId(1);
const OTHER: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const THERE: LocationId = LocationId(11);
const ELSEWHERE: LocationId = LocationId(12);
/// The drawn enemy: no card, and in no registry but these tests' metadata.
const PROBE: &str = "_spawn_probe";

const MOST_CLUES: Prey = Prey::Ranked {
    direction: PreyDirection::Highest,
    measure: PreyMeasure::Clues,
};

fn probe(location: SpawnLocation, prey: Prey) -> CardMetadata {
    CardMetadata {
        code: PROBE.into(),
        name: "Spawn Probe".into(),
        text: None,
        traits: Vec::new(),
        back_name: None,
        back_text: None,
        pack_code: "_synth".into(),
        weakness: None,
        is_unique: false,
        kind: CardKind::Enemy {
            fight: 1,
            evade: 1,
            damage: 0,
            horror: 0,
            health: Some(HealthValue::Fixed(1)),
            victory: None,
            spawn: Some(Spawn { location }),
            surge: false,
            peril: false,
            hunter: false,
            retaliate: false,
            prey,
            quantity: 1,
        },
    }
}

/// Three locations, named "Here", "There" and "There".
fn board() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).name("Here"))
        .with_location(location(THERE).name("There"))
        .with_location(location(ELSEWHERE).name("There"))
}

/// `DRAWER` draws a probe printing `location` and `prey`.
fn draw(state: &mut GameState, location: SpawnLocation, prey: Prey) -> Vec<Event> {
    let mut events = Vec::new();
    let outcome = spawn_enemy(
        &mut Cx::for_test(state, &mut events),
        DRAWER,
        PROBE.into(),
        &probe(location, prey),
        Owner::EncounterDeck,
    );
    assert_eq!(outcome, EngineOutcome::Done);
    events
}

/// The locations or investigators the pending spawn choice is among.
#[track_caller]
fn asked(state: &GameState) -> &SpawnCandidates {
    match state.continuations.top() {
        Some(Continuation::SpawnChoice(frame)) => &frame.candidates,
        other => panic!("no spawn choice is pending: {other:?}"),
    }
}

fn locations(ids: &[LocationId]) -> SpawnCandidates {
    SpawnCandidates::Locations {
        spawner: DRAWER,
        locations: ids.to_vec(),
    }
}

/// The probe went to the encounter discard pile, and nothing is asked.
#[track_caller]
fn assert_discarded(state: &GameState, events: &[Event]) {
    assert!(state.enemies.is_empty());
    assert_eq!(state.encounter_discard, [CardCode::new(PROBE)]);
    assert!(state.continuations.top().is_none());
    assert_no_event!(events, Event::EnemySpawned { .. });
}

/// Two locations in play sharing the printed name are an ordinary choice.
#[test]
fn two_locations_with_the_printed_name_are_a_choice() {
    let mut state = board().with_seat(seat(1).at(HERE)).build();
    let events = draw(
        &mut state,
        SpawnLocation::Named("There".into()),
        Prey::Default,
    );
    assert_eq!(asked(&state), &locations(&[THERE, ELSEWHERE]));
    assert!(state.enemies.is_empty(), "asked before it enters play");
    assert_no_event!(events, Event::EnemySpawned { .. });
}

/// An enemy at a location, whatever its state, keeps it from being empty, and
/// so does an investigator. `glossary/Empty_Location.md`.
#[test]
fn a_location_with_any_enemy_or_investigator_is_not_empty() {
    let ready = enemy(1).at(THERE);
    let exhausted = enemy(1).at(THERE).exhausted();
    let engaged = enemy(1).at(THERE).engaged_with(OTHER);
    for (what, there) in [
        ("ready", ready),
        ("exhausted", exhausted),
        ("engaged", engaged),
    ] {
        let mut state = board()
            .with_location(location(ELSEWHERE).unrevealed())
            .with_seat(seat(1).at(HERE))
            .with_seat(seat(2).at(THERE))
            .with_enemy(there)
            .build();
        // Leave the enemy alone there, so only it can rule the location out.
        if what != "engaged" {
            state
                .investigators
                .get_mut(&OTHER)
                .unwrap()
                .current_location = None;
        }
        draw(&mut state, SpawnLocation::AnyEmptyLocation, Prey::Default);
        let probe = state.enemies.values().find(|e| e.code.as_str() == PROBE);
        assert_eq!(
            probe.expect("one location is empty").current_location,
            Some(ELSEWHERE),
            "{what}"
        );
    }
}

#[test]
fn several_empty_locations_are_a_choice() {
    let mut state = board().with_seat(seat(1).at(HERE)).build();
    draw(&mut state, SpawnLocation::AnyEmptyLocation, Prey::Default);
    assert_eq!(asked(&state), &locations(&[THERE, ELSEWHERE]));
}

#[test]
fn no_empty_location_discards_the_enemy() {
    let mut state = board()
        .with_seat(seat(1).at(HERE))
        .with_enemy(enemy(1).at(THERE))
        .with_enemy(enemy(2).at(ELSEWHERE))
        .build();
    let events = {
        let mut events = Vec::new();
        let metadata = probe(SpawnLocation::AnyEmptyLocation, Prey::Default);
        let mut cx = Cx::for_test(&mut state, &mut events);
        spawn_enemy(
            &mut cx,
            DRAWER,
            PROBE.into(),
            &metadata,
            Owner::EncounterDeck,
        );
        events
    };
    assert_eq!(state.enemies.len(), 2);
    assert_eq!(state.encounter_discard, [CardCode::new(PROBE)]);
    assert_event!(events, Event::CardDiscarded { .. });
}

/// Distance doesn't matter: the locations aren't even connected.
#[test]
fn engaged_with_prey_takes_the_best_investigator_anywhere_on_the_map() {
    let mut state = board()
        .with_seat(seat(1).at(HERE))
        .with_seat(seat(2).at(THERE).clues(1))
        .build();
    let events = draw(&mut state, SpawnLocation::EngagedWithPrey, MOST_CLUES);
    let spawned = state.enemies.values().next().expect("it spawned").id;
    assert_eq!(state.engaged_investigator(spawned), Some(OTHER));
    assert_event!(
        events,
        Event::EnemySpawned {
            location: THERE,
            engaged_with: Some(OTHER),
            ..
        }
    );
}

/// The prey is engaged outright: someone else at their location doesn't tie.
#[test]
fn engaged_with_prey_engages_its_prey_beside_another_investigator() {
    let mut state = board()
        .with_seat(seat(1).at(HERE))
        .with_seat(seat(2).at(HERE).clues(1))
        .build();
    draw(&mut state, SpawnLocation::EngagedWithPrey, MOST_CLUES);
    let spawned = state.enemies.values().next().expect("it spawned").id;
    assert_eq!(state.engaged_investigator(spawned), Some(OTHER));
}

#[test]
fn engaged_with_prey_asks_among_tied_investigators() {
    let mut state = board()
        .with_seat(seat(1).at(HERE).clues(1))
        .with_seat(seat(2).at(THERE).clues(1))
        .with_seat(seat(3).at(THERE))
        .with_lead(OTHER)
        .build();
    draw(&mut state, SpawnLocation::EngagedWithPrey, MOST_CLUES);
    assert_eq!(
        asked(&state),
        &SpawnCandidates::Investigators(vec![OTHER, DRAWER]),
        "in player order"
    );
}

#[test]
fn engaged_with_prey_discards_the_enemy_with_nobody_on_the_map() {
    let mut state = board().with_seat(seat(1)).build();
    let events = draw(&mut state, SpawnLocation::EngagedWithPrey, MOST_CLUES);
    assert_discarded(&state, &events);
}

/// Validate-first: a malformed answer, which no session step can name, leaves
/// the frame as it was.
#[test]
fn a_spawn_choice_rejects_a_bad_answer_and_keeps_its_frame() {
    let mut state = board().with_seat(seat(1).at(HERE)).build();
    draw(&mut state, SpawnLocation::AnyEmptyLocation, Prey::Default);
    let before = state.continuations.top().cloned();
    for response in [
        InputResponse::PickSingle(OptionId(2)),
        InputResponse::Confirm,
    ] {
        let mut events = Vec::new();
        let outcome = resume_spawn_choice(&mut Cx::for_test(&mut state, &mut events), &response);
        assert!(
            matches!(outcome, EngineOutcome::Rejected { .. }),
            "{response:?}: {outcome:?}"
        );
        assert_eq!(state.continuations.top().cloned(), before, "{response:?}");
        assert!(events.is_empty() && state.enemies.is_empty());
    }
}
