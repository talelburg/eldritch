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
use game_core::scenario::ScenarioEnding;
use game_core::state::Phase;
use js_sys::Date;
use leptos::prelude::*;
use protocol::live::LiveSummary;
use protocol::permission;
use protocol::{
    AccountId, CampaignEntry, CampaignEntryState, ReplayCause, UnresumableCause, UnresumableSummary,
};
use wasm_bindgen::JsValue;

use crate::more_menu::MoreMenu;
use crate::store::{self, ConnStatus, Screen};
use crate::{delete_campaign, names, registry, transport, url};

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
    /// Started games waiting on an investigator the account holds.
    NeedsYou,
    /// Games still in their lobby.
    Lobby,
    /// Started games waiting on someone else, or on nobody, and campaigns
    /// between scenarios.
    InProgress,
    /// Finished games: their scenario reached an ending and finished
    /// resolving it. Ended campaigns too, their row saying "Ended".
    Finished,
    /// Started games this build can't replay.
    Unresumable,
}

impl Group {
    /// The group an entry is listed under. A finished game is listed only
    /// under [`Group::Finished`].
    fn of(entry: &CampaignEntry) -> Self {
        match &entry.state {
            CampaignEntryState::Lobby => Group::Lobby,
            CampaignEntryState::Live(summary) if summary.finished.is_some() => Group::Finished,
            // TODO(#1670): an ended campaign's own place in the groups.
            CampaignEntryState::Ended => Group::Finished,
            CampaignEntryState::Live(summary) if summary.needs_you() => Group::NeedsYou,
            CampaignEntryState::Live(_) | CampaignEntryState::CampaignPage => Group::InProgress,
            CampaignEntryState::Unresumable(_) => Group::Unresumable,
        }
    }

    /// The group's heading.
    fn title(self) -> &'static str {
        match self {
            Group::NeedsYou => "Needs you",
            Group::Lobby => "Lobby",
            Group::InProgress => "In progress",
            Group::Finished => "Finished",
            Group::Unresumable => "Can't resume on this build",
        }
    }
}

/// `entries` in their groups, in group order, each group's newest first. A
/// group with no entry is absent.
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
            entries.sort_by_key(|entry| Reverse(entry.last_activity));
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
/// the campaign's creator, the ⋯ menu with Delete. The menu sits outside the link, so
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
    let name = |account: AccountId| entry.name(account).unwrap_or("Unknown").to_owned();
    let investigators = entry
        .investigators
        .iter()
        .map(|seat| {
            let investigator = names::card_name(cards, &seat.investigator);
            let holder = seat.holder.map(name);
            view! {
                <li class="row-investigator">
                    {investigator}
                    {seat.lead.then(|| view! { <span class="lead-star">"★"</span> })}
                    {holder.map(|holder| view! { <span class="row-holder">{holder}</span> })}
                </li>
            }
        })
        .collect_view();
    view! {
        <div class="game-row-item" data-game=entry.campaign_id.as_str().to_owned()>
        <a class="game-row" href=url::campaign_path(&entry.campaign_id)>
            <span class="row-scenario">{names::scenario_name(&entry.scenario_id).to_owned()}</span>
            <span class="row-creator">{format!("Created by {}", name(creator))}</span>
            <ul class="row-investigators">{investigators}</ul>
            {pills(cards, &entry)}
            <span class="row-status">{status_line(&entry)}</span>
            <span class="row-activity">{local_time(entry.last_activity)}</span>
        </a>
        <MoreMenu entries=entries/>
        </div>
    }
}

/// A pill for each waited-on investigator the account holds, naming it:
/// "Daisy Walker needs you". None for a game that doesn't need the account.
fn pills(cards: &'static CardRegistry, entry: &CampaignEntry) -> impl IntoView {
    let CampaignEntryState::Live(summary) = &entry.state else {
        return Vec::new();
    };
    summary
        .yours()
        .map(|waited| {
            let text = format!("{} needs you", names::card_name(cards, &waited.card));
            view! { <span class="row-pill">{text}</span> }
        })
        .collect()
}

/// What a row says of where its game stands.
fn status_line(entry: &CampaignEntry) -> String {
    match &entry.state {
        CampaignEntryState::Lobby => format!(
            "Waiting for {} to begin",
            entry.name(entry.creator).unwrap_or("its creator")
        ),
        CampaignEntryState::CampaignPage => format!(
            "Between scenarios · {} is next",
            names::scenario_name(&entry.scenario_id)
        ),
        CampaignEntryState::Live(LiveSummary {
            finished: Some(ending),
            ..
        }) => ending_reached(*ending),
        CampaignEntryState::Live(summary) => live_status(entry, summary),
        CampaignEntryState::Ended => "Ended".to_owned(),
        CampaignEntryState::Unresumable(summary) => unresumable_status(summary),
    }
}

/// Where an unresumable game stopped and why, in plain words: "Stopped at
/// action {n} of {count}: {why}" for a logged answer that no longer
/// replays, and a sentence of its own for a game that stopped before any.
pub(crate) fn unresumable_status(summary: &UnresumableSummary) -> String {
    match &summary.reason {
        UnresumableCause::Replay { seq, cause } => format!(
            "Stopped at action {} of {}: {}",
            seq + 1,
            summary.logged_answers,
            replay_words(cause)
        ),
        UnresumableCause::Fingerprint => "The start or setup now comes out differently".to_owned(),
        UnresumableCause::Start(message) => format!("The game no longer starts: {message}"),
        UnresumableCause::Version => "Stored by an older version of the server".to_owned(),
    }
}

/// Why a logged answer no longer replays, in plain words.
fn replay_words(cause: &ReplayCause) -> String {
    match cause {
        ReplayCause::OptionNotFound { label, matches: 0 } => {
            format!("no option labelled \"{label}\"")
        }
        ReplayCause::OptionNotFound { label, .. } => {
            format!("more than one option labelled \"{label}\"")
        }
        ReplayCause::PromptChanged => "the game now asks something else here".to_owned(),
        ReplayCause::Rejected => "the engine now refuses that answer".to_owned(),
        ReplayCause::Panicked => "this build crashes on that answer".to_owned(),
        ReplayCause::Draws => "the shuffle now comes out differently".to_owned(),
    }
}

/// The ending a finished game reached, as the campaign guide titles it:
/// "Resolution 1", or "No resolution reached". It names the ending rather
/// than a win or a loss (ADR 0012), as the board's banner does.
fn ending_reached(ending: ScenarioEnding) -> String {
    match ending {
        ScenarioEnding::Resolution(id) => id.to_string(),
        ScenarioEnding::NoResolution => "No resolution reached".to_owned(),
    }
}

/// "Round {n} · {Phase} · waiting for {accounts}", the accounts holding the
/// investigators the live prompt waits on, joined with "and". The last part
/// is left off when nobody is waited on.
fn live_status(entry: &CampaignEntry, summary: &LiveSummary) -> String {
    let place = format!("Round {} · {}", summary.round, phase_name(summary.phase));
    let waiting_for: Vec<&str> = summary
        .waiting_for()
        .into_iter()
        .map(|account| entry.name(account).unwrap_or("Unknown"))
        .collect();
    if waiting_for.is_empty() {
        place
    } else {
        format!("{place} · waiting for {}", joined_with_and(&waiting_for))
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
