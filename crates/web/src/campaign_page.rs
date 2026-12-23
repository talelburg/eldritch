//! The campaign page: what a member sees of a campaign with no game being
//! played, from Begin campaign on.
//!
//! The lobby's header, whose ⋯ menu holds Leave for a member, and for the
//! creator Remove and the handover of the creator's role for each other member,
//! then Delete campaign; once a Start has happened, the creator's ⋯ also holds
//! End campaign, which asks first. Below it the banner, on the opening that
//! made this account a member; then the top section: What happened in the last
//! scenario, from its first finish on, with the button that opens its
//! [resolution](crate::resolution_overlay), or until then the box that opens the
//! [campaign introduction](crate::campaign_introduction), if the campaign has
//! one, beside the next scenario with Start, or the line naming whom the page
//! waits on, and the checklist of what Start waits for; then the last
//! scenario's offers, while it has any, each with the answers this account may
//! give ([`OfferPanel`]); then the investigators in
//! seating order, sitting out, killed and insane included, each with their
//! portrait, holder, trauma and fate, whether they sit out, and for those
//! playing their ready mark and the lead's ★. A living investigator's row says
//! which taboo list their deck is on and lists its warnings, in the lobby's
//! words, and a line above the rows says when the decks of those playing are on
//! different lists. Until their first Start,
//! an investigator's row also shows the basic weakness they were dealt, as a
//! small card that hovers larger. Their holder gets the button that marks them
//! ready and, while they are alive, the one that updates their deck
//! ([`update_dialog`](crate::update_dialog)), their holder and the creator Sit
//! out and Return, or Remove for one not used yet, and Hand over to another
//! member, and the creator the controls that order the seating and choose the
//! lead. Under the seating, every member gets the add box, which imports a deck
//! to add its investigator, with the investigators not yet used beside it.
//!
//! An ended campaign's page has the header over its
//! [chronicle](crate::chronicle), and nothing else.
//!
//! The page of a campaign whose current game the server can't resume has a
//! notice in the next scenario's place, saying where the game stopped and
//! why, with the creator's Abandon. The last scenario, or the campaign
//! introduction's box, and the investigators' rows stay, and nothing else can be
//! done until the game is abandoned.
//!
//! Each part is a component of its own, reading what it shows from the store's
//! [`CampaignPageView`].

use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRegistry;
use game_core::state::{AdjustmentSource, ExperienceLine, InvestigatorFate};
use leptos::prelude::*;
use protocol::campaign_page::{CampaignInvestigator, CampaignPageRefusal, CampaignPageView};
use protocol::lobby::{Direction, MAX_PICKS};
use protocol::permission::{self, CampaignPageCommand, Command, Refused};
use protocol::scenario_result::WhatHappened;
use protocol::{card_names, ClientMessage};

use crate::campaign_introduction::CampaignIntroductionBox;
use crate::card_image::{CardImage, Frame};
use crate::chronicle::Chronicle;
use crate::confirm_dialog::ConfirmDialog;
use crate::lobby::{self, CampaignHeader, Checklist, ImportBox, JoinedBanner, Offer, ReadyMark};
use crate::more_menu::{MenuEntry, MoreMenu};
use crate::offer_panel::OfferPanel;
use crate::popover::{Hover, Popover};
use crate::resolution_overlay::ReadTheResolution;
use crate::store::{self, ClientState, Screen, Store};
use crate::taboo_lists::DifferingLists;
use crate::unresumable_summary::UnresumableDetail;
use crate::update_dialog::{UpdateDeck, UpdateDeckDialog};
use crate::{abandon, delete_campaign, names, registry, sender, taboo_lists};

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
    let ended = Memo::new(move |_| {
        store.with(|s| {
            s.campaign_page
                .as_ref()
                .is_some_and(|page| page.ended().is_some())
        })
    });
    let unresumable = Memo::new(move |_| {
        store.with(|s| {
            s.campaign_page
                .as_ref()
                .is_some_and(|page| page.unresumable.is_some())
        })
    });
    let end_asked = RwSignal::new(false);

    move || {
        shown.get().then(|| {
            let body = if unresumable.get() {
                view! {
                    <PageJoinedBanner/>
                    <div class="page-top">
                        <StorySoFar/>
                        <div class="next-box">
                            <UnresumableNotice/>
                        </div>
                    </div>
                    <Seating/>
                }
                .into_any()
            } else if ended.get() {
                view! { <Chronicle/> }.into_any()
            } else {
                view! {
                    <PageJoinedBanner/>
                    <div class="page-top">
                        <StorySoFar/>
                        <div class="next-box">
                            <NextScenario/>
                        </div>
                    </div>
                    <OfferPanel/>
                    <Seating/>
                    <AddInvestigator/>
                }
                .into_any()
            };
            view! {
                <section class="campaign-page">
                    <div
                        class="screen-lock"
                        inert=move || store.with(|s| s.locks(Screen::CampaignPage))
                    >
                        <PageHeader end_asked=end_asked/>
                        {body}
                    </div>
                </section>
                // Beside the page, whose stacking context is below both logs'
                // drawers: a dialog is above them.
                <EndDialog end_asked=end_asked/>
                <UpdateDeckDialog/>
            }
        })
    }
}

