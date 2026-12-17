//! PROTOTYPE (card 19 slice 3a): drivers that take their frame **owned**.
//!
//! The loop pops the top frame and hands it to the driver by value; the
//! driver says what becomes of it with a [`Step`]. A frame that continues is
//! re-parked *beneath* whatever the driver pushed during its call — the same
//! move `drive_native_tail` makes — so a driver can push a child and keep its
//! own frame in one statement, with no "advance the cursor before emitting"
//! ordering to get right on the stack.

use crate::engine::dispatch::prompt;
use crate::engine::native_tail::StackMark;
use crate::engine::outcome::EngineOutcome;
use crate::engine::Cx;
use crate::state::Frame;

// PROTOTYPE (card 19 slice 3a)
/// What an owned-frame driver did with the frame it was handed.
#[derive(Debug)]
#[must_use = "a Step says whether the frame survives; dropping it loses the frame"]
pub(crate) enum Step<F> {
    /// The frame continues: re-park it beneath anything pushed during the
    /// call (or on top, if nothing was), and let the loop drive the new top.
    Keep(F),
    /// The frame rests as the prompt: put it back on top and suspend on it.
    /// Nothing may have been pushed during the call.
    Suspend(F),
    /// The frame is spent. The outcome is the step's (`Done` to continue the
    /// loop, `Rejected` to fail the apply — snapshot rollback restores the
    /// popped frame).
    Done(EngineOutcome),
}

// PROTOTYPE (card 19 slice 3a)
/// Pop the top frame, which must be an `F`, hand it to `driver`, and apply the
/// [`Step`] it returns. The loop's arm for every converted kind, and — since
/// it is entered with the frame on top either way — `resolve_input`'s too.
#[track_caller]
pub(crate) fn step_owned<F: Frame>(
    cx: &mut Cx,
    driver: impl FnOnce(&mut Cx, F) -> Step<F>,
) -> EngineOutcome {
    let frame = cx.state.continuations.pop_expect::<F>();
    let mark = StackMark::of(cx.state);
    match driver(cx, frame) {
        Step::Done(outcome) => outcome,
        Step::Keep(frame) => {
            let slot = mark.slot(cx.state);
            cx.state.continuations.insert_beneath(slot, frame);
            EngineOutcome::Done
        }
        Step::Suspend(frame) => {
            debug_assert_eq!(
                mark.slot(cx.state),
                cx.state.continuations.len(),
                "Step::Suspend: the driver pushed frames above the prompt it rests on"
            );
            cx.state.continuations.push(frame);
            prompt::suspend(cx.state, cx.cards)
        }
    }
}
