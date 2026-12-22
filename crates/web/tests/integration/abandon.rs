//! Abandoning the game being played: the creator's entry in the board's ⋯
//! menu, which asks first, and the toast everyone else gets.
//!
//! Each game is Tal's, with Sam and Jo as members, at The Midnight Masks. Tal
//! is [`YOU`].
#![cfg(target_arch = "wasm32")]

use game_core::engine::EngineOutcome;
use game_core::scenario::{ScenarioEnding, ScenarioId};
use game_core::state::InvestigatorId;
use leptos::prelude::*;
use leptos::task;
use protocol::event_log::Answered;
use protocol::logged_answer::LoggedResponse;
use protocol::{
    AbandonRefusal, AccountId, Applied, ClientMessage, LogPosition, Refusal, ServerMessage,
};
use wasm_bindgen_test::*;

use crate::campaign_page::used_page;
use crate::common::{arrives, BoardHandle, YOU};
use crate::lobby::{click, sent, texts, SAM};
use crate::more_menu::{choose, open_menu};
use crate::reassign::{self, BOARD_MENU};

/// The board's entry.
const ENTRY: &str = "Abandon The Midnight Masks";

/// The scenario every game here plays.
fn midnight_masks() -> ScenarioId {
    ScenarioId::new("the-midnight-masks")
}

/// The board of Tal's Midnight Masks as `you` sees it, at a prompt unless
/// `outcome` says otherwise.
async fn mount(you: AccountId, outcome: Option<EngineOutcome>) -> BoardHandle {
    let handle = reassign::mount_as(you, outcome).await;
    handle.store.update(|s| {
        s.game.as_mut().expect("a game is loaded").scenario_id = Some(midnight_masks());
    });
    task::tick().await;
    handle
}

/// [`mount`] for Tal, with the confirmation open.
async fn mount_asking() -> BoardHandle {
    let handle = mount(YOU, None).await;
    open_menu(&handle, BOARD_MENU).await;
    choose(&handle, BOARD_MENU, ENTRY).await;
    handle
}

/// What the open confirmation says, a paragraph each; empty while none is
/// open.
pub(crate) fn asked(handle: &BoardHandle) -> Vec<String> {
    texts(handle, ".confirm-dialog p")
}

/// `by` abandoned The Midnight Masks.
fn abandoned(by: AccountId) -> ServerMessage {
    ServerMessage::GameAbandoned {
        by,
        scenario_id: midnight_masks(),
    }
}

/// The `CampaignPage` that follows an abandon, for `you`.
fn page_for(you: AccountId) -> ServerMessage {
    ServerMessage::CampaignPage {
        build: protocol::build_id().to_string(),
        you,
        view: used_page(),
        joined: false,
    }
}

#[wasm_bindgen_test]
async fn the_creator_abandons_a_game_from_the_board_once_confirmed() {
    let mut handle = mount_asking().await;

    assert_eq!(
        asked(&handle),
        [
            "Abandon The Midnight Masks?",
            "The campaign goes back to just before it, with trauma, experience and the campaign \
             log as they were. The unfinished game is deleted for everyone. Investigators who \
             started it still count as used.",
        ]
    );
    assert!(handle.rx.try_recv().is_err(), "nothing is sent yet");

    click(&handle, ".confirm-dialog .confirm-abandon");
    task::tick().await;

    assert!(matches!(sent(&mut handle), ClientMessage::AbandonGame));
    assert!(asked(&handle).is_empty(), "the confirmation closes");
}

#[wasm_bindgen_test]
async fn cancelling_an_abandon_sends_nothing() {
    let mut handle = mount_asking().await;

    click(&handle, ".confirm-dialog .confirm-cancel");
    task::tick().await;

    assert!(asked(&handle).is_empty(), "the confirmation closes");
    assert!(handle.rx.try_recv().is_err(), "nothing was sent");
}

#[wasm_bindgen_test]
async fn only_the_creator_is_offered_abandon_and_not_once_the_game_finished() {
    for (you, outcome) in [(SAM, None), (YOU, Some(EngineOutcome::Done))] {
        let handle = mount(you, outcome).await;
        assert!(!open_menu(&handle, BOARD_MENU)
            .await
            .contains(&ENTRY.to_string()));
    }
}

