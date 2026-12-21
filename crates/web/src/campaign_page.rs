//! The campaign page: what a member sees of a campaign between Begin
//! campaign and Start.
//!
//! The lobby's header, with only Delete in the ⋯ menu, for the creator; below
//! it the banner, on the opening that made this account a member; then the
//! next scenario with Start, or the line naming whom the page waits on; then
//! the investigators in seating order, each with their holder, the lead's ★,
//! and for the creator the controls that order the seating and choose the
//! lead.
//!
//! Each part is a component of its own, reading what it shows from the store's
//! [`CampaignPageView`](protocol::campaign_page::CampaignPageView).

use card_dsl::card_data::CardCode;
use leptos::prelude::*;
use protocol::lobby::Direction;
use protocol::permission::{self, CampaignPageCommand, Command, Refused};
use protocol::ClientMessage;

use crate::lobby::{CampaignHeader, JoinedBanner, Offer};
use crate::more_menu::MenuEntry;
use crate::store::{self, ClientState, Screen, Store};
use crate::{delete_campaign, names, registry, sender};

/// The campaign page. Renders only at [`Screen::CampaignPage`], with a page in
/// the store.
///
/// Its parts sit in a wrapper that is `inert` while [`ClientState::locks`] the
/// page, as the lobby's do.
#[component]
pub fn CampaignPageScreen() -> impl IntoView {
    let store = store::use_store();
    let shown = Memo::new(move |_| {
        store.with(|s| s.screen == Screen::CampaignPage && s.campaign_page.is_some())
    });

    move || {
        shown.get().then(|| {
            view! {
                <section class="campaign-page">
                    <div
                        class="screen-lock"
                        inert=move || store.with(|s| s.locks(Screen::CampaignPage))
                    >
                        <PageHeader/>
                        <PageJoinedBanner/>
                        <NextScenario/>
                        <Seating/>
                    </div>
                </section>
            }
        })
    }
}

/// The page's [`CampaignHeader`], whose ⋯ menu holds only Delete, for the
/// creator.
#[component]
fn PageHeader() -> impl IntoView {
    let store = store::use_store();
    let members = Signal::derive(move || {
        store.with(|s| {
            s.campaign_page
                .iter()
                .flat_map(|page| page.membership.members.iter())
                .map(|member| member.display_name.clone())
                .collect::<Vec<_>>()
        })
    });
    let entries = Signal::derive(move || store.with(|s| menu_entries(store, s)));
    view! { <CampaignHeader members=members entries=entries/> }
}

/// The ⋯ entries for the store's signed-in account: Delete, where
/// [`permission::delete`] allows it.
fn menu_entries(store: Store, s: &ClientState) -> Vec<MenuEntry> {
    let (Some(page), Some(you), Some(campaign_id)) = (&s.campaign_page, s.you, &s.campaign_id)
    else {
        return Vec::new();
    };
    permission::delete(page.membership.creator, you)
        .is_ok()
        .then(|| delete_campaign::delete_entry(store, campaign_id.clone()))
        .into_iter()
        .collect()
}

/// The page's [`JoinedBanner`]: investigators can't be added after Begin
/// campaign, so a new member watches.
#[component]
fn PageJoinedBanner() -> impl IntoView {
    let store = store::use_store();
    let text = Signal::derive(move || {
        store.with(|s| {
            let page = s.campaign_page.as_ref().filter(|_| s.joined)?;
            let creator = page.membership.member_name(page.membership.creator)?;
            Some(format!(
                "You've joined {creator}'s campaign. You can watch: investigators can't be added yet."
            ))
        })
    });
    view! { <JoinedBanner text=text/> }
}

/// How a control sending `command` to the store's campaign page shows, for the
/// store's signed-in account, as [`permission::check`] decides.
fn offer(s: &ClientState, command: CampaignPageCommand<'_>) -> Offer {
    let (Some(page), Some(you)) = (&s.campaign_page, s.you) else {
        return Offer::LeftOut;
    };
    Offer::of(
        permission::check(page.standing(), you, Command::CampaignPage(command)),
        |refused| match refused {
            Refused::CampaignPage(refusal) => store::page_not_now_reason(refusal),
            _ => None,
        },
    )
}

/// What the page says of the next scenario to this account.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Next {
    /// The creator's Start.
    Start,
    /// Every other member's line, naming the creator.
    Waiting {
        /// The creator's display name.
        creator: String,
    },
}

