//! The lobby: what a member sees of a campaign before Begin campaign.
//!
//! The header holds the members, the invite link with Copy and the ⋯ menu;
//! below it the banner, on the opening that made this account a member, and
//! the campaign's difficulty; then the box a deck is imported into to pick a
//! new investigator, the pool of five investigators, and Begin campaign after
//! it.
//!
//! The header and the banner are the campaign page's too
//! ([`campaign_page`](crate::campaign_page)).
//!
//! Each part is a component of its own, reading what it shows from the store's
//! [`LobbyView`](protocol::lobby::LobbyView).

use card_dsl::card_data::CardCode;
use cards::decklist::{DeckNote, DeckWarning};
use cards::decks::{self, DefaultDeck, WeaknessChoice};
use cards::impls::{dr_milan_christopher, elusive, lita_chantler};
use game_core::card_registry::CardRegistry;
use leptos::html;
use leptos::prelude::*;
use protocol::lobby::{DeckRefusal, ImportedDeck};
use protocol::permission::{self, Command, LobbyCommand, RefusalKind, Refused};
use protocol::{CampaignId, ClientMessage};
use serde_json::{Map, Value};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_futures::{spawn_local, JsFuture};

use crate::more_menu::{MenuEntry, MoreMenu};
use crate::store::{self, ClientState, DeckRefused, Screen, Store};
use crate::{delete_campaign, names, registry, sender, url};

/// The lobby. Renders only at [`Screen::Lobby`], with a lobby in the store.
///
/// Its parts sit in a wrapper that is `inert` while
/// [`ClientState::locks`] the lobby. The page itself isn't: it is what
/// scrolls, and an inert element takes no wheel.
#[component]
pub fn LobbyScreen() -> impl IntoView {
    let store = store::use_store();
    let shown = Memo::new(move |_| store.with(|s| s.screen == Screen::Lobby && s.lobby.is_some()));

    move || {
        shown.get().then(|| {
            view! {
                <section class="lobby">
                    <div
                        class="screen-lock"
                        inert=move || store.with(|s| s.locks(Screen::Lobby))
                    >
                        <LobbyHeader/>
                        <LobbyJoinedBanner/>
                        <p class="difficulty">"Difficulty: Standard"</p>
                        <NewInvestigator/>
                        <Pool/>
                        <BeginFooter/>
                    </div>
                </section>
            }
        })
    }
}

/// The lobby's [`CampaignHeader`].
#[component]
fn LobbyHeader() -> impl IntoView {
    let store = store::use_store();
    let members = Signal::derive(move || {
        store.with(|s| {
            s.lobby
                .iter()
                .flat_map(|lobby| lobby.membership.members.iter())
                .map(|member| member.display_name.clone())
                .collect::<Vec<_>>()
        })
    });
    let entries = Signal::derive(move || store.with(|s| menu_entries(store, s)));
    view! { <CampaignHeader members=members entries=entries/> }
}

/// The header row of the lobby and the campaign page: the members by display
/// name, then the campaign's invite link with a button that copies it, and
/// the ⋯ menu holding `entries`.
#[component]
pub(crate) fn CampaignHeader(
    /// The members' display names, in the order they joined.
    members: Signal<Vec<String>>,
    /// The ⋯ menu's entries.
    entries: Signal<Vec<MenuEntry>>,
) -> impl IntoView {
    let store = store::use_store();
    let link = Memo::new(move |_| {
        store.with(|s| s.campaign_id.as_ref().map(invite_link).unwrap_or_default())
    });
    let copied = RwSignal::new(false);

    view! {
        <header class="lobby-header">
            <ul class="lobby-members">
                {move || {
                    members
                        .get()
                        .into_iter()
                        .map(|name| view! { <li class="lobby-member">{name}</li> })
                        .collect_view()
                }}
            </ul>
            <div class="invite">
                <span class="invite-link">{move || link.get()}</span>
                <button class="copy-link" on:click=move |_| copy(&link.get_untracked(), copied)>
                    {move || if copied.get() { "Copied" } else { "Copy" }}
                </button>
            </div>
            <MoreMenu entries=entries/>
        </header>
    }
}

