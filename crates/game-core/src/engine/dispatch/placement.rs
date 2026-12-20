//! Placing an investigator at a location: a relocation that is not a move.
//!
//! A card that *places* an investigator (Trapped 01108's *"Place each
//! investigator in the Hallway"*) relocates them without performing a move, so
//! nothing a move carries happens here: no engaged enemy comes along, and no
//! move trigger fires. The Move action's own relocation lives in
//! `actions/move.rs`.

use crate::engine::dispatch::{cursor, reveal};
use crate::engine::Cx;
use crate::event::Event;
use crate::state::{InvestigatorId, LocationId};

/// Place `investigator` at `location`. A card-local native reaches it as
/// [`NativeCx::place_investigator`](crate::engine::NativeCx::place_investigator).
///
/// Emits [`Event::InvestigatorMoved`] only when the investigator was at a
/// location and it differs from `location`. The event's `from` is not
/// optional, so placing an investigator who had no location sets it
/// silently, and placing one where they already are announces nothing.
///
/// No-op for an investigator not in the game.
pub(crate) fn place_investigator(cx: &mut Cx, investigator: InvestigatorId, location: LocationId) {
    let Some(inv) = cx.state.investigators.get_mut(&investigator) else {
        return;
    };
    let from = inv.current_location.replace(location);
    if let Some(from) = from.filter(|&from| from != location) {
        cx.events.push(Event::InvestigatorMoved {
            investigator,
            from,
            to: location,
        });
    }
}

/// Place every investigator still in the game at `location`, then reveal it:
/// the start of a scenario, whose instructions say *"Each investigator begins
/// play in"* a place. Everyone stands there before its clues are placed.
/// Engaging an enemy already there is the caller's: a scenario's setup does
/// it, and a test's staged start doesn't.
///
/// # Panics
///
/// Panics if `location` is not in play: whoever sets up the board names one
/// they put there.
pub(crate) fn start_investigators_at(cx: &mut Cx, location: LocationId) {
    assert!(
        cx.state.locations.contains_key(&location),
        "start_investigators_at: {location:?} is not in play",
    );
    for investigator in cursor::player_order(cx.state) {
        place_investigator(cx, investigator, location);
    }
    reveal::reveal_location(cx, location);
}
