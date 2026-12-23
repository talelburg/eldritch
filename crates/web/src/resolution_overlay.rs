//! The resolution overlay: how a finished scenario is told, over its final
//! board and again from the campaign page.
//!
//! It shows the scenario's name, the heading, the story and the instructions the
//! campaign guide prints for its ending, and What happened. Over the board
//! it opens on the answer that finishes the game, and its player looks at the
//! board, which puts [`ResolutionStrip`] above it in the overlay's place, or
//! continues to the campaign page held behind it. Over the campaign page it
//! only closes.
//!
//! The text comes from the scenario's module, looked up by the scenario and the
//! ending, so it reads the same once the finished game no longer replays. All of
//! it sits outside the board's lockout wrapper and sends nothing, so it works
//! while the connection is down.

use game_core::card_registry::CardRegistry;
use game_core::scenario::{ScenarioEnding, ScenarioId};
use leptos::prelude::*;
use protocol::scenario_result::WhatHappened;

use crate::store::{self, ClientState, Screen, Store};
#[cfg(target_arch = "wasm32")]
use crate::transport;
use crate::{campaign_page, guide_text, names, registry};

/// The finished scenario the overlay tells of.
#[derive(Debug, Clone, PartialEq)]
struct Finished {
    /// The scenario, or `None` for a game that names none.
    scenario: Option<ScenarioId>,
    ending: ScenarioEnding,
    /// The board shows its game, rather than the campaign page its result.
    on_the_board: bool,
}

impl Finished {
    /// The finished game the board of `s` shows, or the last scenario finished
    /// on its campaign page. `None` with neither on screen.
    fn of(s: &ClientState) -> Option<Self> {
        match s.screen {
            Screen::Board => Some(Self {
                ending: s.finished_on_the_board()?,
                scenario: s.game.as_ref()?.scenario_id.clone(),
                on_the_board: true,
            }),
            Screen::CampaignPage => {
                let happened = s.campaign_page.as_ref()?.so_far.last_finished()?;
                Some(Self {
                    ending: happened.ending,
                    scenario: Some(happened.scenario.clone()),
                    on_the_board: false,
                })
            }
            Screen::Home | Screen::Lobby => None,
        }
    }

    /// The scenario's printed name.
    fn name(&self) -> String {
        self.scenario
            .as_ref()
            .map_or("The scenario", names::scenario_name)
            .to_owned()
    }

    /// What happened in it, once `s` holds a campaign page that tells of it: a
    /// page held behind the board may tell of a later scenario, played while
    /// this client was away.
    fn what_happened<'a>(&self, s: &'a ClientState) -> Option<&'a WhatHappened> {
        s.campaign_page
            .as_ref()?
            .so_far
            .last_finished()
            .filter(|happened| {
                Some(&happened.scenario) == self.scenario.as_ref() && happened.ending == self.ending
            })
    }
}

/// The overlay, while the store's
/// [`resolution_open`](ClientState::resolution_open) is set and a finished
/// scenario is on screen.
#[component]
pub fn ResolutionOverlay() -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    let scenarios = registry::use_scenarios();
    let open =
        Memo::new(move |_| store.with(|s| s.resolution_open.then(|| Finished::of(s)).flatten()));

    move || {
        open.get().map(|finished| {
            let text = finished
                .scenario
                .as_ref()
                .and_then(scenarios.module_for)
                .and_then(|module| module.resolution_text(finished.ending));
            let heading = text.map_or_else(
                || names::ending_title(finished.ending),
                |text| text.heading.to_owned(),
            );
            let text = text.map(|text| {
                let paragraphs = text
                    .story
                    .iter()
                    .map(|line| view! { <p>{guide_text::text_view(line)}</p> });
                let instructions = text
                    .instructions
                    .iter()
                    .map(|line| view! { <li>{guide_text::text_view(line)}</li> });
                view! {
                    <div class="resolution-story">{paragraphs.collect_view()}</div>
                    <ul class="resolution-instructions">{instructions.collect_view()}</ul>
                }
            });
            let buttons = if finished.on_the_board {
                view! {
                    <button class="look-at-board" on:click=move |_| set_open(store, false)>
                        "Look at the board"
                    </button>
                    <ContinueButton/>
                }
                .into_any()
            } else {
                view! {
                    <button class="close" on:click=move |_| set_open(store, false)>
                        "Close"
                    </button>
                }
                .into_any()
            };
            view! {
                <div class="resolution-backdrop"></div>
                <section class="resolution-overlay" role="dialog" aria-modal="true">
                    <div class="box-label">{finished.name()}</div>
                    <h2>{heading}</h2>
                    {text}
                    {what_happened_view(store, cards, finished)}
                    <div class="resolution-choices">{buttons}</div>
                </section>
            }
        })
    }
}

/// What happened in `finished`, as the campaign page lists it. It is a part of
/// its own, so that a page arriving fills it in without rebuilding the overlay
/// and losing the reader's place.
fn what_happened_view(
    store: Store,
    cards: &'static CardRegistry,
    finished: Finished,
) -> impl IntoView {
    let lines = Memo::new(move |_| {
        store.with(|s| {
            finished
                .what_happened(s)
                .map(|happened| campaign_page::what_happened_lines(cards, happened))
        })
    });
    move || {
        lines.get().map(|lines| {
            view! {
                <div class="resolution-happened">
                    <div class="box-label">"What happened"</div>
                    <ul>{lines.into_iter().map(|line| view! { <li>{line}</li> }).collect_view()}</ul>
                </div>
            }
        })
    }
}

/// The strip above the board of a finished game while the overlay is put aside:
/// which scenario is over and at which ending, Read the resolution, and
/// Continue.
#[component]
pub fn ResolutionStrip() -> impl IntoView {
    let store = store::use_store();
    let title = Memo::new(move |_| {
        store.with(|s| {
            let finished = Finished::of(s).filter(|f| f.on_the_board && !s.resolution_open)?;
            let ending = names::ending_in_a_sentence(finished.ending);
            Some(format!("{} is over: {ending}.", finished.name()))
        })
    });

    move || {
        title.get().map(|title| {
            view! {
                <div class="resolution-strip" role="status">
                    <span class="strip-title">{title}</span>
                    <ReadTheResolution/>
                    <ContinueButton/>
                </div>
            }
        })
    }
}

/// **Read the resolution**: opens the overlay.
#[component]
pub(crate) fn ReadTheResolution() -> impl IntoView {
    let store = store::use_store();
    view! {
        <button class="read-resolution" on:click=move |_| set_open(store, true)>
            "Read the resolution"
        </button>
    }
}

/// **Continue to the campaign page**: shows the page held behind the board, or
/// reloads the tab, which asks the server for it, when none is.
#[component]
fn ContinueButton() -> impl IntoView {
    let store = store::use_store();
    let leave = move |_| {
        let continued = store.try_update(ClientState::continue_to_page);
        if continued == Some(false) {
            #[cfg(target_arch = "wasm32")]
            transport::reload();
        }
    };
    view! {
        <button class="continue-to-page" on:click=leave>
            "Continue to the campaign page"
        </button>
    }
}

/// Open the overlay, or put it aside.
fn set_open(store: Store, open: bool) {
    store.update(|s| s.resolution_open = open);
}
