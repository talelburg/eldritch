//! The campaign page: what a member sees of a campaign between Begin campaign
//! and Start.
//!
//! It is rendered from the `CampaignPage` the server sent, folded into the
//! store by the transport's own decode. One file per part of the page; the
//! helpers they share live here, beside the lobby's.
#![cfg(target_arch = "wasm32")]

mod adding;
mod connection;
mod ended;
mod header;
mod members;
mod offers;
mod ready;
mod seating;
mod sitting_out;
mod start;
mod what_happened;

use leptos::task;
use protocol::campaign_page::{CampaignPage, CampaignPageView};
use protocol::{AccountId, CampaignId, ServerMessage};
use web::store::{self, ClientState};

use crate::common::{self, BoardHandle, YOU};
use crate::lobby::{tals_ready_lobby, CAMPAIGN_ID};

/// Tal's campaign of Night of the Zealot, created by [`YOU`] with Sam a
/// member, begun with `picks` taken in order: each an investigator's card
/// code and the member who takes it, marked ready, as Begin campaign needs.
/// The first pick leads.
pub(crate) fn tals_begun_page(picks: &[(&str, AccountId)]) -> CampaignPage {
    tals_ready_lobby(picks)
        .begin(
            YOU,
            true,
            scenarios::night_of_the_zealot::CAMPAIGN.new_standard_record(),
            cards::weakness_pool::weakness_pool(),
            |_| 0,
        )
        .expect("Tal begins a campaign with picks")
}

/// The view of [`tals_begun_page`].
pub(crate) fn tals_page_with(picks: &[(&str, AccountId)]) -> CampaignPageView {
    tals_begun_page(picks).view()
}

/// Mount the app's main column at the campaign [`CAMPAIGN_ID`], signed in as
/// `you`, after the `CampaignPage` frame carrying `view` and `joined` arrived.
pub(crate) async fn mount_page(
    view: CampaignPageView,
    you: AccountId,
    joined: bool,
) -> BoardHandle {
    let mut client = ClientState {
        campaign_id: Some(CampaignId::new(CAMPAIGN_ID)),
        ..ClientState::default()
    };
    let frame = serde_json::to_string(&ServerMessage::CampaignPage {
        build: protocol::build_id().to_string(),
        you,
        view,
        joined,
    })
    .expect("a CampaignPage serializes");
    store::receive(&mut client, &cards::TEST_REGISTRY, &frame);
    let handle = common::mount_board(client, cards::TEST_REGISTRIES).await;
    task::tick().await;
    handle
}