/// The page's [`CampaignHeader`], with the members and their ⋯ menu, whose
/// End campaign sets `end_asked`.
#[component]
fn PageHeader(end_asked: RwSignal<bool>) -> impl IntoView {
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
    let entries = Signal::derive(move || store.with(|s| menu_entries(store, s, end_asked)));
    view! { <CampaignHeader members=members entries=entries/> }
}

/// The ⋯ entries for the store's signed-in account, each where
/// [`permission::check`] allows its command, as the lobby's: Leave, then for
/// each other member Remove and the handover of the creator's role, then End
/// campaign, which sets `end_asked`, then Delete campaign. So a member gets
/// Leave alone, and the creator, who stays until they hand the role on, gets
/// the rest. While the game can't be resumed the creator gets Delete campaign
/// alone.
fn menu_entries(store: Store, s: &ClientState, end_asked: RwSignal<bool>) -> Vec<MenuEntry> {
    let (Some(page), Some(you)) = (&s.campaign_page, s.you) else {
        return Vec::new();
    };
    let allowed = |command| offer(s, command) == Offer::Enabled;
    let leave = allowed(CampaignPageCommand::Leave).then(|| {
        MenuEntry::action("Leave", || {
            sender::send(ClientMessage::LeaveCampaign);
        })
    });
    let members = &page.membership.members;
    let removes = members
        .iter()
        .filter(|member| allowed(CampaignPageCommand::RemoveMember(member.account)))
        .map(|member| {
            let account = member.account;
            MenuEntry::action(format!("Remove {}", member.display_name), move || {
                sender::send(ClientMessage::RemoveMember { member: account });
            })
        });
    let handovers = members
        .iter()
        .filter(|member| allowed(CampaignPageCommand::HandOverCreator(member.account)))
        .map(|member| {
            let to = member.account;
            MenuEntry::action(
                format!("Hand the creator's role to {}", member.display_name),
                move || {
                    sender::send(ClientMessage::HandOverCreator { to });
                },
            )
        });
    let end = allowed(CampaignPageCommand::EndCampaign)
        .then(|| MenuEntry::action("End campaign", move || end_asked.set(true)));
    let delete = s
        .campaign_id
        .clone()
        .filter(|_| permission::delete(page.membership.creator, you).is_ok())
        .map(|campaign_id| delete_campaign::delete_entry(store, campaign_id));
    leave
        .into_iter()
        .chain(removes)
        .chain(handovers)
        .chain(end)
        .chain(delete)
        .collect()
}

/// What End campaign's confirmation asks.
const END_ASKS: &str = "End the campaign for everyone? No more scenarios can be played.";

