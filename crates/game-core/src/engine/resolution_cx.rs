//! The context a scenario's resolution runs in.

use crate::engine::native_cx::ExitCx;

/// What a [`ScenarioModule`](crate::scenario::ScenarioModule)'s resolution gets:
/// the game as its ending left it, and the [exits](ExitCx) a card's native has.
///
/// The "when the game ends" abilities have resolved, and the victory display
/// holds the victory-point locations. A resolution is ordinary Rust in the
/// order the campaign guide prints that ending's lines. It is handed the
/// [`ScenarioEnding`](crate::scenario::ScenarioEnding), and returns an
/// [`EngineOutcome`](crate::engine::EngineOutcome): `Done`, or a rejection, its
/// own for a number the guide doesn't print or the one an exit returned. Exits
/// run in the order they are written, and reading the game after one has left
/// work pending is `Rejected` (ADR 0020). It is one effect, so *"after…"*
/// abilities it raises wait for all of it (ADR 0021), and the ending cancels the
/// optional ones (ADR 0004).
///
/// It never runs twice, so it can't ask for a choice of its own: one that
/// returns a request for input is `Rejected`. The game still pauses for
/// whatever its exits raise. A resolution that is `Rejected` refuses the answer
/// that ran it.
///
/// ```
/// # use game_core::engine::{EngineOutcome, ResolutionCx};
/// # use game_core::scenario::{ResolutionId, ScenarioEnding};
/// # use game_core::state::CampaignNote;
/// const HOUSE_STANDING: CampaignNote =
///     CampaignNote::from_static("your house is still standing");
///
/// fn resolution(ending: ScenarioEnding, cx: &mut ResolutionCx) -> EngineOutcome {
///     match ending {
///         ScenarioEnding::NoResolution => cx.record_note(HOUSE_STANDING),
///         ScenarioEnding::Resolution(printed) => {
///             return EngineOutcome::Rejected {
///                 reason: format!("this scenario prints no {printed}").into(),
///             }
///         }
///     }
///     EngineOutcome::Done
/// }
/// ```
pub type ResolutionCx<'a> = ExitCx<'a, ResolutionRun>;

/// The marker that makes an [`ExitCx`] a [`ResolutionCx`]: one run of a
/// scenario's resolution.
pub struct ResolutionRun(());

impl ResolutionRun {
    /// Mark one run of a scenario's resolution.
    pub(crate) fn new() -> Self {
        Self(())
    }
}
