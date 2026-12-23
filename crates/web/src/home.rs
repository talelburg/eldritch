//! The "Your campaigns" page (wasm-only): what a page whose address names no
//! campaign shows.
//!
//! It lists the campaigns the signed-in account is a member of, from the
//! listing the transport fetched into the store, in the groups [`Group`]
//! orders, and its heading carries the New campaign button, which creates a
//! campaign and goes to its lobby.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use game_core::card_registry::CardRegistry;
use game_core::scenario::ScenarioId;
use game_core::state::Phase;
use js_sys::Date;
use leptos::prelude::*;
use protocol::permission;
use protocol::waiting::{Need, WaitsOn};
use protocol::{CampaignEntry, CampaignEntryState, EntryInvestigator, HowItEnded};
use wasm_bindgen::JsValue;

use crate::more_menu::MoreMenu;
use crate::store::{self, ConnStatus, Screen};
use crate::{campaign_page, delete_campaign, names, registry, transport, url};

/// The "Your campaigns" page. Renders only at [`Screen::Home`], and is
/// `inert` while the sign-in card covers it.
#[component]
pub fn HomeView() -> impl IntoView {
    let store = store::use_store();
    let shown = Memo::new(move |_| store.with(|s| s.screen == Screen::Home));
    let games = Memo::new(move |_| store.with(|s| s.campaigns.clone().unwrap_or_default()));

    move || {
        shown.get().then(|| {
            view! {
                <section
                    class="home"
                    inert=move || store.with(|s| matches!(s.status, ConnStatus::SignedOut(_)))
                >
                    <header class="games-heading">
                        <h1>"Your campaigns"</h1>
                        <button class="home-new-game" on:click=move |_| transport::new_campaign(store)>
                            "New campaign"
                        </button>
                    </header>
                    {move || {
                        grouped(&games.get())
                            .into_iter()
                            .map(|(group, entries)| view! { <GameGroup group entries/> })
                            .collect_view()
                    }}
                </section>
            }
        })
    }
}

/// A group of the page, in the order the page shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    /// Campaigns in their lobby, between scenarios or playing a game.
    InProgress,
    /// Ended campaigns.
    Finished,
    /// Campaigns this build can't play on.
    Unresumable,
}

impl Group {
    /// The group an entry is listed under.
    fn of(entry: &CampaignEntry) -> Self {
        match &entry.state {
            CampaignEntryState::Lobby(_)
            | CampaignEntryState::BetweenScenarios { .. }
            | CampaignEntryState::Playing { .. } => Group::InProgress,
            CampaignEntryState::Ended { .. } => Group::Finished,
            CampaignEntryState::Unresumable { .. } => Group::Unresumable,
        }
    }

    /// The group's heading.
    fn title(self) -> &'static str {
        match self {
            Group::InProgress => "In progress",
            Group::Finished => "Finished",
            Group::Unresumable => "Can't resume",
        }
    }
}

/// Whether `entry`'s campaign needs the account it is listed to (GLOSSARY
/// **Needs you**).
fn needs_you(entry: &CampaignEntry) -> bool {
    entry.state.waits_on().is_some_and(WaitsOn::needs_you)
}

/// `entries` in their groups, in group order. In each, those that need the
/// account come first, then the newest. A group with no entry is absent.
fn grouped(entries: &[CampaignEntry]) -> Vec<(Group, Vec<CampaignEntry>)> {
    let mut groups: BTreeMap<Group, Vec<CampaignEntry>> = BTreeMap::new();
    for entry in entries {
        groups
            .entry(Group::of(entry))
            .or_default()
            .push(entry.clone());
    }
    groups
        .into_iter()
        .map(|(group, mut entries)| {
            entries.sort_by_key(|entry| Reverse((needs_you(entry), entry.last_activity)));
            (group, entries)
        })
        .collect()
}

/// One group: its heading, then its rows.
#[component]
fn GameGroup(group: Group, entries: Vec<CampaignEntry>) -> impl IntoView {
    view! {
        <section class="games-group">
            <h2 class="games-group-title">{group.title()}</h2>
            <ul class="game-rows">
                {entries.into_iter().map(|entry| view! { <li><GameRow entry/></li> }).collect_view()}
            </ul>
        </section>
    }
}

