//! Research Librarian 01032's `[reaction] After Research Librarian enters play:
//! Search your deck for a [[Tome]] asset and add it to your hand. Shuffle your
//! deck.` end-to-end against the real `cards::REGISTRY`.
//!
//! Exercises the `EnteredPlay` reaction window (the card enters play → its
//! self-referential reaction window opens) and the deck-search filter (entire
//! deck ∩ `Tome` asset). With two eligible Tomes the search suspends for a
//! pick, which also drives the choice-from-reaction reentrancy
//! (`resume_choice` re-driving the window).
//!
//! Runs against `cards::TEST_REGISTRIES`.

use cards::impls::{guts, knife, medical_texts, old_book_of_lore, research_librarian};
use cards::TEST_REGISTRIES;
use game_core::assert_event;
use game_core::engine::{OptionTarget, Responder};
use game_core::event::Event;
use game_core::state::{CardCode, DeckIndex, GameStateBuilder, InvestigatorId, LocationId};
use game_core::test_support::{location, seat, BoardLookup as _, TestSession};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

/// Board: the active investigator's turn at `HERE`, with Research Librarian
/// in hand and `deck` as their deck.
fn board(deck: &[&str]) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .at(HERE)
                .hand([research_librarian::CODE])
                .deck(deck.iter().copied()),
        )
        .with_location(location(HERE))
        .open_turn(INV)
        .session()
}

/// Research Librarian as its own reaction window offers it: the in-play
/// instance it entered play as.
fn librarian(session: &TestSession) -> OptionTarget {
    session.state().card(INV, research_librarian::CODE)
}

#[test]
fn entering_play_tutors_the_only_tome_asset() {
    // Deck has exactly one Tome asset (Old Book), an asset that is not a Tome
    // and a skill.
    let s = board(&[old_book_of_lore::CODE, knife::CODE, guts::CODE])
        .play(INV, research_librarian::CODE);
    // Research Librarian entered play → its EnteredPlay reaction window opened.
    assert!(s.prompt().skippable, "EnteredPlay reaction window opens");

    // Fire the reaction. One eligible Tome ⇒ the search auto-takes (no second
    // prompt) ⇒ back to the turn menu.
    let target = librarian(&s);
    let s = s.pick(target);
    s.assert_at_turn_menu(INV);
    let inv = &s.state().investigators[&INV];
    assert!(
        inv.hand.contains(&CardCode::new(old_book_of_lore::CODE)),
        "the Tome asset was added to hand",
    );
    assert!(
        !inv.deck.contains(&CardCode::new(old_book_of_lore::CODE)),
        "and removed from the deck",
    );
    assert_event!(s.events(), Event::CardSearchedToHand { .. });
    assert_event!(s.events(), Event::DeckShuffled { .. });
}

/// The initiation gate reaches the reaction path too. `Effect::SearchDeck`
/// against an **empty** deck is provably inert — nothing to find, nothing to
/// shuffle — so RR "Ability" (*"a triggered ability can only be initiated if its
/// effect has the potential to change the game state…"*) bars the reaction and
/// no window offers it. Research Librarian still enters play normally.
#[test]
fn an_empty_deck_does_not_open_the_tutor_reaction() {
    let s = board(&[]).play(INV, research_librarian::CODE);
    assert!(
        s.state().investigators[&INV]
            .cards_in_play
            .iter()
            .any(|c| c.code == CardCode::new(research_librarian::CODE)),
        "Research Librarian still enters play — only its reaction is barred",
    );
    // No reaction offered for a search that cannot change the game state.
    s.assert_at_turn_menu(INV);
}

/// A **non-empty** deck with no eligible Tome is deliberately *not* proven inert
/// — the search's mandatory shuffle still reorders the deck — so the reaction is
/// offered and simply finds nothing (the gate's conservative reading).
#[test]
fn a_tomeless_but_non_empty_deck_still_offers_the_reaction() {
    let s = board(&[guts::CODE, guts::CODE]).play(INV, research_librarian::CODE);
    assert!(
        s.prompt().skippable,
        "EnteredPlay reaction window opens even with no eligible Tome",
    );
    // Fire it: 0 eligible cards ⇒ find nothing, shuffle anyway.
    let target = librarian(&s);
    let s = s.pick(target);
    assert!(
        !s.state().investigators[&INV]
            .hand
            .contains(&CardCode::new(guts::CODE)),
        "no Tome to find, so nothing was tutored",
    );
    assert_event!(s.events(), Event::DeckShuffled { .. });
}

#[test]
fn two_tome_assets_prompt_a_choice_then_tutor_the_pick() {
    // Two eligible Tome assets (Old Book at eligible index 0, Medical Texts at
    // index 1, deck order preserved) + non-Tome filler between them.
    let s = board(&[old_book_of_lore::CODE, guts::CODE, medical_texts::CODE])
        .play(INV, research_librarian::CODE);
    assert!(s.prompt().skippable, "EnteredPlay reaction window opens");

    // Fire the reaction → SearchDeck sees 2 eligible Tomes ⇒ suspends for a
    // card pick.
    let target = librarian(&s);
    let s = s.pick(target);
    assert_eq!(
        s.offered_targets(),
        [0, 2].map(|i| Some(OptionTarget::DeckCard {
            investigator: INV,
            index: DeckIndex(i),
        })),
        "2 eligible Tomes ⇒ the search suspends for a pick, each anchored by its position",
    );
    assert_eq!(
        s.prompt().target,
        Some(OptionTarget::PlayerDeck(INV)),
        "the whole deck is searched",
    );
    assert_eq!(s.prompt().responder, Responder::Investigator(INV));

    // Pick the second eligible Tome (Medical Texts). On Done, resume_choice
    // re-drives the still-open reaction window so it closes (Task 4).
    let card = s.state().deck_card(INV, medical_texts::CODE);
    let s = s.pick(card);
    let inv = &s.state().investigators[&INV];
    assert!(
        inv.hand.contains(&CardCode::new(medical_texts::CODE)),
        "the picked Tome was added to hand",
    );
    assert!(
        !inv.deck.contains(&CardCode::new(medical_texts::CODE)),
        "and removed from the deck",
    );
    assert!(
        inv.deck.contains(&CardCode::new(old_book_of_lore::CODE)),
        "the unpicked Tome stays in the deck",
    );
    assert_event!(s.events(), Event::DeckShuffled { .. });
    // The reaction window closed.
    s.assert_at_turn_menu(INV);
}