/// The confirmation End campaign opens, while `end_asked`: End campaign sends
/// it, Cancel sends nothing. Either closes it.
#[component]
fn EndDialog(end_asked: RwSignal<bool>) -> impl IntoView {
    let close = move |()| end_asked.set(false);
    move || {
        end_asked.get().then(|| {
            view! {
                <ConfirmDialog
                    confirm="End campaign"
                    confirm_class="confirm-end"
                    close=close
                    on_confirm=|()| sender::send(ClientMessage::EndCampaign)
                >
                    <p class="confirm-question">{END_ASKS}</p>
                </ConfirmDialog>
            }
        })
    }
}

/// The page's [`JoinedBanner`], pointing a new member at the add box, while
/// the page has one.
#[component]
fn PageJoinedBanner() -> impl IntoView {
    let store = store::use_store();
    let text = Signal::derive(move || {
        store.with(|s| {
            let page = s.campaign_page.as_ref().filter(|_| s.joined)?;
            let creator = page.membership.member_name(page.membership.creator)?;
            let joined = format!("You've joined {creator}'s campaign.");
            Some(if page.unresumable.is_some() {
                joined
            } else {
                format!("{joined} To play, add an investigator below.")
            })
        })
    });
    view! { <JoinedBanner text=text/> }
}

/// How a control sending `command` to the store's campaign page shows, for the
/// store's signed-in account, as [`permission::check`] decides. Left out while
/// the game can't be resumed: the notice says why nothing can be done, so no
/// control repeats it.
pub(crate) fn offer(s: &ClientState, command: CampaignPageCommand<'_>) -> Offer {
    let (Some(page), Some(you)) = (&s.campaign_page, s.you) else {
        return Offer::LeftOut;
    };
    if page.unresumable.is_some() {
        return Offer::LeftOut;
    }
    Offer::of(
        permission::check(page.standing(), you, Command::CampaignPage(command)),
        |refused| match refused {
            Refused::CampaignPage(refusal) => store::page_not_now_reason(Some(page), refusal),
            _ => None,
        },
    )
}

/// The last scenario, once one has finished, and until then the campaign
/// introduction, if the campaign has one.
#[component]
fn StorySoFar() -> impl IntoView {
    view! {
        <LastScenario/>
        <CampaignIntroductionBox/>
    }
}

/// What happened in the scenario the campaign finished last: its name and
/// ending, then a line for each note it recorded or crossed out and each list
/// it added cards to, and for each investigator
/// the trauma they took, the experience they earned with what it was counted
/// from, and whether they were killed or driven insane; then Read the
/// resolution. Nothing before the first finish.
#[component]
fn LastScenario() -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    let shown = Memo::new(move |_| {
        store.with(|s| {
            let happened = s.campaign_page.as_ref()?.so_far.last_finished()?;
            Some((
                finished_title(happened),
                what_happened_lines(cards, happened),
            ))
        })
    });

    move || {
        shown.get().map(|(title, lines)| {
            view! {
                <div class="what-happened">
                    <div class="box-label">"Last scenario"</div>
                    <h3 class="last-scenario">{title}</h3>
                    <ul>{lines.into_iter().map(|line| view! { <li>{line}</li> }).collect_view()}</ul>
                    <ReadTheResolution/>
                </div>
            }
        })
    }
}

/// The name and ending of the scenario `happened` tells of: "The Gathering:
/// Resolution 1".
pub(crate) fn finished_title(happened: &WhatHappened) -> String {
    format!(
        "{}: {}",
        names::scenario_name(&happened.scenario),
        names::ending_title(happened.ending)
    )
}

