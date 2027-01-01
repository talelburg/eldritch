//! Encounter draws tested with probes: surge, whatever drew the surging card,
//! and a Revelation that suspends **directly** into a choice.
//!
//! The rest of the Mythos-phase group runs against real Core Set cards in
//! `mythos_phase.rs`. The probes are declared inline here (ADR 0016: a probe
//! card is test-local, and belongs in the file that reads it), on a
//! [`MockRegistry`] over the corpus, so real cards draw them.
//!
//! `glossary/Surge.md`: *"After drawing and resolving an encounter with the
//! surge keyword, an investigator must draw another card from the encounter
//! deck."*
//!
//! The real cards, with their text (`data/arkhamdb-snapshot/pack/core/`):
//! - Drawn to the Flame 01064: *"Draw the top card of the encounter deck. Then,
//!   discover 2 clues at your location."*
//! - Ward of Protection 01065: *"Fast. Play when you draw a non-weakness
//!   treachery card. Cancel that card's revelation effect. Then, take 1
//!   horror."*
//! - Mysterious Chanting 01171: *"… If there are no \[\[Cultist\]\] enemies in
//!   play, search the encounter deck and discard pile for a \[\[Cultist\]\]
//!   enemy and draw it. Shuffle the encounter deck."*
//! - Paranoia 01097, a weakness: *"**Revelation** - Discard all your
//!   resources."*
//!
//! # Why each probe is not a real card
//!
//! **The surge probes.** No card that prints Surge has a module. The surge
//! treachery differs from the plain one only in its `surge` flag, which is what
//! the tests ask about, so whatever else a real Surge card does would only get
//! in the way (ADR 0016). The others each add the one thing their test is
//! about: a weakness, a spawn choice, an engagement tie, lethal damage, a
//! resolution point.
//!
//! **The choice Revelation.** No implemented card has a
//! top-level choice Revelation. The nearest is Crypt Chill 01167 —
//! *"**Revelation** - Test \[willpower\] (4). If you fail, choose and discard 1
//! asset you control (if you cannot, take 2 damage instead)."* — whose choice
//! sits *under* a skill test, and stripping that wrapper is the entire point of
//! the probe: a choice-only Revelation's disposal has to wait out the pick with
//! no skill-test teardown to run it, which the `EncounterCard` frame does. A
//! real card that reaches that case would have to be a card the game does not
//! print.
//!
//! [MockRegistry]: game_core::test_support::MockRegistry

use card_dsl::card_data::{
    CardCode, CardKind, CardMetadata, CardType, HealthValue, Prey, Spawn, SpawnLocation,
    WeaknessKind,
};
use card_dsl::dsl::{self, Ability, InvestigatorTarget};
use cards::generated::traits::CULTIST;
use cards::impls::{drawn_to_the_flame, mysterious_chanting, paranoia, ward_of_protection};
use cards::TEST_REGISTRY;
use game_core::action::RosterEntry;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx, OptionTarget, PromptNature, Registries};
use game_core::event::Event;
use game_core::scenario::{ResolutionId, ScenarioEnding};
use game_core::state::{
    AbilitySource, ChaosBag, ChaosToken, GameState, GameStateBuilder, InvestigatorId, LocationId,
    Phase, Status,
};
use game_core::test_support::{
    self, seat, BoardLookup as _, MockRegistry, Seat, TestSession, TEST_INV, TEST_SCENARIOS,
};
use game_core::{assert_event, assert_event_sequence};
use std::sync::LazyLock;

const INV1: InvestigatorId = InvestigatorId(1);
const INV2: InvestigatorId = InvestigatorId(2);
/// The probe location's id, and the roster's starting location.
const HERE: LocationId = LocationId(10);
/// Two more locations, for a board with somewhere else for an enemy to spawn.
const ATTIC: LocationId = LocationId(11);
const CELLAR: LocationId = LocationId(12);

/// Probe: a treachery whose Revelation is a bare *"You gain 1 resource"* — the
/// engine primitive "a Revelation that resolves inline and discards", with
/// nothing else attached that a draw-ordering assertion could pick up.
const PROBE_TREACHERY: &str = "_mpp_treachery";

