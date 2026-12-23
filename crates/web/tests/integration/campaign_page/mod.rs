//! The campaign page: what a member sees of a campaign between Begin campaign
//! and Start.
//!
//! It is rendered from the `CampaignPage` the server sent, folded into the
//! store by the transport's own decode. One file per part of the page; the
//! helpers they share live here, beside the lobby's.
#![cfg(target_arch = "wasm32")]

mod adding;
mod connection;
mod deck_update;
mod ended;
mod header;
mod introduction;
mod members;
mod not_updated;
mod offers;
mod ready;
mod seating;
mod sitting_out;
mod start;
mod unresumable;
mod warnings;
mod what_happened;
pub(crate) use unresumable::stopped;
pub(crate) use what_happened::{after_the_gathering_with, the_gathering};

use game_core::scenario::ScenarioId;
use game_core::state::{CampaignRecord, InvestigatorRecord};
use leptos::task;
use protocol::campaign_page::{CampaignPage, CampaignPageView};
use protocol::{AccountId, CampaignId, ServerMessage};
use web::store::{self, ClientState};

use crate::common::{self, BoardHandle, YOU};
use crate::lobby::{tals_ready_lobby, CAMPAIGN_ID, DAISY, ROLAND, SAM};

/// Sam's Daisy, then Tal's Roland: Daisy leads.
pub(crate) const PICKS: [(&str, AccountId); 2] = [(DAISY, SAM), (ROLAND, YOU)];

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

/// `view` once a Start for The Gathering has seated its first `count`
/// investigators, so they are used.
pub(crate) fn used_first(mut view: CampaignPageView, count: usize) -> CampaignPageView {
    for seated in view.investigators.iter_mut().take(count) {
        seated.first_seated_for = Some(ScenarioId::new("the-gathering"));
    }
    for one in view.so_far.investigators.iter_mut().take(count) {
        one.first_seated_for = Some(ScenarioId::new("the-gathering"));
    }
    view
}

/// [`PICKS`]' page once a Start has seated them both.
pub(crate) fn used_page() -> CampaignPageView {
    used_first(tals_page_with(&PICKS), PICKS.len())
}

/// [`used_page`], read back with the record `edit` makes of the one Begin
/// campaign dealt.
pub(crate) fn used_page_with(edit: impl FnOnce(CampaignRecord) -> CampaignRecord) -> CampaignPage {
    let view = used_page();
    CampaignPage::new(
        view.so_far.campaign,
        view.scenario_id,
        view.scenario_built,
        view.membership,
        view.investigators,
        view.lead,
        edit(tals_begun_page(&PICKS).record().clone()),
    )
}

/// The campaign record's entry of `investigator` as `view` has it.
pub(crate) fn record_mut<'a>(
    view: &'a mut CampaignPageView,
    investigator: &str,
) -> &'a mut InvestigatorRecord {
    let mut investigators = view.so_far.investigators.iter_mut();
    let found = investigators.find(|one| one.investigator.as_str() == investigator);
    &mut found.expect("the campaign has them").record
}

/// Mount the app's main column at the campaign [`CAMPAIGN_ID`], signed in as
/// `you`, after the `CampaignPage` frame carrying `view` and `joined` arrived.
pub(crate) async fn mount_page(
    view: CampaignPageView,
    you: AccountId,
    joined: bool,
) -> BoardHandle {
    let client = client_on_page(view, you, joined);
    let handle = common::mount_board(client, scenarios::TEST_REGISTRIES).await;
    task::tick().await;
    handle
}

/// The client of the campaign [`CAMPAIGN_ID`], signed in as `you`, after the
/// `CampaignPage` frame carrying `view` and `joined` arrived.
pub(crate) fn client_on_page(view: CampaignPageView, you: AccountId, joined: bool) -> ClientState {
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
    client
}

/// The page of `view` arrives on the socket of `you`, who was a member
/// already.
pub(crate) async fn page_arrives(handle: &BoardHandle, view: CampaignPageView, you: AccountId) {
    common::arrives(
        handle,
        ServerMessage::CampaignPage {
            build: protocol::build_id().to_string(),
            you,
            view,
            joined: false,
        },
    )
    .await;
}
