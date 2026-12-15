//! Integration: The Gathering's agenda reverses fire on advance, through
//! the real card registry.
//!
//! Drives the reverses through the real advance: the round ends one doom
//! short of the agenda's threshold, so the next Mythos phase's step-1.2 doom
//! advances it and its reverse fires. The session then rests at that Mythos
//! phase's step-1.4 encounter draw, which is where the assertions read the
//! reverse's effect.

use cards::codes;
use cards::impls::{emergency_cache, rise_of_the_ghouls, theyre_getting_out, whats_going_on};
use cards::TEST_REGISTRIES;
use game_core::engine::PromptNature;
use game_core::event::Event;
use game_core::state::{
    CardCode, DiscardPile, EnemyId, GameState, GameStateBuilder, InvestigatorId, LocationId,
    RoundPosition, Zone,
};
use game_core::test_support::{self, seat, Seat, TestSession};

const LEAD: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(20);

/// What's Going On?! (01105), doom 3, then Rise of the Ghouls (01106), doom
/// 7, then They're Getting Out! (01107), doom 10 — The Gathering's agenda
/// deck (`data/arkhamdb-snapshot/pack/core/core_encounter.json`).
const AGENDAS: [(&str, u8); 3] = [
    (whats_going_on::CODE, 3),
    (rise_of_the_ghouls::CODE, 7),
    (theyre_getting_out::CODE, 10),
];

/// The lead seated as `lead` at the Study, at the end of the Upkeep phase —
/// after step 4.4's draw, so no card is drawn into hand — with agenda
/// `AGENDAS[index]` current and one doom short of its threshold, and
/// `encounter_deck` on the encounter deck, top first.
fn ending_the_round_on(index: usize, lead: Seat, encounter_deck: &[&str]) -> GameState {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(test_support::location(HERE))
        .with_seat(lead.at(HERE))
        .ending_upkeep_phase()
        .with_agenda_deck(AGENDAS.map(|(code, _)| code))
        .with_current_agenda(index)
        .with_agenda_doom(AGENDAS[index].1 - 1)
        .with_encounter_deck(encounter_deck.iter().copied())
        .build()
}

/// 01105's reverse is an interactive `ChooseOne`, made by the lead investigator:
/// it suspends with a two-option prompt, and picking branch 1 (the printed
/// "the lead investigator takes 2 horror") resolves it.
#[test]
fn agenda_01105_reverse_choice_lead_takes_two_horror() {
    let state = ending_the_round_on(0, seat(1), &[]);
    assert_eq!(state.investigators[&LEAD].horror(), 0);

    // Advancing fires the reverse, which suspends on the lead's choice.
    let session = TestSession::new(state, TEST_REGISTRIES);
    assert_eq!(
        session.prompt().nature,
        PromptNature::Decision,
        "01105's reverse is a lead choice, not a deterministic effect",
    );

    // Pick branch 1: the lead takes 2 horror, and nothing is left pending.
    let session = session.pick_nth(1);
    session.assert_at_encounter_draw();
    assert_eq!(
        session.state().investigators[&LEAD].horror(),
        2,
        "branch 1 deals 2 horror to the lead investigator",
    );
}

/// The lead answers 01105's reverse at step 1.3, *"Check doom threshold."*,
/// where the agenda advanced, and the round moves to 1.4 only once it is
/// answered: *"If the value of doom in play equals or exceeds the doom
/// threshold of the current agenda, the agenda deck advances."*
/// (`Appendix_II_Timing_and_Gameplay.md`).
#[test]
fn agenda_01105_reverse_is_answered_at_1_3_then_the_draw_is_at_1_4() {
    let session = TestSession::new(ending_the_round_on(0, seat(1), &[]), TEST_REGISTRIES);
    assert_eq!(session.prompt().nature, PromptNature::Decision);
    assert_eq!(
        session.state().round_position,
        Some(RoundPosition::CheckDoomThreshold)
    );

    let session = session.pick_nth(1);
    session.assert_at_encounter_draw();
    assert_eq!(
        session.state().round_position,
        Some(RoundPosition::EncounterDraws)
    );
}

/// Picking branch 0 (each investigator discards 1 random card from hand)
/// moves one card from the lead's seeded hand into their discard.
#[test]
fn agenda_01105_reverse_choice_random_discard_each() {
    // Seed a single known card into the lead's hand so the random discard is
    // deterministic (only one card to pick): Emergency Cache, any hand-legal
    // card.
    let state = ending_the_round_on(0, seat(1).hand([emergency_cache::CODE]), &[]);

    let session = TestSession::new(state, TEST_REGISTRIES).pick_nth(0);
    session.assert_at_encounter_draw();
    let lead_inv = &session.state().investigators[&LEAD];
    assert!(lead_inv.hand.is_empty(), "the one hand card was discarded");
    assert_eq!(
        lead_inv.discard,
        vec![CardCode::new(emergency_cache::CODE)],
        "the discarded card landed in the discard pile",
    );
    assert_eq!(lead_inv.horror(), 0, "no horror branch");
}