/// Probe: the same Revelation with `surge: true`. The load-bearing difference
/// is the metadata bit, which drives the re-draw in the per-card sub-sequence
/// (`glossary/Surge.md`). The module docs say why it is a probe.
const PROBE_SURGE_TREACHERY: &str = "_mpp_surge_treachery";

/// Probe: a treachery whose Revelation is a top-level `Effect::ChooseOne`
/// (gain 2 vs. gain 5 resources) — a Revelation that suspends *directly* into a
/// choice rather than under a skill test.
const PROBE_CHOICE_TREACHERY: &str = "_mpp_choice_treachery";

/// Probe: the surge treachery as a weakness, for a player's deck.
const PROBE_SURGE_WEAKNESS: &str = "_mpp_surge_weakness";

/// Probe: a Cultist enemy with surge that spawns at any empty location.
const PROBE_SURGE_ENEMY: &str = "_mpp_surge_enemy";

/// Probe: an enemy with surge that spawns at [`HERE`], by its name.
const PROBE_SURGE_ENEMY_HERE: &str = "_mpp_surge_enemy_here";

/// Probe: a treachery with surge whose Revelation deals its drawer 8 damage, a
/// stock investigator's whole health.
const PROBE_LETHAL_SURGE: &str = "_mpp_lethal_surge";

/// Probe: a treachery with surge whose Revelation reaches Resolution 1.
const PROBE_ENDING_SURGE: &str = "_mpp_ending_surge";

/// The tag of [`draw_then_place_doom`].
const DRAW_THEN_PLACE_DOOM: &str = "_mpp:draw-then-place-doom";

/// The probe location the roster is seated at.
const PROBE_LOCATION: &str = "_mpp_location";

/// The name of [`HERE`] on the boards [`drawing`] stages.
const HERE_NAME: &str = "Probe Location";

/// The metadata of an enemy with surge and no prey that spawns at `spawn`.
fn surge_enemy_metadata(code: &str, name: &str, spawn: SpawnLocation) -> CardMetadata {
    test_support::test_card_metadata(
        code,
        name,
        CardKind::Enemy {
            fight: 1,
            evade: 1,
            damage: 1,
            horror: 0,
            health: Some(HealthValue::Fixed(1)),
            victory: None,
            spawn: Some(Spawn { location: spawn }),
            surge: true,
            peril: false,
            hunter: false,
            retaliate: false,
            prey: Prey::Default,
            quantity: 1,
        },
    )
}

/// Has the controller draw the top card of the encounter deck, then places 1
/// doom on the agenda: a native with work after its draw.
fn draw_then_place_doom(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    let code = cx
        .take_encounter_top()
        .expect("the test stages a card to draw");
    let drawn = cx.resolve_encounter_card(ctx.controller, code);
    cx.place_doom(AbilitySource::Agenda, 1);
    drawn
}

fn gain_one_revelation() -> Vec<Ability> {
    dsl::abilities![dsl::revelation(dsl::gain_resources(
        InvestigatorTarget::You,
        1,
    ))]
}

fn choice_revelation() -> Vec<Ability> {
    dsl::abilities![dsl::revelation(dsl::choose_one([
        (
            "Gain 2 resources",
            dsl::gain_resources(InvestigatorTarget::You, 2),
        ),
        (
            "Gain 5 resources",
            dsl::gain_resources(InvestigatorTarget::You, 5),
        ),
    ]))]
}

/// The board every test starts from: one probe location and a +0 chaos bag.
/// No investigators — callers supply the roster to
/// `seat_roster`. No act or agenda deck: nothing
/// here discovers a clue or places doom.
fn board() -> GameState {
    let location = test_support::location(HERE).code(PROBE_LOCATION);

    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(location)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .build()
}

/// Seed the encounter deck in draw order (top of deck = index 0), replacing
/// whatever is there.
fn with_encounter_deck(state: &mut GameState, codes: &[&str]) {
    state.encounter_deck = codes.iter().map(|c| CardCode::new(*c)).collect();
}

