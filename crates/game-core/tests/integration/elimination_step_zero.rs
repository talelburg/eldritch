//! Regression for #638: Rules Reference p.10 Elimination **step 0** fires an
//! eliminated investigator's weaknesses' game-end abilities.
//!
//! These pin the scan's scoping, against a mock `CardRegistry`.
//!
//! > 0. For the purpose of resolving weakness cards, the game has ended for the
//! >    eliminated investigator. Trigger any "when the game ends" abilities on
//! >    each weakness the eliminated investigator owns that is in play. Then,
//! >    remove those weaknesses from the game.
//!
//! The corpus consumer (Cover Up 01007) is covered end-to-end in
//! `crates/cards/tests/integration/elimination_teardown.rs`. What *cannot* be covered there
//! is the negative half of the scoping: no in-scope non-weakness card carries a
//! `GameEnd` forced ability, so proving the weakness filter does real work needs
//! a synthetic card that is identical to the weakness in every respect except
//! `CardMetadata::weakness`. Hence a mock registry.
//!
//! Every elimination here is a defeat by damage, which gives 1 physical trauma
//! of its own, so a test tells the weakness's trauma by its kind: mental.
//!
//! Follows the idiom of `forced_triggers.rs` / `native_effect.rs`.

use std::sync::LazyLock;

use card_dsl::card_data::{CardKind, CardMetadata, WeaknessKind};
use card_dsl::dsl::{self, Ability, EventPattern, EventTiming};
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{ApplyResult, EngineOutcome, NativeCx, Registries};
use game_core::event::{Event, TraumaKind};
use game_core::scenario::ScenarioRegistry;
use game_core::state::{
    Continuation, GameState, GameStateBuilder, InvestigatorId, LocationId, Status,
};
use game_core::test_support::{
    self, clues, seat, BoardLookup as _, MockRegistry, Seat, TestSession,
};
use game_core::{assert_event, assert_no_event};

/// A player-owned **weakness** in the threat area carrying a `GameEnd` forced
/// ability — the Cover Up 01007 shape, reduced to what step 0 keys off.
const WEAKNESS: &str = "test-weakness-game-end";

/// The same card in every respect **except** `weakness: None`: same zone, same
/// controller, same `GameEnd` forced ability, same native tag. The control that
/// makes the weakness filter falsifiable.
const NOT_A_WEAKNESS: &str = "test-asset-game-end";

/// The weakness shape the real corpus now has: a `GameEnd` forced declared in
/// the **`when` cell**, as Cover Up 01007 declares it. `EliminationGameEnd` is a
/// coordinator-owned bare milestone, so this cell is walked here rather than
/// rejected — and the fork that decides whether
/// elimination needs its frame at all has to scan every cell to find it.
const WEAKNESS_WHEN_CELL: &str = "test-weakness-game-end-when";

/// Native tag shared by all three mock cards: emit a mental-trauma event iff the
/// firing instance still holds clues. A direct port of Cover Up's `trauma`, and
/// deliberately clue-gated — reading the source instance is what proves the
/// ability fired *while the card was still in play*, i.e. before step 1 removed
/// it.
const TRAUMA_TAG: &str = "test:game-end-trauma";

fn metadata(code: &'static str, weakness: bool) -> CardMetadata {
    CardMetadata {
        code: code.into(),
        name: code.to_owned(),
        traits: vec![],
        text: None,
        back_name: None,
        back_text: None,
        pack_code: "_test".to_owned(),
        weakness: weakness.then_some(WeaknessKind::Other),
        kind: CardKind::Treachery {
            surge: false,
            peril: false,
            quantity: 1,
        },
    }
}

/// The `GameEnd` forced every mock card here prints, in `cell`.
fn game_end_trauma(cell: EventTiming) -> Vec<Ability> {
    vec![dsl::forced_on_event(
        EventPattern::GameEnd,
        cell,
        dsl::native(TRAUMA_TAG),
    )]
}

