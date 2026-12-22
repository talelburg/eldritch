//! The introduction overlay: what the campaign guide prints before a scenario
//! is set up, over the board, and the ways back to it.
//!
//! It opens by itself once the last opening hand is kept, over a map setup
//! hasn't filled yet, and again when asked: from the lead's strip while the
//! game awaits setup, and from the ⋯ menu until the scenario reaches an ending.
//! The store says when it is open
//! ([`introduction_open`](ClientState::introduction_open)), and the scenario's
//! module what it reads. A scenario whose module carries no introduction has no
//! overlay and nothing that offers one.
//!
//! One [`Passage`] is one page. Every account turns and closes its own copy,
//! which sends nothing and works while the connection is down. On the last page,
//! the account holding the lead also has the button that starts setup.

use game_core::action::InputResponse;
use game_core::scenario::{GuideLine, Passage, ScenarioRegistry};
use leptos::prelude::*;

use crate::store::{self, ClientState, Screen, Store};
use crate::{controls, registry};

/// What the lead's button says, here and on the lead's strip.
pub(crate) const SET_UP: &str = "Set up the scenario";

/// What every way back to the overlay says.
pub(crate) const READ: &str = "Read the introduction";

/// A page of the overlay: a passage, and where it stands among the others.
#[derive(Clone, Copy, PartialEq)]
struct Page {
    /// How many pages come before it.
    index: usize,
    is_last: bool,
    passage: Passage,
}

/// The page this client's copy is on, among the passages the campaign log of the
/// game on the board leads to in `scenarios`. `None` before the last mulligan,
/// once an ending is reached, and for a scenario that has none.
fn page(state: &ClientState, scenarios: ScenarioRegistry) -> Option<Page> {
    if !state.introduction_is_readable() {
        return None;
    }
    let game = state.game.as_ref()?;
    let module = (scenarios.module_for)(game.scenario_id.as_ref()?)?;
    let passages = (module.introduction)(game.campaign_record().log());
    let index = state.introduction_page;
    let passage = *passages.get(index)?;
    Some(Page {
        index,
        is_last: index + 1 == passages.len(),
        passage,
    })
}

/// Whether the game on the board has an introduction to read now, among
/// `scenarios`.
pub(crate) fn is_offered(state: &ClientState, scenarios: ScenarioRegistry) -> bool {
    page(state, scenarios).is_some()
}

/// Open this client's copy.
pub(crate) fn open(store: Store) {
    store.update(|s| s.introduction_open = true);
}

/// The overlay, while this client's copy is open and there is an introduction
/// to read.
///
/// Turning the page rebuilds it, so each page starts at its top. The lead's
/// button is a part of its own, so that a frame that moves only that keeps the
/// reader's place.
#[component]
pub fn IntroductionOverlay() -> impl IntoView {
    let store = store::use_store();
    let scenarios = registry::use_scenarios();
    let shown = Memo::new(move |_| {
        store.with(|s| s.introduction_open.then(|| page(s, *scenarios)).flatten())
    });
    let turn_to = move |index| store.update(|s| s.introduction_page = index);

    move || {
        shown.get().map(|page| {
            let Page {
                index,
                is_last,
                passage,
            } = page;
            let back = index.checked_sub(1).map(|before| {
                view! { <button class="back" on:click=move |_| turn_to(before)>"Back"</button> }
            });
            let onward = if is_last {
                view! { <SetUpButton/> }.into_any()
            } else {
                view! {
                    <button class="continue" on:click=move |_| turn_to(index + 1)>
                        "Continue"
                    </button>
                }
                .into_any()
            };
            view! {
                <div class="introduction-backdrop"></div>
                <section class="introduction-overlay" role="dialog" aria-modal="true">
                    {passage_view(passage)}
                    <div class="introduction-choices">
                        {back}
                        <button
                            class="close"
                            on:click=move |_| store.update(|s| s.introduction_open = false)
                        >
                            "Close"
                        </button>
                        {onward}
                    </div>
                </section>
            }
        })
    }
}

/// The lines of `passage`, in order, each run of bullets as one list.
fn passage_view(passage: Passage) -> impl IntoView {
    let is_bullet =
        |line: &GuideLine| matches!(line, GuideLine::Bullet(_) | GuideLine::SubBullet(_));
    passage
        .chunk_by(|a, b| is_bullet(a) && is_bullet(b))
        .map(|run| {
            let lines = run.iter().map(|&line| line_view(line)).collect_view();
            if run.iter().all(is_bullet) {
                view! { <ul>{lines}</ul> }.into_any()
            } else {
                lines.into_any()
            }
        })
        .collect_view()
}

/// One line of the guide.
fn line_view(line: GuideLine) -> AnyView {
    match line {
        GuideLine::Heading(text) => view! { <h2>{text}</h2> }.into_any(),
        GuideLine::Paragraph(text) => view! { <p>{text}</p> }.into_any(),
        GuideLine::Bullet(text) => view! { <li>{text}</li> }.into_any(),
        GuideLine::SubBullet(text) => view! { <li class="sub-bullet">{text}</li> }.into_any(),
    }
}

/// **Set up the scenario**: answers the lead's prompt, for the account holding
/// the lead while the game awaits setup. The overlay sits outside the board's
/// lockout wrapper, so the button disables itself while the board is locked.
#[component]
fn SetUpButton() -> impl IntoView {
    let store = store::use_store();
    let yours = Memo::new(move |_| store.with(ClientState::starts_setup));
    move || {
        yours.get().then(|| {
            view! {
                <button
                    class="set-up"
                    disabled=move || store.with(|s| s.locks(Screen::Board))
                    on:click=move |_| controls::submit(InputResponse::Confirm)
                >
                    {SET_UP}
                </button>
            }
        })
    }
}

/// **Read the introduction**, on the lead's strip: opens the overlay. Nothing
/// when there is no introduction to read.
#[component]
pub(crate) fn ReadTheIntroduction() -> impl IntoView {
    let store = store::use_store();
    let scenarios = registry::use_scenarios();
    let offered = Memo::new(move |_| store.with(|s| is_offered(s, *scenarios)));
    move || {
        offered.get().then(|| {
            view! {
                <button class="read-introduction" on:click=move |_| open(store)>
                    {READ}
                </button>
            }
        })
    }
}
