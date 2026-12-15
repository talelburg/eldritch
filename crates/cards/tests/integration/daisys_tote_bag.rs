//! Daisy's Tote Bag 01008 against the real corpus: *"You have 2 additional
//! hand slots, which can only be used to hold \[\[Tome\]\] assets."* Plus the
//! threat-area half of `glossary/Slots.md`: *"Each asset in an investigator's
//! play area or threat area with a slot symbol is held in a slot of that
//! type."*
//!
//! Mirrors `asset_slots.rs`: the real registries and a one-investigator open
//! turn with plenty of resources and actions.
//!
//! The cards: the Tote Bag 01008 is slot-less and grants the slots; The
//! Necronomicon 01009 is a Tome, a single Hand and a weakness; Old Book of Lore
//! 01031 and Medical Texts 01035 are Tomes, a single Hand each; Magnifying Glass
//! 01030 and Flashlight 01087 are Tools and Knife 01086 a Weapon, a single Hand
//! each.

use cards::impls::{
    daisys_tote_bag, flashlight, knife, magnifying_glass, medical_texts, old_book_of_lore,
    the_necronomicon,
};
use cards::TEST_REGISTRIES;
use game_core::engine::OptionTarget;
use game_core::state::{CardCode, GameStateBuilder, InvestigatorId, LocationId};
use game_core::test_support::{self, horror, seat, BoardLookup as _, Seat, TestSession};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(101);

/// A one-investigator open turn on `seat`, with plenty of resources and
/// actions.
fn session_with(seat: Seat) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat.at(HERE).resources(30).actions(8))
        .with_location(test_support::location(HERE))
        .open_turn(INV)
        .session()
}

fn codes_in_play(session: &TestSession) -> Vec<&str> {
    session.state().investigators[&INV]
        .cards_in_play
        .iter()
        .map(|c| c.code.as_str())
        .collect()
}

#[test]
fn four_hand_tomes_fit_with_the_tote_bag_in_play_and_a_fifth_does_not() {
    let mut session = session_with(seat(1).in_play([daisys_tote_bag::CODE]).hand([
        old_book_of_lore::CODE,
        old_book_of_lore::CODE,
        medical_texts::CODE,
        medical_texts::CODE,
        medical_texts::CODE,
    ]));
    for tome in [
        old_book_of_lore::CODE,
        old_book_of_lore::CODE,
        medical_texts::CODE,
        medical_texts::CODE,
    ] {
        session = session.play(INV, tome);
        session.assert_at_turn_menu(INV);
    }
    assert_eq!(
        codes_in_play(&session),
        vec![
            daisys_tote_bag::CODE,
            old_book_of_lore::CODE,
            old_book_of_lore::CODE,
            medical_texts::CODE,
            medical_texts::CODE
        ],
        "two default hand slots plus the Tote Bag's two hold four Tomes"
    );
    assert!(session.state().investigators[&INV].discard.is_empty());

    let tomes: Vec<_> = session.state().investigators[&INV]
        .cards_in_play
        .iter()
        .filter(|c| c.code.as_str() != daisys_tote_bag::CODE)
        .map(|c| Some(OptionTarget::CardInstance(c.instance_id)))
        .collect();
    let session = session.play(INV, medical_texts::CODE);
    assert_eq!(
        session.offered_targets(),
        tomes,
        "a fifth Tome needs one of the four discarded to make room",
    );
}

#[test]
fn a_third_non_tome_hand_asset_forces_make_room_despite_the_tote_bag() {
    let session = session_with(
        seat(1)
            .in_play([daisys_tote_bag::CODE, knife::CODE, flashlight::CODE])
            .hand([magnifying_glass::CODE]),
    );
    let knife = session.state().in_play(INV, knife::CODE);
    let flashlight = session.state().in_play(INV, flashlight::CODE);
    let tote_bag = session.state().in_play(INV, daisys_tote_bag::CODE);

    let session = session.play(INV, magnifying_glass::CODE);
    assert_eq!(
        (
            session.offered_at(&OptionTarget::CardInstance(knife)),
            session.offered_at(&OptionTarget::CardInstance(flashlight)),
            session.offered_at(&OptionTarget::CardInstance(tote_bag)),
        ),
        (1, 1, 0),
        "the Tote Bag's slots take only Tomes, so the two non-Tomes are the \
         candidates: {:?}",
        session.prompt()
    );

    let session = session.pick(OptionTarget::CardInstance(knife));
    session.assert_at_turn_menu(INV);
    assert_eq!(
        codes_in_play(&session),
        vec![
            daisys_tote_bag::CODE,
            flashlight::CODE,
            magnifying_glass::CODE
        ]
    );
    assert_eq!(
        session.state().investigators[&INV].discard,
        vec![CardCode::new(knife::CODE)]
    );
}

