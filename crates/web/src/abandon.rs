//! Abandoning the campaign's unfinished game: the creator's way out of a game
//! being played, from the board's ⋯ menu, or of one this server can't resume,
//! from the campaign page's notice.
//!
//! Both only open the confirmation, one shared by the two screens. Confirming
//! sends [`ClientMessage::AbandonGame`]; the screen changes once the
//! `CampaignPage` it causes arrives.

use leptos::prelude::*;
use protocol::permission::{self, Command};
use protocol::ClientMessage;

use crate::more_menu::MenuEntry;
use crate::store::{self, ClientState, Store};
use crate::{names, sender};

/// What the confirmation says abandoning does.
const CONSEQUENCES: &str = "The campaign goes back to just before it, with trauma, experience \
    and the campaign log as they were. The unfinished game is deleted for everyone. \
    Investigators who started it still count as used.";

/// What it adds for a game that can't be resumed.
const NO_ROLLBACK: &str = "A rollback can no longer recover it.";

/// The unfinished game this account may abandon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Abandonable {
    /// Its scenario's name.
    pub(crate) scenario: String,
    /// Whether it is one the server can't resume, shown on the campaign page.
    unresumable: bool,
}

/// The game `state`'s signed-in account may abandon now, as
/// [`permission::check`] decides on the campaign page while the client shows
/// one, and on the started game otherwise.
pub(crate) fn abandonable(state: &ClientState) -> Option<Abandonable> {
    let page = state.campaign_page.as_ref();
    let (standing, scenario_id) = match page {
        Some(page) => (page.standing(), Some(&page.scenario_id)),
        None => (state.standing()?, state.game.as_ref()?.scenario_id.as_ref()),
    };
    permission::check(standing, state.you?, Command::Abandon).ok()?;
    Some(Abandonable {
        scenario: scenario_id
            .map_or("the game", names::scenario_name)
            .to_string(),
        unresumable: page.is_some(),
    })
}

/// The board's ⋯ entry that asks to abandon the game, opening the
/// confirmation, for an account that may.
pub(crate) fn abandon_entry(store: Store, state: &ClientState) -> Option<MenuEntry> {
    abandonable(state)
        .map(|game| MenuEntry::action(format!("Abandon {}", game.scenario), move || ask(store)))
}

/// Open the confirmation.
pub(crate) fn ask(store: Store) {
    store.update(|s| s.abandon_asked = true);
}

/// The confirmation, while the store's
/// [`abandon_asked`](ClientState::abandon_asked) is set and there is a game to
/// abandon. Abandon sends the command; Cancel sends nothing. Either closes it,
/// and so does the game finishing or being abandoned from elsewhere.
#[component]
pub fn AbandonDialog() -> impl IntoView {
    let store = store::use_store();
    let asked =
        Memo::new(move |_| store.with(|s| s.abandon_asked.then(|| abandonable(s)).flatten()));
    let close = move || store.update(|s| s.abandon_asked = false);

    move || {
        asked.get().map(|game| {
            let no_rollback = game
                .unresumable
                .then(|| view! { <p class="confirm-detail">{NO_ROLLBACK}</p> });
            view! {
                <div class="dialog-backdrop"></div>
                <div class="confirm-dialog" role="dialog" aria-modal="true">
                    <p class="confirm-question">
                        <strong>{format!("Abandon {}?", game.scenario)}</strong>
                    </p>
                    <p class="confirm-detail">{CONSEQUENCES}</p>
                    {no_rollback}
                    <button
                        class="confirm-abandon"
                        on:click=move |_| {
                            close();
                            sender::send(ClientMessage::AbandonGame);
                        }
                    >
                        "Abandon"
                    </button>
                    <button class="confirm-cancel" on:click=move |_| close()>
                        "Cancel"
                    </button>
                </div>
            }
        })
    }
}
