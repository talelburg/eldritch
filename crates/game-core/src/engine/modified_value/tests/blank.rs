//! The elder sign under a text-box blank.
//!
//! Stubborn Detective 01103: *"While Stubborn Detective is at your location,
//! treat your investigator as if his or her printed text box were blank (except
//! for \[\[Traits\]\])."* [`elder_sign_outcome`] reads the investigator card
//! through the same lookup every other reader of it does, so a blank empties
//! its printed elder sign and leaves a granted one standing.

use super::*;

const HERE: LocationId = LocationId(10);
const ELSEWHERE: LocationId = LocationId(11);
const ID: InvestigatorId = InvestigatorId(1);

/// Investigator 1, printing an elder sign, at [`HERE`] with `in_play`, and the
/// blanking enemy at `blanker_at`.
fn board(blanker_at: LocationId, in_play: &[&str]) -> GameState {
    let blanker = enemy(50)
        .code(CardCode::new("blanks-investigators-here"))
        .at(blanker_at);
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_location(location(ELSEWHERE))
        .with_seat(seat(ID.0).at(HERE).in_play(in_play.iter().copied()))
        .with_enemy(blanker)
        .build();
    print_elder_sign(&mut state);
    state
}

/// Make investigator 1's card one that prints an elder sign. Set after the
/// build: the seat builder reads a card's metadata from the registry, and the
/// mock code prints only abilities.
fn print_elder_sign(state: &mut GameState) {
    state
        .investigators
        .get_mut(&ID)
        .expect("seated")
        .investigator_card
        .code = CardCode::new("elder-sign-clues-here");
}

fn elder_sign_modifier(state: &GameState) -> Option<IntExpr> {
    elder_sign_outcome(state, mock_registry(), ID).map(|outcome| outcome.modifier)
}

#[test]
fn a_blanked_investigator_has_no_elder_sign() {
    assert_eq!(elder_sign_modifier(&board(HERE, &[])), None);
}

#[test]
fn a_blank_at_another_location_leaves_the_elder_sign() {
    assert_eq!(
        elder_sign_modifier(&board(ELSEWHERE, &[])),
        Some(IntExpr::Count(Quantity::CluesAtControllerLocation))
    );
}

/// Whether investigator 1, printing an elder sign, has it with investigator 2
/// beside them and `blanked` controlling a card that blanks its controller.
fn has_elder_sign_with_blank_on(blanked: InvestigatorId) -> bool {
    let holding = |id: InvestigatorId| {
        let codes: &[&str] = if id == blanked {
            &["blanks-controller"]
        } else {
            &[]
        };
        seat(id.0).at(HERE).in_play(codes.iter().copied())
    };
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(holding(ID))
        .with_seat(holding(InvestigatorId(2)))
        .build();
    print_elder_sign(&mut state);
    elder_sign_modifier(&state).is_some()
}

/// A blank names who it reaches as any constant on an investigator does, so one
/// aimed at its controller blanks them and not the investigator beside them.
#[test]
fn a_blank_on_its_controller_reaches_nobody_else() {
    assert!(!has_elder_sign_with_blank_on(ID));
    assert!(has_elder_sign_with_blank_on(InvestigatorId(2)));
}

/// `glossary/Blank.md`: *"Text and/or icons gained from another source are
/// not blanked."* A granted elder sign is gained text, so it survives.
#[test]
fn a_granted_elder_sign_survives_the_blank() {
    assert_eq!(
        elder_sign_modifier(&board(HERE, &["grants-elder-sign"])),
        Some(IntExpr::Lit(5))
    );
}