/// The header's ⋯ entries for the store's signed-in account, each where
/// [`permission::check`] allows its command: Leave, Remove `<member>` for each
/// member, then Delete. So a member gets Leave alone, and the creator, who
/// stays, gets Remove for each other member and Delete.
fn menu_entries(store: Store, s: &ClientState) -> Vec<MenuEntry> {
    let (Some(lobby), Some(you)) = (&s.lobby, s.you) else {
        return Vec::new();
    };
    let allowed = |command| offer(s, command) == Offer::Enabled;
    let leave = allowed(LobbyCommand::Leave).then(|| {
        MenuEntry::action("Leave", || {
            sender::send(ClientMessage::Leave);
        })
    });
    let removes = lobby
        .membership
        .members
        .iter()
        .filter(|member| allowed(LobbyCommand::Remove(member.account)))
        .map(|member| {
            let account = member.account;
            MenuEntry::action(format!("Remove {}", member.display_name), move || {
                sender::send(ClientMessage::Remove { member: account });
            })
        });
    let delete = s
        .campaign_id
        .clone()
        .filter(|_| permission::delete(lobby.membership.creator, you).is_ok())
        .map(|campaign_id| delete_campaign::delete_entry(store, campaign_id));
    leave.into_iter().chain(removes).chain(delete).collect()
}

/// How a control shows the command it sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Offer {
    /// Enabled: [`permission::check`] allows the command.
    Enabled,
    /// Disabled, saying why: the command is this account's but not possible
    /// now.
    Disabled(String),
    /// Left out: the command isn't this account's to give, or there is no
    /// lobby or account to give it as.
    LeftOut,
}

/// How a control sending `command` to the store's lobby shows, for the store's
/// signed-in account, as [`permission::check`] decides.
fn offer(s: &ClientState, command: LobbyCommand<'_>) -> Offer {
    let (Some(lobby), Some(you)) = (&s.lobby, s.you) else {
        return Offer::LeftOut;
    };
    Offer::of(
        permission::check(lobby.standing(), you, Command::Lobby(command)),
        |refused| match refused {
            Refused::Lobby(refusal) => store::not_now_reason(Some(lobby), refusal),
            _ => None,
        },
    )
}

impl Offer {
    /// How a control shows a command [`permission::check`] answered with
    /// `verdict`: enabled if allowed, left out if not the sender's, and
    /// disabled with the reason `reason` gives for a refusal that is not
    /// possible now, or left out if it gives none.
    pub(crate) fn of(
        verdict: Result<(), Refused>,
        reason: impl FnOnce(&Refused) -> Option<String>,
    ) -> Self {
        match verdict {
            Ok(()) => Self::Enabled,
            Err(refused) if refused.kind() == RefusalKind::NotYours => Self::LeftOut,
            Err(refused) => reason(&refused).map_or(Self::LeftOut, Self::Disabled),
        }
    }
}

/// The link that invites an account to `campaign_id`.
#[cfg(target_arch = "wasm32")]
fn invite_link(campaign_id: &CampaignId) -> String {
    url::current_campaign_link(campaign_id)
}

/// Off the browser there is no page to take an origin from, so the link is the
/// campaign's path alone.
#[cfg(not(target_arch = "wasm32"))]
fn invite_link(campaign_id: &CampaignId) -> String {
    url::campaign_path(campaign_id)
}

/// Put `link` on the clipboard, and mark `copied` once it is there.
#[cfg(target_arch = "wasm32")]
fn copy(link: &str, copied: RwSignal<bool>) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let written = window.navigator().clipboard().write_text(link);
    spawn_local(async move {
        if JsFuture::from(written).await.is_ok() {
            copied.set(true);
        }
    });
}

/// Off the browser there is no clipboard, so nothing is copied.
#[cfg(not(target_arch = "wasm32"))]
fn copy(_link: &str, _copied: RwSignal<bool>) {}