/// "Next: <scenario>", then Start for the creator, or for every other member
/// the line naming whom the page waits on.
#[component]
fn NextScenario() -> impl IntoView {
    let store = store::use_store();
    let scenario = Memo::new(move |_| {
        store.with(|s| {
            s.campaign_page
                .as_ref()
                .map(|page| names::scenario_name(&page.scenario_id).to_string())
                .unwrap_or_default()
        })
    });
    let next = Memo::new(move |_| {
        store.with(|s| {
            let page = s.campaign_page.as_ref()?;
            Some(match offer(s, CampaignPageCommand::Start) {
                Offer::Enabled | Offer::Disabled(_) => Next::Start,
                Offer::LeftOut => Next::Waiting {
                    creator: page
                        .membership
                        .member_name(page.membership.creator)
                        .unwrap_or_default()
                        .to_string(),
                },
            })
        })
    });

    view! {
        <p class="next-scenario">{move || format!("Next: {}", scenario.get())}</p>
        {move || {
            next.get().map(|next| match next {
                Next::Start => view! {
                    <button class="start" on:click=move |_| sender::send(ClientMessage::Start)>
                        {format!("Start {}", scenario.get_untracked())}
                    </button>
                }
                .into_any(),
                Next::Waiting { creator } => view! {
                    <p class="waiting">{format!("Waiting for {creator} to start")}</p>
                }
                .into_any(),
            })
        }}
    }
}

/// The investigators in seating order, one numbered position each.
#[component]
fn Seating() -> impl IntoView {
    let store = store::use_store();
    let count = Memo::new(move |_| {
        store.with(|s| {
            s.campaign_page
                .as_ref()
                .map_or(0, |page| page.investigators.len())
        })
    });
    view! {
        <ol class="seating">
            {move || {
                (0..count.get())
                    .map(|position| view! { <SeatingPosition position=position/> })
                    .collect_view()
            }}
        </ol>
    }
}

/// One position of the seating, from 0: the investigator sitting there, named
/// with their holder, and the ★ if they lead. The creator also gets the
/// [`SeatingControls`].
#[component]
fn SeatingPosition(position: usize) -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    let seated = Memo::new(move |_| {
        store.with(|s| {
            let page = s.campaign_page.as_ref()?;
            let seated = page.investigators.get(position)?;
            let text = format!(
                "{} ({})",
                names::card_name(cards, &seated.investigator),
                page.membership
                    .member_name(seated.holder)
                    .unwrap_or_default()
            );
            Some((text, page.lead == seated.investigator))
        })
    });
    let leads = move || seated.with(|seated| seated.as_ref().is_some_and(|(_, lead)| *lead));

    view! {
        <li class="seating-position" class:lead=leads>
            <span class="position-number">{position + 1}</span>
            <span class="position-pick">
                {move || seated.get().map(|(text, _)| text).unwrap_or_default()}
            </span>
            {move || leads().then(|| view! { <span class="lead-star">"★"</span> })}
            <SeatingControls position=position/>
        </li>
    }
}

/// What the creator can do with the investigator at a position of the
/// seating.
#[derive(Clone, PartialEq)]
struct Controls {
    investigator: CardCode,
    /// Why ◀ is disabled, while it is: in position 1 there is nobody to swap
    /// with.
    earlier: Option<String>,
    /// Why ▶ is disabled, while it is: in the last position.
    later: Option<String>,
    /// Whether the investigator already leads, so has no ★ to press.
    leads: bool,
}

/// The controls on the investigator at `position`, from 0, for an account
/// [`permission::check`] lets order the seating, the creator: ◀ ▶ to move
/// them along the seating, disabled at the ends with the reason as their
/// title, and a ★ to make them the lead unless they already lead. Nothing for
/// any other member.
#[component]
fn SeatingControls(position: usize) -> impl IntoView {
    let store = store::use_store();
    let controls = Memo::new(move |_| {
        store.with(|s| {
            let page = s.campaign_page.as_ref()?;
            let investigator = &page.investigators.get(position)?.investigator;
            let shown = |direction| match offer(
                s,
                CampaignPageCommand::MoveInSeating(investigator, direction),
            ) {
                Offer::Enabled => Some(None),
                Offer::Disabled(reason) => Some(Some(reason)),
                Offer::LeftOut => None,
            };
            Some(Controls {
                investigator: investigator.clone(),
                earlier: shown(Direction::Earlier)?,
                later: shown(Direction::Later)?,
                leads: page.lead == *investigator,
            })
        })
    });

    move || {
        controls.get().map(|controls| {
            let moved = |direction: Direction| {
                let investigator = controls.investigator.clone();
                move |_| {
                    sender::send(ClientMessage::MoveInSeating {
                        investigator: investigator.clone(),
                        direction,
                    });
                }
            };
            let starred = controls.investigator.clone();
            view! {
                <span class="seating-controls">
                    <button
                        class="move-earlier"
                        title=controls.earlier.clone().unwrap_or_else(|| "Move earlier in the seating".into())
                        disabled=controls.earlier.is_some()
                        on:click=moved(Direction::Earlier)
                    >
                        "◀"
                    </button>
                    <button
                        class="move-later"
                        title=controls.later.clone().unwrap_or_else(|| "Move later in the seating".into())
                        disabled=controls.later.is_some()
                        on:click=moved(Direction::Later)
                    >
                        "▶"
                    </button>
                    {(!controls.leads)
                        .then(|| {
                            view! {
                                <button
                                    class="set-lead"
                                    title="Make the lead investigator"
                                    on:click=move |_| {
                                        sender::send(ClientMessage::SetLead {
                                            investigator: starred.clone(),
                                        });
                                    }
                                >
                                    "★"
                                </button>
                            }
                        })}
                </span>
            }
        })
    }
}
