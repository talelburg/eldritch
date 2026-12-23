//! Whom a constant reaches, whatever card it is on: a location's constant
//! affects the investigators standing there, and one a card is granted counts
//! like one it prints.
//!
//! No corpus card reaches past its controller with anything but a modifier or a
//! text-box blank.

use card_dsl::card_data::CardType;
use card_dsl::dsl::{
    self, ConstantEffect, GrantTarget, InvestigatorAudience, InvestigatorConstant, LocationConstant,
};
use game_core::test_support::{location, MockRegistry};

use crate::constants::{self, HERE, THERE};

/// A location: *"Each investigator here cannot play assets."*
const NO_ASSETS_HERE: &str = "MOCK-CA-NO-ASSETS";
/// A location that prints nothing.
const PLAIN: &str = "MOCK-CA-PLAIN";
/// An asset that grants [`PLAIN`] *"Investigators cannot move here."*
const GRANTS_BLOCK: &str = "MOCK-CA-GRANTS-BLOCK";

/// This file's probes, layered into `registry`.
pub(super) fn with_audience_probes(registry: MockRegistry) -> MockRegistry {
    registry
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
}

/// Whether `INV` may play the asset at a location printing `here`, connected to
/// one printing `there`.
fn can_play_between(here: &str, there: &str) -> bool {
    constants::can_play_the_asset(&constants::board(
        &[],
        location(HERE).code(here),
        location(THERE).code(there),
    ))
}

/// Whether `INV`, controlling `in_play`, may move to a [`PLAIN`] location.
fn can_move_to_plain(in_play: &[&str]) -> bool {
    constants::can_move_there(&constants::board(
        in_play,
        location(HERE),
        location(THERE).code(PLAIN),
    ))
}

/// Nobody controls the location, so only its audience can carry the ban to the
/// investigator standing there.
#[test]
fn a_locations_play_ban_stops_an_investigator_there_and_not_one_elsewhere() {
    assert!(!can_play_between(NO_ASSETS_HERE, PLAIN));
    assert!(can_play_between(PLAIN, NO_ASSETS_HERE));
}

#[test]
fn a_movement_block_granted_to_a_location_applies() {
    assert!(can_move_to_plain(&[]));
    assert!(!can_move_to_plain(&[GRANTS_BLOCK]));
}