/// The lobby's [`JoinedBanner`].
#[component]
fn LobbyJoinedBanner() -> impl IntoView {
    let store = store::use_store();
    let text = Signal::derive(move || {
        store.with(|s| {
            let lobby = s.lobby.as_ref().filter(|_| s.joined)?;
            let creator = lobby.membership.member_name(lobby.membership.creator)?;
            Some(format!(
                "You've joined {creator}'s campaign: you're a member of it now. \
                 Add an investigator, or just watch as a viewer."
            ))
        })
    });
    view! { <JoinedBanner text=text/> }
}

/// The banner saying whose campaign opening the link joined, in `text`.
/// Renders only on the opening that made this account a member, while `text`
/// says something: there is no Join button.
#[component]
pub(crate) fn JoinedBanner(
    /// What it says, while it shows.
    text: Signal<Option<String>>,
) -> impl IntoView {
    move || {
        text.get()
            .map(|text| view! { <p class="joined-banner">{text}</p> })
    }
}

/// The box a member imports a deck into to pick its investigator, while the
/// lobby is open to them.
#[component]
fn NewInvestigator() -> impl IntoView {
    let store = store::use_store();
    let shown = Memo::new(move |_| {
        store.with(|s| {
            let (Some(lobby), Some(you)) = (&s.lobby, s.you) else {
                return false;
            };
            permission::lobby_gate(lobby.standing(), you).is_ok()
        })
    });
    move || {
        shown.get().then(|| {
            view! {
                <div class="new-investigator">
                    <ImportBox replaces=None label="Import a new investigator"/>
                </div>
            }
        })
    }
}

/// What an import box sends of `pasted`: a link as it is, and JSON trimmed.
///
/// The JSON arkham.build exports keeps only the fields the server reads
/// (`investigator_code`, `slots`, `meta`'s `alternate_front` and
/// `alternate_back`, `name`, `taboo_id` and `problem`), so a deck with a long
/// guide still fits the socket's 64 KiB cap on a message. `None` for text
/// that starts as JSON does but isn't a JSON object.
#[must_use]
pub fn import_text(pasted: &str) -> Option<String> {
    const KEPT: [&str; 5] = ["investigator_code", "slots", "name", "taboo_id", "problem"];
    const SIDES: [&str; 2] = ["alternate_front", "alternate_back"];
    let pasted = pasted.trim();
    if !pasted.starts_with('{') {
        return Some(pasted.to_string());
    }
    let Ok(Value::Object(deck)) = serde_json::from_str::<Value>(pasted) else {
        return None;
    };
    let mut kept: Map<String, Value> = KEPT
        .iter()
        .filter_map(|key| Some(((*key).to_string(), deck.get(*key)?.clone())))
        .collect();
    let meta: Option<Map<String, Value>> = match deck.get("meta") {
        Some(Value::String(meta)) => serde_json::from_str(meta).ok(),
        Some(Value::Object(meta)) => Some(meta.clone()),
        _ => None,
    };
    if let Some(meta) = meta {
        let sides: Map<String, Value> = meta
            .into_iter()
            .filter(|(key, _)| SIDES.contains(&key.as_str()))
            .collect();
        kept.insert(
            "meta".into(),
            Value::String(Value::Object(sides).to_string()),
        );
    }
    Some(Value::Object(kept).to_string())
}

