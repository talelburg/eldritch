//! The constants read by something other than a modified value: play bans and
//! movement blocks. The modified-value query's own tests cover modifiers,
//! grants and the text-box blank, and `cannot_leave_play.rs` the one The
//! Necronomicon 01009 prints.
//!
//! Synthetic cards only (ADR 0016). Each file defines its own probes, and
//! [`registries`] layers them together.

use std::sync::LazyLock;

use game_core::engine::enumerate::{self, TurnAction};
use game_core::engine::Registries;
use game_core::scenario::ScenarioRegistry;
use game_core::state::{GameState, GameStateBuilder, InvestigatorId, LocationId};
use game_core::test_support::{seat, MockRegistry, StagedLocation, TEST_ASSET};

mod audience;
mod condition;

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const THERE: LocationId = LocationId(11);

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: audience::with_audience_probes(
            condition::with_condition_probes(MockRegistry::new()),
        )
        .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// `INV`'s open turn at [`HERE`], with `in_play` under their control and
/// [`TEST_ASSET`] in hand. `here` and `there` stage [`HERE`] and [`THERE`],
/// which are connected.
fn board(in_play: &[&str], here: StagedLocation, there: StagedLocation) -> GameState {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(
            seat(1)
                .at(HERE)
                .resources(5)
                .hand([TEST_ASSET])
                .in_play(in_play.iter().copied()),
        )
        .with_location(here.connections([THERE]))
        .with_location(there.connections([HERE]))
        .open_turn(INV)
        .build()
}

/// Whether `INV`'s turn menu offers the asset in their hand.
fn can_play_the_asset(state: &GameState) -> bool {
    offers(state, |action| {
        matches!(action, TurnAction::PlayCard { .. })
    })
}

/// Whether `INV`'s turn menu offers a move to [`THERE`].
fn can_move_there(state: &GameState) -> bool {
    offers(
        state,
        |action| matches!(action, TurnAction::Move { destination, .. } if *destination == THERE),
    )
}

fn offers(state: &GameState, wanted: impl Fn(&TurnAction) -> bool) -> bool {
    enumerate::legal_actions(state, registries().cards)
        .iter()
        .any(wanted)
}
