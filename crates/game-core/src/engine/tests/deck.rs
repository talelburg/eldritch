use super::*;
use crate::engine::dispatch::cards;
use crate::test_support::TEST_REGISTRIES;

#[test]
fn deck_shuffle_is_deterministic_across_replay() {
    let deck = make_test_deck(20);
    let state_a = GameStateBuilder::new().with_rng_seed(123).build();
    let state_b = GameStateBuilder::new().with_rng_seed(123).build();
    let make_roster = || {
        vec![RosterEntry {
            investigator: CardCode::new(test_support::TEST_INV),
            deck: deck.clone(),
            random_basic_weaknesses: 0,
        }]
    };

    let result_a = seat_and_open(state_a, &make_roster(), 0, TEST_REGISTRIES);
    let result_b = seat_and_open(state_b, &make_roster(), 0, TEST_REGISTRIES);
    let id = InvestigatorId(1);

    assert_eq!(
        result_a.state.investigators[&id].deck,
        result_b.state.investigators[&id].deck
    );
    assert_eq!(
        result_a.state.investigators[&id].hand,
        result_b.state.investigators[&id].hand
    );
    assert_eq!(result_a.state.rng, result_b.state.rng);
}

#[test]
fn shuffling_a_player_deck_permutes_it_and_announces_it() {
    let original_deck = make_test_deck(8);
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).deck(original_deck.clone()))
        .with_rng_seed(99)
        .build();
    let mut events = Vec::new();
    cards::shuffle_player_deck(&mut Cx::for_test(&mut state, &mut events), INV);

    assert_event!(
        events,
        Event::DeckShuffled { investigator } if *investigator == INV
    );
    // Deck contains the same cards (multiset equal) but reordered.
    // Seed 99 moves at least one of the 8.
    let after = &state.investigators[&INV].deck;
    assert_ne!(after, &original_deck);
    assert_eq!(after.len(), original_deck.len());
    let mut sorted_before = original_deck.clone();
    sorted_before.sort();
    let mut sorted_after = after.clone();
    sorted_after.sort();
    assert_eq!(sorted_before, sorted_after);
}
