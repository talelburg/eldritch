//! The unresumable-game overlay (wasm-only).
//!
//! [`ConnStatus::Unresumable`](crate::store::ConnStatus::Unresumable) is
//! terminal: the server closed the socket saying this build can't read the
//! campaign, and the transport has stopped retrying, since every attempt would
//! fail the same way. Without the overlay the campaign would just never load,
//! and the player wouldn't learn why. A campaign that reads, but whose game
//! can't be resumed, opens its campaign page instead, which says so.
//!
//! Modelled on the version-mismatch overlay: a scrim and a card over the
//! board, with no click handler on the scrim. The campaign's link still names
//! the game, so a rollback to the previous build can resume it. The button
//! moves on to a new campaign.
//!
//! When the "Your campaigns" listing the transport fetches has an entry for
//! the campaign, the card adds where it stopped and why, the build it started on and
//! the build the server runs. A non-member has no entry, and sees the
//! sentence alone.

use leptos::prelude::*;
use protocol::{CampaignEntryState, UnresumableSummary};

use crate::store::{self, ClientState, ConnStatus};
use crate::transport;
use crate::unresumable_summary::UnresumableDetail;

/// The terminal unresumable-game overlay. Renders only at
/// [`ConnStatus::Unresumable`].
#[component]
pub fn UnresumableView() -> impl IntoView {
    let store = store::use_store();

    view! {
        {move || {
            if store.with(|s| s.status != ConnStatus::Unresumable) {
                return ().into_any();
            }
            let summary = store.with(this_games_summary);
            view! {
                <div class="ur-backdrop"></div>
                <section class="unresumable">
                    <p class="ur-detail">
                        "This game can't be resumed on this server version"
                    </p>
                    {summary.map(|summary| view! { <UnresumableDetail summary/> })}
                    <button
                        class="ur-new-game"
                        on:click=move |_| transport::new_campaign(store)
                    >
                        "New campaign"
                    </button>
                </section>
            }
            .into_any()
        }}
    }
}

/// The listing's summary of the campaign the page is on, if the listing has
/// it with an unresumable game.
fn this_games_summary(state: &ClientState) -> Option<UnresumableSummary> {
    let campaign_id = state.campaign_id.as_ref()?;
    let entry = state
        .campaigns
        .as_ref()?
        .iter()
        .find(|entry| entry.campaign_id == *campaign_id)?;
    let CampaignEntryState::Unresumable { summary, .. } = &entry.state else {
        return None;
    };
    Some(summary.clone())
}
