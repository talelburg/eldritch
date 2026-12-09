//! The board's ⋯ menu: Reassign `<investigator>`, over the members each may go
//! to, then Delete for the creator. Also the waiting strip's *Reassign
//! `<investigator>`* control, which opens the same members for one
//! investigator.
//!
//! Its entries are [`ClientState::reassignments`]: the creator's cover every
//! investigator, a holder's only their own, a viewer has none, and a finished
//! game offers none. A member who is offline is marked so. Picking a member
//! sends the reassignment; the board changes only once the `Assigned` it
//! causes arrives. wasm-only — it sends through the wasm-only `OutboundTx`.

use game_core::state::investigator::InvestigatorId;
use leptos::prelude::*;
use protocol::lobby::Member;
use protocol::ClientMessage;

use crate::delete_game;
use crate::more_menu::{MenuEntry, MoreMenu};
use crate::store::{self, ClientState, Store};
use crate::transport::OutboundTx;

/// The board's ⋯ menu.
#[component]
pub fn BoardMenu() -> impl IntoView {
    let store = store::use_store();
    let tx = use_context::<OutboundTx>();
    let entries = Signal::derive(move || store.with(|s| entries(store, s, tx.as_ref())));
    view! {
        <div class="board-menu">
            <MoreMenu entries=entries/>
        </div>
    }
}

/// *Reassign `<investigator>`*, opening the members `investigator` may go to,
/// as the ⋯ menu's submenu for them lists them. Nothing when this account may
/// not reassign them.
#[component]
pub fn ReassignControl(investigator: InvestigatorId) -> impl IntoView {
    let store = store::use_store();
    let tx = use_context::<OutboundTx>();
    let entries = Signal::derive(move || {
        store.with(|s| {
            s.reassignments()
                .into_iter()
                .find(|(id, _)| *id == investigator)
                .map(|(_, members)| member_entries(s, investigator, members, tx.as_ref()))
                .unwrap_or_default()
        })
    });
    let label = store.with_untracked(|s| format!("Reassign {}", s.investigator_name(investigator)));
    view! {
        <span class="waiting-reassign">
            <MoreMenu entries=entries label=label/>
        </span>
    }
}

/// The menu's entries for `state`, each member's sending through `tx`, then
/// Delete for the creator, which a finished game offers too.
fn entries(store: Store, state: &ClientState, tx: Option<&OutboundTx>) -> Vec<MenuEntry> {
    let delete = state
        .game_id
        .clone()
        .filter(|_| state.is_creator(state.creator))
        .map(|game_id| delete_game::delete_entry(store, game_id));
    state
        .reassignments()
        .into_iter()
        .map(|(investigator, members)| {
            MenuEntry::submenu(
                format!("Reassign {}", state.investigator_name(investigator)),
                member_entries(state, investigator, members, tx),
            )
        })
        .chain(delete)
        .collect()
}

/// One entry per member of `members`, sending the reassignment of
/// `investigator` to them through `tx`: their name, marked "(offline)" while
/// they are.
fn member_entries(
    state: &ClientState,
    investigator: InvestigatorId,
    members: Vec<&Member>,
    tx: Option<&OutboundTx>,
) -> Vec<MenuEntry> {
    members
        .into_iter()
        .map(|member| {
            let to = member.account;
            let label = if state.is_online(to) {
                member.display_name.clone()
            } else {
                format!("{} (offline)", member.display_name)
            };
            let tx = tx.cloned();
            MenuEntry::action(label, move || {
                if let Some(tx) = &tx {
                    let _ = tx.unbounded_send(ClientMessage::Reassign { investigator, to });
                }
            })
        })
        .collect()
}