/// Seat `seats` test investigators through `seat_roster`, keep every opening
/// hand at the mulligan, and end every turn, the lead choosing them in seat
/// order while two or more are waiting. The last `EndTurn` ticks through
/// Investigation → Enemy → Upkeep into Mythos (round 2), pausing with the
/// encounter-draw cursor on inv1.
fn at_mythos_draw(seats: usize) -> TestSession {
    // Seating refuses one investigator twice, so the seats after the first
    // are `test_inv(2)`, `test_inv(3)`, ….
    let roster: Vec<RosterEntry> = std::iter::once(CardCode::new(TEST_INV))
        .chain((2..).map(test_support::test_inv))
        .take(seats)
        .map(|investigator| RosterEntry {
            investigator,
            deck: vec![],
        })
        .collect();
    let session = test_support::seat_roster(board(), Some(HERE), &roster, registries(), None);
    let in_seat_order = (1..).map(InvestigatorId).take(seats);
    in_seat_order
        .enumerate()
        .fold(session, |s, (turns_taken, investigator)| {
            let waiting = seats - turns_taken;
            let s = if waiting >= 2 {
                s.choose_turn(investigator)
            } else {
                s
            };
            s.take(&TurnAction::EndTurn)
        })
}

/// [`at_mythos_draw`] with the encounter deck then seeded to `codes`. The draw
/// prompt does not depend on the deck, so it stands.
fn at_mythos_draw_of(seats: usize, codes: &[&str]) -> TestSession {
    at_mythos_draw(seats).edit_state(|state| with_encounter_deck(state, codes))
}

// ------------------------------------------------------------------
// Surge chain
// ------------------------------------------------------------------

/// This module's mock, built once on first use.
fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(test_support::test_treachery_card(
                PROBE_TREACHERY,
                "Probe Treachery",
                "Revelation - You gain 1 resource. (Probe; not a printed card.)",
                false,
            ))
            .with_abilities(PROBE_TREACHERY, gain_one_revelation)
            .with_card(test_support::test_treachery_card(
                PROBE_SURGE_TREACHERY,
                "Probe Surge Treachery",
                "Revelation - You gain 1 resource. Surge. (Probe; not a printed card.)",
                true,
            ))
            .with_abilities(PROBE_SURGE_TREACHERY, gain_one_revelation)
            .with_card(test_support::test_treachery_card(
                PROBE_CHOICE_TREACHERY,
                "Probe Choice Treachery",
                "Revelation - Choose one: gain 2 resources; or gain 5 resources. \
                 (Probe; not a printed card.)",
                false,
            ))
            .with_abilities(PROBE_CHOICE_TREACHERY, choice_revelation)
            .with_card(CardMetadata {
                weakness: Some(WeaknessKind::Other),
                ..test_support::test_treachery_card(
                    PROBE_SURGE_WEAKNESS,
                    "Probe Surge Weakness",
                    "Revelation - You gain 1 resource. Surge. (Probe; not a printed card.)",
                    true,
                )
            })
            .with_abilities(PROBE_SURGE_WEAKNESS, gain_one_revelation)
            .with_card(CardMetadata {
                traits: vec![CULTIST.to_owned()],
                ..surge_enemy_metadata(
                    PROBE_SURGE_ENEMY,
                    "Probe Surge Enemy",
                    SpawnLocation::AnyEmptyLocation,
                )
            })
            .with_card(surge_enemy_metadata(
                PROBE_SURGE_ENEMY_HERE,
                "Probe Surge Enemy Here",
                SpawnLocation::Named(HERE_NAME.to_owned()),
            ))
            .with_card(test_support::test_treachery_card(
                PROBE_LETHAL_SURGE,
                "Probe Lethal Surge",
                "Revelation - Take 8 damage. Surge. (Probe; not a printed card.)",
                true,
            ))
            .with_abilities(PROBE_LETHAL_SURGE, || {
                dsl::abilities![dsl::revelation(dsl::deal_damage(
                    InvestigatorTarget::You,
                    8u8
                ))]
            })
            .with_card(test_support::test_treachery_card(
                PROBE_ENDING_SURGE,
                "Probe Ending Surge",
                "Revelation - (→R1). Surge. (Probe; not a printed card.)",
                true,
            ))
            .with_abilities(PROBE_ENDING_SURGE, || {
                dsl::abilities![dsl::revelation(dsl::reach_resolution(1))]
            })
            .with_native_effect(DRAW_THEN_PLACE_DOOM, draw_then_place_doom)
            .over(&TEST_REGISTRY),
        scenarios: &TEST_SCENARIOS,
    });
    *REGISTRIES
}

