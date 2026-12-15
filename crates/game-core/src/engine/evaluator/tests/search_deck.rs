use super::*;

/// "Search the top 3 cards of your deck", with no filter.
fn search_top_three() -> Effect {
    dsl::search_deck(InvestigatorTarget::You, SearchScope::Top(3), None)
}

/// The option anchored to the card at `index` in investigator 1's deck.
fn deck_card(index: u8) -> OptionTarget {
    OptionTarget::DeckCard {
        investigator: INV,
        index: DeckIndex(index),
    }
}

#[test]
fn search_deck_top_n_auto_takes_single_eligible() {
    // One card in the deck top; no filter ⇒ sole eligible ⇒ auto-take.
    let session = at_turn_menu(seat(1).deck(["90001"]))
        .session()
        .resolve(INV, &search_top_three());

    let inv = &session.state().investigators[&INV];
    assert!(inv.hand.contains(&CardCode::new("90001")));
    assert!(inv.deck.is_empty());
    session.assert_at_turn_menu(INV);
}

#[test]
fn search_deck_with_no_eligible_cards_is_find_nothing_not_reject() {
    // Empty deck: 0 eligible ⇒ find nothing, still resolves (RR p.18 — a
    // search may legally find nothing; it is NOT a rejection).
    // A seat's deck is empty unless set.
    let session = at_turn_menu(seat(1))
        .session()
        .resolve(INV, &search_top_three());

    assert_eq!(session.rejection(), None);
    assert!(session.state().investigators[&INV].hand.is_empty());
    session.assert_at_turn_menu(INV);
}

#[test]
fn search_deck_top_n_suspends_on_two_eligible_then_takes_pick() {
    let session = at_turn_menu(seat(1).deck(["90001", "90002", "90003"]))
        .session()
        .resolve(INV, &search_top_three());
    assert_eq!(session.offered_at(&deck_card(1)), 1);

    // Pick the second eligible, "90002".
    let session = session.pick(deck_card(1));

    let inv = &session.state().investigators[&INV];
    assert!(inv.hand.contains(&CardCode::new("90002")));
    assert!(!inv.deck.contains(&CardCode::new("90002")));
    assert_eq!(inv.deck.len(), 2);
    session.assert_at_turn_menu(INV);
}

/// Each searched card is anchored by its position in the deck and labelled
/// with its name, and the prompt is anchored to the searched area (ADR 0011).
/// The area is the top 3 cut to the 2 cards the deck holds, so a host shows
/// no card that isn't there.
#[test]
fn search_deck_options_are_anchored_to_deck_positions_in_the_searched_area() {
    let session =
        at_turn_menu(seat(1).deck([test_support::TEST_ASSET, test_support::TEST_TREACHERY]))
            .session()
            .resolve(INV, &search_top_three());

    assert_eq!(session.offered_labels(), ["Test Asset", "Test Treachery"]);
    assert_eq!(
        session.offered_targets(),
        [Some(deck_card(0)), Some(deck_card(1))]
    );
    assert_eq!(
        session.prompt().target,
        Some(OptionTarget::SearchedTopOfDeck {
            investigator: INV,
            count: 2,
        }),
    );
}

/// A whole-deck search names the whole deck as its area.
#[test]
fn an_entire_deck_search_is_anchored_to_the_whole_deck() {
    let session =
        at_turn_menu(seat(1).deck([test_support::TEST_ASSET, test_support::TEST_TREACHERY]))
            .session()
            .resolve(
                INV,
                &dsl::search_deck(InvestigatorTarget::You, SearchScope::EntireDeck, None),
            );

    assert_eq!(session.prompt().target, Some(OptionTarget::PlayerDeck(INV)));
}
