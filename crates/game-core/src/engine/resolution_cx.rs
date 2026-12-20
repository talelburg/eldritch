//! The context a scenario's resolution runs in, and the exits only a resolution
//! may call.

use card_dsl::card_data::CardCode;
use serde::{Deserialize, Serialize};

use crate::engine::dispatch::{elimination, experience};
use crate::engine::native_cx::ExitCx;
use crate::engine::native_op::NativeOp;
use crate::engine::outcome::EngineOutcome;
use crate::engine::Cx;
use crate::state::{AdjustmentSource, InvestigatorFate, InvestigatorId, Offer};

/// What a [`ScenarioModule`](crate::scenario::ScenarioModule)'s resolution gets:
/// the game as its ending left it, the [exits](ExitCx) a card's native has, and
/// the exits only a resolution may call.
///
/// The "when the game ends" abilities have resolved, and the victory display
/// holds the victory-point locations. A resolution is ordinary Rust in the
/// order the campaign guide prints that ending's lines. It lists only the
/// bonuses and penalties to experience: the engine counts the victory display
/// itself, once everything the resolution raised has resolved. It is handed the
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
///
/// A card's native can't reach the resolution-only exits:
///
/// ```compile_fail,E0599
/// # use game_core::engine::evaluator::EvalContext;
/// # use game_core::engine::{EngineOutcome, NativeCx};
/// fn native(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
///     cx.adjust_experience(ctx.controller, 2);
///     EngineOutcome::Done
/// }
/// ```
///
/// ```compile_fail,E0599
/// # use game_core::engine::evaluator::EvalContext;
/// # use game_core::engine::{EngineOutcome, NativeCx};
/// fn native(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
///     cx.kill_investigator(ctx.controller);
///     EngineOutcome::Done
/// }
/// ```
///
/// ```compile_fail,E0599
/// # use card_dsl::card_data::CardCode;
/// # use game_core::engine::evaluator::EvalContext;
/// # use game_core::engine::{EngineOutcome, NativeCx};
/// fn native(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
///     cx.offer_card(CardCode::from_static("_story_asset"), Some(ctx.controller));
///     EngineOutcome::Done
/// }
/// ```
pub type ResolutionCx<'a> = ExitCx<'a, ResolutionRun>;

/// The marker that makes an [`ExitCx`] a [`ResolutionCx`]: one run of a
/// scenario's resolution.
pub struct ResolutionRun {
    /// What [`ResolutionCx::lead`] answers.
    lead: InvestigatorId,
}

impl ResolutionRun {
    /// Mark one run of a scenario's resolution, which `lead` leads.
    pub(crate) fn new(lead: InvestigatorId) -> Self {
        Self { lead }
    }
}

impl ResolutionCx<'_> {
    /// The lead investigator, as the resolution began: who leads, or who led
    /// last when nobody is left. The same for the whole resolution, whatever its
    /// exits do, so it may be asked after one has left work pending.
    #[must_use]
    pub fn lead(&self) -> InvestigatorId {
        self.kind().lead
    }

    /// Offer `card` to `investigator`, or to nobody in particular when `None`.
    /// It is kept in the
    /// [scenario result](crate::state::GameState::scenario_result) for the
    /// campaign to ask about, and gives nobody the card.
    ///
    /// # Panics
    ///
    /// Panics if `investigator` is not seated in this game.
    pub fn offer_card(&mut self, card: CardCode, investigator: Option<InvestigatorId>) {
        self.run_resolution_op(ResolutionOp::OfferCard(Offer { card, investigator }));
    }

    /// Kill `investigator`: sets that in their entry in the
    /// [campaign record](crate::state::GameState::campaign_record) and emits
    /// [`Event::InvestigatorFateSet`](crate::event::Event::InvestigatorFateSet).
    /// It adds no trauma and eliminates nobody from the scenario. Nothing
    /// happens to an investigator already killed or insane.
    ///
    /// # Panics
    ///
    /// Panics if `investigator` is not seated in this game.
    pub fn kill_investigator(&mut self, investigator: InvestigatorId) {
        self.run_resolution_op(ResolutionOp::KillInvestigator { investigator });
    }

    /// Adjust the experience `investigator` earns from this scenario by
    /// `amount`, beyond the victory display: a bonus, or a penalty when negative.
    /// Each call is a line of its own in the
    /// [scenario result](crate::state::GameState::scenario_result), named after
    /// the resolution. The engine adds the lines up when it counts experience,
    /// and floors that total at 0.
    ///
    /// # Panics
    ///
    /// Panics if `investigator` is not seated in this game.
    pub fn adjust_experience(&mut self, investigator: InvestigatorId, amount: i8) {
        self.run_resolution_op(ResolutionOp::AdjustExperience {
            investigator,
            amount,
        });
    }

    /// Run or defer `op`, which only ever comes back `Done`.
    fn run_resolution_op(&mut self, op: ResolutionOp) {
        let outcome = self.run_op(NativeOp::Resolution(op));
        debug_assert!(
            matches!(outcome, EngineOutcome::Done),
            "run_resolution_op: a resolution-only op returns Done, got {outcome:?}"
        );
    }
}

/// One call of a resolution-only exit, held as data so it can wait behind
/// pending work: a [`NativeOp`]'s resolution half.
///
/// Each variant is documented on the exit of the same name, which builds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResolutionOp {
    /// [`ResolutionCx::adjust_experience`].
    AdjustExperience {
        investigator: InvestigatorId,
        amount: i8,
    },
    /// [`ResolutionCx::offer_card`].
    OfferCard(Offer),
    /// [`ResolutionCx::kill_investigator`].
    KillInvestigator { investigator: InvestigatorId },
}

impl ResolutionOp {
    /// Run the op against `cx` through its exit's engine function.
    pub(crate) fn run(self, cx: &mut Cx) {
        match self {
            Self::AdjustExperience {
                investigator,
                amount,
            } => experience::adjust_experience(
                cx,
                investigator,
                AdjustmentSource::Resolution,
                amount,
            ),
            Self::OfferCard(offer) => offer_card(cx, offer),
            Self::KillInvestigator { investigator } => {
                elimination::set_fate(cx, investigator, InvestigatorFate::Killed);
            }
        }
    }
}

/// Keep `offer` in the scenario result.
fn offer_card(cx: &mut Cx, offer: Offer) {
    if let Some(investigator) = offer.investigator {
        if !cx.state.investigators.contains_key(&investigator) {
            unreachable!("offer_card: {investigator:?} must be seated in this game");
        }
    }
    cx.state.scenario_result.add_offer(offer);
}
