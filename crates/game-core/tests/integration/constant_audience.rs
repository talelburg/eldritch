//! Whom a constant reaches, whatever card it is on: a location's constant
//! affects the investigators standing there, and one a card is granted counts
//! like one it prints. The modified-value query's own tests cover the audiences
//! a modifier can have.
//!
//! Synthetic cards only (ADR 0016): no corpus card reaches past its controller
//! with anything but a modifier or a text-box blank.

use std::sync::LazyLock;

use card_dsl::card_data::CardType;
use card_dsl::dsl::{
    self, ConstantEffect, GrantTarget, InvestigatorAudience, InvestigatorConstant, LocationConstant,
};
use game_core::engine::enumerate::{self, TurnAction};
use game_core::engine::Registries;
use game_core::scenario::ScenarioRegistry;
use game_core::state::{GameState, GameStateBuilder, InvestigatorId, LocationId};
use game_core::test_support::{location, seat, MockRegistry, TEST_ASSET};

/// A location: *"Each investigator here cannot play assets."*
const NO_ASSETS_HERE: &str = "MOCK-CA-NO-ASSETS";
/// A location that prints nothing.
const PLAIN: &str = "MOCK-CA-PLAIN";
/// An asset that grants [`PLAIN`] *"Investigators cannot move here."*
const GRANTS_BLOCK: &str = "MOCK-CA-GRANTS-BLOCK";

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const THERE: LocationId = LocationId(11);

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_abilities(NO_ASSETS_HERE, || {
                dsl::abilities![dsl::constant(dsl::investigators(
                    InvestigatorAudience::AtSourceLocation,
                    InvestigatorConstant::CannotPlay(CardType::Asset),
                ))]
            })
            .with_abilities(GRANTS_BLOCK, || {
                dsl::abilities![dsl::constant(dsl::grant(
                    GrantTarget::Card(PLAIN.into()),
                    dsl::abilities![dsl::constant(ConstantEffect::Location(
                        LocationConstant::InvestigatorMovementBlocked
                    ))],
                ))]
            })
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// `INV`'s open turn at [`HERE`], with `in_play` and [`TEST_ASSET`] in hand.
/// [`HERE`] is `here` and connects to [`THERE`], which is `there`.
fn board(here: &str, there: &str, in_play: &[&str]) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(
            seat(1)
                .at(HERE)
                .resources(5)
                .hand([TEST_ASSET])
                .in_play(in_play.iter().copied()),
        )
        .with_location(location(HERE).code(here).connections([THERE]))
        .with_location(location(THERE).code(there).connections([HERE]))
        .open_turn(INV)
}

fn offers(state: &GameState, wanted: impl Fn(&TurnAction) -> bool) -> bool {
    enumerate::legal_actions(state, registries().cards)
        .iter()
        .any(wanted)
}

fn can_play_the_asset(here: &str, there: &str) -> bool {
    offers(&board(here, there, &[]).build(), |action| {
        matches!(action, TurnAction::PlayCard { .. })
    })
}

/// Whether `INV`, controlling `in_play`, may move to a [`PLAIN`] location.
fn can_move_to_plain(in_play: &[&str]) -> bool {
    offers(
        &board("MOCK-CA-START", PLAIN, in_play).build(),
        |action| matches!(action, TurnAction::Move { destination, .. } if *destination == THERE),
    )
}

/// Nobody controls the location, so only its audience can carry the ban to the
/// investigator standing there.
#[test]
fn a_locations_play_ban_stops_an_investigator_there_and_not_one_elsewhere() {
    assert!(!can_play_the_asset(NO_ASSETS_HERE, PLAIN));
    assert!(can_play_the_asset(PLAIN, NO_ASSETS_HERE));
}

#[test]
fn a_movement_block_granted_to_a_location_applies() {
    assert!(can_move_to_plain(&[]));
    assert!(!can_move_to_plain(&[GRANTS_BLOCK]));
}
