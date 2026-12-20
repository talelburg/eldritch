//! The context a scenario's setup runs in, and the exits only a setup may call.

use card_dsl::card_data::CardCode;
use serde::{Deserialize, Serialize};

use crate::engine::dispatch::{encounter, scenario_setup};
use crate::engine::native_cx::ExitCx;
use crate::engine::native_op::NativeOp;
use crate::engine::outcome::EngineOutcome;
use crate::engine::Cx;
use crate::state::LocationId;

/// What a [`ScenarioModule`](crate::scenario::ScenarioModule)'s setup gets: the
/// game as it stands after the mulligans, the [exits](ExitCx) a card's native
/// has, and the exits only a setup may call.
///
/// A setup is ordinary Rust in the order the campaign guide prints it. It reads
/// the number of investigators, their hands and the campaign record from
/// [`state`](ExitCx::state) and returns an [`EngineOutcome`]: `Done`, or the
/// rejection an exit returned. Exits run in the order they are written, and
/// reading the game after one has left work pending is `Rejected` (ADR 0020).
/// It is one effect, so *"after…"* abilities it raises wait for all of it (ADR
/// 0021).
///
/// The setup-only exits panic on a card code the card registry doesn't know,
/// or one of the wrong cardtype: which cards a scenario sets up is fixed, so a
/// test that runs its setup proves them, as the scenarios crate's
/// `the_board_is_set_up_after_the_mulligans_at_every_player_count`
/// does for The Gathering. A setup that panics or is `Rejected` refuses the
/// answer that ran it.
///
/// ```
/// # use card_dsl::card_data::CardCode;
/// # use game_core::engine::{EngineOutcome, SetupCx};
/// fn setup(cx: &mut SetupCx) -> EngineOutcome {
///     let study = cx.put_location_into_play(&CardCode::new("01111"));
///     cx.start_investigators_at(study);
///     EngineOutcome::Done
/// }
/// ```
///
/// A card's native can't reach them:
///
/// ```compile_fail,E0599
/// # use card_dsl::card_data::CardCode;
/// # use game_core::engine::evaluator::EvalContext;
/// # use game_core::engine::{EngineOutcome, NativeCx};
/// fn native(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
///     let study = cx.put_location_into_play(&CardCode::new("01111"));
///     EngineOutcome::Done
/// }
/// ```
///
/// A setup never runs twice, so it can't ask for a choice the way a native does,
/// by suspending and being re-run:
///
/// ```compile_fail,E0599
/// # use game_core::engine::{EngineOutcome, SetupCx, Suspension};
/// fn setup(cx: &mut SetupCx, choice: Suspension) -> EngineOutcome {
///     cx.suspend(choice)
/// }
/// ```
pub type SetupCx<'a> = ExitCx<'a, SetupRun>;

/// The marker that makes an [`ExitCx`] a [`SetupCx`]: one run of a scenario's
/// setup.
pub struct SetupRun(());

impl<'a> SetupCx<'a> {
    /// Wrap `cx` for one run of a scenario's setup.
    pub(crate) fn for_setup(cx: Cx<'a>) -> Self {
        Self::new(cx, None, SetupRun(()))
    }

    /// Put the location `code` into play, unrevealed, and return its minted
    /// id. It is connected to its in-play neighbours from the scenario's
    /// [layout](crate::scenario::LocationLayout).
    ///
    /// # Panics
    ///
    /// Panics if `code` is no location's the card registry knows.
    pub fn put_location_into_play(&mut self, code: &CardCode) -> LocationId {
        self.value_exit(|cx| scenario_setup::put_location_into_play(cx, code))
    }

    /// Set the card `code` aside, out of play, behind the cards already there.
    ///
    /// # Panics
    ///
    /// Panics if the card registry doesn't know `code`.
    pub fn set_aside(&mut self, code: &CardCode) {
        self.run_setup_op(SetupOp::SetAside { code: code.clone() });
    }

