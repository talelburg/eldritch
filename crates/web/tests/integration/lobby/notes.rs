//! An imported deck's notes and warnings, shown beside its pick to every
//! member: what the import left out, and what to know before playing it.

use cards::decklist::{DeckNote, DeckWarning, Decklist};
use cards::impls::paranoia;
use protocol::lobby::LobbyView;
use wasm_bindgen_test::*;

use super::{
    entry, mount_lobby, pick_of, tals_lobby_with_picks, texts, with_imported, DAISY, ROLAND, SAM,
};
use crate::common::YOU;

/// Give `decklist` arkham.build's `too_few_cards` and taboo list 9, which
/// [`WARNINGS`] words.
pub(crate) fn warn(decklist: &mut Decklist) {
    decklist.warnings = vec![
        DeckWarning::Problem {
            problem: "too_few_cards".to_string(),
        },
        DeckWarning::TabooNotApplied,
    ];
    decklist.taboo = Some(9);
}

/// `view` with `investigator`'s imported deck noting Lita and Paranoia left
/// out, and warned of by [`warn`].
fn with_notes_and_warnings(view: LobbyView, investigator: &str) -> LobbyView {
    let mut view = with_imported(view, investigator, "Noted");
    let decklist = &mut pick_of(&mut view, investigator).deck.decklist;
    decklist.notes = vec![
        DeckNote::LitaLeftOut,
        DeckNote::BasicWeaknessLeftOut {
            card: paranoia::CODE,
            name: "Paranoia".to_string(),
        },
    ];
    warn(decklist);
    view
}

/// The warnings [`warn`] gives, as the lobby words them.
pub(crate) const WARNINGS: [&str; 2] = [
    "arkham.build flags this deck: too few cards.",
    "Built on taboo list 9, which isn't applied yet: Elusive and Dr. Milan Christopher play as printed.",
];

/// The notes every test expects, as the lobby words them.
const NOTES: [&str; 2] = [
    "Lita Chantler is left out: she hasn't been earned.",
    "Paranoia is left out: Begin campaign draws a random basic weakness instead.",
];

#[wasm_bindgen_test]
async fn your_imported_pick_shows_its_notes_and_warnings() {
    let view = with_notes_and_warnings(tals_lobby_with_picks(&[(ROLAND, YOU)]), ROLAND);
    let handle = mount_lobby(view, YOU, false).await;

    assert_eq!(
        texts(&handle, &entry(ROLAND, ".deck-warnings li")),
        WARNINGS
    );
    assert_eq!(texts(&handle, &entry(ROLAND, ".deck-notes li")), NOTES);
}

#[wasm_bindgen_test]
async fn another_members_imported_pick_shows_its_notes_and_warnings() {
    let view = with_notes_and_warnings(tals_lobby_with_picks(&[(DAISY, SAM)]), DAISY);
    let handle = mount_lobby(view, YOU, false).await;

    assert_eq!(texts(&handle, &entry(DAISY, ".deck-warnings li")), WARNINGS);
    assert_eq!(texts(&handle, &entry(DAISY, ".deck-notes li")), NOTES);
}

#[wasm_bindgen_test]
async fn an_imported_pick_with_none_shows_neither_list() {
    let view = with_imported(tals_lobby_with_picks(&[(DAISY, SAM)]), DAISY, "Plain");
    let handle = mount_lobby(view, YOU, false).await;

    assert!(texts(&handle, &entry(DAISY, ".deck-warnings")).is_empty());
    assert!(texts(&handle, &entry(DAISY, ".deck-notes")).is_empty());
}
