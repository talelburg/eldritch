//! The app status bar, rendered inline with the page heading.
//!
//! It shows the connection status, the last rejection, the New-game button,
//! and the signed-in account with its sign-out control. Whom the game waits
//! on is shown on the board instead, by
//! [`prompt_layout`](crate::prompt_layout). It reads the store; the buttons
//! act only on wasm, where the transport is.

use leptos::prelude::*;

use crate::store::{self, ConnStatus, Screen};
#[cfg(target_arch = "wasm32")]
use crate::transport;

/// A horizontal status strip (status · rejection · New campaign) for the app
/// header.
#[component]
pub fn StatusBarView() -> impl IntoView {
    let store = store::use_store();
    let status = Memo::new(move |_| store.with(|s| status_word(s.screen, &s.status)));
    let last_rejection = Memo::new(move |_| store.with(|s| s.last_rejection.clone()));
    let signed_in_as =
        Memo::new(move |_| store.with(|s| s.account.as_ref().map(|a| a.display_name.clone())));

    let rejection = move || last_rejection.get().unwrap_or_default();
    let account = move || {
        signed_in_as.get().map(|display_name| {
            view! {
                <span class="account">"signed in as " {display_name}</span>
                <button class="sign-out" on:click=move |_| sign_out()>
                    "Sign out"
                </button>
            }
        })
    };

    view! {
        <div class="status-bar">
            <span class="status">"status: " {status}</span>
            <span class="rejection">"rejection: " {rejection}</span>
            {
                #[cfg(target_arch = "wasm32")]
                {
                    view! {
                        <button
                            class="new-game"
                            on:click=move |_| transport::new_campaign(store)
                        >
                            "New campaign"
                        </button>
                    }
                    .into_any()
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    ().into_any()
                }
            }
            {account}
        </div>
    }
}

/// What the status line says: the connection's word, except while it has
/// nothing to say of its own. The lobby and the campaign page say where a live
/// connection is, and
/// the home page, which never connects, says there is no game.
fn status_word(screen: Screen, status: &ConnStatus) -> &'static str {
    match (status, screen) {
        (ConnStatus::Connecting, Screen::Home) => "no game",
        (ConnStatus::Connecting, Screen::Lobby | Screen::CampaignPage | Screen::Board) => {
            "connecting"
        }
        (ConnStatus::Connected, Screen::Lobby) => "in lobby",
        (ConnStatus::Connected, Screen::CampaignPage) => "between scenarios",
        (ConnStatus::Connected, Screen::Home | Screen::Board) => "connected",
        (ConnStatus::Reconnecting, _) => "reconnecting",
        (ConnStatus::Restarting, _) => "server restarting",
        (ConnStatus::Failed, _) => "failed",
        (ConnStatus::VersionMismatch, _) => "version mismatch — restart the server and reload",
        (ConnStatus::SignedOut(_), _) => "signed out",
        (ConnStatus::Unresumable, _) => "unresumable game",
    }
}

/// Sign out through the transport. Off wasm there is no transport, and the
/// control does nothing.
fn sign_out() {
    #[cfg(target_arch = "wasm32")]
    transport::sign_out();
}
