use card_dsl::card_data::CardCode;

use super::*;
use crate::engine::outcome::EngineOutcome;
use crate::state::{
    Continuation, EliminationFrame, EliminationStep, GameStateBuilder, HandDiscardCostFrame,
    InvestigatorId,
};
use crate::test_support::{self, TEST_REGISTRIES};

/// A driver that turns its input down hands its frame back with
/// `Step::Reject`: the frame is on top again, exactly as it was found, and the
/// step function returns `Rejected` with the driver's reason. This is the one
/// place the put-back shows, since through `apply` snapshot rollback would
/// restore the frame anyway.
#[test]
fn a_rejecting_driver_leaves_its_frame_on_top() {
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(test_support::seat(1))
        .build();
    let beneath = EliminationFrame {
        remaining: vec![InvestigatorId(1)],
        step: EliminationStep::RunSteps,
    };
    let cost = HandDiscardCostFrame {
        investigator: InvestigatorId(1),
        code: CardCode::new("01005"),
    };
    state.continuations.push(beneath.clone());
    state.continuations.push(cost.clone());
    let mut events = Vec::new();
    let mut cx = Cx::for_test(&mut state, &mut events);

    let outcome = step_owned(&mut cx, |_, frame: HandDiscardCostFrame| {
        Step::Reject(frame, "no card to discard".into())
    });

    assert_eq!(
        outcome,
        EngineOutcome::Rejected {
            reason: "no card to discard".into()
        }
    );
    assert_eq!(
        cx.state.continuations,
        vec![
            Continuation::Elimination(beneath),
            Continuation::HandDiscardCost(cost)
        ]
    );
}
