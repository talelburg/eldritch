//! Notes and warnings: what an import says beside an imported deck, shown to
//! every member of the lobby, and kept with the deck once the campaign begins.
//! None of them refuses the deck: playability refuses, and nothing else does.
//!
//! Every deck served is a starter deck edited here, as in `import.rs`.

use cards::codes::{OVERZEALOUS, RANDOM_BASIC_WEAKNESS};
use cards::decklist::{DeckNote, DeckWarning};
use cards::impls::{lita_chantler, paranoia};
use cards::taboo;
use protocol::lobby::{ImportedDeck, LobbyView};
use serde_json::{json, Value};

use super::{
    begin_seen_by_both, deck_link, edited, import, only_pick, recv_lobby, serve_deck,
    tal_and_sam_at_the_gathering, TwoMembers,
};
use crate::common;
use crate::common::arkham_build::{DAISY_STARTER, ROLAND_STARTER, STARTERS};

/// arkham.build's complaint about a deck saved before its cards were chosen.
const TOO_FEW_CARDS: &str = "too_few_cards";

/// Have arkham.build call `deck`, a starter's JSON, half done.
pub(super) fn leave_half_done(deck: &mut Value) {
    deck["problem"] = json!(TOO_FEW_CARDS);
}

/// The warning a deck [`leave_half_done`] edited comes with.
pub(super) fn half_done_warning() -> DeckWarning {
    DeckWarning::Problem {
        problem: TOO_FEW_CARDS.to_string(),
    }
}

/// Sam pastes `pasted` into the new-investigator box; returns the imported
/// deck as Sam's socket and as Tal's are each sent it.
async fn imported_as_both_see(members: &mut TwoMembers, pasted: &str) -> [ImportedDeck; 2] {
    import(&mut members.sam_ws, pasted, None).await;
    let deck = |view: LobbyView| only_pick(&view).deck.clone();
    [
        deck(recv_lobby(&mut members.sam_ws).await.1),
        deck(recv_lobby(&mut members.tal_ws).await.1),
    ]
}

/// Serve the starter deck `starter`, edited by `edit`, as the arkham.build
/// deck `id`; Sam imports it, and both members' views of the deck are
/// returned.
async fn import_edited(
    members: &mut TwoMembers,
    id: &str,
    starter: &str,
    edit: impl FnOnce(&mut Value),
) -> [ImportedDeck; 2] {
    let link = serve_deck(members, id, edited(starter, edit));
    imported_as_both_see(members, &link).await
}

#[tokio::test]
async fn arkham_builds_own_problem_is_a_warning_both_members_see() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;

    let seen = import_edited(
        &mut members,
        "daisyHalfDone1",
        DAISY_STARTER,
        leave_half_done,
    )
    .await;

    for deck in seen {
        assert_eq!(deck.decklist.warnings, [half_done_warning()]);
        assert!(deck.decklist.notes.is_empty());
    }
}

/// A list newer than Eldritch has is stored the same: the client warns of it
/// for as long as it is newer.
#[tokio::test]
async fn a_taboo_list_is_kept_with_the_deck_and_is_no_stored_warning() {
    for list in [9, taboo::newest_list() + 1] {
        let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;

        let seen = import_edited(&mut members, "rolandTaboo1", ROLAND_STARTER, |deck| {
            deck["taboo_id"] = json!(list);
        })
        .await;

        for deck in seen {
            assert!(deck.decklist.warnings.is_empty());
            assert_eq!(deck.decklist.taboo, Some(list));
            assert!(deck.decklist.notes.is_empty());
        }
    }
}

#[tokio::test]
async fn an_unearned_lita_left_out_is_a_note_both_members_see() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;

    let seen = import_edited(&mut members, "rolandWithLita2", ROLAND_STARTER, |deck| {
        deck["slots"][lita_chantler::CODE.as_str()] = json!(1);
    })
    .await;

    for deck in seen {
        assert_eq!(deck.decklist.notes, [DeckNote::LitaLeftOut]);
        assert!(deck.decklist.warnings.is_empty());
        assert!(!deck.decklist.cards.contains_key(&lita_chantler::CODE));
    }
}