/// A box a deck's link or JSON is pasted into, with Import: into the
/// sender's pick of `replaces`, or picking the deck's investigator with no
/// investigator. Under it, why the last deck it sent was refused, while that
/// is the last import this client sent.
#[component]
fn ImportBox(
    /// The pick whose deck this box replaces, or `None` to pick a new
    /// investigator.
    replaces: Option<CardCode>,
    /// What the box is labelled.
    label: &'static str,
) -> impl IntoView {
    let store = store::use_store();
    let input = NodeRef::<html::Input>::new();
    let sends = replaces.clone();
    let import = move |_| {
        let pasted = input.get().map(|input| input.value()).unwrap_or_default();
        let replaces = sends.clone();
        match import_text(&pasted) {
            Some(pasted) => {
                store.update(|s| s.deck_refusal = None);
                sender::send(ClientMessage::Import { pasted, replaces });
            }
            None => store.update(|s| {
                s.deck_refusal = Some(DeckRefused {
                    replaces,
                    reason: DeckRefusal::NotADeck,
                });
            }),
        }
    };
    let refusal = Memo::new(move |_| {
        store.with(|s| {
            s.deck_refusal
                .as_ref()
                .filter(|refused| refused.replaces == replaces)
                .map(|refused| store::deck_refusal_text(&refused.reason))
        })
    });

    view! {
        <div class="import-box">
            <label>
                {label}
                <input
                    type="text"
                    class="import-deck"
                    node_ref=input
                    placeholder="arkham.build deck link, or its exported JSON"
                />
            </label>
            <button class="import" on:click=import>"Import"</button>
            {move || refusal.get().map(|(sentence, cards)| view! {
                <div class="deck-refusal">
                    <p>{sentence}</p>
                    {(!cards.is_empty()).then(|| view! {
                        <ul class="unplayable">
                            {cards.into_iter().map(|card| view! { <li>{card}</li> }).collect_view()}
                        </ul>
                    })}
                </div>
            })}
        </div>
    }
}

/// The pool: every default deck's investigator, side by side, in
/// [`DEFAULT_DECKS`](decks::DEFAULT_DECKS) order.
#[component]
fn Pool() -> impl IntoView {
    view! {
        <div class="lobby-pool">
            {decks::DEFAULT_DECKS
                .iter()
                .map(|deck| view! { <PoolEntry deck=deck/> })
                .collect_view()}
        </div>
    }
}

/// Who holds one investigator of the pool, as this account sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Holding {
    /// Nobody: free, with how its Take shows.
    Free(Offer),
    /// This account, with the pick's weakness choice and its imported deck.
    Yours(WeaknessChoice, Option<ImportedDeck>),
    /// Another member, by display name, with the pick's weakness choice and
    /// its imported deck.
    Held(String, WeaknessChoice, Option<ImportedDeck>),
}

/// Who holds `investigator` in the store's lobby, as the store's signed-in
/// account sees it.
fn holding(s: &ClientState, investigator: &CardCode) -> Holding {
    let Some(lobby) = &s.lobby else {
        return Holding::Free(Offer::LeftOut);
    };
    let Some(pick) = lobby
        .picks
        .iter()
        .find(|pick| pick.investigator == *investigator)
    else {
        return Holding::Free(offer(s, LobbyCommand::Take(investigator)));
    };
    if s.you == Some(pick.account) {
        return Holding::Yours(pick.weakness, pick.deck.clone());
    }
    Holding::Held(
        lobby
            .membership
            .member_name(pick.account)
            .unwrap_or_default()
            .to_string(),
        pick.weakness,
        pick.deck.clone(),
    )
}

