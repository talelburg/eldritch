//! The board surfaces the engine names by role: the three
//! always-present investigator-panel controls (End turn, Gain resource, Draw),
//! the per-investigator player deck, and the scenario's encounter deck.
//!
//! Two rendering rules, both from ADR 0011:
//!
//! - **A surface named by role submits directly.** These controls are buttons
//!   that submit on click rather than opening the one-item context menu a board
//!   *entity* opens — a control labelled `"End turn"` carries no ambiguity about
//!   which of several actions it means, so the extra click defends against a
//!   confusion that cannot occur.
//! - **They are always rendered, and `disabled` when nothing anchors to them.**
//!   The panel's shape then does not jump as prompts arrive and resolve, which is
//!   most of what made the retired `.action-bar` worth deleting.

use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::{ChoiceOption, OptionTarget};
use game_core::state::{GameState, InvestigatorId};
use leptos::prelude::*;
use protocol::ClientMessage;

use crate::card_image::CardBack;
use crate::interaction::{self, ConfirmAnchor};
use crate::sender::Sender;
use crate::store;

/// The first option the live prompt anchors to `target`, else `None`. The three
/// named controls carry at most one option each, so "the option" is well-defined.
fn live_option(target: &OptionTarget) -> Option<ChoiceOption> {
    let pending = interaction::pending_options_untracked();
    interaction::options_for(&pending, target)
        .into_iter()
        .next()
}

/// Submit one [`InputResponse`](game_core::action::InputResponse) to the engine
/// as the answer to the prompt the store holds.
///
/// The event-log header comes back with the `Applied` that answer produces,
/// built from who answered and what.
///
/// The answer is named for the investigator the live prompt asks
/// ([`ClientState::answer`](crate::store::ClientState::answer)). With no live
/// prompt to name one, it logs an error and sends nothing.
///
/// **The one place the client sends player input.** Every surface that submits —
/// these controls, the prompt strips' buttons, the skill-test modal's Confirm —
/// goes through it, so the store update and the frame can't drift apart at one
/// call site. The [`Sender`] is read from context and absent in render-only
/// mounts, so a missing one is a no-op rather than a panic.
pub fn submit(response: InputResponse) {
    let store = store::use_store();
    let Some(action) = store.with_untracked(|s| s.answer(response)) else {
        leptos::logging::error!("submit: no live prompt names who answers it");
        return;
    };
    send(action);
}

/// [`submit`], answering as `investigator`.
///
/// For a pass in a window several answer, where each holder passes separately
/// (ADR 0019) and the response alone does not say whose pass it is.
pub fn submit_as(investigator: InvestigatorId, response: InputResponse) {
    send(PlayerAction::ResolveInput {
        investigator,
        response,
    });
}

/// Send `action` as the answer to the prompt the store holds, if a [`Sender`]
/// is in context, recording the investigator it answers for.
fn send(action: PlayerAction) {
    if let Some(Sender(send)) = use_context::<Sender>() {
        let store = store::use_store();
        let PlayerAction::ResolveInput { investigator, .. } = action;
        store.update_untracked(|s| s.last_submit = Some(investigator));
        let prompt = store.with_untracked(|s| s.prompt);
        send.run(ClientMessage::Submit { prompt, action });
    }
}

/// A named control anchored to one board surface: always rendered, `disabled`
/// and un-glowing unless the live prompt anchors an option to `target`, and
/// submitting that option directly on click.
///
/// `class` is the control's stable hook (`turn-control`, `resource-control`,
/// `draw-control`) so a test can find it whether or not it is live.
#[expect(
    clippy::needless_pass_by_value,
    reason = "Leptos #[component] props are owned; the anchor is only compared"
)]
#[component]
pub fn AnchoredControl(
    /// The button's text.
    label: String,
    /// Stable class for this control, independent of its live/dead state.
    class: &'static str,
    /// The surface the engine anchors this control's option to.
    target: OptionTarget,
) -> impl IntoView {
    let option = live_option(&target);
    let live = option.is_some();
    let on_click = move |_| {
        if let Some(opt) = option.clone() {
            submit(InputResponse::PickSingle(opt.id));
        }
    };
    view! {
        <button
            class=class
            class:actionable=live
            disabled=!live
            on:click=on_click
        >
            {label}
        </button>
    }
}

/// One investigator's own player deck: the player card back, the remaining
/// count, and the Draw control anchored to [`OptionTarget::PlayerDeck`].
///
/// Renders at a count of zero without glowing — an investigator whose deck has
/// run out is at their worst moment, and the board silently losing an element
/// there is exactly the wrong time for it.
#[component]
pub fn PlayerDeckView(investigator: InvestigatorId, remaining: usize) -> impl IntoView {
    view! {
        <div class="player-deck">
            {CardBack::Player.view()}
            <span class="deck-count">{remaining}</span>
            <AnchoredControl
                label="Draw".to_string()
                class="draw-control"
                target=OptionTarget::PlayerDeck(investigator)
            />
        </div>
    }
}

/// The scenario's encounter deck, beside the act and agenda: the encounter card
/// back, the remaining count, and a Draw button live exactly while the Mythos
/// step-1.4 prompt is up.
///
/// That prompt is an option-less `Confirm`, so it is the **request** anchor —
/// not an option anchor — that puts the button here and tells it apart from the
/// skill-test acknowledge pause, which is the same shape on the wire (ADR 0011).
pub fn encounter_deck_view(game: &GameState) -> impl IntoView {
    let remaining = game.encounter_deck.len();
    let live = use_context::<ConfirmAnchor>()
        .and_then(|a| a.0.get())
        .is_some_and(|a| a == OptionTarget::EncounterDeck);
    view! {
        <div class="encounter-deck">
            <span class="deck-label">"Encounter"</span>
            {CardBack::Encounter.view()}
            <span class="deck-count">{remaining}</span>
            <button
                class="encounter-draw"
                class:actionable=live
                disabled=!live
                on:click=move |_| {
                            if live {
                                submit(InputResponse::Confirm);
                            }
                        }
            >
                "Draw"
            </button>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use game_core::engine::{InputRequest, Responder};
    use protocol::LogPosition;

    use crate::store::ClientState;
    use crate::test_recorder;
    use crate::test_table::{self, DAISY, SAM};

    use super::*;

    /// What every button that answers a prompt calls: the answer names the
    /// prompt on screen and the investigator it asks.
    #[test]
    fn a_submitted_answer_names_its_prompt_and_its_investigator() {
        let request = InputRequest::confirm("Continue").answered_by(Responder::Investigator(DAISY));
        let client = ClientState {
            prompt: LogPosition(7),
            ..test_table::seen_by(SAM, request)
        };

        let sent = test_recorder::sent_by(client, |_| submit(InputResponse::Confirm));

        assert!(
            matches!(
                sent[..],
                [ClientMessage::Submit {
                    prompt: LogPosition(7),
                    action: PlayerAction::ResolveInput {
                        investigator: DAISY,
                        response: InputResponse::Confirm,
                    },
                }]
            ),
            "Daisy's Confirm of prompt 7, once: {sent:?}"
        );
    }
}