/// 01106's reverse digs past non-Ghoul cards to the Ghoul enemy and the
/// lead draws (spawns) it. The "Shuffle the encounter discard pile into the
/// encounter deck." step randomizes order, so the order-independent
/// invariant is: the Ghoul is always reached and drawn, both non-Ghoul cards
/// remain (in the deck if the Ghoul sat above them, in the discard if they
/// were dug through), and each one dug through announces its own discard, in
/// dig order. Seeded deck =
/// [Hunting Shadow (01135), False Lead (01136), Ghoul Minion (01160, the
/// Ghoul enemy)].
#[test]
fn agenda_01106_reverse_digs_until_a_ghoul_and_the_lead_draws_it() {
    let session = TestSession::new(
        ending_the_round_on(
            1,
            seat(1),
            &[
                codes::HUNTING_SHADOW, // treachery (non-Ghoul)
                codes::FALSE_LEAD,     // treachery (non-Ghoul)
                codes::GHOUL_MINION,   // Ghoul Minion
            ],
        ),
        TEST_REGISTRIES,
    );
    session.assert_at_encounter_draw();
    let state = session.state();
    let events = session.events();

    // The Ghoul Minion was drawn → spawned into play (always reached,
    // whatever the shuffle order).
    let ghoul = state
        .enemies
        .values()
        .find(|e| e.code.as_str() == codes::GHOUL_MINION)
        .expect("the dug-up Ghoul enemy (01160) spawned");
    assert_eq!(
        ghoul.current_location,
        Some(HERE),
        "Ghoul Minion (no spawn rule) spawns at the lead's location",
    );
    assert!(state
        .enemies
        .contains_key(&EnemyId(state.enemy_ids.peek() - 1)));
    // The Ghoul left both deck and discard (it was drawn into play).
    assert!(!state
        .encounter_deck
        .contains(&CardCode::new(codes::GHOUL_MINION)));
    assert!(!state
        .encounter_discard
        .contains(&CardCode::new(codes::GHOUL_MINION)));
    // Both non-Ghoul cards remain somewhere (deck if the Ghoul was above
    // them, discard if they were dug through).
    assert_eq!(
        state.encounter_deck.len() + state.encounter_discard.len(),
        2,
        "deck={:?} discard={:?}",
        state.encounter_deck,
        state.encounter_discard,
    );
    // One discard event per miss, in dig order.
    assert_eq!(encounter_deck_discards(events), state.encounter_discard);
}

/// The codes of every `CardDiscarded` from the encounter deck to the
/// encounter discard, in emission order.
fn encounter_deck_discards(events: &[Event]) -> Vec<CardCode> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::CardDiscarded {
                code,
                from: Zone::EncounterDeck,
                to: DiscardPile::Encounter,
            } => Some(code.clone()),
            _ => None,
        })
        .collect()
}

/// 01106's dig discards non-Ghoul cards. A deck of two non-Ghoul cards: both
/// are discarded, each with its own discard event in dig order, nothing is
/// drawn, and the reverse resolves (deck exhausted with no Ghoul — a faithful
/// no-op draw), Mythos going on to its step-1.4 draw. The reshuffle randomizes which miss comes
/// first, so the order is read off the discard pile.
#[test]
fn agenda_01106_reverse_discards_non_ghoul_cards() {
    let session = TestSession::new(
        ending_the_round_on(
            1,
            seat(1),
            &[
                codes::HUNTING_SHADOW, // treachery, no Ghoul
                codes::FALSE_LEAD,     // treachery, no Ghoul
            ],
        ),
        TEST_REGISTRIES,
    );
    session.assert_at_encounter_draw();
    let state = session.state();
    let events = session.events();
    let mut discarded = state.encounter_discard.clone();
    discarded.sort_unstable();
    assert_eq!(
        discarded,
        vec![
            CardCode::new(codes::HUNTING_SHADOW),
            CardCode::new(codes::FALSE_LEAD)
        ],
        "both non-Ghoul cards are discarded",
    );
    assert_eq!(
        encounter_deck_discards(events),
        state.encounter_discard,
        "one discard event per miss, in dig order",
    );
    assert!(state.encounter_deck.is_empty());
    assert!(
        state.enemies.is_empty(),
        "no Ghoul to draw → nothing spawns"
    );
}