/// One investigator of the pool, named, and marked with who holds them: free
/// (Take), yours (the weakness choice, Give up, and a box to import a deck in
/// place of theirs), or another member's (their name). A pick's deck is listed
/// read-only: its imported deck, or else its default deck with its weakness
/// choice. An imported deck's basic weakness is always random, so it offers
/// no weakness choice.
#[component]
fn PoolEntry(deck: &'static DefaultDeck) -> impl IntoView {
    let store = store::use_store();
    let holding = Memo::new(move |_| store.with(|s| holding(s, &deck.investigator)));
    let investigator = move || deck.investigator.clone();
    let name = names::card_name(registry::use_cards(), &investigator());

    view! {
        <div class="pool-entry" data-investigator=deck.investigator.as_str()>
            <span class="pool-name">{name}</span>
            {move || match holding.get() {
                Holding::Free(take) => {
                    let (shown, reason) = match take {
                        Offer::Enabled => (true, None),
                        Offer::Disabled(reason) => (true, Some(reason)),
                        Offer::LeftOut => (false, None),
                    };
                    let disabled = reason.is_some();
                    view! {
                        <span class="pool-state">"Free"</span>
                        {shown.then(|| view! {
                            <button
                                class="take"
                                disabled=disabled
                                on:click=move |_| sender::send(ClientMessage::Take { investigator: investigator() })
                            >
                                "Take"
                            </button>
                        })}
                        {reason.map(|reason| view! { <p class="control-reason">{reason}</p> })}
                    }
                    .into_any()
                }
                Holding::Yours(weakness, imported) => view! {
                    <span class="pool-state">"Yours"</span>
                    {imported.is_none().then(|| view! {
                        <label class="pool-weakness">
                            <input
                                type="checkbox"
                                class="random-basic-weakness"
                                prop:checked=weakness == WeaknessChoice::Random
                                on:change=move |_| {
                                    let choice = match weakness {
                                        WeaknessChoice::Fixed => WeaknessChoice::Random,
                                        WeaknessChoice::Random => WeaknessChoice::Fixed,
                                    };
                                    sender::send(ClientMessage::SetWeakness { investigator: investigator(), choice });
                                }
                            />
                            " Random basic weakness"
                        </label>
                    })}
                    <button
                        class="give-up"
                        on:click=move |_| sender::send(ClientMessage::GiveUp { investigator: investigator() })
                    >
                        "Give up"
                    </button>
                    {imported.map(|imported| view! { <ImportedDeckList deck=imported/> })}
                    <ImportBox replaces=Some(investigator()) label="Replace this deck"/>
                }
                .into_any(),
                Holding::Held(member, _, Some(imported)) => view! {
                    <span class="pool-state">{member}</span>
                    <ImportedDeckList deck=imported/>
                }
                .into_any(),
                Holding::Held(member, weakness, None) => view! {
                    <span class="pool-state">{member}</span>
                    <DeckList deck=deck weakness=weakness/>
                }
                .into_any(),
            }}
        </div>
    }
}

/// `deck`'s cards, read-only: the counted cards, then the signatures, a
/// repeated card shown once with its count, then the basic weakness `weakness`
/// chooses: the fixed one, or a random one drawn at Begin campaign.
#[component]
fn DeckList(deck: &'static DefaultDeck, weakness: WeaknessChoice) -> impl IntoView {
    let cards = registry::use_cards();
    let card_name = |code: &CardCode| names::card_name(cards, code);
    let mut counted: Vec<(&CardCode, usize)> = Vec::new();
    for code in deck.cards.iter().chain(deck.signatures) {
        match counted.iter_mut().find(|(seen, _)| *seen == code) {
            Some((_, count)) => *count += 1,
            None => counted.push((code, 1)),
        }
    }
    view! {
        <ul class="pool-deck">
            {counted
                .into_iter()
                .map(|(code, count)| {
                    let name = card_name(code);
                    let line = if count > 1 { format!("{count}× {name}") } else { name };
                    view! { <li>{line}</li> }
                })
                .collect_view()}
            <li class="pool-weakness">
                {match weakness {
                    WeaknessChoice::Fixed => card_name(&deck.weakness),
                    WeaknessChoice::Random => "Random basic weakness".to_string(),
                }}
            </li>
        </ul>
    }
}

/// An imported deck, read-only: its name, its warnings and its notes, then
/// each card it holds with its count, in code order, then the random basic
/// weakness Begin campaign draws.
#[component]
fn ImportedDeckList(deck: ImportedDeck) -> impl IntoView {
    let cards = registry::use_cards();
    let warnings: Vec<String> = deck
        .decklist
        .warnings
        .iter()
        .map(|warning| warning_text(cards, warning))
        .collect();
    let notes: Vec<String> = deck
        .decklist
        .notes
        .iter()
        .map(|note| note_text(cards, note))
        .collect();
    let listed = |class: &'static str, lines: Vec<String>| {
        (!lines.is_empty()).then(|| {
            view! {
                <ul class=class>
                    {lines.into_iter().map(|line| view! { <li>{line}</li> }).collect_view()}
                </ul>
            }
        })
    };
    let warnings = listed("deck-warnings", warnings);
    let notes = listed("deck-notes", notes);
    let lines: Vec<String> = deck
        .decklist
        .cards
        .iter()
        .map(|(code, count)| {
            let name = names::card_name(cards, code);
            if *count > 1 {
                format!("{count}× {name}")
            } else {
                name
            }
        })
        .collect();
    view! {
        <p class="deck-name">{deck.name}</p>
        {warnings}
        {notes}
        <ul class="pool-deck">
            {lines.into_iter().map(|line| view! { <li>{line}</li> }).collect_view()}
            <li class="pool-weakness">"Random basic weakness"</li>
        </ul>
    }
}

