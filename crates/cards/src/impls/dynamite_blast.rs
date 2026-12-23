//! Dynamite Blast (Guardian event, 01024).
//!
//! ```text
//! Choose either your location or a connecting location. Deal 3 damage to
//!   each enemy and to each investigator at the chosen location.
//! ```
//!
//! A card-local native, like agenda 01105 / Crypt
//! Chill: it enumerates the controller's location and its connections, offers
//! them through [`resolve_grounded_choice`](engine::resolve_grounded_choice)
//! (1 candidate → auto-target, 2+ → suspend for a pick), and on the pick deals
//! 3 damage to every enemy and every investigator (the controller included if
//! they blast their own location) at the chosen location.
//!
//! **It is one deal** ([`deal_harm_to_each`](NativeCx::deal_harm_to_each)), so
//! it is one moment (ADR 0009): the investigators assign in player order, and
//! nothing is placed on anyone, enemies included, until the last has. It is
//! credited to the controller, so an enemy it defeats is one they defeated
//! (Roland Banks 01001).
//!
//! # Native, not a DSL effect — on purpose
//!
//! No other card in the corpus, Core and Dunwich, deals the same harm to enemies
//! and investigators at once, and `docs/agents/standards-engine.md` has the DSL wait for
//! the second card that wants a pattern. **The next such card moves both onto a
//! shared DSL effect.** The snapshot prints several outside the corpus. Dynamite
//! Blast 50002 has this card's sentence, so it can share this native's function
//! instead. The Way Out 03245 has a different shape, which the shared effect would
//! have to fit: *"Move each investigator and enemy that was at that location to a
//! connecting location and deal 2 damage to each of them."*
//!
//! Suspending from an `OnPlay` event relies on the played event being discarded
//! on *completion* (RR Appendix I step 4: the card is placed in discard
//! "simultaneously with the completion" of its effect) — so it's discarded when
//! the choice resolves, not stranded in hand. The card rides its
//! `Continuation::PlayFromHand` frame across the suspension; when the attack of
//! opportunity this play provokes lets a Fast event be played on top, the two
//! plays get their own frames rather than sharing one slot.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability};
use game_core::card_registry::CardRecord;
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{self, EngineOutcome, Grounded, HarmAmount, NativeCx, OptionTarget};
use game_core::state::{GameState, InvestigatorId, LocationId};

/// `ArkhamDB` code for Dynamite Blast (original-Core printing).
pub const CODE: CardCode = CardCode::from_static("01024");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities).effects(&[(BLAST, dynamite_blast)]);

const BLAST: &str = "01024:blast";

/// Damage dealt to each enemy and investigator at the chosen location.
const DAMAGE: u8 = 3;

/// Dynamite Blast's `OnPlay` area-of-effect.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::on_play(dsl::native(BLAST))]
}

/// Candidate target locations: the controller's location followed by each
/// connected location, connections sorted by id so an `OptionId` indexes the
/// same location when the choice replays on resume.
fn candidate_locations(state: &GameState, controller: InvestigatorId) -> Vec<LocationId> {
    let Some(here) = state
        .investigators
        .get(&controller)
        .and_then(|inv| inv.current_location)
    else {
        return Vec::new();
    };
    let mut locations = vec![here];
    if let Some(loc) = state.locations.get(&here) {
        let mut connections = loc.connections.clone();
        connections.sort_unstable();
        locations.extend(connections);
    }
    locations
}

fn dynamite_blast(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    let controller = ctx.controller;
    let locations = candidate_locations(cx.state(), controller);
    match engine::resolve_grounded_choice(
        cx.state(),
        cx.cards(),
        ctx,
        &locations,
        "Choose a location to blast",
        |id| OptionTarget::Location(*id),
    ) {
        Grounded::Picked(loc) => blast_location(cx, loc),
        // Controller is between locations — no legal target.
        Grounded::Empty => EngineOutcome::Rejected {
            reason: "01024 blast: controller has no location to target".into(),
        },
        Grounded::Suspend(suspension) => cx.suspend(suspension),
    }
}

/// Deal [`DAMAGE`] to each enemy and each investigator at `loc`, in one deal.
fn blast_location(cx: &mut NativeCx, loc: LocationId) -> EngineOutcome {
    let investigators = engine::active_investigators_at(cx.state(), loc)
        .into_iter()
        .map(|id| (id, HarmAmount::new(DAMAGE, 0)))
        .collect();
    let enemies = cx
        .state()
        .enemies
        .iter()
        .filter(|(_, e)| e.current_location == Some(loc))
        .map(|(id, _)| (*id, DAMAGE))
        .collect();
    cx.deal_harm_to_each(investigators, enemies)
}

#[cfg(test)]
mod tests {
    use game_core::state::GameStateBuilder;
    use game_core::test_support;

    use super::*;

    /// The lone location, with no connections, so the blast auto-targets it.
    const HERE: LocationId = LocationId(1);

    #[test]
    fn single_location_blast_surfaces_under_interactive_flag() {
        // Sole candidate (controller's location, no connections). With
        // interactive_acknowledge on, the blast target must surface as a
        // one-option pick rather than auto-targeting silently.
        let loc = test_support::location(HERE); // no connections by default
        let mut state = GameStateBuilder::new()
            .with_registries(crate::TEST_REGISTRIES)
            .with_seat(test_support::seat(1).at(HERE))
            .with_location(loc)
            .with_interactive_acknowledge(true)
            .build();
        let ctx = EvalContext::for_controller(InvestigatorId(1));
        let (out, _) = test_support::run_native(&mut state, &crate::REGISTRY, dynamite_blast, &ctx);
        match out {
            EngineOutcome::AwaitingInput { request, .. } => {
                assert_eq!(
                    request.options.len(),
                    1,
                    "lone location surfaces as one option"
                );
            }
            other => panic!("expected a one-option blast suspend, got {other:?}"),
        }
    }
}