#[test]
fn mythos_phase_surge_chains_into_next_card() {
    // Surge treachery on top, plain treachery below.
    let drawing = at_mythos_draw_of(1, &[PROBE_SURGE_TREACHERY, PROBE_TREACHERY]);
    assert_eq!(drawing.state().phase, Phase::Mythos);

    let session = drawing.confirm();

    session.assert_at_turn_menu(INV1);
    let state = session.state();
    assert!(
        state.encounter_deck.is_empty(),
        "both cards consumed by surge chain"
    );
    assert_eq!(
        state.encounter_discard.len(),
        2,
        "both treacheries must be in discard after surge chain",
    );
    assert_eq!(state.phase, Phase::Investigation);

    // Both cards were revealed; surge treachery first.
    assert_event_sequence!(
        session.finish().events,
        Event::CardRevealed { code, .. }
            if *code == CardCode::new(PROBE_SURGE_TREACHERY),
        Event::CardRevealed { code, .. }
            if *code == CardCode::new(PROBE_TREACHERY),
    );
}

// ------------------------------------------------------------------
// Multi-investigator surge isolation
// ------------------------------------------------------------------

#[test]
fn mythos_phase_multi_investigator_surge_does_not_spill() {
    // Verifies that a surge in inv1's draw chain resolves entirely within
    // inv1's encounter draw — consuming two cards from the shared encounter
    // deck — without disrupting inv2's subsequent draw.
    //
    // Encounter deck (top → bottom):
    //   [PROBE_SURGE_TREACHERY, PROBE_TREACHERY, PROBE_TREACHERY]
    //
    // Drive: seat_roster → mulligans → EndTurn(inv1) → EndTurn(inv2)
    //        → draw (inv1) → draw (inv2)
    //
    // Expected:
    //   - inv1's draw: draws the surge treachery, which
    //     triggers an immediate chain-draw of the next card (plain
    //     treachery). Both cards resolve, 2× CardRevealed, discard grows
    //     by 2. Still Mythos after; the cursor sits on inv2.
    //   - inv2's draw: draws the third card (plain treachery),
    //     1× CardRevealed, discard grows by 1 more (3 total).
    //     Phase transitions to Investigation; the cursor clears.
    let drawing = at_mythos_draw_of(
        2,
        &[PROBE_SURGE_TREACHERY, PROBE_TREACHERY, PROBE_TREACHERY],
    );

    assert_eq!(drawing.state().phase, Phase::Mythos);
    assert_eq!(
        drawing.state().current_encounter_drawer(),
        Some(INV1),
        "inv1 draws first"
    );

    // inv1 draws: surge chain pulls TWO cards (surge + plain treachery), then
    // the loop re-prompts inv2.
    let second = drawing.confirm();
    second.assert_at_encounter_draw();
    // The surge chain resolves within inv1's single draw; still Mythos
    // because inv2 still needs to draw.
    assert_eq!(second.state().phase, Phase::Mythos);
    assert_eq!(
        second.state().current_encounter_drawer(),
        Some(INV2),
        "cursor advances to inv2 after inv1's chain completes"
    );
    assert_eq!(
        second.state().encounter_discard.len(),
        2,
        "surge + plain treachery both discarded after inv1's chain"
    );
    assert_eq!(
        second.state().encounter_deck.len(),
        1,
        "one card remains for inv2"
    );
    // Both cards emitted CardRevealed attributed to inv1.
    assert_event!(
        second.events(),
        Event::CardRevealed { investigator, code, .. }
            if *investigator == INV1
                && *code == CardCode::new(PROBE_SURGE_TREACHERY)
    );
    assert_event!(
        second.events(),
        Event::CardRevealed { investigator, code, .. }
            if *investigator == INV1
                && *code == CardCode::new(PROBE_TREACHERY)
    );

    // inv2 draws: one plain treachery, no surge.
    let done = second.confirm().choose_turn(INV1);
    done.assert_at_turn_menu(INV1);
    assert_eq!(done.state().phase, Phase::Investigation);
    assert_eq!(done.state().current_encounter_drawer(), None);
    assert!(done.state().encounter_deck.is_empty());
    assert_eq!(
        done.state().encounter_discard.len(),
        3,
        "all three cards in discard after both investigators draw"
    );
    assert_event!(
        done.events(),
        Event::CardRevealed { investigator, code, .. }
            if *investigator == INV2
                && *code == CardCode::new(PROBE_TREACHERY)
    );
}