/// The lines of `happened`, in order: the notes it recorded, those it crossed
/// out, the cards it added to each list, then each investigator's trauma,
/// experience and fate, leaving out what didn't happen.
pub(crate) fn what_happened_lines(cards: &CardRegistry, happened: &WhatHappened) -> Vec<String> {
    let notes = happened
        .notes
        .iter()
        .map(|note| format!("Campaign log: {}.", note.as_str()));
    let crossed_out = happened
        .crossed_out
        .iter()
        .map(|note| format!("Crossed out of the campaign log: {}.", note.as_str()));
    let lists = happened.lists.iter().map(|list| {
        let added: Vec<String> = list
            .cards
            .iter()
            .map(|card| card_names::card_name(cards, card))
            .collect();
        format!("{}: {}.", list.name.as_str(), added.join(", "))
    });
    let investigators = happened.investigators.iter().flat_map(|to| {
        let name = card_names::card_name(cards, &to.investigator);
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
    notes
        .chain(crossed_out)
        .chain(lists)
        .chain(investigators)
        .collect()
}

/// One thing experience was counted from: a victory card and its value, the
/// resolution's bonus or penalty, or a card's adjustment.
fn experience_line_words(cards: &CardRegistry, line: &ExperienceLine) -> String {
    match line {
        ExperienceLine::VictoryCard { code, victory } => {
            format!("{} {victory}", card_names::card_name(cards, code))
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
        } => format!("{} {amount}", card_names::card_name(cards, code)),
    }
}

/// The name of whoever holds `seated`, an investigator of `page`. A holder who
/// left still holds their used investigators, but the page no longer names
/// them.
pub(crate) fn holder_name<'a>(
    page: &'a CampaignPageView,
    seated: &CampaignInvestigator,
) -> &'a str {
    page.membership
        .member_name(seated.holder)
        .unwrap_or("holder has left")
}

/// "1 physical and 2 mental trauma", or `None` for none.
pub(crate) fn trauma_words(physical: u8, mental: u8) -> Option<String> {
    match (physical, mental) {
        (0, 0) => None,
        (physical, 0) => Some(format!("{physical} physical trauma")),
        (0, mental) => Some(format!("{mental} mental trauma")),
        (physical, mental) => Some(format!("{physical} physical and {mental} mental trauma")),
    }
}

/// "Killed" or "Driven insane", or `None` for an investigator still alive.
pub(crate) fn fate_words(fate: InvestigatorFate) -> Option<&'static str> {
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
                .and_then(|page| page.next())
                .map(|next| names::scenario_name(&next.scenario).to_string())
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

/// What the page says in the next scenario's place while the server can't
/// resume the game: which scenario, where it stopped and why, and that it is
/// kept; then the creator's Abandon, which asks first, or for every other
/// member the line naming who can.
#[component]
fn UnresumableNotice() -> impl IntoView {
    let store = store::use_store();
    let shown = Memo::new(move |_| {
        store.with(|s| {
            let page = s.campaign_page.as_ref()?;
            let summary = page.unresumable.clone()?;
            let scenario = names::scenario_name(&page.next()?.scenario).to_string();
            let creator = page
                .membership
                .member_name(page.membership.creator)
                .unwrap_or_default()
                .to_string();
            Some((
                scenario,
                summary,
                creator,
                abandon::abandonable(s).is_some(),
            ))
        })
    });
    move || {
        shown.get().map(|(scenario, summary, creator, abandons)| {
            let way_out = if abandons {
                view! {
                    <button class="abandon" on:click=move |_| abandon::ask(store)>
                        {format!("Abandon {scenario}…")}
                    </button>
                }
                .into_any()
            } else {
                view! {
                    <p class="waiting">{format!("{creator} can abandon it and go back.")}</p>
                }
                .into_any()
            };
            view! {
                <p class="next-scenario">{format!("{scenario} can't be resumed")}</p>
                <UnresumableDetail summary/>
                {way_out}
            }
        })
    }
}

/// The investigators in seating order, one numbered position each, under the
/// line saying that the taboo lists of the decks being played differ, while
/// they do.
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
    let cards = registry::use_cards();
    let differing = Memo::new(move |_| {
        store.with(|s| {
            let seated = s.campaign_page.iter().flat_map(|page| &page.investigators);
            let playing = seated.filter(|seated| seated.is_playing());
            taboo_lists::differing(cards, playing.map(|seated| &seated.decklist))
        })
    });
    view! {
        <DifferingLists text=differing/>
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
    /// Alive and sitting out the next scenario.
    sitting_out: bool,
    /// "Deck not updated since" the last finished scenario, or `None` unless
    /// they earned experience there and weren't updated since.
    not_updated: Option<String>,
    /// The basic weaknesses they were dealt, shown until their first Start:
    /// none once used.
    weaknesses: Vec<CardCode>,
    /// The taboo list their deck is on, if any: none unless alive.
    taboo: Option<u32>,
    /// Their deck's warnings, in the lobby's words: none unless alive.
    warnings: Vec<String>,
}

