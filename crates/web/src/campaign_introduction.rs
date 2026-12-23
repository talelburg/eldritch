//! The campaign introduction: what the campaign guide prints before its first
//! scenario, in an overlay over the campaign page, and the page's box that opens
//! it again.
//!
//! The overlay opens by itself when the lobby this client held turns into the
//! campaign page, and the box is there until the campaign finishes a scenario.
//! The store says when it is open
//! ([`campaign_introduction_open`](ClientState::campaign_introduction_open)), and
//! the campaign in `scenarios` what it reads. A campaign that has none, or that
//! this client doesn't know, has neither.
//!
//! Every account closes its own copy, which sends nothing and works while the
//! connection is down.

use game_core::scenario::{GuideLine, Passage};
use leptos::prelude::*;

use crate::guide_text;
use crate::store::{self, ClientState, Screen, Store};

/// The introduction of the campaign whose page is on screen, until it finishes a
/// scenario.
fn introduction(s: &ClientState) -> Option<Passage> {
    let page = s
        .campaign_page
        .as_ref()
        .filter(|page| s.screen == Screen::CampaignPage && page.so_far.finished.is_empty())?;
    scenarios::campaign_for(&page.so_far.campaign)?.introduction
}

/// Open the overlay, or close it.
fn set_open(store: Store, open: bool) {
    store.update(|s| s.campaign_introduction_open = open);
}

/// The overlay, while this client's copy is open.
#[component]
pub fn CampaignIntroductionOverlay() -> impl IntoView {
    let store = store::use_store();
    let shown = Memo::new(move |_| {
        store.with(|s| {
            s.campaign_introduction_open
                .then(|| introduction(s))
                .flatten()
        })
    });
    move || {
        shown.get().map(|passage| {
            let close = view! {
                <button class="close" on:click=move |_| set_open(store, false)>
                    "Close"
                </button>
            };
            guide_text::overlay("campaign-introduction", passage, close)
        })
    }
}

/// The campaign page's box, where the last scenario is once there is one: the
/// introduction's first heading, and **Read the campaign introduction**.
#[component]
pub(crate) fn CampaignIntroductionBox() -> impl IntoView {
    let store = store::use_store();
    let shown = Memo::new(move |_| store.with(introduction));
    move || {
        shown.get().map(|passage| {
            let title = passage.iter().find_map(|line| match line {
                GuideLine::Heading(text) => Some(*text),
                _ => None,
            });
            view! {
                <div class="campaign-introduction-box">
                    {title.map(|title| view! { <h3>{title}</h3> })}
                    <button
                        class="read-campaign-introduction"
                        on:click=move |_| set_open(store, true)
                    >
                        "Read the campaign introduction"
                    </button>
                </div>
            }
        })
    }
}
