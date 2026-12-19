//! The set-aside zone: bringing a set-aside card into play.
//!
//! Rules Reference, `Set Aside`: *"Set-aside cards have no interaction with
//! the game until they are referenced by instructions within the scenario or
//! by a card ability."*
//!
//! The zone is [`GameState::set_aside_cards`](crate::state::GameState::set_aside_cards)
//! — printed codes, one collection for every cardtype. Nothing is built when
//! a card is set aside, because nothing *can* be: an enemy's per-investigator health
//! needs the live investigator count, and a location's [`LocationId`] is
//! minted on entry. [`put_set_aside_card_into_play`] brings back a card of
//! any cardtype, dispatching on the metadata's
//! [`CardKind`](card_dsl::card_data::CardKind), and returns an
//! [`EngineOutcome`], because an enemy's spawn can be rejected, and a prey tie
//! leaves its engagement prompt pushed rather than an engaged id to hand back.
//! [`put_set_aside_location_into_play`] is its location-only sibling: a
//! location never asks anything, so it returns the minted [`LocationId`].
//!
//! A location's connections come with it: they are printed as connection
//! symbols on the cards, which the pinned snapshot has no field for, so
//! they live in the active scenario's
//! [`LocationLayout`](crate::scenario::LocationLayout) and are wired at
//! entry — the only moment both endpoints of a connection have ids.

use std::borrow::Cow;

use card_dsl::card_data::{CardCode, CardKind, CardMetadata};

use crate::engine::dispatch::{encounter, threat_area};
use crate::engine::outcome::EngineOutcome;
use crate::engine::{evaluator, Cx};
use crate::scenario::{self, ScenarioModule};
use crate::state::{GameState, LocationId, Owner};

/// Bring the set-aside card `code` into play, owned by `owner`, dispatching on
/// its printed cardtype.
///
/// **The caller states the owner**, because being set aside does not settle
/// it: an encounter-set enemy like the Ghoul Priest 01116 is the encounter
/// deck's, while Lita Chantler 01117 has no pile to return to and is the
/// scenario's (`GLOSSARY.md`, **Owner / Controller**). A location records no
/// owner, so the argument is unused for one.
///
/// - **Location** — minted into play (`at` must be `None`; a location
///   brings its own place), then wired to every in-play neighbour the
///   active scenario's layout pairs it with.
/// - **Enemy** — spawned at the location named by `at`, minting its stats
///   from the corpus so per-investigator health scales by the live
///   investigator count.
/// - **Asset** — put into play **at** the location named by `at`, in that
///   location's `cards_at_location` zone and under **no investigator's
///   control**. Act 01109b's *"Put the set-aside Lita Chantler into play in
///   the Parlor"* is the shape; `glossary/In_Play_and_Out_of_Play.md`
///   counts *"each encounter card in a investigator's threat area **or at a
///   location**"* as in play, so she is in play with no controller until
///   somebody takes control of her.
///
/// Validate-first: rejects, mutating nothing, if `code` isn't in the
/// set-aside zone, the code has no metadata, the cardtype's target argument is wrong, or the named spawn
/// location isn't in play. A rejection is additionally rolled back
/// wholesale by `apply_via`'s snapshot-restore, so validate-first here is
/// about precise reasons, not state safety.
pub(crate) fn put_set_aside_card_into_play(
    cx: &mut Cx,
    code: &CardCode,
    at: Option<&CardCode>,
    owner: Owner,
) -> EngineOutcome {
    let (pos, metadata) = match find_set_aside(cx, code, "put_set_aside_card_into_play") {
        Ok(found) => found,
        Err(reason) => return EngineOutcome::Rejected { reason },
    };
    match metadata.kind {
        CardKind::Location { .. } => {
            if at.is_some() {
                return EngineOutcome::Rejected {
                    reason: format!(
                        "put_set_aside_card_into_play: location {code} enters play as its own \
                         place, so it takes no target location"
                    )
                    .into(),
                };
            }
            // All checks passed — mutate.
            cx.state.set_aside_cards.remove(pos);
            enter_location(cx, metadata);
            EngineOutcome::Done
        }
        CardKind::Enemy { .. } => {
            let Some(location_code) = at else {
                return EngineOutcome::Rejected {
                    reason: format!(
                        "put_set_aside_card_into_play: enemy {code} needs a spawn location"
                    )
                    .into(),
                };
            };
            let Some(location_id) = evaluator::location_id_by_code(cx.state, location_code) else {
                return EngineOutcome::Rejected {
                    reason: format!(
                        "put_set_aside_card_into_play: location {location_code} not in play"
                    )
                    .into(),
                };
            };
            // All checks passed — mutate.
            cx.state.set_aside_cards.remove(pos);
            encounter::spawn_enemy_at(cx, code.clone(), metadata, location_id, owner)
        }
        CardKind::Asset { .. } => {
            let Some(location_code) = at else {
                return EngineOutcome::Rejected {
                    reason: format!(
                        "put_set_aside_card_into_play: asset {code} needs a location to be put \
                         into play at"
                    )
                    .into(),
                };
            };
            let Some(location_id) = evaluator::location_id_by_code(cx.state, location_code) else {
                return EngineOutcome::Rejected {
                    reason: format!(
                        "put_set_aside_card_into_play: location {location_code} not in play"
                    )
                    .into(),
                };
            };
            // All checks passed — mutate.
            cx.state.set_aside_cards.remove(pos);
            threat_area::put_into_play_at_location(cx, location_id, code.clone(), owner);
            EngineOutcome::Done
        }
        // TODO(#824): a set-aside card of any other kind needs a put-into-play
        // path.
        ref kind => EngineOutcome::Rejected {
            reason: format!(
                "putting a set-aside {kind:?} ({code}) into play \
                 is not supported yet; only a location, an enemy or an asset can be"
            )
            .into(),
        },
    }
}

