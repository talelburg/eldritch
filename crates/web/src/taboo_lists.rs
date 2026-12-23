//! What the lobby, the campaign page and the update dialog say of the taboo
//! lists of the campaign's decks.
//!
//! Everything here is worked out from the list numbers the decklists hold,
//! each time it is shown, and none of it stops anyone: members may agree on a
//! list or play on.

use cards::taboo;
use leptos::prelude::*;

/// The line saying which taboo list `list` a deck is on, or nothing for a deck
/// on none.
pub(crate) fn list_line(list: Option<u32>) -> Option<impl IntoView> {
    list.map(|list| view! { <p class="deck-taboo">{format!("Taboo list {list}")}</p> })
}

/// The warning that a deck built on the taboo list `list` plays by an older
/// one, or `None` if Eldritch has that list.
pub(crate) fn newer_list_warning(list: u32) -> Option<String> {
    let newest = taboo::newest_list();
    (list > newest).then(|| {
        format!(
            "Built on taboo list {list}, which Eldritch doesn't have yet: \
             it plays by list {newest}."
        )
    })
}