/// Two Tomes in the Tote Bag's slots and two non-Tomes in the default ones.
/// A third non-Tome can only displace a non-Tome: discarding a Tome frees a
/// slot the new asset cannot use, so no Tome is offered.
#[test]
fn a_non_tome_never_occupies_a_tote_bag_slot() {
    let session = session_with(
        seat(1)
            .in_play([
                daisys_tote_bag::CODE,
                old_book_of_lore::CODE,
                medical_texts::CODE,
                knife::CODE,
                flashlight::CODE,
            ])
            .hand([magnifying_glass::CODE]),
    );
    let old_book = session.state().in_play(INV, old_book_of_lore::CODE);
    let medical_texts = session.state().in_play(INV, medical_texts::CODE);
    let knife = session.state().in_play(INV, knife::CODE);
    let flashlight = session.state().in_play(INV, flashlight::CODE);

    let session = session.play(INV, magnifying_glass::CODE);
    assert_eq!(
        (
            session.offered_at(&OptionTarget::CardInstance(old_book)),
            session.offered_at(&OptionTarget::CardInstance(medical_texts)),
            session.offered_at(&OptionTarget::CardInstance(knife)),
            session.offered_at(&OptionTarget::CardInstance(flashlight)),
        ),
        (0, 0, 1, 1),
        "only the non-Tomes are make-room candidates: {:?}",
        session.prompt()
    );
}

/// The Necronomicon sits in the threat area with its Hand slot. With one hand
/// asset in play, a second one takes the investigator over the two default
/// hand slots, so one hand asset has to go.
#[test]
fn the_necronomicon_in_the_threat_area_counts_against_hand_capacity() {
    let session = session_with(
        seat(1)
            .in_play([knife::CODE])
            .threat_area([the_necronomicon::CODE])
            .hand([flashlight::CODE]),
    );
    let knife = session.state().in_play(INV, knife::CODE);

    let session = session.play(INV, flashlight::CODE);
    let session = session.pick(OptionTarget::CardInstance(knife));
    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&INV];
    assert_eq!(codes_in_play(&session), vec![flashlight::CODE]);
    assert_eq!(inv.discard, vec![CardCode::new(knife::CODE)]);
    assert_eq!(
        inv.threat_area
            .iter()
            .map(|c| c.code.as_str())
            .collect::<Vec<_>>(),
        vec![the_necronomicon::CODE]
    );
}

/// With horror on it, The Necronomicon is never a make-room candidate: *"It
/// cannot leave play while it has 1 or more horror on it."*, and
/// `glossary/Cannot.md`: *"The word "cannot" is absolute, and cannot be
/// countermanded by other abilities."* Crypt Chill 01167's ruling applies the
/// same reading to a discard the player chooses
/// (<https://arkhamdb.com/card/01167>): *"You cannot choose and discard The
/// Necronomicon or Baron Samedi because they 'cannot leave play'."*
///
/// Two hand assets beside it already over-fill the two hand slots, a layout
/// the engine never checks until the next asset enters. Playing a third
/// offers only the two play-area assets.
#[test]
fn make_room_never_offers_the_necronomicon_while_it_has_horror() {
    let session = session_with(
        seat(1)
            .in_play([knife::CODE, flashlight::CODE])
            .threat_area([(the_necronomicon::CODE, horror(3))])
            .hand([magnifying_glass::CODE]),
    );
    let knife = session.state().in_play(INV, knife::CODE);
    let flashlight = session.state().in_play(INV, flashlight::CODE);
    let necronomicon = session.state().in_play(INV, the_necronomicon::CODE);

    let session = session.play(INV, magnifying_glass::CODE);
    assert_eq!(
        (
            session.offered_at(&OptionTarget::CardInstance(knife)),
            session.offered_at(&OptionTarget::CardInstance(flashlight)),
            session.offered_at(&OptionTarget::CardInstance(necronomicon)),
        ),
        (1, 1, 0),
        "only the assets that can leave play are candidates: {:?}",
        session.prompt()
    );
}