/// Bring the set-aside location `code` into play and return its minted
/// [`LocationId`], wiring it to every in-play neighbour the active
/// scenario's layout pairs it with.
///
/// The location-only sibling of [`put_set_aside_card_into_play`]. A
/// location never suspends on entry, so the id exists by the time this
/// returns and the caller need not search the board for it.
///
/// Validate-first: returns the rejection reason, mutating nothing, if
/// `code` isn't in the set-aside zone, has no metadata, or isn't a
/// location.
pub(crate) fn put_set_aside_location_into_play(
    cx: &mut Cx,
    code: &CardCode,
) -> Result<LocationId, Cow<'static, str>> {
    let (pos, metadata) = find_set_aside(cx, code, "put_set_aside_location_into_play")?;
    if !matches!(metadata.kind, CardKind::Location { .. }) {
        return Err(format!("put_set_aside_location_into_play: {code} is not a location").into());
    }
    // All checks passed — mutate.
    cx.state.set_aside_cards.remove(pos);
    Ok(enter_location(cx, metadata))
}

/// Find the set-aside card `code`: its position in the set-aside zone and
/// its printed metadata.
///
/// Returns the rejection reason, prefixed with `caller`, if `code` isn't in
/// the zone or has no metadata. Mutates nothing.
fn find_set_aside(
    cx: &Cx,
    code: &CardCode,
    caller: &str,
) -> Result<(usize, &'static CardMetadata), Cow<'static, str>> {
    let Some(pos) = cx.state.set_aside_cards.iter().position(|c| c == code) else {
        return Err(format!("{caller}: {code} is not set aside").into());
    };
    let Some(metadata) = cx.cards.metadata_for(code) else {
        return Err(format!("{caller}: no metadata for {code}").into());
    };
    Ok((pos, metadata))
}

/// Put a location into play, unrevealed: mint its [`LocationId`] and wire it to
/// its in-play neighbours. The caller has already validated that `metadata` is a
/// location's, and taken the card out of whatever zone it was in.
pub(super) fn enter_location(cx: &mut Cx, metadata: &CardMetadata) -> LocationId {
    let id = cx.state.add_location(metadata);
    wire_layout_connections(cx.state, cx.scenario, id);
    id
}

/// Wire `id`'s printed connections from the active scenario's
/// [`LocationLayout`](crate::scenario::LocationLayout): for every pair
/// naming `id`'s code, connect it to the paired location if that one is
/// already in play.
///
/// Connections are bidirectional, so the pass is symmetric — whichever of
/// a pair enters second is the one that wires it, and a pair whose other
/// half never enters play stays unwired.
fn wire_layout_connections(
    state: &mut GameState,
    scenario: Option<&ScenarioModule>,
    id: LocationId,
) {
    let code = state.locations[&id].code.clone();
    let layout = scenario::scenario_layout(scenario);
    let neighbours: Vec<LocationId> = layout
        .iter()
        .filter_map(|(a, b)| {
            let other = if *a == code {
                b
            } else if *b == code {
                a
            } else {
                return None;
            };
            evaluator::location_id_by_code(state, other)
        })
        .filter(|&n| n != id)
        .collect();
    for neighbour in neighbours {
        state.connect(id, neighbour);
    }
}

#[cfg(test)]
mod tests {
    use card_dsl::card_data::CardCode;

    use crate::engine::dispatch::set_aside;
    use crate::engine::outcome::EngineOutcome;
    use crate::engine::Cx;
    use crate::state::{GameStateBuilder, Owner};
    use crate::test_support::{self, TEST_REGISTRIES};

    #[test]
    fn rejects_a_code_that_is_not_set_aside() {
        // Empty set-aside zone — the call must reject before touching the
        // registry or the board, and mint nothing.
        let mut state = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_seat(test_support::seat(1))
            .build();
        let mut events = Vec::new();
        let outcome = set_aside::put_set_aside_card_into_play(
            &mut Cx::for_test(&mut state, &mut events),
            &CardCode::new("01116"),
            Some(&CardCode::new("01112")),
            Owner::EncounterDeck,
        );
        assert!(
            matches!(outcome, EngineOutcome::Rejected { .. }),
            "a code that isn't set aside must reject, got {outcome:?}",
        );
        assert!(state.enemies.is_empty(), "no enemy minted on reject");
        assert!(state.locations.is_empty(), "no location minted on reject");
    }

    #[test]
    fn keeps_the_code_aside_on_a_failed_entry() {
        // The card is set aside, but the test registry doesn't know it — the
        // call must reject without removing the code from the
        // zone (validate-first: no mutation on reject).
        let mut state = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_seat(test_support::seat(1))
            .build();
        state.set_aside_cards.push(CardCode::new("01116"));
        let mut events = Vec::new();
        let outcome = set_aside::put_set_aside_card_into_play(
            &mut Cx::for_test(&mut state, &mut events),
            &CardCode::new("01116"),
            Some(&CardCode::new("01112")), // not in play
            Owner::EncounterDeck,
        );
        assert!(
            matches!(outcome, EngineOutcome::Rejected { .. }),
            "an entry that cannot complete must reject, got {outcome:?}",
        );
        assert_eq!(
            state.set_aside_cards,
            vec![CardCode::new("01116")],
            "the code stays set aside when the entry rejects",
        );
        assert!(state.enemies.is_empty(), "no enemy minted on reject");
    }
}