/// The last answer of `handle`'s game arrives, finishing it with no resolution
/// reached.
async fn finishes(handle: &BoardHandle) {
    let mut state = handle
        .store
        .with_untracked(|s| s.game.clone().expect("a game is loaded"));
    state.ending = Some(ScenarioEnding::NoResolution);
    arrives(
        handle,
        ServerMessage::Applied(Applied {
            answered: LogPosition(0),
            by: InvestigatorId(1),
            response: LoggedResponse::Confirm,
            what: Answered::Confirm,
            prompt: LogPosition(1),
            state: Box::new(state),
            events: Vec::new(),
            outcome: EngineOutcome::Done,
        }),
    )
    .await;
}

/// Another member gives the last answer while Tal's confirmation is open.
#[wasm_bindgen_test]
async fn the_confirmation_closes_when_the_game_finishes() {
    let handle = mount_asking().await;

    finishes(&handle).await;

    assert!(asked(&handle).is_empty());
}

#[wasm_bindgen_test]
async fn the_confirmation_closes_when_another_tab_abandons_the_game() {
    let handle = mount_asking().await;

    arrives(&handle, abandoned(YOU)).await;
    assert!(asked(&handle).is_empty());

    arrives(&handle, page_for(YOU)).await;
    assert!(asked(&handle).is_empty());
    assert_eq!(texts(&handle, ".campaign-page").len(), 1);
}

#[wasm_bindgen_test]
async fn everyone_but_the_creator_is_told_who_abandoned_what_over_the_campaign_page() {
    for (you, toast) in [
        (SAM, vec!["Tal abandoned The Midnight Masks."]),
        (YOU, Vec::new()),
    ] {
        let handle = mount(you, None).await;

        arrives(&handle, abandoned(YOU)).await;
        arrives(&handle, page_for(you)).await;

        assert_eq!(texts(&handle, ".campaign-page").len(), 1);
        assert_eq!(texts(&handle, ".toast"), toast);
    }
}

/// The finishing answer landed before Tal's abandon did, and the page after it
/// is held behind the final board; or another tab's abandon did, and the page is
/// up.
#[wasm_bindgen_test]
async fn a_refused_abandon_says_what_became_of_the_game() {
    for (reason, toast) in [
        (
            AbandonRefusal::CampaignUnreadable,
            "This server version can't read the campaign the game would go back to, so nothing \
             was deleted.",
        ),
        (
            AbandonRefusal::Failed,
            "Couldn't abandon the game, try again.",
        ),
    ] {
        let handle = mount(YOU, None).await;
        arrives(&handle, ServerMessage::AbandonRefused { reason }).await;
        assert_eq!(texts(&handle, ".toast"), [toast]);
    }

    let refused = ServerMessage::AbandonRefused {
        reason: AbandonRefusal::NoUnfinishedGame,
    };
    let handle = mount_asking().await;
    finishes(&handle).await;
    arrives(&handle, page_for(YOU)).await;
    arrives(&handle, refused.clone()).await;
    assert_eq!(
        texts(&handle, ".toast"),
        ["The game had already finished, so nothing was deleted."]
    );

    let handle = mount(YOU, None).await;
    arrives(&handle, abandoned(YOU)).await;
    arrives(&handle, page_for(YOU)).await;
    arrives(&handle, refused).await;
    assert_eq!(
        texts(&handle, ".toast"),
        ["The game had already been abandoned."]
    );
}

/// Sam's answer was on its way when Tal abandoned the game.
#[wasm_bindgen_test]
async fn an_answer_that_crossed_the_abandon_is_no_client_bug() {
    let handle = mount(SAM, None).await;
    arrives(&handle, abandoned(YOU)).await;
    arrives(&handle, page_for(SAM)).await;

    arrives(&handle, ServerMessage::Rejected(Refusal::NotStarted)).await;

    assert_eq!(
        handle.store.with_untracked(|s| s.last_rejection.clone()),
        None
    );
}
