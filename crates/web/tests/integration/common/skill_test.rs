//! The skill-test panel's running example, shared by its browser tests.
//!
//! Roland Banks performs a Willpower test: Rotting Remains 01163,
//! *"Revelation - Test [willpower] (3). For each point you fail by, take 1
//! horror."* Daisy Walker, beside him, commits Fearless 01067 (*"If this skill
//! test is successful, heal 1 horror."*), and Roland commits Guts 01089 (*"Max
//! 1 committed per skill test. If this test is successful, draw 1 card."*).
//! Both add an ST.7 result, so on a success Roland orders them.

use card_dsl::dsl::SkillTestKind;
use game_core::engine::{ChoiceOption, EngineOutcome, OptionId, OptionTarget};
use game_core::state::{
    CardCode, CommittedCard, CommittedIndex, Continuation, GameState, GameStateBuilder,
    Investigator, InvestigatorId, LocationId, SkillKind, SkillTestId,
};
use game_core::test_support::{self, location};

pub(crate) const ROLAND: InvestigatorId = InvestigatorId(1);
pub(crate) const DAISY: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const FEARLESS: &str = "01067";
const GUTS: &str = "01089";

/// Seat `seat`, named `name`.
fn investigator(seat: u32, name: &str) -> Investigator {
    let mut inv = test_support::test_investigator(seat);
    inv.name = String::from(name);
    inv
}

/// Roland's Willpower test in flight, with Daisy's Fearless and then Roland's
/// Guts committed to it. Render-only.
pub(crate) fn fearless_and_guts_committed() -> GameState {
    let mut game = GameStateBuilder::new()
        .with_investigator_at(investigator(1, "Roland Banks"), HERE)
        .with_investigator_at(investigator(2, "Daisy Walker"), HERE)
        .with_location(location(10))
        .with_active_investigator(ROLAND)
        .build();
    let mut test = test_support::test_skill_test(
        SkillTestId(0),
        ROLAND,
        SkillKind::Willpower,
        SkillTestKind::Plain,
        3,
    );
    test.committed = vec![
        CommittedCard::new(CardCode::new(FEARLESS), DAISY),
        CommittedCard::new(CardCode::new(GUTS), ROLAND),
    ];
    game.continuations = test_support::from_frames_unchecked([Continuation::SkillTest(test)]);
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
