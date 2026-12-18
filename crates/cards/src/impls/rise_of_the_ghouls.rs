//! Rise of the Ghouls (The Gathering Agenda 2, 01106).
//!
//! ```text
//! Agenda 2 — Rise of the Ghouls. Doom: 7.
//! (reverse) Shuffle the encounter discard pile into the encounter deck.
//!   Discard cards from the top of the encounter deck until a [[Ghoul]]
//!   enemy is discarded. The lead investigator draws that enemy.
//! ```
//!
//! Forced on-advance reverse, fired at the agenda's own `AgendaAdvanced` condition
//! from `advance_agenda` (the mirror of the act path). Board-dependent,
//! single-use scenario logic, so it lives card-locally as an `Effect::Native`
//! handler, orchestrating engine primitives
//! ([`reshuffle_encounter_discard`](NativeCx::reshuffle_encounter_discard),
//! `take_encounter_top`,
//! [`resolve_encounter_card`](NativeCx::resolve_encounter_card)) over the
//! encounter deck.
//!
//! The dug-up enemy is a *generic* `Ghoul` from the encounter deck — distinct
//! from act-2's set-aside Ghoul Priest (01116). "Draws that enemy"
//! resolves it through the normal encounter-draw path
//! ([`resolve_encounter_card`](NativeCx::resolve_encounter_card)):
//! `CardRevealed`, any Revelation, then spawn.
//!
//! Empty-deck note: The Gathering's encounter deck isn't assembled yet, so
//! today the reshuffle finds an empty discard and the dig an empty deck —
//! the reverse is a faithful no-op (RR: "discard … until a `Ghoul` …";
//! a deck with no Ghoul yields none). The algorithm is exercised against a
//! seeded deck in `cards/tests/integration/agenda_reverses.rs`.
//!
//! The native never suspends: `resolve_encounter_card` pushes the card's
//! Revelation and disposal frames and returns `Done`, and the drawn Ghoul
//! spawns later, when the `drive` loop disposes of it — so any engagement
//! choice its spawn needs is asked there, not here.
//!
//! Each card dug through is discarded with `discard_encounter_card`, which
//! announces its `CardDiscarded` from the encounter deck.
//!
//! **Cell: the `after` cell of the `AgendaAdvanced` condition.** The reverse
//! prints no trigger word, because it is not a triggered ability: it is step 2
//! of the Rules Reference's advance procedure — *"Flip the advancing card over
//! and follow the instructions on the reverse ("b") side."*
//! (`glossary/Act_Deck_and_Agenda_Deck.md`). Declaring it in the `after` cell of
//! the flip is what puts it where the procedure puts it: after step 1's token
//! removal and the flip itself, and before step 3's *"the next card in the deck
//! becomes the current act/agenda"* — the `AdvanceReverse` frame holds the deck
//! cursor until its `Finalize` step, which it reaches only once the dig has
//! drained, so the drawn Ghoul spawns while this agenda is still the current
//! one. With no printed word to read against, nothing contests the cell. The
//! card has no rulings (recorded in `data/arkhamdb-faq/no-rulings.txt`).

use card_dsl::card_data::CardType;
use card_dsl::dsl::{self, Ability, CardFilter, EventPattern, EventTiming};
use game_core::card_registry::CardRecord;
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx};
use game_core::state::{CardCode, Zone};

use crate::generated::traits::GHOUL;

/// `ArkhamDB` code for Agenda 2, "Rise of the Ghouls".
pub const CODE: &str = "01106";

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities).effects(&[(REVERSE, reverse)]);

/// Native-effect tag for this agenda's reverse.
const REVERSE: &str = "01106:reverse";

#[must_use]
pub fn abilities() -> Vec<Ability> {
    vec![dsl::forced_on_event(
        EventPattern::AgendaAdvanced,
        EventTiming::After,
        dsl::native(REVERSE),
    )]
}

/// `true` if `code` is an encounter **enemy** carrying the `Ghoul` trait.
fn is_ghoul_enemy(code: &CardCode) -> bool {
    let ghoul_enemy = CardFilter::with_trait(GHOUL).and_kind(CardType::Enemy);
    crate::REGISTRY
        .metadata_for(code)
        .is_some_and(|m| ghoul_enemy.matches(m))
}

/// Shuffle the encounter discard into the deck, then dig from the top —
/// discarding each non-`Ghoul`-enemy — until a `Ghoul` enemy is found, and
/// have the lead investigator draw it. A deck exhausted without a Ghoul is
/// a no-op (nothing to draw).
fn reverse(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    cx.reshuffle_encounter_discard();
    // `take_encounter_top` never reshuffles, so the just-discarded cards are
    // not fed back into the dig. The deck is finite and shrinks by one each
    // iteration, so this terminates.
    while let Some(code) = cx.take_encounter_top() {
        if is_ghoul_enemy(&code) {
            return cx.resolve_encounter_card(ctx.controller, code);
        }
        cx.discard_encounter_card(code, Zone::EncounterDeck);
    }
    EngineOutcome::Done
}

#[cfg(test)]
mod tests {
    use game_core::state::CardCode;

    use crate::codes;
    use crate::impls::whats_going_on;

    #[test]
    fn is_ghoul_enemy_recognises_ghoul_enemies_only() {
        assert!(
            super::is_ghoul_enemy(&CardCode::new(codes::GHOUL_MINION)),
            "Ghoul Minion is a Ghoul enemy"
        );
        assert!(
            super::is_ghoul_enemy(&CardCode::new(codes::GHOUL_PRIEST)),
            "Ghoul Priest is a Ghoul enemy",
        );
        assert!(
            !super::is_ghoul_enemy(&CardCode::new(whats_going_on::CODE)),
            "an agenda is not a Ghoul enemy",
        );
    }
}