/// arkham.build's draw button swaps the `01000` placeholder for a basic
/// weakness of its own choosing.
#[tokio::test]
async fn a_listed_basic_weakness_is_a_note_that_the_campaign_draws_instead() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;

    let seen = import_edited(&mut members, "daisyDrewOne1", DAISY_STARTER, |deck| {
        let slots = deck["slots"].as_object_mut().expect("slots");
        slots.remove(RANDOM_BASIC_WEAKNESS.as_str());
        slots.insert(paranoia::CODE.as_str().to_string(), json!(1));
    })
    .await;

    for deck in seen {
        assert_eq!(
            deck.decklist.notes,
            [DeckNote::BasicWeaknessLeftOut {
                card: paranoia::CODE,
                name: "Paranoia".to_string(),
            }]
        );
        assert!(deck.decklist.warnings.is_empty());
        assert!(!deck.decklist.cards.contains_key(&paranoia::CODE));
    }
}

/// The draw button can pick a basic weakness from a cycle Eldritch doesn't
/// hold: it is left out all the same, and the note names it.
#[tokio::test]
async fn a_listed_basic_weakness_outside_the_corpus_is_a_note_naming_it() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;

    let seen = import_edited(&mut members, "daisyDrewCarcosa1", DAISY_STARTER, |deck| {
        let slots = deck["slots"].as_object_mut().expect("slots");
        slots.remove(RANDOM_BASIC_WEAKNESS.as_str());
        slots.insert(OVERZEALOUS.as_str().to_string(), json!(1));
    })
    .await;

    for deck in seen {
        assert_eq!(
            deck.decklist.notes,
            [DeckNote::BasicWeaknessLeftOut {
                card: OVERZEALOUS,
                name: "Overzealous".to_string(),
            }]
        );
        assert!(!deck.decklist.cards.contains_key(&OVERZEALOUS));
    }
}

#[tokio::test]
async fn a_starter_deck_has_no_notes_or_warnings() {
    for id in STARTERS {
        let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;

        let seen = imported_as_both_see(&mut members, &deck_link(id)).await;

        for deck in seen {
            assert!(deck.decklist.notes.is_empty(), "{id}: {:?}", deck.decklist);
            assert!(
                deck.decklist.warnings.is_empty(),
                "{id}: {:?}",
                deck.decklist
            );
        }
    }
}

#[tokio::test]
async fn begin_campaign_keeps_the_warnings_with_the_deck() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    let _ = import_edited(&mut members, "rolandHalfDone1", ROLAND_STARTER, |deck| {
        leave_half_done(deck);
        deck["taboo_id"] = json!(9);
    })
    .await;

    let view = begin_seen_by_both(&mut members).await;

    let decklist = &view.investigators[0].decklist;
    assert_eq!(decklist.warnings, [half_done_warning()]);
    assert_eq!(decklist.taboo, Some(9));
}

#[tokio::test]
async fn a_restart_keeps_the_notes_and_warnings() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    let [before, _] = import_edited(&mut members, "rolandAllOfIt1", ROLAND_STARTER, |deck| {
        deck["problem"] = json!("too_many_cards");
        deck["taboo_id"] = json!(9);
        deck["slots"][lita_chantler::CODE.as_str()] = json!(1);
    })
    .await;

    let restarted = common::spawn_server_on(members.pool.clone(), server::REGISTRIES).await;
    let mut ws = common::connect(restarted, &members.campaign_id).await;
    let (_, after, _) = recv_lobby(&mut ws).await;

    let after = only_pick(&after).deck.clone();
    assert_eq!(after.decklist.notes, [DeckNote::LitaLeftOut]);
    assert_eq!(
        after.decklist.warnings,
        [DeckWarning::Problem {
            problem: "too_many_cards".to_string()
        }]
    );
    assert_eq!(after, before);
}
