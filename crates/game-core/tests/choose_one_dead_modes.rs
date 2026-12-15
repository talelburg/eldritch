//! Regression for #664: an [`Effect::ChooseOne`] offers only its **live**
//! modes, and one whose
//! modes are *all* dead is **skipped**, not rejected.
//!
//! The skip half needs a `ChooseOne` reached where no initiation gate has
//! already proved a branch live: a skill test whose `on_success` heals. A
//! `SkillTest` is never provably inert, so the test resolves, and only then
//! does the heal find nobody to heal. Rejecting there would unwind the whole
//! effect through `apply_via`'s snapshot restore — chaos draw included — so
//! the sub-effect is skipped instead, the convention
//! `ground_investigator_choice` follows for the same reason.
//!
//! No corpus card carries a modal `on_success` yet, so the effect is built
//! inline from `card-dsl` and resolved with a synthetic in-play card as its
//! source (ADR 0016).

use card_dsl::dsl::{self, Effect, InvestigatorTarget};
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{ApplyResult, EngineOutcome, OptionTarget};
use game_core::event::Event;
use game_core::state::{
    AbilitySource, ChaosBag, ChaosToken, GameState, GameStateBuilder, InvestigatorId, LocationId,
    SkillKind,
};
use game_core::test_support::{self, seat, BoardLookup as _, TestSession, TEST_REGISTRIES};
use game_core::{assert_event, assert_no_event};

/// A synthetic in-play card with no text of its own: the source the modal
/// heal resolves under, so its prompt has a card to anchor to.
const SOURCE: &str = "_dm_source";

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

/// `Test intellect(2). If you succeed, heal 1 damage or horror from you.` — a
/// skill test with a modal heal on success, so the post-test `ChooseOne` can
/// be reached with every mode dead.
fn modal_heal_on_success() -> Effect {
    dsl::skill_test(
        SkillKind::Intellect,
        2,
        Some(dsl::choose_one([
            (
                "Heal 1 damage",
                dsl::heal_damage(InvestigatorTarget::You, 1),
            ),
            (
                "Heal 1 horror",
                dsl::heal_horror(InvestigatorTarget::You, 1),
            ),
        ])),
        None,
    )
}

/// Board: the source card in play, the investigator at `HERE` carrying `damage`
/// damage and `horror` horror, and an all-`Numeric(0)` chaos bag so the
/// intellect(2) test's outcome is decided by the investigator's stats alone.
fn board(damage: u8, horror: u8) -> GameState {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).at(HERE).harm(damage, horror).in_play([SOURCE]))
        .with_location(test_support::location(HERE))
        .open_turn(INV)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .build()
}

/// Open a session on `state` and resolve the modal heal at the turn menu with
/// the in-play [`SOURCE`] as its source, resting at its test's commit window.
fn start_modal_heal(state: GameState) -> TestSession {
    let source = AbilitySource::InPlay(state.in_play(INV, SOURCE));
    TestSession::new(state, TEST_REGISTRIES).resolve_in(
        EvalContext::for_controller_with_source(INV, source),
        &modal_heal_on_success(),
    )
}

/// Resolve the modal heal and commit nothing to its test.
fn resolve_through_the_test(state: GameState) -> ApplyResult {
    start_modal_heal(state).commit(&[]).finish()
}

/// The control: with damage to heal the modal `on_success` has a live mode, so
/// the test's success runs it.
#[test]
fn a_live_mode_under_a_skill_test_still_resolves() {
    let r = resolve_through_the_test(board(2, 0));
    assert_event!(
        r.events,
        Event::SkillTestSucceeded {
            skill: SkillKind::Intellect,
            ..
        }
    );
    assert_eq!(r.state.investigators[&INV].damage(), 1, "1 damage healed");
}

/// The regression: unharmed, both modes are dead. The test still resolves —
/// and the modal heal is *skipped*, leaving the resolved test standing rather
/// than rejecting and unwinding it.
#[test]
fn every_mode_dead_under_a_skill_test_skips_rather_than_rejecting() {
    let r = resolve_through_the_test(board(0, 0));
    assert!(
        !matches!(r.outcome, EngineOutcome::Rejected { .. }),
        "a dead modal heal must not unwind the resolved test: {:?}",
        r.outcome,
    );
    assert_event!(
        r.events,
        Event::SkillTestSucceeded {
            skill: SkillKind::Intellect,
            ..
        }
    );
    assert_no_event!(r.events, Event::Healed { .. });
    // The test stood: its chaos-token draw was not unwound.
    assert_event!(r.events, Event::ChaosTokenRevealed { .. });
}

/// **The anchor survives the chaos-token suspension.**
///
/// The eval context that runs the `on_success` is not the one that started the
/// test — it is rebuilt at the `ApplyResults` step from the source parked on
/// `InFlightSkillTest`. Park the `AbilitySource::instance()` projection there
/// instead of the whole descriptor and this still passes for an in-play card
/// while silently un-anchoring every board source (an act's `on_fail`), which
/// is the half-fix this test rules out. ADR 0011: *"the client never
/// decides where a control belongs — it reads the anchor the engine attached"*.
#[test]
fn a_modal_on_success_keeps_its_source_cards_anchor_across_the_test() {
    // Both modes live, so the ChooseOne suspends instead of auto-resolving.
    let state = board(2, 2);
    let card = state.in_play(INV, SOURCE);
    let session = start_modal_heal(state).commit(&[]);
    // The session rests at the `on_success` ChooseOne.
    let request = session.prompt();
    assert_eq!(
        request
            .options
            .iter()
            .map(|o| o.label.as_str())
            .collect::<Vec<_>>(),
        ["Heal 1 damage", "Heal 1 horror"],
    );
    for option in &request.options {
        assert_eq!(
            option.target,
            Some(OptionTarget::CardInstance(card)),
            "still anchored to the source card after the test resolved",
        );
    }
}
