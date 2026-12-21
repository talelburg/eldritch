//! The campaign page: what a member sees of a campaign between Begin
//! campaign and Start.
//!
//! The lobby's header, with only Delete in the ⋯ menu, for the creator; below
//! it the banner, on the opening that made this account a member; then the
//! top section, design D of the prototype (#1643): What happened in the last
//! scenario, from its first finish on, beside the next scenario with Start, or
//! the line naming whom the page waits on, and the checklist of what Start
//! waits for; then the investigators in seating order, each with their
//! portrait, holder, ready mark, the lead's ★, trauma and fate, for their
//! holder the button that marks them ready, and for the creator the controls
//! that order the seating and choose the lead.
//!
//! Each part is a component of its own, reading what it shows from the store's
//! [`CampaignPageView`](protocol::campaign_page::CampaignPageView).

use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRegistry;
use game_core::scenario::ScenarioEnding;
use game_core::state::{AdjustmentSource, ExperienceLine, InvestigatorFate};
use leptos::prelude::*;
use protocol::lobby::Direction;
use protocol::permission::{self, CampaignPageCommand, Command, Refused};
use protocol::scenario_result::WhatHappened;
use protocol::ClientMessage;

use crate::card_image::{CardImage, Frame};
use crate::lobby::{CampaignHeader, Checklist, JoinedBanner, Offer, ReadyMark};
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
                        <div class="page-top">
                            <LastScenario/>
                            <div class="next-box">
                                <NextScenario/>
                            </div>
                        </div>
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
            Refused::CampaignPage(refusal) => store::page_not_now_reason(Some(page), refusal),
            _ => None,
        },
    )
}

/// What happened in the scenario the campaign finished last: its name and
/// ending, then a line for each note it recorded, and for each investigator
/// the trauma they took, the experience they earned with what it was counted
/// from, and whether they were killed or driven insane. Nothing before the
/// first Start.
#[component]
fn LastScenario() -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    let shown = Memo::new(move |_| {
        store.with(|s| {
            let happened = s.campaign_page.as_ref()?.what_happened.as_ref()?;
            let title = format!(
                "{}: {}",
                names::scenario_name(&happened.scenario),
                ending_words(happened.ending)
            );
            Some((title, what_happened_lines(cards, happened)))
        })
    });

    move || {
        shown.get().map(|(title, lines)| {
            view! {
                <div class="what-happened">
                    <div class="box-label">"Last scenario"</div>
                    <h3 class="last-scenario">{title}</h3>
                    <ul>{lines.into_iter().map(|line| view! { <li>{line}</li> }).collect_view()}</ul>
                </div>
            }
        })
    }
}

/// How a scenario ended, as the campaign guide titles it.
fn ending_words(ending: ScenarioEnding) -> String {
    match ending {
        ScenarioEnding::Resolution(resolution) => resolution.to_string(),
        ScenarioEnding::NoResolution => "No resolution reached".to_string(),
    }
}

/// The lines of `happened`, in order: its notes, then each investigator's
/// trauma, experience and fate, leaving out what didn't happen.
fn what_happened_lines(cards: &CardRegistry, happened: &WhatHappened) -> Vec<String> {
    let notes = happened
        .notes
        .iter()
        .map(|note| format!("Campaign log: {}.", note.as_str()));
    let investigators = happened.investigators.iter().flat_map(|to| {
        let name = names::card_name(cards, &to.investigator);
        let trauma = trauma_words(to.physical_trauma, to.mental_trauma)
            .map(|trauma| format!("{name}: {trauma}."));
        let experience = to.experience.as_ref().map(|earned| {
            let lines: Vec<String> = earned
                .lines
                .iter()
                .map(|line| experience_line_words(cards, line))
                .collect();
            if lines.is_empty() {
                format!("{name} earns {} experience.", earned.total)
            } else {
                format!(
                    "{name} earns {} experience: {}.",
                    earned.total,
                    lines.join(", ")
                )
            }
        });
        let fate = fate_words(to.fate).map(|fate| format!("{name} was {}.", fate.to_lowercase()));
        [trauma, experience, fate].into_iter().flatten()
    });
    notes.chain(investigators).collect()
}

/// One thing experience was counted from: a victory card and its value, the
/// resolution's bonus or penalty, or a card's adjustment.
fn experience_line_words(cards: &CardRegistry, line: &ExperienceLine) -> String {
    match line {
        ExperienceLine::VictoryCard { code, victory } => {
            format!("{} {victory}", names::card_name(cards, code))
        }
        ExperienceLine::Adjustment {
            source: AdjustmentSource::Resolution,
            amount,
        } if *amount < 0 => format!("penalty {}", amount.unsigned_abs()),
        ExperienceLine::Adjustment {
            source: AdjustmentSource::Resolution,
            amount,
        } => format!("bonus {amount}"),
        ExperienceLine::Adjustment {
            source: AdjustmentSource::Card(code),
            amount,
        } => format!("{} {amount}", names::card_name(cards, code)),
    }
}

/// "1 physical and 2 mental trauma", or `None` for none.
fn trauma_words(physical: u8, mental: u8) -> Option<String> {
    match (physical, mental) {
        (0, 0) => None,
        (physical, 0) => Some(format!("{physical} physical trauma")),
        (0, mental) => Some(format!("{mental} mental trauma")),
        (physical, mental) => Some(format!("{physical} physical and {mental} mental trauma")),
    }
}

