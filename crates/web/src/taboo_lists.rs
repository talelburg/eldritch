//! What the lobby, the campaign page and the update dialog say of the taboo
//! lists of the campaign's decks.
//!
//! Everything here is worked out from the list numbers the decklists hold,
//! each time it is shown, and none of it stops anyone: members may agree on a
//! list or play on.

use cards::decklist::Decklist;
use cards::taboo;
use game_core::card_registry::CardRegistry;
use leptos::prelude::*;
use protocol::{card_names, deck_update::TabooListChange};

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

/// What the line above `decks` says when they aren't all on the same taboo
/// list, where none is a choice like any other: each investigator, named from
/// `cards`, with their deck's list, in the order given. `None` while the decks
/// agree, as a single deck does.
pub(crate) fn differing<'a>(
    cards: &CardRegistry,
    decks: impl IntoIterator<Item = &'a Decklist>,
) -> Option<String> {
    let decks: Vec<&Decklist> = decks.into_iter().collect();
    if decks.windows(2).all(|pair| pair[0].taboo == pair[1].taboo) {
        return None;
    }
    let lists: Vec<String> = decks
        .iter()
        .map(|deck| {
            let name = card_names::card_name(cards, &deck.investigator);
            match deck.taboo {
                Some(list) => format!("{name}'s list {list}"),
                None => format!("{name}'s none"),
            }
        })
        .collect();
    Some(format!(
        "These decks use different taboo lists: {}.",
        lists.join(", ")
    ))
}

/// The line above the decks, while `text`, from [`differing`], says anything.
#[component]
pub(crate) fn DifferingLists(
    /// What it says, while it shows.
    text: Memo<Option<String>>,
) -> impl IntoView {
    move || {
        text.get()
            .map(|text| view! { <p class="differing-lists">{text}</p> })
    }
}

/// The line of the update dialog saying that confirming the deck makes the
/// taboo list `change`.
pub(crate) fn change_line(change: TabooListChange) -> impl IntoView {
    let list = |number: Option<u32>| number.map_or_else(|| "none".to_string(), |n| n.to_string());
    let TabooListChange { from, to } = change;
    view! {
        <p class="list-change">{format!("Taboo list: {} → {}", list(from), list(to))}</p>
    }
}
