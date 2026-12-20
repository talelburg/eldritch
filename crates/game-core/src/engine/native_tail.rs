//! The tail of a native, or of a scenario's setup or resolution: the exits it
//! called after an earlier exit left work pending, deferred until that work has
//! resolved, so it resolves in the order its author wrote it.
//!
//! See `docs/adr/0020-a-native-resolves-in-program-order.md`.

use crate::engine::dispatch::emit::ConditionResolution;
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::outcome::EngineOutcome;
use crate::engine::Cx;
use crate::state::{Continuation, GameState, NativeTailFrame};

/// The stack as it stood before a run of exits, so the frames they push can be
/// told from the ones beneath.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StackMark {
    len: usize,
    ending_latched: bool,
}

impl StackMark {
    /// Mark the stack of `state` as it stands.
    pub(crate) fn of(state: &GameState) -> Self {
        Self {
            len: state.continuations.len(),
            ending_latched: state.ending.is_some(),
        }
    }

    /// The stack index the mark stood at, lifted by one if an ending was
    /// inserted at the bottom since (ADR 0004): where a frame popped just
    /// before the mark goes back, beneath everything pushed since.
    pub(crate) fn slot(self, state: &GameState) -> usize {
        self.len + usize::from(!self.ending_latched && state.ending.is_some())
    }

    /// The stack index of the first frame pushed since the mark that starts a
    /// deferral, if any: the frame a deferred tail parks beneath.
    ///
    /// Every pushed frame starts it except the coordinator of a caller-owned
    /// condition (`EnemyEnteredPlay` behind a spawn): the caller has already
    /// made that change, so the frame holds only the condition's timing cells,
    /// and work called after it is still part of the effect that has priority
    /// over them (`glossary/Effects.md`). A lethal
    /// [`deal_damage_to_enemy`](crate::engine::NativeCx::deal_damage_to_enemy)
    /// does start it: its `EnemyDefeated` is coordinator-owned, so the enemy is
    /// still to leave play.
    ///
    /// An ending latched since the mark was inserted at the bottom of the
    /// stack (ADR 0004), lifting every frame by one; the pushed frames are
    /// counted above it.
    pub(crate) fn deferral_start(self, state: &GameState) -> Option<usize> {
        state
            .continuations
            .iter()
            .enumerate()
            .skip(self.slot(state))
            .find(|(_, frame)| starts_deferral(frame))
            .map(|(index, _)| index)
    }
}

/// Whether a frame an exit pushed defers the exits called after it.
fn starts_deferral(frame: &Continuation) -> bool {
    !matches!(
        frame,
        Continuation::EmitEvent(emit)
            if matches!(emit.event.condition_resolution(), ConditionResolution::Caller)
    )
}

/// Step the [`NativeTail`](Continuation::NativeTail) frame on top: run its ops
/// in order until one leaves work pending, then re-park the rest beneath that
/// work. `Rejected` naming the tail's source if an op is.
pub(crate) fn drive_native_tail(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, drive_native_tail_owned)
}

/// [`drive_native_tail`] on the frame it was handed (ADR 0025).
///
/// The rest re-parks here rather than through `Step::Keep`, and the step is
/// always `Done`. It goes beneath the first pushed frame that
/// [starts a deferral](StackMark::deferral_start), which can sit *above* a
/// caller-owned emit an earlier op pushed in this same call; `Keep` would put
/// it beneath everything pushed, that emit included, and change the order.
fn drive_native_tail_owned(cx: &mut Cx, frame: NativeTailFrame) -> Step<NativeTailFrame> {
    let NativeTailFrame {
        source,
        ops,
        mut next,
    } = frame;
    let mark = StackMark::of(cx.state);
    while let Some(op) = ops.get(next).cloned() {
        next += 1;
        let outcome = op.run(cx);
        if let EngineOutcome::Rejected { reason } = outcome {
            return Step::Done(EngineOutcome::Rejected {
                reason: format!("{source}, a deferred exit: {reason}").into(),
            });
        }
        debug_assert!(
            matches!(outcome, EngineOutcome::Done),
            "an op never suspends: {outcome:?}"
        );
        if let Some(at) = mark.deferral_start(cx.state) {
            if next < ops.len() {
                cx.state
                    .continuations
                    .insert_beneath(at, NativeTailFrame { source, ops, next });
            }
            return Step::Done(EngineOutcome::Done);
        }
    }
    Step::Done(EngineOutcome::Done)
}
