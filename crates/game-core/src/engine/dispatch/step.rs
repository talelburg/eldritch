//! Drivers that take their frame **owned** (ADR 0025).
//!
//! The loop pops the top frame and hands it to the driver by value, and the
//! driver says what becomes of it with a [`Step`]. A frame that continues goes
//! back *beneath* whatever the driver pushed during its call, the move
//! `drive_native_tail` makes, so a driver can push a child and keep its own
//! frame in one return, and the order on the stack is the step function's job
//! rather than the driver's.

use std::borrow::Cow;

use crate::engine::dispatch::prompt;
use crate::engine::native_tail::StackMark;
use crate::engine::outcome::EngineOutcome;
use crate::engine::Cx;
use crate::state::Frame;

/// What an owned-frame driver did with the frame it was handed.
#[derive(Debug)]
#[must_use = "a Step says whether the frame survives; dropping it loses the frame"]
pub(crate) enum Step<F> {
    /// The frame continues: put it back beneath anything pushed during the
    /// call (on top, if nothing was), and the loop drives the new top.
    Keep(F),
    /// The frame rests as the prompt: put it back on top and suspend on it.
    /// Nothing may have been pushed during the call.
    Suspend(F),
    /// The frame is spent, and the outcome is the step's.
    Done(EngineOutcome),
    /// The driver turns the input or the step down: put the frame back on top
    /// as it was found, and return `Rejected` with the reason. Validate-first,
    /// so nothing may have been pushed or changed during the call; the apply's
    /// snapshot rollback is only the backstop.
    Reject(F, Cow<'static, str>),
}

/// Pop the top frame, which must be an `F`, hand it to `driver`, and apply the
/// [`Step`] it returns. Every converted driver's entry point, and its resume's
/// too, since `resolve_input` is entered with the prompt frame on top.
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
        Step::Reject(frame, reason) => {
            debug_assert_eq!(
                mark.slot(cx.state),
                cx.state.continuations.len(),
                "Step::Reject: the driver pushed frames before rejecting"
            );
            cx.state.continuations.push(frame);
            EngineOutcome::Rejected { reason }
        }
    }
}

#[cfg(test)]
mod tests;
