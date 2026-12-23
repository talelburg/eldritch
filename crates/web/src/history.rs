//! A campaign told in order: its introduction, then each finished scenario with
//! What happened and the resolution's text, with the basic weaknesses drawn
//! between them.
//!
//! The campaign log drawer's History tab shows it, and so does an ended
//! campaign's [chronicle](crate::chronicle), so the two can't tell different
//! stories.

use card_dsl::card_data::CardCode;
use game_core::scenario::{GuideLine, Passage};
use leptos::prelude::*;
use protocol::campaign_so_far::{CampaignSoFar, InvestigatorSoFar};
use protocol::card_names;
use protocol::scenario_result::WhatHappened;

use crate::store::{self, ClientState, Store};
use crate::{campaign_page, dates, guide_text, registry};

/// The campaign a [`History`] tells.
#[derive(Clone, Copy)]
pub struct Story<'a> {
    /// The campaign's `scenarios` id.
    pub campaign: &'a str,
    /// The campaign so far, or `None` when the server can't read it.
    pub so_far: Option<&'a CampaignSoFar>,
}

impl Story<'_> {
    /// The campaign's introduction, if it has one.
    fn introduction(&self) -> Option<Passage> {
        scenarios::campaign_for(self.campaign)?.introduction
    }

    /// Its entries as `telling` tells them, oldest first.
    fn entries(&self, telling: Telling) -> Vec<Entry> {
        let introduction = self.introduction().map(|_| Entry::Introduction);
        let mut entries: Vec<Entry> = introduction.into_iter().collect();
        let Some(so_far) = self.so_far else {
            entries.push(Entry::Unreadable);
            return entries;
        };
        // Where `one`'s weaknesses go: before the scenario that first seated
        // them, or after the last finished one while that one isn't finished.
        let place = |one: &InvestigatorSoFar| {
            so_far
                .finished
                .iter()
                .position(|happened| one.first_seated_for.as_ref() == Some(&happened.scenario))
                .unwrap_or(so_far.finished.len())
        };
        let is_told = |one: &InvestigatorSoFar| {
            !one.record.basic_weaknesses.is_empty()
                && (telling == Telling::InTheDrawer || one.first_seated_for.is_some())
        };
        for index in 0..=so_far.finished.len() {
            entries.extend(
                so_far
                    .investigators
                    .iter()
                    .filter(|one| place(one) == index && is_told(one))
                    .map(|one| {
                        let drawn = one.record.basic_weaknesses.clone();
                        Entry::Weaknesses(one.investigator.clone(), drawn)
                    }),
            );
            if index < so_far.finished.len() {
                entries.push(Entry::Scenario(index));
            }
        }
        entries
    }
}

/// Where a [`History`] is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Telling {
    /// In the campaign log drawer.
    InTheDrawer,
    /// In an ended campaign's chronicle, which dates each scenario and leaves
    /// out the investigators no Start seated, who never joined.
    AsTheChronicle,
}

/// One entry of the history, by what tells it from the others. An entry
/// keeps its place on the page, and its text stays unfolded, for as long as its
/// key does.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Entry {
    /// The campaign's introduction.
    Introduction,
    /// The basic weaknesses drawn for an investigator.
    Weaknesses(CardCode, Vec<CardCode>),
    /// The finished scenario at this place in the campaign's, from 0.
    Scenario(usize),
    /// The server can't read the campaign's earlier scenarios.
    Unreadable,
}

/// The history of the campaign on screen.
#[component]
pub fn History(
    /// Reads the campaign from the client's state: `None` with none on screen.
    told: fn(&ClientState) -> Option<Story<'_>>,
    telling: Telling,
) -> impl IntoView {
    let store = store::use_store();
    let entries = Memo::new(move |_| {
        store.with(|s| {
            told(s)
                .map(|story| story.entries(telling))
                .unwrap_or_default()
        })
    });
    view! {
        <For
            each=move || entries.get()
            key=Entry::clone
            children=move |entry| entry_view(store, told, telling, entry)
        />
    }
}

/// One entry of the history. What it tells never changes under its key, so
/// the store is read once.
fn entry_view(
    store: Store,
    told: fn(&ClientState) -> Option<Story<'_>>,
    telling: Telling,
    entry: Entry,
) -> AnyView {
    match entry {
        Entry::Introduction => store
            .with_untracked(|s| told(s)?.introduction())
            .map(introduction_view)
            .into_any(),
        Entry::Weaknesses(investigator, drawn) => {
            drawn_weaknesses(&investigator, &drawn).into_any()
        }
        Entry::Scenario(index) => store
            .with_untracked(|s| told(s)?.so_far?.finished.get(index).cloned())
            .map(|happened| finished_view(&happened, telling))
            .into_any(),
        Entry::Unreadable => view! {
            <p class="history-unreadable">
                "The earlier scenarios can't be read by this version."
            </p>
        }
        .into_any(),
    }
}

/// The introduction `passage` under its own first heading, the rest folded.
fn introduction_view(passage: Passage) -> impl IntoView {
    let (title, text) = match passage {
        [GuideLine::Heading(title), text @ ..] => (Some(*title), text),
        text => (None, text),
    };
    view! {
        <section class="history-entry history-introduction">
            {title.map(|title| view! { <h3>{title}</h3> })}
            <details class="guide-text">
                <summary>"Read the campaign introduction"</summary>
                {guide_text::lines_view(text)}
            </details>
        </section>
    }
}

/// The basic weaknesses drawn for an investigator, each a small card.
fn drawn_weaknesses(investigator: &CardCode, drawn: &[CardCode]) -> impl IntoView {
    let cards = registry::use_cards();
    let name = card_names::card_name(cards, investigator);
    let weaknesses: Vec<String> = drawn
        .iter()
        .map(|code| card_names::card_name(cards, code))
        .collect();
    let line = format!("{name} drew {}.", weaknesses.join(" and "));
    view! {
        <section class="history-entry history-weaknesses">
            {drawn.iter().map(campaign_page::weakness_card).collect_view()}
            <span class="drawn-line">{line}</span>
        </section>
    }
}

/// A finished scenario: its name and ending, in the chronicle when it finished,
/// What happened, and the text the guide prints for that ending, folded.
fn finished_view(happened: &WhatHappened, telling: Telling) -> impl IntoView {
    let cards = registry::use_cards();
    let scenarios = registry::use_scenarios();
    let lines = campaign_page::what_happened_lines(cards, happened)
        .into_iter()
        .map(|line| view! { <li>{line}</li> });
    let date =
        (telling == Telling::AsTheChronicle).then(|| dates::local_date(happened.finished_at));
    let text = (scenarios.module_for)(&happened.scenario)
        .and_then(|module| module.resolution_text(happened.ending));
    view! {
        <section class="history-entry history-scenario">
            <h3>{campaign_page::finished_title(happened)}</h3>
            {date.map(|date| view! { <p class="history-date">{date}</p> })}
            <ul>{lines.collect_view()}</ul>
            {text
                .map(|text| {
                    view! {
                        <details class="guide-text">
                            <summary>"Read the resolution"</summary>
                            {guide_text::resolution_view(text)}
                        </details>
                    }
                })}
        </section>
    }
}
