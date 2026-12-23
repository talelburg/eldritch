//! Elusive (Rogue event, 01050) as taboo list 4 and every later one have it.
//!
//! The printed text:
//!
//! ```text
//! Fast. Play only during your turn.
//! Disengage from each enemy engaged with you and move to a revealed location
//!   with no enemies.
//! ```
//!
//! What list 10 says of it (`data/arkhamdb-snapshot/taboos.json`):
//!
//! ```text
//! This card now reads: "Disengage from each enemy engaged with you and move to a connecting location with no enemies."
//! ```
//!
//! **It stays Fast, and playable only during your turn. This is our reading,
//! not a ruling.** Read literally, *"This card now reads"* would drop *"Fast.
//! Play only during your turn."*, and no vendored source settles it. We read
//! the entry as rewriting the effect sentence only.
//!
//! The text drops *"revealed"*, so a connecting location is a destination
//! whether it is revealed or not. Moving to an unrevealed one reveals it, as
//! any move does (`glossary/Move.md`: *"If an investigator moves to an
//! unrevealed location, that location is revealed by turning it to its other
//! side, …"*).
//!
//! Everything else is the printed card's, in [`elusive`]: the three steps, a
//! destination a rule bars being none, and the play being offered while it can
//! do either half.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::Ability;
use game_core::card_registry::CardRecord;
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx};
use game_core::state::GameState;

use crate::impls::elusive::{self, Destinations};

/// Elusive 01050's code, on the taboo lists from the fourth.
pub const CODE: CardCode = CardCode::from_static("01050-t4");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities)
    .effects(&[
        (MOVE, move_to_connecting_location),
        (ENGAGE, elusive::engage_ready_enemies),
    ])
    .conditions(&[(CAN_RESOLVE, can_resolve)]);

/// Native tag: move to a connecting location with no enemies.
const MOVE: &str = "01050-t4:move";
/// Native tag: the engagement rule, once the card has resolved.
const ENGAGE: &str = "01050-t4:engage";
/// Native-condition tag, the play's eligibility: engaged with an enemy, or a
/// destination to move to.
const CAN_RESOLVE: &str = "01050-t4:can-resolve";

/// On play: disengage from each enemy engaged with you, move, then let the
/// engagement rule catch up.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    elusive::abilities_with(MOVE, ENGAGE, CAN_RESOLVE)
}

fn move_to_connecting_location(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    elusive::move_by(cx, ctx, Destinations::Connecting)
}

fn can_resolve(state: &GameState, ctx: &EvalContext) -> bool {
    elusive::can_resolve_by(state, ctx, Destinations::Connecting)
}
