//! Updating a deck from arkham.build on the campaign page: the button on an
//! investigator's row, and the dialog it opens.
//!
//! The dialog checks a deck, shows its holder what it would change, and sends
//! the confirm. Opening it checks the link the campaign keeps at once. Its box
//! starts with that link, and Check checks what is pasted there instead.
//!
//! Each check has a number of its own, and only the answer to the one the
//! dialog waits for changes it. So *Use this deck* always confirms the deck
//! shown, whatever answers arrive late.

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use cards::decklist::{DeckNote, Decklist};
use cards::impls::lita_chantler;
use game_core::card_registry::CardRegistry;
use leptos::{html, prelude::*};
use protocol::campaign_page::{CampaignPageRefusal, CampaignPageView};
use protocol::deck_update::{CheckNumber, CheckedDeck, DeckDifference, UpdateAnswer};
use protocol::lobby::DeckRefusal;
use protocol::permission::CampaignPageCommand;
use protocol::{card_names, ClientMessage};

use crate::lobby::{self, Offer};
use crate::store::{self, ClientState, Screen, Store};
use crate::{campaign_page, registry, sender, taboo_lists};

/// The open dialog that updates an investigator's deck.
#[derive(Debug, Clone, PartialEq)]
pub struct UpdateDialog {
    /// Whose deck it updates.
    investigator: CardCode,
    phase: Phase,
}

/// What an [`UpdateDialog`] shows under its box.
#[derive(Debug, Clone, PartialEq)]
enum Phase {
    /// Nothing checked yet.
    Unchecked,
    /// The check of this number is running.
    Checking(CheckNumber),
    /// The check of this number read this deck, which can be confirmed.
    Checked(CheckNumber, CheckedDeck),
    /// The confirm of this check, which showed this deck, was sent.
    Confirming(CheckNumber, CheckedDeck),
    /// The last check, or the confirm, was refused.
    Refused(CampaignPageRefusal),
}

impl Phase {
    /// The deck shown: one that can be confirmed, or is being.
    fn deck(&self) -> Option<&CheckedDeck> {
        match self {
            Self::Checked(_, deck) | Self::Confirming(_, deck) => Some(deck),
            Self::Unchecked | Self::Checking(_) | Self::Refused(_) => None,
        }
    }
}

/// Fold the server's `answer` to the check numbered `check`, or to its
/// confirm, into the open dialog. One the dialog doesn't wait for changes
/// nothing: a later check replaced it, or the dialog that sent it closed.
pub(crate) fn answered(state: &mut ClientState, check: CheckNumber, answer: UpdateAnswer) {
    let Some(dialog) = &mut state.update_dialog else {
        return;
    };
    let waited_for = match &dialog.phase {
        Phase::Checking(waiting) | Phase::Confirming(waiting, _) => *waiting == check,
        Phase::Unchecked | Phase::Checked(..) | Phase::Refused(_) => false,
    };
    if !waited_for {
        return;
    }
    match answer {
        UpdateAnswer::Checked(deck) => dialog.phase = Phase::Checked(check, deck),
        UpdateAnswer::Confirmed => state.update_dialog = None,
        UpdateAnswer::Refused(reason) => dialog.phase = Phase::Refused(reason),
    }
}

/// Fold a `CampaignPage` that has just arrived into the open dialog: it closes
/// once its investigator is no longer this account's to update. The server
/// keeps a checked deck with the connection that checked it, so on the first
/// page of a new one, `reconnected`, the dialog asks for a new check.
pub(crate) fn page_arrived(state: &mut ClientState, reconnected: bool) {
    let Some(mut dialog) = state.update_dialog.take() else {
        return;
    };
    if !updatable(state, &dialog.investigator) {
        return;
    }
    let lost = matches!(
        dialog.phase,
        Phase::Checking(_) | Phase::Checked(..) | Phase::Confirming(..)
    );
    if reconnected && lost {
        dialog.phase = Phase::Refused(CampaignPageRefusal::CheckAgain);
    }
    state.update_dialog = Some(dialog);
}

/// Whether the store's signed-in account may update `investigator`'s deck now.
fn updatable(state: &ClientState, investigator: &CardCode) -> bool {
    campaign_page::offer(state, CampaignPageCommand::UpdateDeck(investigator)) == Offer::Enabled
}

/// The arkham.build link `page` keeps for `investigator`'s deck.
fn kept_link(page: Option<&CampaignPageView>, investigator: &CardCode) -> Option<String> {
    page?.investigator(investigator)?.link.clone()
}

/// Open the dialog for `investigator`, and check the link the campaign keeps
/// for them, if it keeps one.
fn open(store: Store, investigator: &CardCode) {
    let link = store
        .with_untracked(|s| kept_link(s.campaign_page.as_ref(), investigator))
        .is_some();
    store.update(|s| {
        s.update_dialog = Some(UpdateDialog {
            investigator: investigator.clone(),
            phase: Phase::Unchecked,
        });
    });
    if link {
        check(store, None);
    }
}