/// One campaign's row, which opens the campaign's link, and beside it, for
/// the campaign's creator, the ⋯ menu with Delete campaign. The menu sits outside the link, so
/// opening it doesn't follow the link.
#[component]
fn GameRow(entry: CampaignEntry) -> impl IntoView {
    let store = store::use_store();
    let campaign_id = entry.campaign_id.clone();
    let creator = entry.creator;
    let entries = Signal::derive(move || {
        store.with(|s| {
            let signed_in = s.account.as_ref().map(|account| account.account_id);
            if signed_in.is_some_and(|account| permission::delete(creator, account).is_ok()) {
                vec![delete_campaign::delete_entry(store, campaign_id.clone())]
            } else {
                Vec::new()
            }
        })
    });
    let cards = registry::use_cards();
    let investigators = entry
        .investigators
        .iter()
        .map(|seated| investigator(cards, &entry, seated))
        .collect_view();
    view! {
        <div class="game-row-item" data-game=entry.campaign_id.as_str().to_owned()>
        <a
            class="game-row"
            class:needs-you=needs_you(&entry)
            href=url::campaign_path(&entry.campaign_id)
        >
            <div class="row-campaign">
                <span class="row-title">{title(&entry)}</span>
                {place(&entry).map(|place| view! { <span class="row-place">{place}</span> })}
            </div>
            <ul class="row-investigators">{investigators}</ul>
            <div class="row-right">
                {right_side(cards, &entry)}
                <span class="row-activity">{local_time(entry.last_activity)}</span>
            </div>
        </a>
        <MoreMenu entries=entries/>
        </div>
    }
}

/// `seated`, an investigator of `entry`: their name, struck through with their
/// fate beside it once they are killed or insane, muted while they sit out,
/// the ★ if they lead, and their holder's name.
fn investigator(
    cards: &'static CardRegistry,
    entry: &CampaignEntry,
    seated: &EntryInvestigator,
) -> impl IntoView {
    let name = names::card_name(cards, &seated.investigator);
    let fate = seated.fate.and_then(campaign_page::fate_words);
    let sitting_out = seated.sitting_out && fate.is_none();
    let name = if fate.is_some() {
        view! { <s>{name}</s> }.into_any()
    } else {
        name.into_any()
    };
    // The listing names members only, and a holder who left still holds
    // their used investigators.
    let holder = entry
        .name(seated.holder)
        .unwrap_or("holder has left")
        .to_owned();
    view! {
        <li class="row-investigator" class:sitting-out=sitting_out>
            {name}
            {fate.map(|fate| view! { <span class="row-fate">{fate}</span> })}
            {sitting_out.then(|| view! { <span class="row-sitting-out">"Sitting out"</span> })}
            {seated.lead.then(|| view! { <span class="lead-star">"★"</span> })}
            <span class="row-holder">{holder}</span>
        </li>
    }
}

/// "Night of the Zealot · Standard", or the campaign alone when its difficulty
/// can't be read.
fn title(entry: &CampaignEntry) -> String {
    let campaign = names::campaign_name(&entry.campaign);
    match entry.difficulty {
        Some(difficulty) => format!("{campaign} · {}", names::difficulty_name(difficulty)),
        None => campaign.to_owned(),
    }
}

/// Where the campaign stands, under its title: `None` for an unresumable one
/// that names no scenario.
fn place(entry: &CampaignEntry) -> Option<String> {
    match &entry.state {
        CampaignEntryState::Lobby(_) => Some("In the lobby".to_owned()),
        CampaignEntryState::BetweenScenarios { next, .. } => Some(format!(
            "Between scenarios · {} is next",
            names::scenario_name(next)
        )),
        CampaignEntryState::Playing { scenario, summary } => Some(format!(
            "{} · Round {} · {}",
            names::scenario_name(scenario),
            summary.round,
            phase_name(summary.phase)
        )),
        CampaignEntryState::Ended { after, .. } => Some(after.as_ref().map_or_else(
            || "No scenario finished".to_owned(),
            |after| format!("Stopped after {}", names::scenario_name(after)),
        )),
        CampaignEntryState::Unresumable { scenario, .. } => scenario
            .as_ref()
            .map(|scenario| names::scenario_name(scenario).to_owned()),
    }
}