// ------------------------------------------------------------------
// Revelation suspending directly into a choice
// ------------------------------------------------------------------

#[test]
fn revelation_suspending_into_a_choice_discards_after_the_pick() {
    let drawing = at_mythos_draw_of(1, &[PROBE_CHOICE_TREACHERY]);

    // Confirm the draw → the Revelation's ChooseOne suspends for the pick.
    let drawn = drawing.confirm();
    assert_eq!(
        drawn.prompt().nature,
        PromptNature::Decision,
        "the Revelation choice suspends, got {:?}",
        drawn.prompt(),
    );
    let res_before = drawn.state().investigators[&INV1].resources;
    // The card was revealed as a treachery on the way in.
    assert_event!(
        drawn.events(),
        Event::CardRevealed { investigator, code, card_type }
            if *investigator == INV1
                && *code == CardCode::new(PROBE_CHOICE_TREACHERY)
                && *card_type == CardType::Treachery
    );

    // Pick branch 0 (gain 2 resources). The choice resolves, and the framework
    // disposes of the treachery to encounter_discard.
    let resolved = drawn.pick_nth(0);
    assert_eq!(
        resolved.state().investigators[&INV1].resources,
        res_before + 2,
        "branch 0 granted 2 resources",
    );
    assert!(
        resolved
            .state()
            .encounter_discard
            .contains(&CardCode::new(PROBE_CHOICE_TREACHERY)),
        "the treachery discards once its directly-suspended choice resolves",
    );
}

// ------------------------------------------------------------------
// Surge outside the Mythos draw
// ------------------------------------------------------------------

/// `drawer`'s open turn at the probe location, which has 3 clues, with
/// `encounter` as the encounter deck, top first.
fn turn_of(drawer: Seat, encounter: &[&str]) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_location(test_support::location(HERE).code(PROBE_LOCATION).clues(3))
        .with_seat(drawer.at(HERE))
        .open_turn(INV1)
        .with_encounter_deck(encounter.iter().copied())
}

/// Mythos step 1.4 at the probe location, `seats` each to draw in turn from
/// `encounter`, top first.
fn drawing<const N: usize>(seats: [Seat; N], encounter: &[&str]) -> GameStateBuilder {
    seats
        .into_iter()
        .map(|seat| seat.at(HERE))
        .fold(
            GameStateBuilder::new().with_registries(registries()),
            GameStateBuilder::with_seat,
        )
        .with_location(
            test_support::location(HERE)
                .code(PROBE_LOCATION)
                .name(HERE_NAME),
        )
        .at_encounter_draw((1..).map(InvestigatorId).take(N))
        .with_encounter_deck(encounter.iter().copied())
}

/// The encounter cards and weaknesses revealed so far, in order, each with its
/// drawer.
fn revealed(session: &TestSession) -> Vec<(InvestigatorId, &str)> {
    session
        .events()
        .iter()
        .filter_map(|event| match event {
            Event::CardRevealed {
                investigator, code, ..
            } => Some((*investigator, code.as_str())),
            _ => None,
        })
        .collect()
}

