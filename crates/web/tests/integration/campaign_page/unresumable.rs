//! A campaign whose game the server can't resume: its page says so in the
//! next scenario's place, and nothing can be done there but reading the
//! campaign introduction and the creator's Abandon, which asks first.

use game_core::scenario::ScenarioId;
use leptos::task;
use protocol::campaign_page::CampaignPageView;
use protocol::{
    AccountId, ClientMessage, ReplayCause, ServerMessage, UnresumableCause, UnresumableSummary,
};
use wasm_bindgen_test::*;

use crate::abandon::asked;
use crate::campaign_page::{mount_page, used_page};
use crate::common::{arrives, YOU};
use crate::lobby::{click, sent, texts, HEADER, SAM};
use crate::more_menu::open_menu;

/// Every button on the page but the ⋯ menu's and the invite link's.
const CONTROLS: &str = ".campaign-page button:not(.more-menu-toggle):not(.copy-link)";

/// The button that reads the campaign introduction, which every member keeps.
const READ: &str = "Read the campaign introduction";

/// Tal's played campaign, whose The Gathering stopped at its 215th answer.
pub(crate) fn stopped() -> CampaignPageView {
    CampaignPageView {
        unresumable: Some(UnresumableSummary {
            reason: UnresumableCause::Replay {
                seq: 214,
                cause: ReplayCause::Rejected,
            },
            logged_answers: 340,
            created_build: Some("older-build".to_string()),
            server_build: "newer-build".to_string(),
        }),
        ..used_page()
    }
}

/// The `CampaignPage` frame of `view` for `you`.
fn page(view: CampaignPageView, you: AccountId) -> ServerMessage {
    ServerMessage::CampaignPage {
        build: protocol::build_id().to_string(),
        you,
        view,
        joined: false,
    }
}

#[wasm_bindgen_test]
async fn the_notice_says_where_the_game_stopped_and_offers_the_creator_only_abandon() {
    let handle = mount_page(stopped(), YOU, false).await;

    assert_eq!(
        texts(&handle, ".next-box p"),
        [
            "The Gathering can't be resumed",
            "Stopped at action 215 of 340: the engine now refuses that answer",
            "It started on build older-build, and the server runs build newer-build.",
            "The game is kept as it was: if the server rolls back to its build, it opens again.",
        ]
    );
    assert_eq!(texts(&handle, CONTROLS), [READ, "Abandon The Gathering…"]);
    assert_eq!(
        texts(&handle, ".seating-position").len(),
        2,
        "the investigators stay"
    );
    assert_eq!(open_menu(&handle, HEADER).await, ["Delete campaign"]);
}

#[wasm_bindgen_test]
async fn another_member_is_told_who_can_abandon_it_and_only_reads() {
    let handle = mount_page(stopped(), SAM, false).await;

    assert_eq!(
        texts(&handle, ".next-box .waiting"),
        ["Tal can abandon it and go back."]
    );
    assert_eq!(texts(&handle, CONTROLS), [READ]);
    assert!(
        texts(&handle, ".campaign-page .more-menu-toggle").is_empty(),
        "no ⋯ menu has anything in it"
    );
}

/// The page has no add box to point them at.
#[wasm_bindgen_test]
async fn a_first_time_visitors_banner_says_only_that_they_joined() {
    let handle = mount_page(stopped(), SAM, true).await;

    assert_eq!(
        texts(&handle, ".joined-banner"),
        ["You've joined Tal's campaign."]
    );
}

#[wasm_bindgen_test]
async fn the_notices_abandon_warns_of_the_rollback_and_sends_only_once_confirmed() {
    let mut handle = mount_page(stopped(), YOU, false).await;

    click(&handle, ".next-box .abandon");
    task::tick().await;
    let said = asked(&handle);
    assert_eq!(
        said.first().map(String::as_str),
        Some("Abandon The Gathering?")
    );
    assert_eq!(
        said.last().map(String::as_str),
        Some("A rollback can no longer recover it.")
    );
    click(&handle, ".confirm-dialog .confirm-cancel");
    task::tick().await;
    assert!(asked(&handle).is_empty());
    assert!(handle.rx.try_recv().is_err(), "cancelling sends nothing");

    click(&handle, ".next-box .abandon");
    task::tick().await;
    click(&handle, ".confirm-dialog .confirm-abandon");
    task::tick().await;
    assert!(matches!(sent(&mut handle), ClientMessage::AbandonGame));
}

/// A new member opening the link broadcasts the page again, with the game
/// still there; an abandon from another tab broadcasts it without.
#[wasm_bindgen_test]
async fn the_confirmation_outlasts_the_page_changing_but_not_the_game_going() {
    let handle = mount_page(stopped(), YOU, false).await;
    click(&handle, ".next-box .abandon");
    task::tick().await;

    arrives(&handle, page(stopped(), YOU)).await;
    assert!(!asked(&handle).is_empty());

    arrives(&handle, page(used_page(), YOU)).await;
    assert!(asked(&handle).is_empty());
    assert_eq!(
        texts(&handle, ".next-scenario"),
        ["Next: The Gathering"],
        "the page is back to the next scenario"
    );
}

/// Sam opened the link straight onto the page, so only the page names Tal.
#[wasm_bindgen_test]
async fn a_member_on_the_notice_is_told_who_abandoned_the_game() {
    let handle = mount_page(stopped(), SAM, false).await;

    arrives(
        &handle,
        ServerMessage::GameAbandoned {
            by: YOU,
            scenario_id: ScenarioId::new("the-gathering"),
        },
    )
    .await;

    assert_eq!(texts(&handle, ".toast"), ["Tal abandoned The Gathering."]);
}