/// What a pill says of `need`: one thing the account can do.
fn need_words(cards: &'static CardRegistry, need: &Need) -> String {
    let name = |code| names::card_name(cards, code);
    match need {
        Need::Prompt(investigator) => format!("{} needs you", name(investigator)),
        Need::NotReady(investigator) => format!("{} isn't ready", name(investigator)),
        Need::Offer { card, investigator } => {
            format!("{} is offered to {}", name(card), name(investigator))
        }
        Need::ChooseWhoEarns(card) => format!("Choose who earns {}", name(card)),
        Need::Begin => "Ready to begin".to_owned(),
        Need::Start => "Ready to start".to_owned(),
    }
}

/// What the row says on the right: what the campaign waits on, how it ended, or
/// that it can't be resumed.
fn right_side(cards: &'static CardRegistry, entry: &CampaignEntry) -> AnyView {
    match &entry.state {
        CampaignEntryState::Lobby(waits_on) => waiting(cards, entry, waits_on, None),
        CampaignEntryState::BetweenScenarios { next, waits_on } => {
            waiting(cards, entry, waits_on, Some(next))
        }
        CampaignEntryState::Playing { summary, .. } => {
            waiting(cards, entry, &summary.waits_on, None)
        }
        CampaignEntryState::Ended { how, .. } => status(match how {
            HowItEnded::ByThePlayers => "Ended by the players",
            HowItEnded::Lost => "Lost",
        }),
        CampaignEntryState::Unresumable { .. } => status("Can't be resumed"),
    }
}

/// The one line of a row that doesn't need the account.
fn status(words: impl Into<String>) -> AnyView {
    view! { <span class="row-status">{words.into()}</span> }.into_any()
}

/// What `entry`'s campaign, whose next scenario is `next`, waits on: a pill for
/// each thing the account can do, or else whom or what it waits for. Nothing
/// for a game that waits on nobody.
fn waiting(
    cards: &'static CardRegistry,
    entry: &CampaignEntry,
    waits_on: &WaitsOn,
    next: Option<&ScenarioId>,
) -> AnyView {
    let name = |account| entry.name(account).unwrap_or("a holder who has left");
    match waits_on {
        WaitsOn::You(needs) => needs
            .iter()
            .map(|need| view! { <span class="row-pill">{need_words(cards, need)}</span> })
            .collect_view()
            .into_any(),
        WaitsOn::Others(accounts) if accounts.is_empty() => ().into_any(),
        WaitsOn::Others(accounts) => {
            let accounts: Vec<&str> = accounts.iter().map(|account| name(*account)).collect();
            status(format!("Waiting for {}", joined_with_and(&accounts)))
        }
        WaitsOn::CreatorToBegin => status(format!("Waiting for {} to begin", name(entry.creator))),
        WaitsOn::CreatorToStart => status(format!("Waiting for {} to start", name(entry.creator))),
        WaitsOn::Investigator => status("Waiting for an investigator to join"),
        WaitsOn::NextScenario => status(format!(
            "{} isn't built yet",
            next.map_or("The next scenario", names::scenario_name)
        )),
    }
}

/// `names` joined with commas, the last two with "and": "Sam", "Sam and
/// Tal", "Alex, Sam and Tal".
fn joined_with_and(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// The phase's name.
fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Mythos => "Mythos",
        Phase::Investigation => "Investigation",
        Phase::Enemy => "Enemy",
        Phase::Upkeep => "Upkeep",
    }
}

/// `millis` since the Unix epoch, as a date and time in the browser's locale
/// and time zone.
fn local_time(millis: i64) -> String {
    #[expect(
        clippy::cast_precision_loss,
        reason = "millis since the epoch stay well inside f64's exact integers"
    )]
    let date = Date::new(&JsValue::from_f64(millis as f64));
    date.to_locale_string("default", &JsValue::UNDEFINED).into()
}
