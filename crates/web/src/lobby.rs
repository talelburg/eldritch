//! The lobby: what a member sees of a campaign before Begin campaign.
//!
//! The header holds the members, the invite link with Copy and the ⋯ menu;
//! below it the banner, on the opening that made this account a member, and
//! the campaign's difficulty; then the box a deck is imported into to pick a
//! new investigator, the picks with their decks, under a line saying when the
//! decks' taboo lists differ, and Begin campaign after them.
//!
//! The header and the banner are the campaign page's too
//! ([`campaign_page`](crate::campaign_page)).
//!
//! Each part is a component of its own, reading what it shows from the store's
//! [`LobbyView`](protocol::lobby::LobbyView).

use card_dsl::card_data::CardCode;
use cards::decklist::{DeckNote, DeckWarning, Decklist};
use cards::impls::lita_chantler;
use game_core::card_registry::CardRegistry;
use leptos::html;
use leptos::prelude::*;
use protocol::deck_json::DeckJson;
use protocol::lobby::{self, DeckRefusal, ImportedDeck, LobbyRefusal, MAX_PICKS};
use protocol::permission::{self, Command, LobbyCommand, RefusalKind, Refused};
use protocol::{card_names, CampaignId, ClientMessage};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_futures::{spawn_local, JsFuture};

use crate::more_menu::{MenuEntry, MoreMenu};
use crate::store::{self, ClientState, DeckRefused, Screen, Store};
use crate::taboo_lists::DifferingLists;
use crate::{delete_campaign, registry, sender, taboo_lists, url};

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
                        <Picks/>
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
/// member, then Delete campaign. So a member gets Leave alone, and the creator, who
/// stays, gets Remove for each other member and Delete campaign.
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

/// What the box that picks a new investigator shows this account.
#[derive(Debug, Clone, PartialEq, Eq)]
enum NewPick {
    /// The box.
    Open,
    /// Why no investigator can be picked: the lobby is full.
    Full(String),
}

/// The box a member imports a deck into to pick its investigator, while the
/// lobby is open to them, and in its place, once [`MAX_PICKS`] investigators
/// are picked, the line saying so.
#[component]
fn NewInvestigator() -> impl IntoView {
    let store = store::use_store();
    let shown = Memo::new(move |_| {
        store.with(|s| {
            let (Some(lobby), Some(you)) = (&s.lobby, s.you) else {
                return None;
            };
            permission::lobby_gate(lobby.standing(), you).ok()?;
            Some(if lobby.picks.len() >= MAX_PICKS {
                NewPick::Full(
                    store::not_now_reason(Some(lobby), &LobbyRefusal::LobbyFull)
                        .unwrap_or_default(),
                )
            } else {
                NewPick::Open
            })
        })
    });
    move || {
        shown.get().map(|shown| {
            view! {
                <div class="new-investigator">
                    {match shown {
                        NewPick::Open => view! {
                            <ImportBox replaces=None label="Import a new investigator"/>
                        }
                        .into_any(),
                        NewPick::Full(reason) => view! {
                            <p class="control-reason">{reason}</p>
                        }
                        .into_any(),
                    }}
                </div>
            }
        })
    }
}

/// What an import box sends of `pasted`: a link as it is, and JSON trimmed.
///
/// The JSON keeps only the fields the server reads ([`DeckJson`]), so a deck
/// with a long guide still fits the server's cap on a message. `None` for
/// text that starts as JSON does but isn't an arkham.build deck.
#[must_use]
pub fn import_text(pasted: &str) -> Option<String> {
    let pasted = pasted.trim();
    if !pasted.starts_with('{') {
        return Some(pasted.to_string());
    }
    let deck: DeckJson = serde_json::from_str(pasted).ok()?;
    serde_json::to_string(&deck).ok()
}

/// What the lobby's import boxes send of `pasted`: an `Import` into the
/// sender's pick of `replaces`, or picking the deck's investigator with no
/// investigator.
fn lobby_import(pasted: String, replaces: Option<CardCode>) -> ClientMessage {
    ClientMessage::Import { pasted, replaces }
}

/// A box a deck's link or JSON is pasted into, with Import, which sends what
/// `message` makes of the pasted text and `replaces`. Under it, why the last
/// deck it sent was refused, while that is the last import this client sent.
#[component]
pub(crate) fn ImportBox(
    /// The pick whose deck this box replaces, or `None` to pick a new
    /// investigator.
    replaces: Option<CardCode>,
    /// What the box is labelled.
    label: &'static str,
    /// The message Import sends: the lobby's `Import`, unless the box says
    /// otherwise.
    #[prop(default = lobby_import)]
    message: fn(String, Option<CardCode>) -> ClientMessage,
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
                sender::send(message(pasted, replaces));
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
                .map(|refused| lobby::deck_refusal_text(&cards::REGISTRY, &refused.reason))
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
            {move || refusal.get().map(deck_refusal_view)}
        </div>
    }
}