    /// Start every investigator at `location`, and reveal it: the guide's
    /// *"Each investigator begins play in the Study."* A placement, not a move.
    /// Once everyone stands there, its printed clues are placed, and each
    /// ready, unengaged enemy at an investigator's location engages
    /// (`glossary/Enemy_Engagement.md`: *"Any time a ready unengaged enemy is at
    /// the same location as an investigator, it engages that investigator, …"*),
    /// which leaves work pending if its prey ties. A test's staged start
    /// ([`seat_roster`](crate::test_support::seat_roster)) places everyone the
    /// same way but engages no enemy.
    ///
    /// # Panics
    ///
    /// Panics if `location` is not in play.
    pub fn start_investigators_at(&mut self, location: LocationId) {
        self.run_setup_op(SetupOp::StartInvestigatorsAt { location });
    }

    /// Add `codes` to the encounter deck, beneath the cards already in it.
    /// Cards are added unshuffled; see
    /// [`shuffle_encounter_deck`](Self::shuffle_encounter_deck).
    ///
    /// # Panics
    ///
    /// Panics if the card registry doesn't know one of `codes`.
    pub fn add_to_encounter_deck(&mut self, codes: impl IntoIterator<Item = CardCode>) {
        self.run_setup_op(SetupOp::AddToEncounterDeck {
            codes: codes.into_iter().collect(),
        });
    }

    /// Shuffle the encounter deck with the game's RNG. Emits
    /// [`Event::EncounterDeckShuffled`](crate::event::Event::EncounterDeckShuffled)
    /// if it holds two cards or more.
    pub fn shuffle_encounter_deck(&mut self) {
        self.run_setup_op(SetupOp::ShuffleEncounterDeck);
    }

    /// Set the agenda deck to `codes`, the first agenda on top, with their
    /// printed doom thresholds.
    ///
    /// # Panics
    ///
    /// Panics if one of `codes` is no agenda's the card registry knows.
    pub fn set_agenda_deck(&mut self, codes: impl IntoIterator<Item = CardCode>) {
        self.run_setup_op(SetupOp::SetAgendaDeck {
            codes: codes.into_iter().collect(),
        });
    }

    /// Set the act deck to `codes`, the first act on top, with their printed
    /// clue values.
    ///
    /// # Panics
    ///
    /// Panics if one of `codes` is no act's the card registry knows.
    pub fn set_act_deck(&mut self, codes: impl IntoIterator<Item = CardCode>) {
        self.run_setup_op(SetupOp::SetActDeck {
            codes: codes.into_iter().collect(),
        });
    }

    /// Run or defer `op`, which only ever comes back `Done`: a setup-only exit
    /// panics on what it can't do.
    fn run_setup_op(&mut self, op: SetupOp) {
        let outcome = self.run_op(NativeOp::Setup(op));
        debug_assert!(
            matches!(outcome, EngineOutcome::Done),
            "run_setup_op: a setup-only op returns Done, got {outcome:?}"
        );
    }
}

/// One call of a setup-only exit that returns nothing the setup reads, held as
/// data so it can wait behind pending work: a [`NativeOp`]'s setup half.
///
/// Each variant is documented on the exit of the same name, which builds it. It
/// holds codes, not metadata, which is looked up when the op runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetupOp {
    /// [`SetupCx::set_aside`].
    SetAside { code: CardCode },
    /// [`SetupCx::start_investigators_at`].
    StartInvestigatorsAt { location: LocationId },
    /// [`SetupCx::add_to_encounter_deck`].
    AddToEncounterDeck { codes: Vec<CardCode> },
    /// [`SetupCx::shuffle_encounter_deck`].
    ShuffleEncounterDeck,
    /// [`SetupCx::set_agenda_deck`].
    SetAgendaDeck { codes: Vec<CardCode> },
    /// [`SetupCx::set_act_deck`].
    SetActDeck { codes: Vec<CardCode> },
}

impl SetupOp {
    /// Run the op against `cx` through its exit's engine function.
    pub(crate) fn run(self, cx: &mut Cx) {
        match self {
            Self::SetAside { code } => scenario_setup::set_card_aside(cx, &code),
            Self::StartInvestigatorsAt { location } => {
                scenario_setup::start_investigators_and_engage(cx, location);
            }
            Self::AddToEncounterDeck { codes } => scenario_setup::add_to_encounter_deck(cx, codes),
            Self::ShuffleEncounterDeck => encounter::shuffle_encounter_deck(cx),
            Self::SetAgendaDeck { codes } => scenario_setup::set_agenda_deck(cx, &codes),
            Self::SetActDeck { codes } => scenario_setup::set_act_deck(cx, &codes),
        }
    }
}
