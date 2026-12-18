//! The drawn encounter card, shown while its draw waits to be resolved.
//!
//! The engine pauses on every card drawn from the encounter deck with a
//! one-option "Resolve" pick, anchored to the card
//! ([`OptionTarget::DrawnEncounterCard`], ADR 0011). The account answering it
//! gets a modal: who drew, the card, and the Resolve button. Every other
//! account, viewers included, gets who drew and the card, with no scrim and no
//! button, so its board stays usable.
//!
//! What shows follows from the live prompt alone, with no latch and no timer: a
//! reconnect mid-pause shows the card again, and the answer takes it off every
//! screen. The code is read from the client's own state
//! ([`GameState::resolving_encounter_card`](game_core::state::GameState::resolving_encounter_card)),
//! since the anchor carries none.
//!
//! The modal is the **sole** surface for its prompt, as the card modal is for a
//! choice: while it is up, the prompt strip renders neither its text nor its
//! option.
//!
//! [`live_drawn_card`] is pure and native-tested through
//! [`crate::prompt_layout::layout`]; the view's submit is wasm-only.

use card_dsl::card_data::CardCode;
#[cfg(target_arch = "wasm32")]
use game_core::action::InputResponse;
use game_core::engine::{EngineOutcome, OptionId, OptionTarget, Responder};
use leptos::prelude::*;

use crate::card;
#[cfg(target_arch = "wasm32")]
use crate::controls;
use crate::drag::Drag;
use crate::prompt_layout::{self, OpenTab};
use crate::store::{self, ClientState};

/// The drawn encounter card, as this account sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawnCard {
    /// The name of the investigator who drew it.
    pub drawer: String,
    /// The card.
    pub code: CardCode,
    /// The option the Resolve button submits, for the account that answers.
    /// `None` for every other account, which gets the card alone.
    pub resolve: Option<OptionId>,
}

/// The drawn card the live prompt waits on, or `None` when it waits on none.
/// Pure.
#[must_use]
pub fn live_drawn_card(state: &ClientState) -> Option<DrawnCard> {
    let Some(EngineOutcome::AwaitingInput { request, .. }) = &state.outcome else {
        return None;
    };
    let option = request
        .options
        .iter()
        .find(|option| option.target == Some(OptionTarget::DrawnEncounterCard))?;
    let Responder::Investigator(drawer) = request.responder else {
        return None;
    };
    let code = state.game.as_ref()?.resolving_encounter_card()?.clone();
    Some(DrawnCard {
        drawer: state.investigator_name(drawer),
        code,
        resolve: state.holds(drawer).then_some(option.id),
    })
}

/// True iff the drawn card's modal is up: this account answers the pause. The
/// prompt strips consult it, since the modal is the prompt's sole surface.
/// Pure.
#[must_use]
pub fn modal_is_live(state: &ClientState) -> bool {
    live_drawn_card(state).is_some_and(|drawn| drawn.resolve.is_some())
}

/// The drawn card, centred. Renders nothing unless the live prompt waits on one.
///
/// The account that answers gets a scrim and the Resolve button, the modal's
/// **only** exit: neither a backdrop click nor Escape is wired, the rule the
/// card modal follows.
///
/// **Draggable** ([`crate::drag`]) for every account, so the board under it can
/// be read.
#[component]
pub fn DrawnCardView() -> impl IntoView {
    let store = store::use_store();
    // Read from `layout`, which places every part of the prompt. The card's
    // place doesn't depend on the open tab.
    let drawn =
        Memo::new(move |_| store.with(|s| prompt_layout::layout(s, OpenTab::default()).drawn_card));
    // The prompt's fingerprint: the log position of the prompt the card is up
    // for, as the card modal's is.
    let drag = Drag::per_prompt(move || {
        drawn
            .with(Option::is_some)
            .then(|| store.with(|s| s.prompt))
    });
    move || {
        let DrawnCard {
            drawer,
            code,
            resolve,
        } = drawn.get()?;
        let backdrop = resolve.map(|_| {
            view! {
                // No `on:click` on the backdrop: the only exit is engine input.
                <div class="drawn-card-backdrop" style=move || drag.scrim_style()></div>
            }
        });
        let button = resolve.map(|id| {
            view! {
                <button
                    class="drawn-card-resolve"
                    on:click={
                        #[cfg(target_arch = "wasm32")]
                        {
                            move |_| controls::submit(InputResponse::PickSingle(id))
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            let _ = id;
                            |_| ()
                        }
                    }
                >
                    "Resolve"
                </button>
            }
        });
        Some(view! {
            {backdrop}
            <section
                class="drawn-card"
                class:drawn-card--modal=resolve.is_some()
                style=move || drag.transform_style()
                on:pointerdown=move |ev| drag.down(&ev)
                on:pointermove=move |ev| drag.movement(&ev)
                on:pointerup=move |ev| drag.up(&ev)
            >
                <p class="drawn-card-header">{format!("{drawer} drew")}</p>
                {card::whole_card_image(code)}
                {button}
            </section>
        })
    }
}