/// Check what is `pasted`, or the link the campaign keeps, for the open
/// dialog's investigator, in place of the check before it.
fn check(store: Store, pasted: Option<String>) {
    let sent = store.try_update(|s| {
        let dialog = s.update_dialog.as_mut()?;
        s.last_check = s.last_check.next();
        dialog.phase = Phase::Checking(s.last_check);
        Some((s.last_check, dialog.investigator.clone()))
    });
    if let Some(Some((check, investigator))) = sent {
        sender::send(ClientMessage::CheckDeckUpdate {
            check,
            investigator,
            pasted,
        });
    }
}

/// Send the confirm of the deck the open dialog shows.
fn confirm(store: Store) {
    let sent = store.try_update(|s| {
        let dialog = s.update_dialog.as_mut()?;
        let Phase::Checked(check, deck) = &dialog.phase else {
            return None;
        };
        let check = *check;
        dialog.phase = Phase::Confirming(check, deck.clone());
        Some((check, dialog.investigator.clone()))
    });
    if let Some(Some((check, investigator))) = sent {
        sender::send(ClientMessage::ConfirmDeckUpdate {
            check,
            investigator,
        });
    }
}

/// *Update from arkham.build* on the investigator at `position` of the
/// seating, from 0, which opens the dialog, for the account that may update
/// them. Nothing for anyone else, or on one killed or insane.
#[component]
pub(crate) fn UpdateDeck(position: usize) -> impl IntoView {
    let store = store::use_store();
    let investigator = Memo::new(move |_| {
        store.with(|s| {
            let seated = s.campaign_page.as_ref()?.investigators.get(position)?;
            updatable(s, &seated.investigator).then(|| seated.investigator.clone())
        })
    });
    move || {
        investigator.get().map(|investigator| {
            view! {
                <button class="update-deck" on:click=move |_| open(store, &investigator)>
                    "Update from arkham.build"
                </button>
            }
        })
    }
}

/// The dialog, while the store has one open.
#[component]
pub(crate) fn UpdateDeckDialog() -> impl IntoView {
    let store = store::use_store();
    let investigator = Memo::new(move |_| {
        store.with(|s| {
            s.update_dialog
                .as_ref()
                .map(|dialog| dialog.investigator.clone())
        })
    });
    move || {
        investigator
            .get()
            .map(|investigator| view! { <OpenDialog investigator=investigator/> })
    }
}

/// The dialog open for `investigator`: its box with Check, what the last check
/// came to, then Cancel and *Use this deck*. Nothing but Cancel can be pressed
/// while the page is locked, and nothing at all while a confirm is on its way.
#[component]
fn OpenDialog(investigator: CardCode) -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    let title = format!(
        "Update {}'s deck",
        card_names::card_name(cards, &investigator)
    );
    let heading = title.clone();
    let link = store
        .with_untracked(|s| kept_link(s.campaign_page.as_ref(), &investigator))
        .unwrap_or_default();
    let phase = Memo::new(move |_| {
        store.with(|s| s.update_dialog.as_ref().map(|dialog| dialog.phase.clone()))
    });
    let locked = move || store.with(|s| s.locks(Screen::CampaignPage));
    let confirming = move || phase.with(|p| matches!(p, Some(Phase::Confirming(..))));
    let confirmable = move || phase.with(|p| matches!(p, Some(Phase::Checked(..)))) && !locked();
    let warned = move || {
        phase.with(|p| {
            p.as_ref()
                .and_then(Phase::deck)
                .is_some_and(|checked| !lobby::warning_lines(&checked.deck.decklist).is_empty())
        })
    };
    let input = NodeRef::<html::Input>::new();
    let check_pasted = move |_| {
        let pasted = input.get().map(|input| input.value()).unwrap_or_default();
        match lobby::import_text(&pasted) {
            Some(pasted) => check(store, Some(pasted)),
            None => store.update(|s| {
                if let Some(dialog) = &mut s.update_dialog {
                    dialog.phase =
                        Phase::Refused(CampaignPageRefusal::DeckRefused(DeckRefusal::NotADeck));
                }
            }),
        }
    };
    let result = move || match phase.get()? {
        Phase::Unchecked => None,
        // A dropped connection leaves the check unanswered.
        Phase::Checking(_) if locked() => None,
        Phase::Checking(_) => {
            Some(view! { <p class="update-checking">"Checking arkham.build…"</p> }.into_any())
        }
        Phase::Checked(_, checked) | Phase::Confirming(_, checked) => {
            Some(view! { <CheckedDeckView checked=checked/> }.into_any())
        }
        Phase::Refused(reason) => {
            let text = store
                .with_untracked(|s| store::update_refusal_text(s.campaign_page.as_ref(), reason));
            Some(lobby::deck_refusal_view(text).into_any())
        }
    };

    view! {
        <div class="dialog-backdrop"></div>
        <div class="update-dialog" role="dialog" aria-modal="true" aria-label=title>
            <h2>{heading}</h2>
            <div class="update-box">
                <input
                    type="text"
                    class="update-link"
                    node_ref=input
                    value=link
                    placeholder="arkham.build deck link, or its exported JSON"
                />
                <button
                    class="check-deck"
                    disabled=move || locked() || confirming()
                    on:click=check_pasted
                >
                    "Check"
                </button>
            </div>
            <div class="update-result">{result}</div>
            <div class="update-choices">
                <button
                    class="cancel-update"
                    disabled=move || confirming() && !locked()
                    on:click=move |_| store.update(|s| s.update_dialog = None)
                >
                    "Cancel"
                </button>
                <button
                    class="use-deck"
                    disabled=move || !confirmable()
                    on:click=move |_| confirm(store)
                >
                    {move || if warned() { "Use it anyway" } else { "Use this deck" }}
                </button>
            </div>
        </div>
    }
}

