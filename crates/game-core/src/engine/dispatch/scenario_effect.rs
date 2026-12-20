//! Running a function of the scenario module, its setup or its resolution, as
//! one effect.

use crate::engine::native_cx::ExitCx;
use crate::engine::outcome::EngineOutcome;
use crate::engine::{evaluator, Cx};
use crate::state::TailSource;

/// Run `function`, which `source` names, as one effect in an [`ExitCx`] of the
/// kind `kind` marks.
///
/// An [`EffectBase`](crate::state::Continuation::EffectBase) marker beneath
/// whatever the function pushes holds the *"after…"* abilities it raises until
/// all of it has resolved (ADR 0021). The exits it called after one that left
/// work pending are parked beneath that work as its tail (ADR 0020).
///
/// `Done` once the function has been called, whatever it left to resolve.
/// `Rejected` when the function is, when it read the game after an exit left
/// work pending, or when it asked for input.
pub(super) fn run<K>(
    cx: &mut Cx,
    source: TailSource,
    kind: K,
    function: impl FnOnce(&mut ExitCx<K>) -> EngineOutcome,
) -> EngineOutcome {
    evaluator::push_effect_base(cx);
    let inner = Cx {
        state: &mut *cx.state,
        events: &mut *cx.events,
        cards: cx.cards,
        scenario: cx.scenario,
    };
    let mut exits = ExitCx::new(inner, None, kind);
    let outcome = function(&mut exits);
    if exits.read_after_deferral() {
        return EngineOutcome::Rejected {
            reason: format!(
                "{source} read the game after one of its exits left work pending; the board it \
                 read is not yet the board that work will leave"
            )
            .into(),
        };
    }
    match outcome {
        // No exit suspends and neither function has anything to suspend on, so
        // this is a request the function made up, which no frame would answer.
        EngineOutcome::AwaitingInput { .. } => EngineOutcome::Rejected {
            reason: format!("{source} asked for input; only an exit can pause it").into(),
        },
        done_or_rejected => {
            exits.park_tail_of(source);
            done_or_rejected
        }
    }
}