/// <https://arkhamdb.com/card/01064>: *"Resolve any keywords and
/// **Revelation** abilities on the encounter card before discovering clues."*
#[test]
fn drawn_to_the_flame_resolves_the_surge_draw_before_discovering_clues() {
    let session = turn_of(
        seat(1).hand([drawn_to_the_flame::CODE]),
        &[PROBE_SURGE_TREACHERY, PROBE_TREACHERY],
    )
    .session()
    .play(INV1, drawn_to_the_flame::CODE);

    session.assert_at_turn_menu(INV1);
    assert_event_sequence!(
        session.events(),
        Event::CardRevealed { code, .. } if code.as_str() == PROBE_SURGE_TREACHERY,
        Event::CardDiscarded { code, .. } if code.as_str() == PROBE_SURGE_TREACHERY,
        Event::CardRevealed { code, .. } if code.as_str() == PROBE_TREACHERY,
        Event::CardDiscarded { code, .. } if code.as_str() == PROBE_TREACHERY,
        Event::CluesDiscovered { investigator, count: 2 } if *investigator == INV1,
    );
}

/// An enemy found by a search is drawn like any other card, so its surge draws
/// from the deck the search has shuffled. Mysterious Chanting, still resolving
/// beneath, is disposed of last.
#[test]
fn a_surging_enemy_a_search_finds_makes_its_drawer_draw_again() {
    let session = drawing(
        [seat(1)],
        &[
            mysterious_chanting::CODE.as_str(),
            PROBE_TREACHERY,
            PROBE_SURGE_ENEMY,
        ],
    )
    .with_location(test_support::location(ATTIC))
    .session()
    .confirm();

    session.assert_at_turn_menu(INV1);
    assert_eq!(
        revealed(&session),
        [
            (INV1, mysterious_chanting::CODE.as_str()),
            (INV1, PROBE_SURGE_ENEMY),
            (INV1, PROBE_TREACHERY),
        ]
    );
    let state = session.state();
    assert_eq!(state.sole_enemy().current_location, Some(ATTIC));
    assert_eq!(
        state.encounter_discard,
        [PROBE_TREACHERY.into(), mysterious_chanting::CODE]
    );
}

/// The surge draw is part of a native's draw too: what the native does next
/// waits for both cards.
#[test]
fn what_a_native_does_after_its_draw_waits_for_the_surge_draw() {
    let session = turn_of(seat(1), &[PROBE_SURGE_TREACHERY, PROBE_TREACHERY])
        .with_agenda_deck([test_support::agenda("_mpp_agenda", 9)])
        .session()
        .resolve(INV1, &dsl::native(DRAW_THEN_PLACE_DOOM));

    session.assert_at_turn_menu(INV1);
    assert_event_sequence!(
        session.events(),
        Event::CardDiscarded { code, .. } if code.as_str() == PROBE_SURGE_TREACHERY,
        Event::CardDiscarded { code, .. } if code.as_str() == PROBE_TREACHERY,
        Event::DoomPlaced { .. },
    );
}

/// The draw is from the encounter deck though the weakness came from the
/// player's, and it comes before the other weakness drawn beside it.
/// `glossary/Weakness.md`: *"resolve that card as if it were just drawn from the
/// encounter deck."*
#[test]
fn a_surging_weakness_draws_an_encounter_card_before_the_next_weakness() {
    let paranoia = paranoia::CODE;
    let session = turn_of(
        seat(1).deck([PROBE_SURGE_WEAKNESS.into(), paranoia.clone()]),
        &[PROBE_TREACHERY],
    )
    .session()
    .resolve(INV1, &dsl::draw_cards(InvestigatorTarget::You, 2_u8))
    .pick(OptionTarget::HandCard {
        investigator: INV1,
        hand_index: 0,
    });

    session.assert_at_turn_menu(INV1);
    assert_eq!(
        revealed(&session),
        [
            (INV1, PROBE_SURGE_WEAKNESS),
            (INV1, PROBE_TREACHERY),
            (INV1, paranoia.as_str()),
        ]
    );
    let state = session.state();
    assert_eq!(state.encounter_discard, [PROBE_TREACHERY.into()]);
    assert_eq!(
        state.investigators[&INV1].discard,
        [PROBE_SURGE_WEAKNESS.into(), paranoia]
    );
}

