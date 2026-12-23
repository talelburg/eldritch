//! The chronicle: what an ended campaign's page shows under its header.
//!
//! At the top, how the campaign ended, the dates it began and ended, and the
//! story the guide prints for its last ending. Below, the campaign's
//! [history](crate::history), each scenario dated, and beside it each
//! investigator a Start has seated, as they ended up. Nothing here sends
//! anything: all a member can do is unfold the guide's texts.

use card_dsl::card_data::CardCode;
use leptos::prelude::*;
use protocol::campaign_page::{CampaignInvestigator, CampaignPageView};
use protocol::{CampaignReading, HowItEnded};

use crate::card_image::{CardImage, Frame};
use crate::history::{History, Story, Telling};
use crate::store::{self, ClientState};
use crate::{campaign_page, dates, guide_text, names, registry};

/// The chronicle of the ended campaign whose page is in the store.
#[component]
pub(crate) fn Chronicle() -> impl IntoView {
    view! {
        <HowItWent/>
        <div class="chronicle">
            <div class="chronicle-history">
                <History told=told telling=Telling::AsTheChronicle/>
            </div>
            <Investigators/>
        </div>
    }
}

/// What the chronicle tells: the campaign whose page `s` holds.
fn told(s: &ClientState) -> Option<Story<'_>> {
    let so_far = &s.campaign_page.as_ref()?.so_far;
    Some(Story {
        campaign: &so_far.campaign,
        so_far: Some(so_far),
    })
}

/// The top: how the campaign ended, its dates, and its last scenario's ending
/// with the story the guide prints for it, or that no scenario was finished.
/// An ending this build has no text for is shown alone.
#[component]
fn HowItWent() -> impl IntoView {
    let store = store::use_store();
    let scenarios = registry::use_scenarios();
    let shown = Memo::new(move |_| {
        store.with(|s| {
            let page = s.campaign_page.as_ref()?;
            Some((
                page.created_at,
                page.ended()?.clone(),
                page.so_far.last_finished().cloned(),
            ))
        })
    });
    move || {
        shown.get().map(|(created_at, ended, last)| {
            let dates = format!(
                "{} to {}",
                dates::local_date(created_at),
                dates::local_date(ended.at)
            );
            let last = match last {
                Some(last) => {
                    let text = (scenarios.module_for)(&last.scenario)
                        .and_then(|module| module.resolution_text(last.ending));
                    view! {
                        <h3 class="chronicle-ending">{campaign_page::finished_title(&last)}</h3>
                        {text.map(guide_text::story_view)}
                    }
                    .into_any()
                }
                None => {
                    view! { <p class="chronicle-ending">"No scenario was finished"</p> }.into_any()
                }
            };
            view! {
                <section class="chronicle-top">
                    <div class="box-label">{dates}</div>
                    <h2 class=format!("how-it-ended {}", tone(ended.how))>
                        {names::how_it_ended(ended.how)}
                    </h2>
                    {last}
                </section>
            }
        })
    }
}

/// The class that colours how a campaign ended.
fn tone(how: HowItEnded) -> &'static str {
    match how {
        HowItEnded::ByThePlayers => "by-the-players",
        HowItEnded::SequenceOver { reading, .. } => match reading {
            CampaignReading::Won => "won",
            CampaignReading::Lost => "lost",
            CampaignReading::Survived => "survived",
        },
        HowItEnded::NobodyCanPlay => "lost",
    }
}

/// An investigator as they ended up.
#[derive(Clone, PartialEq)]
struct EndedUp {
    investigator: CardCode,
    /// Their holder's name.
    holder: String,
    how: Fared,
}

/// What became of an investigator.
#[derive(Clone, PartialEq)]
enum Fared {
    /// They are alive, with this trauma and these story cards.
    Alive {
        trauma: String,
        story_cards: Vec<String>,
    },
    /// "Killed in The Gathering".
    Lost(String),
}

impl EndedUp {
    /// `seated`, an investigator of `page`, as they ended up.
    fn of(page: &CampaignPageView, seated: &CampaignInvestigator) -> Self {
        let cards = registry::use_cards();
        let record = page.so_far.record_of(&seated.investigator);
        let how = lost_words(page, seated).map_or_else(
            || Fared::Alive {
                trauma: record
                    .and_then(|r| campaign_page::trauma_words(r.physical_trauma, r.mental_trauma))
                    .unwrap_or_else(|| "No trauma".to_owned()),
                story_cards: record
                    .iter()
                    .flat_map(|record| &record.earned_cards)
                    .map(|card| names::card_name(cards, card))
                    .collect(),
            },
            Fared::Lost,
        );
        Self {
            investigator: seated.investigator.clone(),
            holder: campaign_page::holder_name(page, seated).to_owned(),
            how,
        }
    }
}

/// "Killed in The Gathering" or "Driven insane in The Gathering", for `seated`,
/// an investigator of `page`, or `None` while they are alive.
fn lost_words(page: &CampaignPageView, seated: &CampaignInvestigator) -> Option<String> {
    let fate = campaign_page::fate_words(seated.fate)?;
    // Their fate is told by the scenario they came to it in, and by none after.
    let scenario = page.so_far.finished.iter().find(|happened| {
        let mut told = happened.investigators.iter();
        told.any(|to| to.investigator == seated.investigator && to.fate == seated.fate)
    });
    Some(scenario.map_or_else(
        || fate.to_owned(),
        |happened| format!("{fate} in {}", names::scenario_name(&happened.scenario)),
    ))
}

/// Each investigator a Start has seated, in seating order, with their portrait
/// and holder: a living one's trauma and story cards, or the scenario that
/// killed one or drove them insane.
#[component]
fn Investigators() -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    let shown = Memo::new(move |_| {
        store.with(|s| {
            s.campaign_page
                .iter()
                .flat_map(|page| {
                    let used = page.investigators.iter().filter(|seated| seated.is_used());
                    used.map(|seated| EndedUp::of(page, seated))
                })
                .collect::<Vec<_>>()
        })
    });
    let ended_up = move |one: EndedUp| {
        let how = match one.how {
            Fared::Alive {
                trauma,
                story_cards,
            } => view! {
                <div class="ended-up-trauma">{trauma}</div>
                {story_cards
                    .into_iter()
                    .map(|card| view! { <div class="ended-up-card">{card}</div> })
                    .collect_view()}
            }
            .into_any(),
            Fared::Lost(words) => view! { <div class="position-fate">{words}</div> }.into_any(),
        };
        view! {
            <li class="ended-up">
                <span class="position-portrait">
                    {CardImage::front(&one.investigator).view(Frame::Marker, ())}
                </span>
                <div>
                    <b class="ended-up-name">{names::card_name(cards, &one.investigator)}</b>
                    <div class="ended-up-holder">{one.holder}</div>
                    {how}
                </div>
            </li>
        }
    };
    view! {
        <ul class="chronicle-investigators">
            {move || shown.get().into_iter().map(ended_up).collect_view()}
        </ul>
    }
}