/// What a check read: the deck's name, its taboo list if it is on one, its
/// warnings, in the lobby's words, and its notes, read against the page as it
/// stands ([`note_lines`]). Then come the change of its taboo list, the cards it
/// adds and those it removes, or, when none of that changes, that it has the
/// same cards, and that its link won't find an upgrade when it won't.
#[component]
fn CheckedDeckView(checked: CheckedDeck) -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    let CheckedDeck {
        deck,
        fixed_link,
        difference,
    } = checked;
    let same_cards = (difference == DeckDifference::default()).then(|| {
        let name = card_names::card_name(cards, &deck.decklist.investigator);
        view! {
            <p class="same-cards">{format!("Same cards as the deck {name} has.")}</p>
            {fixed_link.then(|| view! {
                <p class="fixed-link">
                    "This link doesn't follow upgrades. Paste the upgraded deck's link."
                </p>
            })}
        }
    });
    let warnings = lobby::warning_lines(&deck.decklist);
    let changed = |label: &'static str, class: &'static str, copies| {
        let lines = copies_lines(cards, copies);
        (!lines.is_empty()).then(|| {
            view! {
                <div class=class>
                    <div class="box-label">{label}</div>
                    {lobby::lines("changed-cards", lines)}
                </div>
            }
        })
    };
    let taboo = deck.decklist.taboo;
    let decklist = deck.decklist;
    let notes = Memo::new(move |_| {
        store.with(|s| {
            s.campaign_page
                .as_ref()
                .map(|page| note_lines(cards, page, &decklist))
                .unwrap_or_default()
        })
    });
    view! {
        <p class="deck-name">{deck.name}</p>
        {taboo_lists::list_line(taboo)}
        {lobby::lines("deck-warnings", warnings)}
        {move || lobby::lines("deck-notes", notes.get())}
        {same_cards}
        {difference.taboo.map(taboo_lists::change_line)}
        <div class="deck-difference">
            {changed("Added", "cards-added", &difference.added)}
            {changed("Removed", "cards-removed", &difference.removed)}
        </div>
    }
}

/// A line for each note of the checked `decklist` that says something `page`
/// doesn't already settle for its investigator: a basic weakness left out that
/// isn't the one the campaign record keeps for them, and Lita Chantler 01117
/// left out while they have neither earned nor accepted her. An accepted offer
/// reaches the record only at Start.
fn note_lines(cards: &CardRegistry, page: &CampaignPageView, decklist: &Decklist) -> Vec<String> {
    let investigator = &decklist.investigator;
    let name = card_names::card_name(cards, investigator);
    let record = page.so_far.record_of(investigator);
    let weaknesses = record.map_or(&[][..], |record| &record.basic_weaknesses);
    let has_lita = record.is_some_and(|record| record.earned_cards.contains(&lita_chantler::CODE))
        || page
            .offers
            .iter()
            .any(|offer| offer.card == lita_chantler::CODE && offer.accepted_for(investigator));
    decklist
        .notes
        .iter()
        .filter_map(|note| match note {
            DeckNote::LitaLeftOut => (!has_lita).then(|| {
                let lita = card_names::card_name(cards, &lita_chantler::CODE);
                format!("{lita} is left out: {name} hasn't earned her.")
            }),
            DeckNote::BasicWeaknessLeftOut { card, .. } if weaknesses.contains(card) => None,
            DeckNote::BasicWeaknessLeftOut { name: listed, .. } => Some(match weaknesses {
                [] => format!(
                    "{listed} is left out: {name}'s weakness is drawn at their first ready mark."
                ),
                drawn => {
                    let drawn: Vec<String> = drawn
                        .iter()
                        .map(|card| card_names::card_name(cards, card))
                        .collect();
                    format!(
                        "{listed} is left out: {name}'s weakness is {}.",
                        drawn.join(" and ")
                    )
                }
            }),
        })
        .collect()
}

/// A line for each card of `copies` with its count, naming it from `cards`:
/// *"2× Cryptic Research (4)"*.
fn copies_lines(cards: &CardRegistry, copies: &BTreeMap<CardCode, u32>) -> Vec<String> {
    copies
        .iter()
        .map(|(code, count)| format!("{count}× {}", card_names::card_name_with_level(cards, code)))
        .collect()
}