/// One position of the seating, from 0: the investigator sitting there, with
/// their portrait, named with their holder, their trauma and fate where they
/// have any, "Sitting out" if they sit out, and the reminder that their deck
/// wasn't updated since the last finished scenario; for one playing, their
/// [`ReadyMark`] and the ★ if they lead. One alive has their deck's taboo list
/// and warnings under the rest. The holder gets [`UpdateDeck`], the holder and the creator
/// the [`PlayingControls`], and the creator also the [`SeatingControls`].
#[component]
fn SeatingPosition(position: usize) -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    // Only an investigator playing has a ready mark.
    let investigator = Memo::new(move |_| {
        store.with(|s| {
            s.campaign_page
                .as_ref()?
                .investigators
                .get(position)
                .filter(|seated| seated.is_playing())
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
                card_names::card_name(cards, &seated.investigator),
                holder_name(page, seated)
            );
            let record = page.so_far.record_of(&seated.investigator);
            Some(Seated {
                investigator: seated.investigator.clone(),
                text,
                leads: page.lead.as_ref() == Some(&seated.investigator),
                trauma: record.and_then(|r| trauma_words(r.physical_trauma, r.mental_trauma)),
                fate: fate_words(seated.fate),
                sitting_out: seated.sitting_out && seated.fate == InvestigatorFate::Alive,
                not_updated: page.not_updated_since(seated).map(|scenario| {
                    format!("Deck not updated since {}", names::scenario_name(scenario))
                }),
                weaknesses: record
                    .filter(|_| !seated.is_used())
                    .map(|r| r.basic_weaknesses.clone())
                    .unwrap_or_default(),
                taboo: seated
                    .decklist
                    .taboo
                    .filter(|_| seated.fate == InvestigatorFate::Alive),
                warnings: if seated.fate == InvestigatorFate::Alive {
                    lobby::warning_lines(&seated.decklist)
                } else {
                    Vec::new()
                },
            })
        })
    });
    let leads = move || seated.with(|seated| seated.as_ref().is_some_and(|seated| seated.leads));
    let portrait = Memo::new(move |_| seated.with(|s| s.as_ref().map(|s| s.investigator.clone())));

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
                    .with(|s| s.as_ref().is_some_and(|s| s.sitting_out))
                    .then(|| view! { <span class="status">"Sitting out"</span> })
            }}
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
                seated
                    .with(|s| s.as_ref().and_then(|s| s.not_updated.clone()))
                    .map(|reminder| {
                        view! { <span class="position-not-updated">{reminder}</span> }
                    })
            }}
            {move || {
                seated
                    .with(|s| s.as_ref().map(|s| s.weaknesses.clone()).unwrap_or_default())
                    .into_iter()
                    .map(|code| weakness_card(&code))
                    .collect_view()
            }}
            {move || {
                investigator
                    .get()
                    .map(|(investigator, _)| {
                        view! { <ReadyMark investigator=investigator ready=ready toggles=toggles/> }
                    })
            }}
            <UpdateDeck position=position/>
            <PlayingControls position=position/>
            <HandOver position=position/>
            <SeatingControls position=position/>
            {move || {
                taboo_lists::list_line(seated.with(|s| s.as_ref().and_then(|s| s.taboo)))
            }}
            {move || {
                let warnings = seated
                    .with(|s| s.as_ref().map(|s| s.warnings.clone()).unwrap_or_default());
                lobby::lines("deck-warnings", warnings)
            }}
        </li>
    }
}