/// Why a deck was refused, as [`lobby::deck_refusal_text`] says it: the
/// sentence, then the cards it lists.
pub(crate) fn deck_refusal_view((sentence, cards): (String, Vec<String>)) -> impl IntoView {
    view! {
        <div class="deck-refusal">
            <p>{sentence}</p>
            {lines("unplayable", cards)}
        </div>
    }
}

/// A list of class `class` with a line for each of `lines`, or nothing for
/// none.
pub(crate) fn lines(class: &'static str, lines: Vec<String>) -> Option<impl IntoView> {
    (!lines.is_empty()).then(|| {
        view! {
            <ul class=class>
                {lines.into_iter().map(|line| view! { <li>{line}</li> }).collect_view()}
            </ul>
        }
    })
}

/// The picks, side by side, in the order they were made, under the line saying
/// that their decks' taboo lists differ, while they do.
#[component]
fn Picks() -> impl IntoView {
    let store = store::use_store();
    let investigators = Memo::new(move |_| {
        store.with(|s| {
            s.lobby
                .iter()
                .flat_map(|lobby| &lobby.picks)
                .map(|pick| pick.investigator.clone())
                .collect::<Vec<_>>()
        })
    });
    let cards = registry::use_cards();
    let differing = Memo::new(move |_| {
        store.with(|s| {
            let picks = s.lobby.iter().flat_map(|lobby| &lobby.picks);
            taboo_lists::differing(cards, picks.map(|pick| &pick.deck.decklist))
        })
    });
    view! {
        <DifferingLists text=differing/>
        <div class="lobby-pool">
            {move || {
                investigators
                    .get()
                    .into_iter()
                    .map(|investigator| view! { <PickEntry investigator=investigator/> })
                    .collect_view()
            }}
        </div>
    }
}

/// Who holds one pick, as this account sees it, with its deck.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Holding {
    /// This account.
    Yours(ImportedDeck),
    /// Another member, by display name.
    Held(String, ImportedDeck),
}

/// Who holds `investigator` in the store's lobby, as the store's signed-in
/// account sees it, or `None` while nobody has picked them.
fn holding(s: &ClientState, investigator: &CardCode) -> Option<Holding> {
    let lobby = s.lobby.as_ref()?;
    let pick = lobby
        .picks
        .iter()
        .find(|pick| pick.investigator == *investigator)?;
    if s.you == Some(pick.account) {
        return Some(Holding::Yours(pick.deck.clone()));
    }
    Some(Holding::Held(
        lobby
            .membership
            .member_name(pick.account)
            .unwrap_or_default()
            .to_string(),
        pick.deck.clone(),
    ))
}

/// One pick, named, and marked with who holds it: yours (Give up, and a box
/// to import a deck in place of theirs) or another member's (their name), and
/// with its [`ReadyMark`]. Its imported deck is listed read-only.
#[component]
fn PickEntry(investigator: CardCode) -> impl IntoView {
    let store = store::use_store();
    let code = investigator.clone();
    let holding = Memo::new(move |_| store.with(|s| holding(s, &code)));
    let name = card_names::card_name(registry::use_cards(), &investigator);
    let data = investigator.as_str().to_string();
    let code = investigator.clone();
    let ready = Signal::derive(move || {
        store.with(|s| {
            s.lobby
                .as_ref()?
                .picks
                .iter()
                .find(|pick| pick.investigator == code)
                .map(|pick| pick.ready)
        })
    });
    let code = investigator.clone();
    let toggles = Signal::derive(move || {
        store.with(|s| {
            let ready = s
                .lobby
                .as_ref()
                .and_then(|lobby| lobby.picks.iter().find(|pick| pick.investigator == code))
                .is_some_and(|pick| pick.ready);
            offer(
                s,
                LobbyCommand::SetReady {
                    investigator: &code,
                    ready: !ready,
                },
            ) == Offer::Enabled
        })
    });

    view! {
        <div class="pool-entry" data-investigator=data>
            <span class="pool-name">{name}</span>
            <ReadyMark investigator=investigator.clone() ready=ready toggles=toggles/>
            {move || match holding.get() {
                Some(Holding::Yours(deck)) => {
                    let gives_up = investigator.clone();
                    view! {
                        <span class="pool-state">"Yours"</span>
                        <button
                            class="give-up"
                            on:click=move |_| sender::send(ClientMessage::GiveUp { investigator: gives_up.clone() })
                        >
                            "Give up"
                        </button>
                        <ImportedDeckList deck=deck/>
                        <ImportBox replaces=Some(investigator.clone()) label="Replace this deck"/>
                    }
                    .into_any()
                }
                Some(Holding::Held(member, deck)) => view! {
                    <span class="pool-state">{member}</span>
                    <ImportedDeckList deck=deck/>
                }
                .into_any(),
                None => ().into_any(),
            }}
        </div>
    }
}