/// `warning` about an imported deck, as every member is shown it, naming cards
/// from `cards`.
fn warning_text(cards: &CardRegistry, warning: &DeckWarning) -> String {
    match warning {
        DeckWarning::Problem { problem } => {
            format!(
                "arkham.build flags this deck: {}.",
                problem.replace('_', " ")
            )
        }
        DeckWarning::TabooNotApplied { list } => format!(
            "Built on taboo list {list}, which isn't applied yet: {} and {} play as printed.",
            names::card_name(cards, &elusive::CODE),
            names::card_name(cards, &dr_milan_christopher::CODE),
        ),
    }
}

/// `note` of what an import left out of a deck, as every member is shown it,
/// naming cards from `cards`.
fn note_text(cards: &CardRegistry, note: &DeckNote) -> String {
    match note {
        DeckNote::LitaLeftOut => format!(
            "{} is left out: she hasn't been earned.",
            names::card_name(cards, &lita_chantler::CODE)
        ),
        DeckNote::BasicWeaknessLeftOut { card } => format!(
            "{} is left out: Begin campaign draws a random basic weakness instead.",
            names::card_name(cards, card)
        ),
    }
}

/// What follows the pool for this account.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Footer {
    /// The creator's Begin campaign, which begins with this many
    /// investigators.
    Begin {
        /// How many investigators are picked.
        picks: usize,
        /// Why Begin campaign is disabled, while it is.
        unavailable: Option<String>,
    },
    /// Every other member's line, naming the creator.
    Waiting {
        /// The creator's display name.
        creator: String,
    },
}

/// The end of the lobby: **Begin campaign** for the creator, saying what
/// pressing it commits to, and while [`permission::check`] says it isn't
/// possible now, disabled with the reason under it instead. Every member it
/// isn't for sees whom the lobby waits on in its place.
#[component]
fn BeginFooter() -> impl IntoView {
    let store = store::use_store();
    let footer = Memo::new(move |_| {
        store.with(|s| {
            let lobby = s.lobby.as_ref()?;
            let picks = lobby.picks.len();
            Some(match offer(s, LobbyCommand::BeginCampaign) {
                Offer::Enabled => Footer::Begin {
                    picks,
                    unavailable: None,
                },
                Offer::Disabled(reason) => Footer::Begin {
                    picks,
                    unavailable: Some(reason),
                },
                Offer::LeftOut => Footer::Waiting {
                    creator: lobby
                        .membership
                        .member_name(lobby.membership.creator)
                        .unwrap_or_default()
                        .to_string(),
                },
            })
        })
    });

    move || {
        footer.get().map(|footer| match footer {
            Footer::Begin { picks, unavailable } => {
                let disabled = unavailable.is_some();
                let line = match unavailable {
                    Some(reason) => view! { <p class="control-reason">{reason}</p> }.into_any(),
                    None => view! { <p class="commits-to">{begins_with(picks)}</p> }.into_any(),
                };
                view! {
                    <button
                        class="begin-campaign"
                        disabled=disabled
                        on:click=move |_| sender::send(ClientMessage::BeginCampaign)
                    >
                        "Begin campaign"
                    </button>
                    {line}
                }
                .into_any()
            }
            Footer::Waiting { creator } => view! {
                <p class="waiting">{format!("Waiting for {creator} to begin the campaign")}</p>
            }
            .into_any(),
        })
    }
}

/// What Begin campaign says it commits to, with `picks` investigators picked.
fn begins_with(picks: usize) -> String {
    let investigators = if picks == 1 {
        "investigator"
    } else {
        "investigators"
    };
    format!("Begins with {picks} {investigators}. They can't change after.")
}