/// "If there are any clues on it: you suffer 1 mental trauma."
fn trauma(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    let Some(source) = ctx.source_instance() else {
        return EngineOutcome::Rejected {
            reason: "test trauma: no source instance".into(),
        };
    };
    let has_clues = cx
        .state()
        .investigators
        .get(&ctx.controller)
        .is_some_and(|inv| {
            inv.controlled_card_instances()
                .any(|c| c.instance_id == source && c.clues > 0)
        });
    if has_clues {
        cx.suffer_trauma(ctx.controller, TraumaKind::Mental, 1);
    }
    EngineOutcome::Done
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        // `TEST_INV` rides `build`'s base, `TEST_REGISTRY`, so
        // `max_health()` resolves for the fixture investigator.
        cards: MockRegistry::new()
            .with_card(metadata(WEAKNESS, true))
            .with_card(metadata(WEAKNESS_WHEN_CELL, true))
            .with_card(metadata(NOT_A_WEAKNESS, false))
            .with_abilities(WEAKNESS, || game_end_trauma(EventTiming::After))
            .with_abilities(NOT_A_WEAKNESS, || game_end_trauma(EventTiming::After))
            .with_abilities(WEAKNESS_WHEN_CELL, || game_end_trauma(EventTiming::When))
            .with_native_effect(TRAUMA_TAG, trauma)
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

/// One investigator at a location on their open turn, holding `code` (with
/// `clues` clues on it) in the given zone. `TEST_INV` capacity is 8/8, so 8
/// damage is lethal.
///
/// A weakness is its bearer's (`glossary/Weakness.md`: *"The bearer of a
/// weakness is the investigator who started the game with the weakness in his
/// or her deck or play area."*); every other threat-area card here is the
/// encounter deck's — the owner the seat gives each by its printed card.
fn board(code: &str, clues_on_card: u8, in_threat_area: bool) -> GameState {
    board_seated(seat(1), code, clues_on_card, in_threat_area).build()
}

/// [`board`] unbuilt, with the investigator seated as `seated`.
fn board_seated(
    seated: Seat,
    code: &str,
    clues_on_card: u8,
    in_threat_area: bool,
) -> GameStateBuilder {
    let card = (code, clues(clues_on_card));
    let seated = seated.at(HERE);
    let seated = if in_threat_area {
        seated.threat_area([card])
    } else {
        seated.in_play([card])
    };
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seated)
        .with_location(test_support::location(HERE))
        .open_turn(INV)
}

#[test]
fn elimination_fires_an_owned_weaknesss_game_end_ability_before_removing_it() {
    // Step 0 in one assertion: the ability fires, and its clue-gated condition
    // saw the card still in play — so it ran *before* step 1's removal.
    let state = board(WEAKNESS, 3, true);
    let ApplyResult {
        state,
        events,
        outcome,
        ..
    } = TestSession::new(state, registries())
        .take_damage(INV, 8)
        .finish();

    assert_eq!(outcome, EngineOutcome::Done);
    assert_eq!(state.investigators[&INV].status, Status::Defeated);
    assert_event!(events, Event::TraumaSuffered {
        investigator, kind: TraumaKind::Mental, amount: 1
    } if *investigator == INV);

    // "Then, remove those weaknesses from the game."
    let inv = &state.investigators[&INV];
    assert!(
        inv.threat_area.is_empty(),
        "the weakness left the threat area"
    );
    assert!(
        inv.removed_from_game.iter().any(|c| c.as_str() == WEAKNESS),
        "removed from the game; removed = {:?}",
        inv.removed_from_game,
    );
}

#[test]
fn elimination_does_not_fire_a_non_weaknesss_game_end_ability() {
    // The acceptance criterion this file exists for. Identical card, identical
    // ability, identical zone — only `weakness: None` differs, and that alone
    // must keep it out of step 0's scan. The game has not ended for anyone else,
    // so a non-weakness card the eliminated investigator controls has no
    // game-end trigger point here.
    let state = board(NOT_A_WEAKNESS, 3, true);
    let ApplyResult {
        state,
        events,
        outcome,
        ..
    } = TestSession::new(state, registries())
        .take_damage(INV, 8)
        .finish();

    assert_eq!(outcome, EngineOutcome::Done);
    assert_eq!(state.investigators[&INV].status, Status::Defeated);
    assert_no_event!(
        events,
        Event::TraumaSuffered {
            kind: TraumaKind::Mental,
            ..
        }
    );
}

#[test]
fn elimination_fires_an_owned_weakness_held_outside_the_threat_area() {
    // Step 0 says "each weakness the eliminated investigator owns that is in
    // play", not "in the threat area" — a weakness among `cards_in_play` (a
    // weakness asset) fires too. Same scan, different zone.
    let state = board(WEAKNESS, 1, false);
    let ApplyResult { events, .. } = TestSession::new(state, registries())
        .take_damage(INV, 8)
        .finish();

    assert_event!(events, Event::TraumaSuffered { investigator, kind: TraumaKind::Mental, .. }
        if *investigator == INV);
}

#[test]
fn a_weakness_whose_condition_fails_gives_no_trauma() {
    // The ability fires either way; its own "if there are any clues" condition
    // is what decides. Keeps the positive tests honest about *why* they pass.
    let state = board(WEAKNESS, 0, true);
    let ApplyResult { state, events, .. } = TestSession::new(state, registries())
        .take_damage(INV, 8)
        .finish();

    assert_eq!(state.investigators[&INV].status, Status::Defeated);
    assert_no_event!(
        events,
        Event::TraumaSuffered {
            kind: TraumaKind::Mental,
            ..
        }
    );
}