/// `Appendix_II_Timing_and_Gameplay.md` step 1.4 has the spawn at *"4."* and
/// surge at *"5."*.
#[test]
fn a_surging_enemys_spawn_choice_is_made_before_the_next_card_is_drawn() {
    let asked = drawing([seat(1)], &[PROBE_SURGE_ENEMY, PROBE_TREACHERY])
        .with_location(test_support::location(ATTIC))
        .with_location(test_support::location(CELLAR))
        .session()
        .confirm();

    assert_eq!(asked.offered_at(&OptionTarget::Location(CELLAR)), 1);
    assert_eq!(asked.state().encounter_deck.len(), 1);
    assert_eq!(
        asked.state().resolving_encounter_card(),
        Some(&PROBE_SURGE_ENEMY.into()),
        "it is still the card resolving"
    );

    let session = asked.pick(OptionTarget::Location(CELLAR));
    session.assert_at_turn_menu(INV1);
    assert_eq!(session.state().sole_enemy().current_location, Some(CELLAR));
    assert_event_sequence!(
        session.events(),
        Event::EnemySpawned { location: CELLAR, .. },
        Event::CardRevealed { code, .. } if code.as_str() == PROBE_TREACHERY,
    );
}

/// Both investigators stand where the enemy spawns, and it has no prey to tell
/// them apart, so the lead picks whom it engages as part of its spawn, *"4."* of
/// step 1.4, before the *"5."* of its surge.
#[test]
fn a_surging_enemys_engagement_tie_is_settled_before_the_next_card_is_drawn() {
    let asked = drawing(
        [seat(1), seat(2)],
        &[PROBE_SURGE_ENEMY_HERE, PROBE_TREACHERY],
    )
    .session()
    .confirm();

    asked.assert_lead_asked_between(INV1, &[INV1, INV2]);
    assert_eq!(revealed(&asked), [(INV1, PROBE_SURGE_ENEMY_HERE)]);
    assert_eq!(asked.state().encounter_deck, [PROBE_TREACHERY.into()]);

    let engaged = asked.state().investigators[&INV2].card_anchor();
    let session = asked.pick(engaged);
    session.assert_at_encounter_draw();
    assert_eq!(session.state().current_encounter_drawer(), Some(INV2));
    assert_event_sequence!(
        session.events(),
        Event::EnemyEngaged { investigator: INV2, .. },
        Event::CardRevealed { investigator: INV1, code, .. } if code.as_str() == PROBE_TREACHERY,
    );
}

/// Ward cancels *"that card's revelation effect"*, and surge is a keyword, not
/// part of it.
#[test]
fn a_surging_treachery_ward_of_protection_cancels_still_draws_again() {
    let session = drawing(
        [seat(1).hand([ward_of_protection::CODE]).resources(5)],
        &[PROBE_SURGE_TREACHERY, PROBE_TREACHERY],
    )
    .session()
    .confirm()
    .pick(OptionTarget::HandCardByCode {
        investigator: INV1,
        code: ward_of_protection::CODE,
    });

    session.assert_at_turn_menu(INV1);
    assert_eq!(
        revealed(&session),
        [(INV1, PROBE_SURGE_TREACHERY), (INV1, PROBE_TREACHERY)]
    );
    let drawer = &session.state().investigators[&INV1];
    assert_eq!(drawer.horror(), 1);
    assert_eq!(
        drawer.resources,
        5 - 1 + 1,
        "Ward's cost, and only the second card's Revelation"
    );
}