/// A basic weakness dealt to an investigator: a small card, its full image on
/// hover.
pub(crate) fn weakness_card(code: &CardCode) -> impl IntoView {
    let hover = Hover::new();
    let image = CardImage::front(code);
    let cards = registry::use_cards();
    let name = card_names::card_name(cards, code);
    let label = name.clone();
    view! {
        <span class="position-weakness" {..hover.handlers()} title=label>
            {image.view(Frame::Slot, view! { <span class="weakness-name">{name}</span> })}
            <Popover hover=hover>{image.view(Frame::Hover, ())}</Popover>
        </span>
    }
}

/// The holder's and the creator's control on whether the investigator at a
/// position of the seating plays.
#[derive(Clone, PartialEq)]
enum Playing {
    /// Sit a used investigator who plays out, disabled with its reason while
    /// it is.
    SitOut {
        investigator: CardCode,
        unavailable: Option<String>,
    },
    /// Bring an investigator sitting out back, disabled with its reason while
    /// it is, such as with four playing.
    Return {
        investigator: CardCode,
        unavailable: Option<String>,
    },
    /// Remove an investigator not used yet from the campaign.
    Remove { investigator: CardCode },
}

/// The control on the investigator at `position`, from 0, for an account
/// [`permission::check`] lets sit them out and bring them back, their holder
/// and the creator: Sit out on a used investigator playing, Return on one
/// sitting out, and Remove on one not used yet. Nothing on one killed or
/// insane, who can't return.
#[component]
fn PlayingControls(position: usize) -> impl IntoView {
    let store = store::use_store();
    let control = Memo::new(move |_| {
        store.with(|s| {
            let seated = s.campaign_page.as_ref()?.investigators.get(position)?;
            let investigator = seated.investigator.clone();
            let unavailable = |command| match offer(s, command) {
                Offer::Enabled => Some(None),
                Offer::Disabled(reason) => Some(Some(reason)),
                Offer::LeftOut => None,
            };
            if !seated.is_used() {
                (offer(s, CampaignPageCommand::RemoveInvestigator(&investigator)) == Offer::Enabled)
                    .then_some(Playing::Remove { investigator })
            } else if seated.is_playing() {
                Some(Playing::SitOut {
                    unavailable: unavailable(CampaignPageCommand::SitOut(&investigator))?,
                    investigator,
                })
            } else if seated.sitting_out && seated.fate == InvestigatorFate::Alive {
                Some(Playing::Return {
                    unavailable: unavailable(CampaignPageCommand::ReturnToPlay(&investigator))?,
                    investigator,
                })
            } else {
                None
            }
        })
    });

    move || {
        control.get().map(|control| match control {
            Playing::SitOut {
                investigator,
                unavailable,
            } => view! {
                <button
                    class="sit-out"
                    title=unavailable.clone().unwrap_or_else(|| "Sit out the next scenario".into())
                    disabled=unavailable.is_some()
                    on:click=move |_| {
                        sender::send(ClientMessage::SitOut {
                            investigator: investigator.clone(),
                        });
                    }
                >
                    "Sit out"
                </button>
            }
            .into_any(),
            Playing::Return {
                investigator,
                unavailable,
            } => view! {
                <button
                    class="return-to-play"
                    title=unavailable.clone().unwrap_or_else(|| "Play the next scenario".into())
                    disabled=unavailable.is_some()
                    on:click=move |_| {
                        sender::send(ClientMessage::ReturnToPlay {
                            investigator: investigator.clone(),
                        });
                    }
                >
                    "Return"
                </button>
            }
            .into_any(),
            Playing::Remove { investigator } => view! {
                <button
                    class="remove-investigator"
                    title="Remove from the campaign"
                    on:click=move |_| {
                        sender::send(ClientMessage::RemoveInvestigator {
                            investigator: investigator.clone(),
                        });
                    }
                >
                    "Remove"
                </button>
            }
            .into_any(),
        })
    }
}

