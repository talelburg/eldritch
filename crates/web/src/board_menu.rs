//! The board's ⋯ menu, and the waiting strip's *Reassign `<investigator>`*
//! control, which opens the menu's members for one investigator.
//!
//! The menu's entries are Read the introduction, while the scenario has one to
//! read, then Reassign `<investigator>`, over the members each may go to, then
//! for the creator Abandon, while the game is unfinished, and Delete campaign.
//!
//! Everyone may read the introduction, viewers included. The Reassign entries
//! are [`ClientState::reassignments`]: the creator's cover every investigator, a
//! holder's only their own, a viewer has none, and a finished game offers none.
//! A member who is offline is marked so. Picking a member sends the
//! reassignment; the board changes only once the `Assigned` it causes arrives.

use game_core::state::investigator::InvestigatorId;
use leptos::prelude::*;
use protocol::lobby::Member;
use protocol::permission;
use protocol::ClientMessage;

use crate::more_menu::{MenuEntry, MoreMenu};
use crate::store::{self, ClientState, Store};
use crate::{abandon, delete_campaign, introduction_overlay, registry, sender};

/// The board's ⋯ menu.
#[component]
pub fn BoardMenu() -> impl IntoView {
    let store = store::use_store();
    let scenarios = registry::use_scenarios();
    let entries = Signal::derive(move || {
        store.with(|s| entries(store, s, introduction_overlay::is_offered(s, *scenarios)))
    });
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
    let entries = Signal::derive(move || {
        store.with(|s| {
            s.reassignments()
                .into_iter()
                .find(|(id, _)| *id == investigator)
                .map(|(_, members)| member_entries(s, investigator, members))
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

/// The menu's entries for `state`: Read the introduction if it is offered
/// (`offers_introduction`), the reassignments, then for the creator Abandon, and
/// Delete campaign, which a finished game offers too.
fn entries(store: Store, state: &ClientState, offers_introduction: bool) -> Vec<MenuEntry> {
    let introduction = offers_introduction.then(|| {
        MenuEntry::action(introduction_overlay::READ, move || {
            introduction_overlay::open(store);
        })
    });
    let delete = state
        .campaign_id
        .clone()
        .filter(|_| {
            matches!(
                (state.membership.as_ref(), state.you),
                (Some(membership), Some(you)) if permission::delete(membership.creator, you).is_ok()
            )
        })
        .map(|campaign_id| delete_campaign::delete_entry(store, campaign_id));
    let reassignments = state
        .reassignments()
        .into_iter()
        .map(|(investigator, members)| {
            MenuEntry::submenu(
                format!("Reassign {}", state.investigator_name(investigator)),
                member_entries(state, investigator, members),
            )
        });
    introduction
        .into_iter()
        .chain(reassignments)
        .chain(abandon::abandon_entry(store, state))
        .chain(delete)
        .collect()
}

/// One entry per member of `members`, sending the reassignment of
/// `investigator` to them: their name, marked "(offline)" while they are.
fn member_entries(
    state: &ClientState,
    investigator: InvestigatorId,
    members: Vec<&Member>,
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
            MenuEntry::action(label, move || {
                sender::send(ClientMessage::Reassign { investigator, to });
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use game_core::engine::InputRequest;

    use crate::test_recorder;
    use crate::test_table::{self, ALEX, DAISY, TAL};

    use super::*;

    /// Tal, the creator, hands Sam's Daisy Walker to Alex from the ⋯ menu.
    #[test]
    fn picking_a_member_under_an_investigator_sends_their_reassignment() {
        let client = test_table::seen_by(TAL, InputRequest::confirm("Continue"));

        let sent = test_recorder::sent_by(client, |store| {
            let entries = store.with_untracked(|s| entries(store, s, false));
            choose(&entries, "Reassign Daisy Walker", "Alex");
        });

        assert!(
            matches!(
                sent[..],
                [ClientMessage::Reassign { investigator, to }] if investigator == DAISY && to == ALEX
            ),
            "one reassignment, of Daisy to Alex: {sent:?}"
        );
    }

    /// Run the entry `child` of the submenu `heading`.
    fn choose(entries: &[MenuEntry], heading: &str, child: &str) {
        let children = entries
            .iter()
            .find_map(|entry| match entry {
                MenuEntry::Submenu { label, children } if label == heading => Some(children),
                _ => None,
            })
            .expect("the submenu");
        let on_select = children
            .iter()
            .find_map(|entry| match entry {
                MenuEntry::Action { label, on_select } if label == child => Some(on_select),
                _ => None,
            })
            .expect("the entry");
        on_select.run(());
    }
}
