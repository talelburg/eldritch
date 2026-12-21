//! The lobby: what a member sees of a campaign before Begin campaign.
//!
//! The header holds the members, the invite link with Copy and the ⋯ menu;
//! below it the banner, on the opening that made this account a member, and
//! the campaign's difficulty; then the pool of five investigators, and Begin
//! campaign after it.
//!
//! The header and the banner are the campaign page's too
//! ([`campaign_page`](crate::campaign_page)).
//!
//! Each part is a component of its own, reading what it shows from the store's
//! [`LobbyView`](protocol::lobby::LobbyView).

use card_dsl::card_data::CardCode;
use cards::decks::{self, DefaultDeck, WeaknessChoice};
use leptos::prelude::*;
use protocol::permission::{self, Command, LobbyCommand, RefusalKind, Refused};
use protocol::{CampaignId, ClientMessage};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_futures::{spawn_local, JsFuture};

use crate::more_menu::{MenuEntry, MoreMenu};
use crate::store::{self, ClientState, Screen, Store};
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
    /// This account, with the pick's weakness choice.
    Yours(WeaknessChoice),
    /// Another member, by display name, with the pick's weakness choice.
    Held(String, WeaknessChoice),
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
        return Holding::Yours(pick.weakness);
    }
    Holding::Held(
        lobby
            .membership
            .member_name(pick.account)
            .unwrap_or_default()
            .to_string(),
        pick.weakness,
    )
}

/// One investigator of the pool, named, and marked with who holds them: free
/// (Take), yours (the weakness choice, and Give up), or another member's
/// (their name, and the default deck the pick plays with its weakness choice,
/// read-only).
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
                Holding::Yours(weakness) => view! {
                    <span class="pool-state">"Yours"</span>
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
                    <button
                        class="give-up"
                        on:click=move |_| sender::send(ClientMessage::GiveUp { investigator: investigator() })
                    >
                        "Give up"
                    </button>
                }
                .into_any(),
                Holding::Held(member, weakness) => view! {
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
