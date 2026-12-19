use card_dsl::card_data::{CardCode, SkillKind};

use super::*;
use crate::action::RosterEntry;
use crate::creation::{CreationInputs, StartRefusal};
use crate::engine::Responder;
use crate::state::{
    GameStateBuilder, LastingEffect, LastingEffectKind, Lifetime, SkillSubstitution,
};
use crate::test_support::{
    roster_entry, seat_to_mulligan, stock_inputs, TestSession, TEST_INV, TEST_REGISTRIES,
};
use crate::{engine, test_support};

/// Why starting a game from `inputs` is refused for its roster.
fn seating_refusal(inputs: &CreationInputs) -> String {
    match engine::start_game(inputs, TEST_REGISTRIES) {
        Err(StartRefusal::Seating(reason)) => reason,
        other => panic!("expected the roster refused, got {other:?}"),
    }
}

#[test]
fn an_empty_roster_is_refused() {
    let reason = seating_refusal(&stock_inputs(vec![]));
    assert!(reason.contains("non-empty roster"), "{reason}");
}

#[test]
fn round_end_clears_round_lifetime_lasting_effects() {
    // Appendix II step 4.6: "until the end of the round" lasting effects
    // expire as the round ends — in upkeep_round_end, before `RoundEnded` is
    // emitted, not at the next Mythos step. That they expire ahead of the
    // round-end abilities is `tests/integration/round_lifetime.rs`'s.
    let id = InvestigatorId(1);
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(test_support::seat(1))
        .with_round(1)
        .ending_upkeep_phase()
        .build();
    state.lasting_effects.push(LastingEffect {
        lifetime: Lifetime::Round,
        kind: LastingEffectKind::SkillSubstitution(SkillSubstitution {
            investigator: id,
            use_skill: SkillKind::Intellect,
            for_skills: vec![SkillKind::Combat, SkillKind::Agility],
        }),
    });

    // Settling runs the round end; play goes on to round 2's Mythos phase.
    let session = TestSession::new(state, TEST_REGISTRIES);
    crate::assert_event!(
        session.events(),
        Event::PhaseEnded {
            phase: Phase::Upkeep
        }
    );
    assert_eq!(session.state().round, 2, "the round ended");
    assert!(
        session.state().lasting_effects.is_empty(),
        "round end (step 4.6) clears round-scoped substitutions",
    );
}

/// Seating shuffles the shared encounter deck (like the player decks) with
/// the game's RNG: the deck's multiset is preserved and
/// `EncounterDeckShuffled` fires.
#[test]
fn start_scenario_shuffles_the_encounter_deck() {
    let codes = ["e1", "e2", "e3", "e4", "e5"];
    let state = GameStateBuilder::new().with_encounter_deck(codes).build();
    let roster = [roster_entry(TEST_INV, vec![])];

    let result = seat_to_mulligan(state, None, &roster, TEST_REGISTRIES, None);

    assert!(matches!(
        result.outcome,
        EngineOutcome::AwaitingInput { .. }
    ));
    crate::assert_event!(result.events, Event::EncounterDeckShuffled);
    let mut after: Vec<&str> = result
        .state
        .encounter_deck
        .iter()
        .map(CardCode::as_str)
        .collect();
    after.sort_unstable();
    assert_eq!(after, codes, "shuffle preserves the deck's contents");
}

/// Two different investigators, `TEST_INV` and `test_inv(2)`, with empty decks.
fn two_seat_roster() -> Vec<RosterEntry> {
    [CardCode::new(TEST_INV), test_support::test_inv(2)]
        .into_iter()
        .map(|investigator| RosterEntry {
            investigator,
            deck: vec![],
        })
        .collect()
}

/// Appendix III step 3: *"Choose one of those investigators to be the lead
/// investigator for this game."* The lead is a roster index at creation; with
/// the second seat chosen, it is stored, and the setup mulligan — *"Each
/// player, in player order, may mulligan once at this time."* (step 8) — asks
/// the lead first and the first seat second.
#[test]
fn seating_with_the_second_seat_as_lead_mulligans_it_first() {
    let inputs = CreationInputs {
        lead: 1,
        ..stock_inputs(two_seat_roster())
    };
    let result = engine::start_game(&inputs, TEST_REGISTRIES).expect("the game starts");

    assert_eq!(result.state.lead, Some(InvestigatorId(2)));
    let session = TestSession::new(result.state, TEST_REGISTRIES);
    assert_eq!(
        session.prompt().responder,
        Responder::Investigator(InvestigatorId(2))
    );
    let session = session.choose_from_hand(&[]);
    assert_eq!(
        session.prompt().responder,
        Responder::Investigator(InvestigatorId(1))
    );
}

/// A lead index past the roster's end names no investigator.
#[test]
fn a_lead_index_past_the_roster_is_refused() {
    let reason = seating_refusal(&CreationInputs {
        lead: 2,
        ..stock_inputs(two_seat_roster())
    });
    assert!(reason.contains("lead"), "refused for its lead: {reason}");
}
