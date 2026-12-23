//! The campaign log drawer: what the campaign has recorded and how it was
//! played, opened from the header over the board or the campaign page.
//!
//! **Log** is what is recorded now: the campaign log's notes and lists, and the
//! investigators something is written about. **History** is the campaign told in
//! order: its introduction, then each finished scenario, with the basic
//! weaknesses drawn between them ([`history`](crate::history)). On an ended
//! campaign's page, whose [chronicle](crate::chronicle) tells the same, the
//! drawer is the Log alone, without tabs.
//!
//! It sits in the header, outside the board's lockout wrapper, has no backdrop
//! and sends nothing, so it can be read while a decision waits, while the board
//! is played, and while the connection is down. Whether it is open belongs to
//! this client alone.

use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRegistry;
use game_core::state::{CampaignLog, GameState, InvestigatorRecord};
use leptos::prelude::*;
use protocol::campaign_so_far::{CampaignSoFar, HelloCampaign};
use protocol::card_names;

use crate::history::{History, Story, Telling};
use crate::store::{self, ClientState, Screen};
use crate::{campaign_page, registry};

/// The campaign on screen, as the drawer reads it.
struct Told<'a> {
    /// The campaign's `scenarios` id.
    campaign: &'a str,
    /// The campaign so far, or `None` when the server can't read it.
    so_far: Option<&'a CampaignSoFar>,
    /// The game being played, whose own record is ahead of `so_far`. `None`
    /// when a campaign page tells of the campaign.
    game: Option<&'a GameState>,
    /// The campaign log as it stands now.
    log: &'a CampaignLog,
}

impl<'a> Told<'a> {
    /// The campaign the board or the campaign page of `s` shows. A campaign
    /// page held behind a finished game's board already has that game's
    /// scenario, so it is read before the game. `None` on any other screen, and
    /// until the first frame.
    fn of(s: &'a ClientState) -> Option<Self> {
        if !matches!(s.screen, Screen::CampaignPage | Screen::Board) {
            return None;
        }
        if let Some(page) = &s.campaign_page {
            return Some(Self {
                campaign: &page.so_far.campaign,
                so_far: Some(&page.so_far),
                game: None,
                log: &page.log,
            });
        }
        let game = s.game.as_ref()?;
        let campaign = s.game_campaign.as_ref()?;
        Some(Self {
            campaign: campaign.campaign(),
            so_far: HelloCampaign::so_far(campaign),
            game: Some(game),
            log: game.campaign_record().log(),
        })
    }

    /// Each investigator and their entry in the campaign record as it stands
    /// now, in seating order. Those `game` seats are read from its own record.
    /// With no campaign so far, they are the only ones known.
    fn investigators(&self) -> Vec<(CardCode, InvestigatorRecord)> {
        let playing: Vec<&CardCode> = self
            .game
            .iter()
            .flat_map(|game| game.investigators.values())
            .map(|investigator| &investigator.investigator_card.code)
            .collect();
        let current = |code: &CardCode| {
            let game = self.game.filter(|_| playing.contains(&code))?;
            Some(game.campaign_record().investigator_entry(code))
        };
        match self.so_far {
            Some(so_far) => so_far
                .investigators
                .iter()
                .map(|one| {
                    let code = &one.investigator;
                    let record = current(code).unwrap_or_else(|| one.record.clone());
                    (code.clone(), record)
                })
                .collect(),
            None => playing
                .iter()
                .filter_map(|&code| Some((code.clone(), current(code)?)))
                .collect(),
        }
    }
}

/// The two tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Log,
    History,
}

/// The header's **Campaign log** button, while the board or the campaign page
/// is on screen, and the drawer it opens and closes. The drawer stays open when
/// one of those screens replaces the other. It is built afresh each time it
/// opens, so it always opens on Log.
#[component]
pub fn CampaignLogDrawer() -> impl IntoView {
    let store = store::use_store();
    let open = RwSignal::new(false);
    let offered = Memo::new(move |_| store.with(|s| Told::of(s).is_some()));

    move || {
        offered.get().then(|| {
            view! {
                <button
                    class="campaign-log-toggle"
                    aria-expanded=move || open.get().to_string()
                    on:click=move |_| open.update(|open| *open = !*open)
                >
                    "Campaign log"
                </button>
                {move || open.get().then(|| view! { <Drawer open=open/> })}
            }
        })
    }
}

