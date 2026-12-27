use card_dsl::card_data::{CardKind, ClueValue};
use card_dsl::dsl::{ConstantEffect, LocationConstant, LocationScope};

use super::*;
use crate::engine::{self, Registries};
use crate::event::Event;
use crate::test_support::MockRegistry;

/// Connects to [`HERE`], revealed, with no enemies.
const NEAR: LocationId = LocationId(11);
/// Named "Far" and printed [`TRAITED`]: unrevealed, not connecting, with no
/// enemies.
const FAR: LocationId = LocationId(12);
/// Revealed and not connecting, with an enemy at it.
const OCCUPIED: LocationId = LocationId(13);
/// Connects to [`HERE`], and its unrevealed side bars investigators.
const BARRED: LocationId = LocationId(14);

/// The code of a location with the trait `Probe`.
const TRAITED: &str = "_mtl_traited";
/// The code of a location whose unrevealed side bars investigators.
const BARRIER: &str = "_mtl_barrier";

fn registries() -> Registries {
    let mut traited = test_support::test_card_metadata(
        TRAITED,
        "Far",
        CardKind::Location {
            shroud: 1,
            printed_clues: ClueValue::Fixed(0),
            victory: None,
        },
    );
    traited.traits = vec!["Probe".to_owned()];
    Registries {
        cards: MockRegistry::new()
            .with_card(traited)
            .with_back_abilities(BARRIER, || {
                dsl::abilities![dsl::constant(ConstantEffect::Location(
                    LocationConstant::InvestigatorMovementBlocked
                ))]
            })
            .build(),
        ..TEST_REGISTRIES
    }
}

/// [`INV`]'s open turn at [`HERE`], with the four other locations in play.
fn board() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location(HERE).connections([NEAR, BARRED]))
        .with_location(location(NEAR))
        .with_location(location(FAR).code(TRAITED).name("Far").unrevealed())
        .with_location(location(OCCUPIED))
        .with_location(location(BARRED).code(BARRIER).unrevealed())
        .with_enemy(enemy(ENEMY.0).at(OCCUPIED).exhausted())
        .with_seat(seat(1).at(HERE))
        .open_turn(INV)
}

fn standing_at(session: &TestSession) -> Option<LocationId> {
    session.state().investigators[&INV].current_location
}

/// [`HERE`] and [`BARRED`] are in none of them, and the check that the effect
/// can do anything reads the same list.
#[test]
fn each_constraint_narrows_the_legal_destinations() {
    let state = board().build();
    let anywhere = LocationScope::anywhere;
    let probe = || CardFilter::with_trait("Probe");
    for (scope, expected) in [
        (anywhere(), vec![NEAR, FAR, OCCUPIED]),
        (anywhere().connecting(), vec![NEAR]),
        (anywhere().revealed(), vec![NEAR, OCCUPIED]),
        (anywhere().no_enemies(), vec![NEAR, FAR]),
        (anywhere().named("Far"), vec![FAR]),
        (anywhere().only(probe()), vec![FAR]),
        (anywhere().revealed().no_enemies(), vec![NEAR]),
        (anywhere().connecting().only(probe()), vec![]),
    ] {
        assert_eq!(
            engine::legal_destinations(&state, registries().cards, INV, &scope),
            expected,
            "{scope:?}"
        );
        assert_eq!(
            effect_can_change_state(
                &state,
                registries().cards,
                &ctx(),
                &dsl::move_to_location(scope.clone())
            ),
            !expected.is_empty(),
            "{scope:?}"
        );
    }
}

/// An eliminated investigator, or one at no location, has nowhere to move from.
#[test]
fn an_investigator_not_active_at_a_location_has_no_legal_destination() {
    for nobody in [seat(1), seat(1).at(HERE).status(Status::Defeated)] {
        let state = bare_board()
            .with_location(location(HERE))
            .with_location(location(NEAR))
            .with_seat(nobody)
            .build();
        let scope = LocationScope::anywhere();
        assert_eq!(
            engine::legal_destinations(&state, TEST_REGISTRIES.cards, INV, &scope),
            []
        );
    }
}

#[test]
fn several_destinations_are_offered_on_the_map_and_the_pick_is_moved_to() {
    let session = board().session().resolve(
        INV,
        &dsl::move_to_location(LocationScope::anywhere().no_enemies()),
    );
    assert_eq!(session.prompt().prompt, "Choose a location to move to");
    assert_eq!(
        session.offered_targets(),
        [NEAR, FAR].map(|id| Some(OptionTarget::Location(id)))
    );

    let session = session.pick(OptionTarget::Location(FAR));
    session.assert_at_turn_menu(INV);
    assert_eq!(standing_at(&session), Some(FAR));
    assert!(session.state().location(FAR).revealed);
}

/// Even in interactive play, where another chosen target would be shown as a
/// one-option pick.
#[test]
fn a_lone_destination_is_taken_without_a_prompt() {
    for interactive in [false, true] {
        let session = board()
            .with_interactive_acknowledge(interactive)
            .session()
            .resolve(
                INV,
                &dsl::move_to_location(LocationScope::anywhere().connecting()),
            );
        session.assert_at_turn_menu(INV);
        assert_eq!(standing_at(&session), Some(NEAR), "{interactive}");
    }
}

/// `glossary/Move.md`: *"If there is no valid destination for a move, the move
/// cannot be attempted."* The effect resolves all the same.
#[test]
fn with_no_destination_nothing_moves_and_nothing_is_rejected() {
    let session = board().session().resolve(
        INV,
        &dsl::move_to_location(LocationScope::anywhere().named("Nowhere")),
    );
    session.assert_at_turn_menu(INV);
    assert_eq!(standing_at(&session), Some(HERE));
    assert_no_event!(session.events(), Event::InvestigatorMoved { .. });
}