#[test]
fn elimination_without_a_step_zero_ability_still_runs_its_steps() {
    // The other side of the fork in `apply_investigator_elimination`: with nothing
    // for step 0 to fire, elimination stays synchronous. Steps 1–6 must land
    // identically either way.
    let state = board_seated(seat(1).clues(2), "plain-card", 0, true).build();

    let ApplyResult {
        state,
        events,
        outcome,
        ..
    } = TestSession::new(state, registries())
        .take_damage(INV, 8)
        .finish();

    assert_eq!(outcome, EngineOutcome::Done);
    assert_eq!(state.investigators[&INV].status, Status::Defeated);
    assert_no_event!(
        events,
        Event::TraumaSuffered {
            kind: TraumaKind::Mental,
            ..
        }
    );
    // Step 2 still deposited the possessed clues at the location.
    assert_eq!(state.locations[&HERE].clues, 2);
    // No `Elimination` frame is pushed at all on this path. (The stack is not
    // empty: the solo death latches `ScenarioEnding::NoResolution`, which parks the
    // `ScenarioEnd` frame at the bottom for the apply boundary to finalize.)
    assert!(
        !state
            .continuations
            .iter()
            .any(|c| matches!(c, Continuation::Elimination(_))),
        "elimination stays synchronous with no step-0 ability; stack = {:?}",
        state.continuations,
    );
    // `plain-card` is the encounter deck's → step 4's encounter discard.
    assert_eq!(state.encounter_discard.len(), 1);
}

#[test]
fn interactive_elimination_acknowledges_step_zero_before_running_the_steps() {
    // `interactive_acknowledge` is the server's default (`session.rs`), so this
    // is the shape real play takes: step 0's lone forced hit pushes an
    // `AcknowledgeForced`, elimination *suspends* mid-sequence, and steps 1–6
    // run only once the player has acknowledged. The resumability the
    // `Elimination` frame exists for.
    let state = board_seated(seat(1), WEAKNESS, 3, true)
        .with_interactive_acknowledge(true)
        .build();
    let weakness = state.card(INV, WEAKNESS);
    let paused = TestSession::new(state, registries()).take_damage(INV, 8);

    // Step 0's forced acknowledge surfaces, anchored to the weakness.
    assert_eq!(
        paused.offered_at(&weakness),
        1,
        "step 0's forced acknowledge must surface; got {:?}",
        paused.prompt(),
    );
    assert_no_event!(
        paused.events(),
        Event::TraumaSuffered {
            kind: TraumaKind::Mental,
            ..
        }
    );
    // Mid-sequence: already eliminated, but step 1 has not run — the weakness is
    // still in play for its own ability to read.
    let inv = &paused.state().investigators[&INV];
    assert_eq!(inv.status, Status::Defeated, "status flips before step 0");
    assert!(
        inv.threat_area.iter().any(|c| c.code.as_str() == WEAKNESS),
        "the weakness is still in play while its ability is pending",
    );

    let done = paused.pick(weakness).finish();

    assert_event!(done.events, Event::TraumaSuffered {
        investigator, kind: TraumaKind::Mental, amount: 1
    } if *investigator == INV);
    let inv = &done.state.investigators[&INV];
    assert!(inv.threat_area.is_empty(), "steps 1–6 ran on resume");
    assert!(inv.removed_from_game.iter().any(|c| c.as_str() == WEAKNESS));
    assert!(
        !done
            .state
            .continuations
            .iter()
            .any(|c| matches!(c, Continuation::Elimination(_))),
        "no stranded elimination frame; stack = {:?}",
        done.state.continuations,
    );
}

/// Step 0's condition is a **bare milestone**, so its `when` cell is walked.
/// The unit-level counterpart of `GameEnd`'s cell walk in
/// `timing_resolve_step.rs`, on the point that scans the same
/// `EventPattern::GameEnd` declaration.
///
/// Two regressions fail this test, and neither announces itself the same way.
/// Put `EliminationGameEnd` back on the caller-owned arm and the elimination
/// **rejects**, because a caller-owned condition's `when` cell is not walked.
/// Leave `has_weakness_game_end_ability` scanning one hardcoded cell and the
/// ability is **silently dropped** instead: the fork takes its inline path and
/// step 1 removes the weakness unfired, with no reject to show for it. The
/// clue-gated trauma catches both, since it can only fire while the card is
/// still in play.
#[test]
fn elimination_fires_a_when_cell_weakness_ability() {
    let state = board(WEAKNESS_WHEN_CELL, 3, true);
    let ApplyResult {
        state,
        events,
        outcome,
        ..
    } = TestSession::new(state, registries())
        .take_damage(INV, 8)
        .finish();

    assert_eq!(
        outcome,
        EngineOutcome::Done,
        "the `when` cell is walked rather than rejecting the declaration"
    );
    assert_event!(events, Event::TraumaSuffered {
        investigator, kind: TraumaKind::Mental, amount: 1
    } if *investigator == INV);

    // Step 0's tail still runs: firing in an earlier cell does not skip it.
    let inv = &state.investigators[&INV];
    assert!(
        inv.threat_area.is_empty(),
        "the weakness left the threat area"
    );
    assert!(
        inv.removed_from_game
            .iter()
            .any(|c| c.as_str() == WEAKNESS_WHEN_CELL),
        "removed from the game; removed = {:?}",
        inv.removed_from_game,
    );
}