/// An investigator's ready mark, "Ready" or "Not ready", while `ready` says
/// which, and while `toggles` says this account may, the button that marks
/// them ready or takes the mark back: their holder's alone.
#[component]
pub(crate) fn ReadyMark(
    /// The investigator marked.
    investigator: CardCode,
    /// Their mark, or `None` while there is none to show.
    ready: Signal<Option<bool>>,
    /// Whether this account may change it.
    toggles: Signal<bool>,
) -> impl IntoView {
    move || {
        ready.get().map(|ready| {
            let investigator = investigator.clone();
            let button = toggles.get().then(|| {
                view! {
                    <button
                        class="set-ready"
                        on:click=move |_| {
                            sender::send(ClientMessage::SetReady {
                                investigator: investigator.clone(),
                                ready: !ready,
                            });
                        }
                    >
                        {if ready { "Take ready back" } else { "Mark ready" }}
                    </button>
                }
            });
            view! {
                <span class="ready-mark" class:ready=ready>
                    {if ready { "Ready" } else { "Not ready" }}
                </span>
                {button}
            }
        })
    }
}

/// What Start or Begin campaign still waits for, one item each, while
/// `lines` names any: every member sees it, so they know whom to nudge.
#[component]
pub(crate) fn Checklist(
    /// The lines, in the order the check refuses with them.
    lines: Signal<Vec<String>>,
) -> impl IntoView {
    move || {
        let lines = lines.get();
        (!lines.is_empty()).then(|| {
            view! {
                <ul class="checklist">
                    {lines.into_iter().map(|line| view! { <li>{line}</li> }).collect_view()}
                </ul>
            }
        })
    }
}

/// An imported deck, read-only: its name, its taboo list if it is on one, its
/// warnings and its notes, then each card it holds with its count, in code order, then the random basic
/// weakness Begin campaign draws.
#[component]
fn ImportedDeckList(deck: ImportedDeck) -> impl IntoView {
    let cards = registry::use_cards();
    let warnings = warning_lines(&deck.decklist);
    let notes: Vec<String> = deck
        .decklist
        .notes
        .iter()
        .map(|note| note_text(cards, note))
        .collect();
    let warnings = lines("deck-warnings", warnings);
    let notes = lines("deck-notes", notes);
    let listed: Vec<String> = deck
        .decklist
        .cards
        .iter()
        .map(|(code, count)| {
            let name = card_names::card_name(cards, code);
            if *count > 1 {
                format!("{count}× {name}")
            } else {
                name
            }
        })
        .collect();
    view! {
        <p class="deck-name">{deck.name}</p>
        {taboo_lists::list_line(deck.decklist.taboo)}
        {warnings}
        {notes}
        <ul class="pool-deck">
            {listed.into_iter().map(|line| view! { <li>{line}</li> }).collect_view()}
            <li class="pool-weakness">"Random basic weakness"</li>
        </ul>
    }
}

/// Each warning about the imported `decklist`: those stored with it, as
/// [`warning_text`] words them, then that its taboo list is newer than Eldritch
/// has, if it is ([`taboo_lists::newer_list_warning`]).
pub(crate) fn warning_lines(decklist: &Decklist) -> Vec<String> {
    let newer_list = decklist.taboo.and_then(taboo_lists::newer_list_warning);
    decklist
        .warnings
        .iter()
        .map(warning_text)
        .chain(newer_list)
        .collect()
}

/// `warning` about an imported deck, as every member is shown it.
fn warning_text(warning: &DeckWarning) -> String {
    match warning {
        DeckWarning::Problem { problem } => {
            format!(
                "arkham.build flags this deck: {}.",
                problem.replace('_', " ")
            )
        }
    }
}

/// `note` of what an import left out of a deck, as every member is shown it,
/// naming cards from `cards`.
fn note_text(cards: &CardRegistry, note: &DeckNote) -> String {
    match note {
        DeckNote::LitaLeftOut => format!(
            "{} is left out: she hasn't been earned.",
            card_names::card_name(cards, &lita_chantler::CODE)
        ),
        DeckNote::BasicWeaknessLeftOut { name, .. } => {
            format!("{name} is left out: Begin campaign draws a random basic weakness instead.")
        }
    }
}

/// What follows the picks for this account.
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
/// possible now, disabled instead. Every member it isn't for sees whom the
/// lobby waits on in its place. Every member sees the [`Checklist`] of what it
/// waits for.
#[component]
fn BeginFooter() -> impl IntoView {
    let store = store::use_store();
    let checklist = Signal::derive(move || {
        store.with(|s| {
            s.lobby
                .as_ref()
                .map(store::begin_checklist)
                .unwrap_or_default()
        })
    });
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

    let footer = move || {
        footer.get().map(|footer| match footer {
            Footer::Begin { picks, unavailable } => {
                let disabled = unavailable.is_some();
                // The checklist says why, where it lists the reason.
                let line = match unavailable {
                    Some(_) if !checklist.with(Vec::is_empty) => ().into_any(),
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
    };
    view! {
        {footer}
        <Checklist lines=checklist/>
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