/// "Killed" or "Driven insane", or `None` for an investigator still alive.
fn fate_words(fate: InvestigatorFate) -> Option<&'static str> {
    match fate {
        InvestigatorFate::Alive => None,
        InvestigatorFate::Killed => Some("Killed"),
        InvestigatorFate::Insane => Some("Driven insane"),
    }
}

/// What the page says of the next scenario to this account.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Next {
    /// The creator's Start.
    Start {
        /// Why Start is disabled, while it is.
        unavailable: Option<String>,
    },
    /// Every other member's line, naming the creator.
    Waiting {
        /// The creator's display name.
        creator: String,
    },
}

/// "Next: <scenario>", then Start for the creator, disabled while
/// [`permission::check`] says it isn't possible now, or for every other member
/// the line naming whom the page waits on. Then, for every member, the
/// [`Checklist`] of what Start waits for.
#[component]
fn NextScenario() -> impl IntoView {
    let store = store::use_store();
    let checklist = Signal::derive(move || {
        store.with(|s| {
            s.campaign_page
                .as_ref()
                .map(store::start_checklist)
                .unwrap_or_default()
        })
    });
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
                Offer::Enabled => Next::Start { unavailable: None },
                Offer::Disabled(reason) => Next::Start {
                    unavailable: Some(reason),
                },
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
                Next::Start { unavailable } => {
                    // The checklist says why, where it lists the reason.
                    let reason = unavailable
                        .clone()
                        .filter(|_| checklist.with(Vec::is_empty))
                        .map(|reason| view! { <p class="control-reason">{reason}</p> });
                    view! {
                        <button
                            class="start"
                            disabled=unavailable.is_some()
                            on:click=move |_| sender::send(ClientMessage::Start)
                        >
                            {format!("Start {}", scenario.get_untracked())}
                        </button>
                        {reason}
                    }
                    .into_any()
                }
                Next::Waiting { creator } => view! {
                    <p class="waiting">{format!("Waiting for {creator} to start")}</p>
                }
                .into_any(),
            })
        }}
        <Checklist lines=checklist/>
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

/// What a position of the seating shows of the investigator sitting there.
#[derive(Clone, PartialEq)]
struct Seated {
    investigator: CardCode,
    /// Their name and their holder's.
    text: String,
    leads: bool,
    /// Their trauma, or `None` for none.
    trauma: Option<String>,
    /// Killed or driven insane, or `None` while alive.
    fate: Option<&'static str>,
}

/// One position of the seating, from 0: the investigator sitting there, with
/// their portrait, named with their holder, their [`ReadyMark`], the ★ if they
/// lead, and their trauma and fate where they have any. The creator also gets
/// the [`SeatingControls`].
#[component]
fn SeatingPosition(position: usize) -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    let investigator = Memo::new(move |_| {
        store.with(|s| {
            s.campaign_page
                .as_ref()?
                .investigators
                .get(position)
                .map(|seated| (seated.investigator.clone(), seated.ready))
        })
    });
    let ready = Signal::derive(move || {
        investigator.with(|seated| seated.as_ref().map(|(_, ready)| *ready))
    });
    let toggles = Signal::derive(move || {
        investigator.with(|seated| {
            seated.as_ref().is_some_and(|(investigator, ready)| {
                store.with(|s| {
                    offer(
                        s,
                        CampaignPageCommand::SetReady {
                            investigator,
                            ready: !ready,
                        },
                    ) == Offer::Enabled
                })
            })
        })
    });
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
            let record = page.records.get(&seated.investigator);
            Some(Seated {
                investigator: seated.investigator.clone(),
                text,
                leads: page.lead == seated.investigator,
                trauma: record.and_then(|r| trauma_words(r.physical_trauma, r.mental_trauma)),
                fate: record.and_then(|r| fate_words(r.fate)),
            })
        })
    });
    let leads = move || seated.with(|seated| seated.as_ref().is_some_and(|seated| seated.leads));
    let portrait =
        Memo::new(move |_| investigator.with(|s| s.as_ref().map(|(code, _)| code.clone())));

    view! {
        <li class="seating-position" class:lead=leads>
            <span class="position-portrait">
                {move || {
                    portrait
                        .get()
                        .map(|code| CardImage::front(&code).view(Frame::Marker, ()))
                }}
            </span>
            <span class="position-number">{position + 1}</span>
            <span class="position-pick">
                {move || seated.with(|s| s.as_ref().map(|s| s.text.clone()).unwrap_or_default())}
            </span>
            {move || leads().then(|| view! { <span class="lead-star">"★"</span> })}
            {move || {
                seated
                    .with(|s| s.as_ref().and_then(|s| s.trauma.clone()))
                    .map(|trauma| view! { <span class="position-trauma">{trauma}</span> })
            }}
            {move || {
                seated
                    .with(|s| s.as_ref().and_then(|s| s.fate))
                    .map(|fate| view! { <span class="position-fate">{fate}</span> })
            }}
            {move || {
                investigator
                    .get()
                    .map(|(investigator, _)| {
                        view! { <ReadyMark investigator=investigator ready=ready toggles=toggles/> }
                    })
            }}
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
