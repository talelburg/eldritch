//! The skill-test panel's running example, shared by its browser tests.
//!
//! Roland Banks performs a Willpower test: Rotting Remains 01163,
//! *"Revelation - Test \[willpower\] (3). For each point you fail by, take 1
//! horror."* Daisy Walker, beside him, commits Fearless 01067 (*"If this skill
//! test is successful, heal 1 horror."*), and Roland commits Guts 01089 (*"Max
//! 1 committed per skill test. If this test is successful, draw 1 card."*).
//! Both add an ST.7 result, so on a success Roland orders them.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::SkillTestKind;
use game_core::engine::{ChoiceOption, EngineOutcome, OptionId, OptionTarget};
use game_core::event::Event;
use game_core::state::{
    ChaosToken, CommittedCard, CommittedIndex, Continuation, GameState, GameStateBuilder,
    InvestigatorId, LocationId, ResolvedTest, RevealedToken, SkillKind, SkillTestId, TestToken,
    TokenResolution, Verdict,
};
use game_core::test_support::{self, location, seat};
use leptos::prelude::*;
use protocol::event_log::Answered;
use protocol::logged_answer::LoggedResponse;
use protocol::{Applied, ServerMessage};
use web::store;

use crate::common::BoardHandle;

pub(crate) const ROLAND: InvestigatorId = InvestigatorId(1);
pub(crate) const DAISY: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const ROLAND_BANKS: &str = "01001";
const DAISY_WALKER: &str = "01002";
pub(crate) const FEARLESS: &str = "01067";
pub(crate) const GUTS: &str = "01089";

/// Roland's Willpower test in flight on his turn, with Daisy's Fearless and
/// then Roland's Guts committed to it. Render-only.
pub(crate) fn fearless_and_guts_committed() -> GameState {
    testing_with_committed(&[(FEARLESS, DAISY), (GUTS, ROLAND)])
}

/// Roland's Willpower test in flight on his turn, with each card of
/// `committed` committed to it by the investigator beside it. Render-only.
pub(crate) fn testing_with_committed(committed: &[(&str, InvestigatorId)]) -> GameState {
    testing_with(SkillTestId(0), committed)
}

/// [`testing_with_committed`], as test `id`, for a test that follows another.
/// Render-only.
pub(crate) fn testing_with(id: SkillTestId, committed: &[(&str, InvestigatorId)]) -> GameState {
    let mut game = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).as_card(ROLAND_BANKS).at(HERE))
        .with_seat(seat(2).as_card(DAISY_WALKER).at(HERE))
        .with_location(location(HERE))
        .open_turn(ROLAND)
        .build();
    let mut test =
        test_support::test_skill_test(id, ROLAND, SkillKind::Willpower, SkillTestKind::Plain, 3);
    test.committed = committed
        .iter()
        .map(|&(code, by)| CommittedCard::new(CardCode::new(code), by))
        .collect();
    game.continuations = test_support::from_frames_unchecked(
        game.continuations
            .iter()
            .cloned()
            .chain([Continuation::SkillTest(test)]),
    );
    game
}

/// `game`, its in-flight test naming the card `origin` started it and the card
/// `target` it is made against. Render-only.
pub(crate) fn naming(mut game: GameState, origin: Option<&str>, target: Option<&str>) -> GameState {
    test_support::edit_skill_test(&mut game, |test| {
        test.origin_card = origin.map(CardCode::new);
        test.target_card = target.map(CardCode::new);
    });
    game
}

/// `game`, its in-flight test naming the card `origin` started it by an ability
/// it gained from the card `granting`. Render-only.
pub(crate) fn naming_granted(mut game: GameState, origin: &str, granting: &str) -> GameState {
    test_support::edit_skill_test(&mut game, |test| {
        test.origin_card = Some(CardCode::new(origin));
        test.granting_card = Some(CardCode::new(granting));
    });
    game
}

/// `game`, its in-flight test having revealed `token`, counting as itself and
/// resolved as `resolution`. Render-only.
pub(crate) fn revealing(
    mut game: GameState,
    token: ChaosToken,
    resolution: TokenResolution,
) -> GameState {
    test_support::edit_skill_test(&mut game, |test| {
        test.token = TestToken::Revealed(RevealedToken {
            token,
            counts_as: token,
            resolution,
        });
    });
    game
}

/// `game`, its in-flight test's verdict logged as `verdict`: what the frame
/// holds from the result until ST.8. Render-only.
pub(crate) fn deciding(mut game: GameState, verdict: ResolvedTest) -> GameState {
    test_support::edit_skill_test(&mut game, |test| {
        test.verdict = Verdict::Final(Box::new(verdict));
    });
    game
}

/// ST.7's result-order pick on a success, asked of Roland: Rotting Remains'
/// own result (its Revelation is in limbo, so un-anchored), then each
/// committed card's addition, anchored to its place in the committed list.
pub(crate) fn result_order_pick() -> EngineOutcome {
    test_support::awaiting_pick_single_with(
        "Choose which result of the skill test to apply next.",
        vec![
            ChoiceOption::new(OptionId(0), "Result of Rotting Remains"),
            ChoiceOption::new(OptionId(1), "Result of Fearless").at(OptionTarget::CommittedCard {
                index: CommittedIndex(0),
            }),
            ChoiceOption::new(OptionId(2), "Result of Guts").at(OptionTarget::CommittedCard {
                index: CommittedIndex(1),
            }),
        ],
    )
}

/// The cosmetic acknowledge pause, asked of Roland: an option-less,
/// **un-anchored** `Confirm` (ADR 0011).
pub(crate) fn acknowledge_pause() -> EngineOutcome {
    test_support::awaiting_confirm_input("Acknowledge the skill-test result.")
}

/// Roland's `skill` test against `difficulty` starting, as its batch logs it.
pub(crate) fn started(skill: SkillKind, difficulty: i8) -> Event {
    Event::SkillTestStarted {
        investigator: ROLAND,
        skill,
        difficulty,
    }
}

/// Fold one `Applied` batch carrying `game`, `events` and `outcome` into
/// `board`'s store, answering the prompt the store holds, so a second call
/// follows the first.
pub(crate) fn apply(
    board: &BoardHandle,
    game: &GameState,
    events: Vec<Event>,
    outcome: EngineOutcome,
) {
    board.store.update(|s| {
        let answered = s.prompt;
        store::reduce(
            s,
            ServerMessage::Applied(Applied {
                answered,
                by: ROLAND,
                response: LoggedResponse::Confirm,
                what: Answered::Confirm,
                prompt: answered.next(),
                state: Box::new(game.clone()),
                events,
                outcome,
            }),
        );
    });
}