/// The open drawer: its tabs and Close, over the open tab. Over a chronicle it
/// has no tabs and shows the Log, whichever tab was open when the chronicle
/// came up.
#[component]
fn Drawer(open: RwSignal<bool>) -> impl IntoView {
    let store = store::use_store();
    let tab = RwSignal::new(Tab::Log);
    let over_a_chronicle = Memo::new(move |_| {
        store.with(|s| {
            let page = s.campaign_page.as_ref();
            s.screen == Screen::CampaignPage && page.is_some_and(|page| page.ended().is_some())
        })
    });
    let shown = Memo::new(move |_| {
        if over_a_chronicle.get() {
            Tab::Log
        } else {
            tab.get()
        }
    });
    let tab_button = move |which: Tab, name: &'static str| {
        view! {
            <button
                class="drawer-tab"
                role="tab"
                aria-selected=move || (tab.get() == which).to_string()
                on:click=move |_| tab.set(which)
            >
                {name}
            </button>
        }
    };
    view! {
        <aside class="campaign-log-drawer" aria-label="Campaign log">
            <div class="drawer-head">
                {move || {
                    (!over_a_chronicle.get())
                        .then(|| {
                            view! {
                                <div class="drawer-tabs" role="tablist">
                                    {tab_button(Tab::Log, "Log")}
                                    {tab_button(Tab::History, "History")}
                                </div>
                            }
                        })
                }}
                <button class="close" on:click=move |_| open.set(false)>
                    "Close"
                </button>
            </div>
            <div class="drawer-body">
                {move || match shown.get() {
                    Tab::Log => view! { <LogTab/> }.into_any(),
                    Tab::History => {
                        view! { <History told=told_in_history telling=Telling::InTheDrawer/> }
                            .into_any()
                    }
                }}
            </div>
        </aside>
    }
}

/// What the Log tab shows.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Logged {
    /// Each note, and whether it is crossed out.
    notes: Vec<(String, bool)>,
    /// Each list with a card on it: its name and its cards' names.
    lists: Vec<(String, Vec<String>)>,
    /// Each investigator something is written about: their name, and what.
    investigators: Vec<(String, String)>,
}

impl Logged {
    fn of(told: &Told<'_>, cards: &CardRegistry) -> Self {
        let named = |codes: &[CardCode]| -> Vec<String> {
            codes
                .iter()
                .map(|code| card_names::card_name(cards, code))
                .collect()
        };
        let notes = told.log.notes().iter();
        let lists = told.log.lists().iter();
        Self {
            notes: notes
                .map(|logged| (logged.note.as_str().to_owned(), logged.crossed_out))
                .collect(),
            lists: lists
                .filter(|list| !list.cards.is_empty())
                .map(|list| (list.name.as_str().to_owned(), named(&list.cards)))
                .collect(),
            investigators: told
                .investigators()
                .into_iter()
                .filter_map(|(code, record)| {
                    let fate = campaign_page::fate_words(record.fate).map(str::to_lowercase);
                    let trauma =
                        campaign_page::trauma_words(record.physical_trauma, record.mental_trauma);
                    let written: Vec<String> = fate
                        .into_iter()
                        .chain(trauma)
                        .chain(named(&record.earned_cards))
                        .collect();
                    (!written.is_empty())
                        .then(|| (card_names::card_name(cards, &code), written.join(", ")))
                })
                .collect(),
        }
    }

    /// Whether the campaign has recorded nothing to show.
    fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.lists.is_empty() && self.investigators.is_empty()
    }
}

/// The Log tab: the notes, each list with a card on it, and the investigators
/// something is written about, each under a heading of its own.
#[component]
fn LogTab() -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    let logged =
        Memo::new(move |_| store.with(|s| Told::of(s).map(|told| Logged::of(&told, cards))));
    move || logged.get().map(logged_view)
}

/// `logged`, as the Log tab lays it out.
fn logged_view(logged: Logged) -> impl IntoView {
    let empty = logged
        .is_empty()
        .then(|| view! { <p class="nothing-recorded">"Nothing recorded yet."</p> });
    let notes = logged.notes.into_iter().map(|(note, crossed_out)| {
        if crossed_out {
            view! { <li><s>{note}</s></li> }.into_any()
        } else {
            view! { <li>{note}</li> }.into_any()
        }
    });
    let lists = logged.lists.into_iter().map(|(name, cards)| {
        let cards = cards.into_iter().map(|card| view! { <li>{card}</li> });
        section("logged-list", name, cards.collect_view())
    });
    let investigators = logged
        .investigators
        .into_iter()
        .map(|(name, written)| view! { <li><b>{name}</b>": "{written}</li> });
    view! {
        {empty}
        {(notes.len() > 0)
            .then(|| section("logged-notes", "Campaign notes".to_owned(), notes.collect_view()))}
        {lists.collect_view()}
        {(investigators.len() > 0)
            .then(|| {
                section(
                    "logged-investigators",
                    "Investigators".to_owned(),
                    investigators.collect_view(),
                )
            })}
    }
}

/// A heading over a list of `items`.
fn section(class: &'static str, heading: String, items: impl IntoView) -> impl IntoView {
    view! {
        <section class=class>
            <h3>{heading}</h3>
            <ul>{items}</ul>
        </section>
    }
}

/// What the History tab tells of `s`.
fn told_in_history(s: &ClientState) -> Option<Story<'_>> {
    let told = Told::of(s)?;
    Some(Story {
        campaign: told.campaign,
        so_far: told.so_far,
    })
}
