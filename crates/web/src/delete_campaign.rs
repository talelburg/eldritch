//! Deleting a campaign, with its game: the creator's Delete campaign entry in
//! each ⋯ menu, and the confirmation it opens, which asks before anything is deleted.
//!
//! The entry only opens the confirmation. Confirming runs the [`DeleteCampaign`]
//! the page provides through context: the wasm build's sends
//! `DELETE /campaigns/{id}`, and a test's records the campaign.

use leptos::prelude::*;
use protocol::CampaignId;

use crate::more_menu::MenuEntry;
use crate::store::{self, Store};

/// What the confirmation asks.
const QUESTION: &str = "Delete for everyone? This can't be undone.";

/// What confirming a delete does with the campaign, provided through context.
#[derive(Clone, Copy)]
pub struct DeleteCampaign(pub Callback<CampaignId>);

/// The ⋯ entry that asks to delete `campaign_id`, opening the confirmation.
pub fn delete_entry(store: Store, campaign_id: CampaignId) -> MenuEntry {
    MenuEntry::action("Delete campaign", move || {
        let campaign_id = campaign_id.clone();
        store.update(|s| s.delete_asked = Some(campaign_id));
    })
}

/// The confirmation a Delete campaign entry opens, while the store's
/// [`delete_asked`](crate::store::ClientState::delete_asked) names a
/// campaign. Delete hands that campaign to the [`DeleteCampaign`] in context; Cancel deletes
/// nothing. Either closes it.
#[component]
pub fn DeleteDialog() -> impl IntoView {
    let store = store::use_store();
    let delete = use_context::<DeleteCampaign>();
    let asked = Memo::new(move |_| store.with(|s| s.delete_asked.clone()));
    let close = move || store.update(|s| s.delete_asked = None);

    move || {
        asked.get().map(|campaign_id| {
            view! {
                <div class="dialog-backdrop"></div>
                <div class="confirm-dialog" role="dialog" aria-modal="true">
                    <p class="confirm-question">{QUESTION}</p>
                    <button
                        class="confirm-delete"
                        on:click=move |_| {
                            close();
                            if let Some(DeleteCampaign(delete)) = delete {
                                delete.run(campaign_id.clone());
                            }
                        }
                    >
                        "Delete"
                    </button>
                    <button class="confirm-cancel" on:click=move |_| close()>
                        "Cancel"
                    </button>
                </div>
            }
        })
    }
}
