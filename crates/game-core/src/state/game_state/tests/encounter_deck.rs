use super::*;
use crate::state::GameStateBuilder;

#[test]
fn encounter_deck_and_discard_serde_roundtrip() {
    let state = GameStateBuilder::new()
        .with_encounter_deck([CardCode::new("filler1"), CardCode::new("filler2")])
        .with_encounter_discard([CardCode::new("filler99")])
        .build();

    let json = serde_json::to_string(&state).expect("serialize");
    let back: GameState = serde_json::from_str(&json).expect("deserialize");

    assert_eq!(back.encounter_deck.len(), 2);
    assert_eq!(back.encounter_deck[0], CardCode::new("filler1"));
    assert_eq!(back.encounter_deck[1], CardCode::new("filler2"));
    assert_eq!(back.encounter_discard.len(), 1);
    assert_eq!(back.encounter_discard[0], CardCode::new("filler99"));
}

#[test]
fn fresh_state_has_empty_encounter_deck_and_discard() {
    let state = GameStateBuilder::new().build();
    assert!(state.encounter_deck.is_empty());
    assert!(state.encounter_discard.is_empty());
}

#[test]
fn game_state_default_has_no_encounter_draw_pending() {
    let state = GameStateBuilder::new().build();
    assert_eq!(state.current_encounter_drawer(), None);
}
