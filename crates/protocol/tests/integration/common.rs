//! Shared helpers for the protocol integration tests.

use game_core::card_registry::CardRegistry;
use game_core::engine::enumerate::{self, TurnAction};
use game_core::engine::{EngineOutcome, InputRequest, OptionId};
use game_core::state::GameState;
use protocol::live::LiveGame;

/// The id of the turn-menu option on `state` that takes `action`, the menu
/// listing `cards`' legal actions.
pub(crate) fn turn_option(
    state: &GameState,
    cards: &CardRegistry,
    action: &TurnAction,
) -> OptionId {
    let idx = enumerate::legal_actions(state, cards)
        .iter()
        .position(|a| a == action)
        .expect("the action is legal at the open turn");
    OptionId(u32::try_from(idx).expect("an action index fits u32"))
}

/// The prompt `live` awaits an answer to.
pub(crate) fn prompt_request(live: &LiveGame) -> &InputRequest {
    let EngineOutcome::AwaitingInput { request, .. } = live.outcome() else {
        panic!("the game awaits no prompt: {:?}", live.outcome());
    };
    request
}