/// *Hand over*, opening the members the investigator at `position`, from 0,
/// may be handed to: every member but their holder, for an account
/// [`permission::check`] lets hand them over, their holder and the creator.
/// Nothing for any other member.
#[component]
fn HandOver(position: usize) -> impl IntoView {
    let store = store::use_store();
    let entries = Signal::derive(move || {
        store.with(|s| {
            let Some(page) = &s.campaign_page else {
                return Vec::new();
            };
            let Some(seated) = page.investigators.get(position) else {
                return Vec::new();
            };
            let investigator = &seated.investigator;
            page.membership
                .members
                .iter()
                .filter(|member| {
                    offer(
                        s,
                        CampaignPageCommand::HandOver {
                            investigator,
                            to: member.account,
                        },
                    ) == Offer::Enabled
                })
                .map(|member| {
                    let (investigator, to) = (investigator.clone(), member.account);
                    MenuEntry::action(member.display_name.clone(), move || {
                        sender::send(ClientMessage::HandOver {
                            investigator: investigator.clone(),
                            to,
                        });
                    })
                })
                .collect()
        })
    });
    let offered = Memo::new(move |_| entries.with(|entries| !entries.is_empty()));
    move || {
        offered.get().then(|| {
            view! {
                <span class="hand-over">
                    <MoreMenu entries=entries label="Hand over"/>
                </span>
            }
        })
    }
}

/// What the add box shows this account.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Adding {
    /// The box, with the investigators not yet used, by name.
    Open { not_yet_used: Vec<String> },
    /// Why no investigator can be added: four are playing.
    Full(String),
}

/// The box a member pastes a deck into to add its investigator, as
/// `AddInvestigator`, with beside it the investigators the card registry can
/// seat who aren't in the campaign: never used, and not held by anyone. In
/// its place, while [`MAX_PICKS`] investigators play, the line saying so.
/// Nothing for an account the page's gate refuses.
#[component]
fn AddInvestigator() -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    let shown = Memo::new(move |_| {
        store.with(|s| {
            let (Some(page), Some(you)) = (&s.campaign_page, s.you) else {
                return None;
            };
            permission::campaign_page_gate(page.standing(), you).ok()?;
            let playing = page
                .investigators
                .iter()
                .filter(|seated| seated.is_playing())
                .count();
            if playing >= MAX_PICKS {
                return Some(Adding::Full(
                    store::page_not_now_reason(Some(page), &CampaignPageRefusal::Full)
                        .unwrap_or_default(),
                ));
            }
            let not_yet_used = cards
                .investigators()
                .into_iter()
                .filter(|code| {
                    !page
                        .investigators
                        .iter()
                        .any(|seated| seated.investigator == *code)
                })
                .map(|code| card_names::card_name(cards, &code))
                .collect();
            Some(Adding::Open { not_yet_used })
        })
    });
    move || {
        shown.get().map(|shown| {
            view! {
                <div class="add-investigator">
                    {match shown {
                        Adding::Open { not_yet_used } => view! {
                            <ImportBox
                                replaces=None
                                label="Add an investigator"
                                message=|pasted, _| ClientMessage::AddInvestigator { pasted }
                            />
                            {(!not_yet_used.is_empty()).then(|| view! {
                                <p class="not-yet-used">
                                    {format!("Not yet used: {}.", not_yet_used.join(", "))}
                                </p>
                            })}
                        }
                        .into_any(),
                        Adding::Full(reason) => view! {
                            <p class="control-reason">{reason}</p>
                        }
                        .into_any(),
                    }}
                </div>
            }
        })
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
    /// Whether a ★ makes them the lead: they play, and don't lead already.
    can_lead: bool,
}

/// The controls on the investigator at `position`, from 0, for an account
/// [`permission::check`] lets order the seating, the creator: ◀ ▶ to move
/// them along the seating, disabled at the ends with the reason as their
/// title, and a ★ to make one playing the lead unless they already lead.
/// Nothing for any other member.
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
                can_lead: page.lead.as_ref() != Some(investigator)
                    && offer(s, CampaignPageCommand::SetLead(investigator)) == Offer::Enabled,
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
                    {controls.can_lead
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