/// `glossary/Elimination.md`: *"The only manner in which eliminated
/// investigators interact with the game is when establishing "per investigator"
/// values"*.
#[test]
fn a_drawer_a_surging_card_defeats_draws_nothing_more_and_the_next_one_draws() {
    let defeated = drawing([seat(1), seat(2)], &[PROBE_LETHAL_SURGE, PROBE_TREACHERY])
        .session()
        .confirm();

    defeated.assert_at_encounter_draw();
    let state = defeated.state();
    assert_eq!(state.investigators[&INV1].status, Status::Defeated);
    assert_eq!(state.current_encounter_drawer(), Some(INV2));
    assert_eq!(state.encounter_deck, [PROBE_TREACHERY.into()]);

    let session = defeated.confirm();
    session.assert_at_turn_menu(INV2);
    assert_eq!(
        revealed(&session),
        [(INV1, PROBE_LETHAL_SURGE), (INV2, PROBE_TREACHERY)]
    );
}

/// ADR 0004: the card is a resolution under way and completes, and the draw its
/// surge owes is cancelled.
#[test]
fn a_surging_card_that_ends_the_scenario_is_discarded_and_draws_nothing() {
    let session = drawing([seat(1)], &[PROBE_ENDING_SURGE, PROBE_TREACHERY])
        .session()
        .confirm();

    let state = session.state();
    assert_eq!(
        state.ending,
        Some(ScenarioEnding::Resolution(ResolutionId::new(1)))
    );
    assert_eq!(state.encounter_discard, [PROBE_ENDING_SURGE.into()]);
    assert_eq!(state.encounter_deck, [PROBE_TREACHERY.into()]);
}

/// The enemy leaves nothing in the deck or its discard for its surge to draw.
#[test]
fn a_surge_with_no_encounter_card_left_draws_nothing() {
    let session = drawing([seat(1)], &[PROBE_SURGE_ENEMY])
        .with_location(test_support::location(ATTIC))
        .session()
        .confirm();

    session.assert_at_turn_menu(INV1);
    assert_eq!(session.state().sole_enemy().current_location, Some(ATTIC));
    assert_eq!(revealed(&session), [(INV1, PROBE_SURGE_ENEMY)]);
}

/// Each treachery is discarded before the next draw reshuffles the discard, so
/// an encounter deck of nothing but surging treacheries never runs out. That is
/// broken card data, and it is refused rather than drawn from forever.
#[test]
fn a_deck_of_nothing_but_surging_treacheries_is_rejected() {
    let reason = drawing([seat(1)], &[PROBE_SURGE_TREACHERY])
        .session()
        .assert_rejects(TestSession::confirm);

    assert!(reason.contains("surged 64 times"), "{reason}");
}

/// Each card of a chain pauses to be shown, and the state names the card whose
/// surge drew it, one back.
#[test]
fn a_card_a_surge_drew_is_shown_with_the_card_that_surged() {
    let first = drawing(
        [seat(1)],
        &[PROBE_SURGE_TREACHERY, PROBE_SURGE_ENEMY, PROBE_TREACHERY],
    )
    .with_location(test_support::location(ATTIC))
    .with_interactive_acknowledge(true)
    .session()
    .confirm();
    assert_shown(&first, PROBE_SURGE_TREACHERY, None);

    let second = first.pick(OptionTarget::DrawnEncounterCard);
    assert_shown(&second, PROBE_SURGE_ENEMY, Some(PROBE_SURGE_TREACHERY));

    let third = second.pick(OptionTarget::DrawnEncounterCard);
    assert_shown(&third, PROBE_TREACHERY, Some(PROBE_SURGE_ENEMY));

    let done = third.pick(OptionTarget::DrawnEncounterCard);
    done.assert_at_turn_menu(INV1);
    assert_eq!(done.state().resolving_encounter_card(), None);
    assert_eq!(done.state().surged_from(), None);
}

/// `session` rests at the pause on `card`, which `surged_from`'s surge drew.
#[track_caller]
fn assert_shown(session: &TestSession, card: &str, surged_from: Option<&str>) {
    session.assert_at_drawn_card(INV1, card);
    assert_eq!(
        session.state().surged_from().map(CardCode::as_str),
        surged_from
    );
}
