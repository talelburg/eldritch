//! The continuation stack's frames: the [`Continuation`] enum, the payload
//! and step types that exist only to serve a frame, and the per-frame
//! classifiers.

use std::collections::BTreeMap;
use std::{fmt, iter, mem};

use card_dsl::card_data::{CardCode, SkillKind};
use card_dsl::dsl::{
    ActionDesignator, Determination, Effect, EventTiming, HarmKind, IntExpr, RevealClause,
    SkillTestKind,
};
use serde::{Deserialize, Serialize};

use crate::engine::evaluator::{EachBinding, EvalContext};
use crate::engine::modified_value::ModifierBreakdown;
use crate::engine::{HarmAmount, NativeOp, OptionTarget, PromptNature, TimingEvent};
use crate::state::ability_source::{AbilityAddress, AbilitySource};
use crate::state::card::{CardInPlay, CardInstanceId, Owner};
use crate::state::chaos_bag::RevealedToken;
use crate::state::continuation::frame::impl_frame;
use crate::state::enemy::EnemyId;
use crate::state::game_state::{DifficultyBasis, EffectOrigin, GameState, SkillTestId};
use crate::state::investigator::{EliminationCause, InvestigatorId};
use crate::state::location::LocationId;

mod frame;
mod stack;

pub use frame::Frame;
pub use stack::ContinuationStack;

/// Which driver to resume after a mid-attack reaction window closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EnemyAttackSource {
    /// Enemy-phase step 3.3 (`resolve_attacks_for_investigator`).
    EnemyPhase,
    /// Attack of opportunity (`drive_aoo`).
    AttackOfOpportunity,
    /// Retaliate attack from a failed Fight (`drive_retaliate`, `glossary/Retaliate.md`).
    Retaliate,
}

/// Where a parked enemy-attack loop stands in its per-attacker sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttackLoopStage {
    /// The head attacker's `EnemyAttacks` triggering condition is walking its
    /// `when → resolve → at → after` sequence on the coordinator frame above
    /// this one. The head is still at the front of `remaining_attackers`
    /// — the loop takes it off when the coordinator pops and this frame is
    /// re-exposed, exhausting it (enemy phase only) before moving on.
    ///
    /// Not a suspension: the `drive` loop dispatches this frame directly. It
    /// exists so the attack's sequence can suspend *anywhere* inside itself (a
    /// `when` cancel window, the assign prompt, an `after` reaction)
    /// without the loop having to read the stack after emitting — the shape ADR
    /// 0003 forbids, and the reason the attack was the last condition to bypass
    /// the coordinator.
    Attacking,
    /// Suspended on the player's attack-order `PickSingle`: 2+
    /// attackers remain and none has dealt this iteration. The `AttackLoop`
    /// frame is the **top** frame and *is* the prompt. Resume reorders
    /// `remaining_attackers` to put the picked enemy at the head and begins its
    /// attack. Unlike [`Attacking`](Self::Attacking), which the `drive` loop
    /// dispatches, this stage resumes on `ResolveInput` via
    /// `resume_attack_order_pick`.
    PickOrder,
}

/// A computed damage/horror distribution for one investigator a deal hits.
///
/// How much of the harm's damage and horror lands on that investigator
/// versus each soak-bearing asset. Built by the distribution, which asks for it in
/// one prompt; placed by `place_deal`, at once with everyone else's in the same
/// deal (`glossary/Dealing_Damage_Horror.md`: *"placed on each card to which it
/// has been assigned, simultaneously"*).
///
/// Lives here (not in `engine`) because the live one is owned by the
/// [`Continuation::DealDamage`] frame that walks the two steps, and each of the
/// two triggering conditions snapshots it into its own event
/// (`docs/adr/0009-damage-is-assigned-then-placed.md`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    /// Damage absorbed by the investigator.
    pub investigator_damage: u8,
    /// Horror absorbed by the investigator.
    pub investigator_horror: u8,
    /// instance → damage soaked onto that asset.
    pub asset_damage: BTreeMap<CardInstanceId, u8>,
    /// instance → horror soaked onto that asset.
    pub asset_horror: BTreeMap<CardInstanceId, u8>,
}

impl Assignment {
    /// All the harm of `kind` in this assignment: the investigator's share plus
    /// every asset's.
    #[must_use]
    pub fn total(&self, kind: HarmKind) -> u32 {
        let (investigator, assets) = match kind {
            HarmKind::Damage => (self.investigator_damage, &self.asset_damage),
            HarmKind::Horror => (self.investigator_horror, &self.asset_horror),
        };
        u32::from(investigator) + assets.values().map(|n| u32::from(*n)).sum::<u32>()
    }

    /// What each card is assigned, the investigator's share on
    /// `investigator_card`, which is listed even with none.
    #[must_use]
    pub fn by_card(
        &self,
        investigator_card: CardInstanceId,
    ) -> BTreeMap<CardInstanceId, HarmAmount> {
        let own = HarmAmount::new(self.investigator_damage, self.investigator_horror);
        let mut by_card = BTreeMap::from([(investigator_card, own)]);
        for (card, damage) in &self.asset_damage {
            by_card.entry(*card).or_default().damage = *damage;
        }
        for (card, horror) in &self.asset_horror {
            by_card.entry(*card).or_default().horror = *horror;
        }
        by_card
    }
}

/// What is dealing the damage/horror a [`Continuation::DealDamage`] frame is
/// walking.
///
/// Carried on the frame and snapshotted into both of its triggering conditions.
/// The assign prompt names it, so every new kind of deal says what deals it.
/// Rules read one thing from it, whether it is an
/// [`EnemyAttack`](Self::EnemyAttack). The rest is for display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DamageSource {
    /// An enemy attack. Guard Dog 01021's *"When an enemy attack deals damage to
    /// Guard Dog"* is scoped to this arm, and the reaction window binds `enemy`
    /// as the attacker its retaliate names.
    EnemyAttack {
        /// The attacking enemy (binds the retaliate's target).
        enemy: EnemyId,
    },
    /// An effect: an `Effect::Deal`, a card-local native's harm, or the harm an
    /// ability costs, which is named after the card whose ability it pays for.
    Effect {
        /// The card or chaos token the effect is named after, or `None` for an
        /// effect that has no origin.
        origin: Option<EffectOrigin>,
    },
    /// Drawing from an empty deck. `glossary/Drawing_Cards.md`: *"upon
    /// completion of the entire draw takes one horror."*
    EmptyDeck,
    /// An investigator's failed attack on an enemy engaged with another.
    /// `glossary/Fight_Action.md`: *"the damage of the attack is dealt to the
    /// investigator engaged with that enemy."* It is no enemy attack, so Guard
    /// Dog 01021 stays silent.
    FailedAttack {
        /// The investigator who made the attack.
        attacker: InvestigatorId,
    },
}

/// One deal of damage and/or horror: what deals it, everyone it hits, and what
/// each is assigned.
///
/// One effect on many targets is one moment, so a deal carries every recipient
/// (`glossary/Priority_of_Simultaneous_Resolution.md`): *"Once all necessary
/// choices have been made, the effect resolves simultaneously upon all affected
/// entities."* A deal to one investigator is the same thing with one recipient.
/// The live one is owned by the [`Continuation::DealDamage`] frame, and each of
/// its two triggering conditions snapshots it
/// (`docs/adr/0009-damage-is-assigned-then-placed.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarmDeal {
    /// What is dealing it: what the assign prompt names, and the scoping both
    /// conditions carry.
    pub source: DamageSource,
    /// Each investigator dealt to, in player order, with their own assignment.
    pub investigators: Vec<InvestigatorShare>,
    /// Each enemy dealt to, with the damage it takes. An enemy has no assets, so
    /// it has nothing to assign.
    pub enemies: Vec<EnemyShare>,
    /// The investigator credited with dealing it, who defeats any enemy it
    /// defeats. `None` for a deal no investigator makes.
    pub by: Option<InvestigatorId>,
}

/// One investigator's share of a [`HarmDeal`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvestigatorShare {
    /// The investigator dealt to.
    pub investigator: InvestigatorId,
    /// How they have assigned it, across themselves and their assets.
    pub assignment: Assignment,
}

/// One enemy's share of a [`HarmDeal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnemyShare {
    /// The enemy dealt to.
    pub enemy: EnemyId,
    /// The damage it takes.
    pub damage: u8,
}

impl HarmDeal {
    /// What `investigator` is assigned of this deal, or `None` if it doesn't hit
    /// them.
    #[must_use]
    pub fn assignment(&self, investigator: InvestigatorId) -> Option<&Assignment> {
        self.investigators
            .iter()
            .find(|share| share.investigator == investigator)
            .map(|share| &share.assignment)
    }

    /// [`assignment`](Self::assignment), to change it.
    pub fn assignment_mut(&mut self, investigator: InvestigatorId) -> Option<&mut Assignment> {
        self.investigators
            .iter_mut()
            .find(|share| share.investigator == investigator)
            .map(|share| &mut share.assignment)
    }

    /// The investigator this deal is dealt to, if it is dealt to exactly one.
    #[must_use]
    pub fn sole_investigator(&self) -> Option<InvestigatorId> {
        match self.investigators.as_slice() {
            [share] => Some(share.investigator),
            _ => None,
        }
    }
}

/// Everyone one moment defeats: enemies, investigators and assets.
///
/// With an enemy among them it is what
/// [`TimingEvent::EnemyDefeated`] announces, fixed when the harm landed: nothing
/// that event's `when` cell does to any of them changes it (ADR 0008).
///
/// The [`Default`] is nobody, so a moment names only what it defeats.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Defeats {
    /// The enemies, in the order they are to leave play.
    pub enemies: Vec<DefeatedEnemy>,
    /// Who is credited with defeating the enemies, if anyone: the *"you"* of
    /// *"after you defeat an enemy"*.
    pub by: Option<InvestigatorId>,
    /// The investigators. One who is no longer `Active` is not defeated again.
    pub investigators: Vec<InvestigatorElimination>,
    /// The assets. One that has left play, or whose controller has left the
    /// game, by the time the moment resolves is not defeated.
    pub assets: Vec<CardInstanceId>,
}

/// An enemy that a moment defeats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefeatedEnemy {
    /// The enemy.
    pub enemy: EnemyId,
    /// Its printed code, which the defeat's `at` and `after` cells can no longer
    /// read off the board.
    pub code: CardCode,
}

/// An investigator to be eliminated, and what eliminates them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvestigatorElimination {
    /// The investigator.
    pub investigator: InvestigatorId,
    /// What eliminates them.
    pub cause: EliminationCause,
}

/// Where a [`Continuation::DealDamage`] frame stands in the Rules Reference's
/// two-step procedure for dealing damage/horror.
///
/// The steps are `glossary/Dealing_Damage_Horror.md`'s, plus the bookends that
/// get the frame there and hand back to the caller.
///
/// The two steps are two triggering conditions with a named window between
/// them, the second nested in the first's resolve step. ADR 0003 forbids
/// emitting from the middle of a call, so the cursor is not organisation: the
/// assignment must exist before `DamageDealt` is announced, and the frame must
/// outlive that announcement's sequence to hand back to its caller. See
/// `docs/adr/0009-damage-is-assigned-then-placed.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DealDamageStep {
    /// Rules Reference step 1's determination: each investigator in turn
    /// distributes their harm across themselves and their eligible soakers
    /// (`glossary/Dealing_Damage_Horror.md` step 1). A kind no soaker can take is
    /// the investigator's at once, and if that is all of theirs the next
    /// investigator follows unasked. Otherwise
    /// this frame is the top frame and **is** their prompt for all the rest,
    /// resumed by one `Assign`.
    Distribute {
        /// The investigators who have still to assign, in player order, each
        /// with what they have left to assign: the first is the one being
        /// asked. Never empty: the last to assign moves the cursor on.
        to_assign: Vec<(InvestigatorId, HarmAmount)>,
    },
    /// Emit [`DamageDealt`](crate::engine::TimingEvent::DamageDealt), whose
    /// resolve step emits [`DamagePlaced`](crate::engine::TimingEvent::DamagePlaced)
    /// — the placement nests inside the deal. Advances the cursor before
    /// emitting (tail position), straight to `Finish`: a cancel in
    /// `DamageDealt`'s `when` cell abandons that resolve step, and the frame
    /// then only pops, so nothing is placed.
    Announce,
    /// The deal's sequence has run, or was cancelled: pop. Whatever the deal's
    /// caller does next is on the frames beneath.
    Finish,
}

/// Which deck an [`AdvanceReverse`](Continuation::AdvanceReverse) frame advances.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdvanceDeck {
    /// The act deck (`act_index` / clue thresholds).
    Act,
    /// The agenda deck (`agenda_index` / doom thresholds).
    Agenda,
}

/// Step cursor for the [`AdvanceReverse`](Continuation::AdvanceReverse) frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdvanceStep {
    /// Push the observable `…Advanced` event, then move on: to
    /// [`AwaitAck`](Self::AwaitAck) for a **forced** advance in interactive
    /// mode, or straight to [`FireReverse`](Self::FireReverse) for a
    /// **deliberate** one, whose advance was already the player's choice.
    Announce,
    /// The event is out and the flip waits on a one-option on-card pick,
    /// anchored to the act/agenda. The frame rests here until resumed; the
    /// prompt is built from the frame (`engine::dispatch::prompt`), so a frame
    /// staged at this step shows it without announcing the event again.
    AwaitAck,
    /// Remove all doom in play if the agenda is advancing, then queue the
    /// leaving card's Forced on-advance reverse via `queue_event` —
    /// the frame lands above this one and the `drive` loop resolves it, which is
    /// what re-exposes this frame at [`Finalize`](Self::Finalize) (ADR 0003).
    FireReverse,
    /// The reverse has resolved: bump the deck cursor and pop the frame.
    Finalize,
}

/// Why an act/agenda is advancing — decides whether the acknowledge prompts.
///
/// A **forced** advance (agenda doom threshold; act 01110 on Ghoul Priest
/// defeat) surfaces the flip as an on-card pick the player clicks. A
/// **deliberate** advance (the `AdvanceAct` action, or the round-end
/// objective) was already the player's choice, so the ack is skipped — the
/// action *was* the flip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdvanceTrigger {
    /// Game-forced (doom threshold / a forced ability). Prompts the flip pick.
    Forced,
    /// Player-chosen (spend clues / round-end objective). The advance action
    /// was the flip, so the ack is skipped.
    Deliberate,
}

/// **Why an asset instance is entering one of an investigator's areas** —
/// which decides the area it lands in and whether the arrival is announced as
/// *entering play*.
///
/// The paths share the slot make-room machinery, because
/// `glossary/Slots.md` writes playing and taking control into one sentence —
/// *"If playing **or gaining control** of an asset would put an investigator
/// above his or her slot limit …"* — and `glossary/Put_into_Play.md` holds a
/// card put into play to the same standard: *"cards that enter play in this
/// manner must do so in a play area that satisfies the standard game rules
/// associated with playing or drawing (for encounter cards) that card."* Only
/// a play from hand is announced as entering play. A card whose control
/// changes was already in play and does not enter it again, so announcing it
/// would fire every after-enters-play reaction a second time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssetEntry {
    /// Played from hand (RR Appendix I step 4, *"placed in play"*). Lands in
    /// the play area, announced via the `EnteredPlay` timing event.
    PlayedFromHand,
    /// Control of an already-in-play card was taken
    /// ([`Effect::TakeControl`]). Lands in the play area, not
    /// announced: the card never left play, so it does not re-enter it.
    ControlTaken,
    /// Put into play in the investigator's **threat area**
    /// ([`Effect::PutIntoThreatArea`]): The Necronomicon 01009's
    /// Revelation. Announced as every threat-area entry is, by
    /// [`Event::CardEnteredThreatArea`](crate::event::Event::CardEnteredThreatArea).
    PutIntoThreatArea,
}

/// A frame on the
/// [`GameState::continuations`](crate::state::game_state::GameState::continuations)
/// suspend/resume stack.
///
/// A frame is a typed resume point, not a closure, so it serializes for
/// replay/persistence like every other state field.
///
/// Open windows live here as [`TimingPointWindow`](Self::TimingPointWindow)
/// (event windows and the forced-ability run) and [`FastWindow`](Self::FastWindow)
/// (framework player windows). A window is just "paused, the player may act
/// here, resume on act/pass," so it is a continuation frame, and there is no
/// separate window structure to keep in sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Continuation {
    /// See [`TimingPointWindowFrame`].
    TimingPointWindow(TimingPointWindowFrame),
    /// See [`FastWindowFrame`].
    FastWindow(FastWindowFrame),
    /// See [`AdvanceReverseFrame`].
    AdvanceReverse(AdvanceReverseFrame),
    /// See [`AcknowledgeForcedFrame`].
    AcknowledgeForced(AcknowledgeForcedFrame),
    /// See [`AcknowledgeDrawFrame`].
    AcknowledgeDraw(AcknowledgeDrawFrame),
    /// A skill test is mid-resolution. Carries the in-flight test's data
    /// directly. Pushed at test start; popped when the test fully
    /// resolves. At most one is ever on the stack (no nesting today);
    /// [`GameState::current_skill_test`](crate::state::game_state::GameState::current_skill_test) returns the topmost one.
    SkillTest(InFlightSkillTest),
    /// A suspended Hunter-movement choice: where a hunter moves. See
    /// [`HunterChoice`].
    HunterMove(HunterChoice),
    /// See [`EngagementTieFrame`].
    EngagementTie(EngagementTieFrame),
    /// See [`SpawnChoiceFrame`].
    SpawnChoice(SpawnChoiceFrame),
    /// See [`TurnChoiceFrame`].
    TurnChoice(TurnChoiceFrame),
    /// A suspended upkeep hand-size discard.
    HandSizeDiscard(HandSizeDiscard),
    /// See [`EmitEventFrame`].
    EmitEvent(EmitEventFrame),
    /// See [`TimingPointFrame`].
    TimingPoint(TimingPointFrame),
    /// See [`SubstitutionPromptFrame`].
    SubstitutionPrompt(SubstitutionPromptFrame),
    /// See [`MulliganFrame`].
    Mulligan(MulliganFrame),
    /// See [`EncounterDrawFrame`].
    EncounterDraw(EncounterDrawFrame),
    /// See [`EncounterCardFrame`].
    EncounterCard(EncounterCardFrame),
    /// See [`PlayFromHandFrame`].
    PlayFromHand(PlayFromHandFrame),
    /// See [`MoveEnterFrame`].
    MoveEnter(MoveEnterFrame),
    /// See [`SlotDiscardFrame`].
    SlotDiscard(SlotDiscardFrame),
    /// See [`AdditionalActionChoiceFrame`].
    AdditionalActionChoice(AdditionalActionChoiceFrame),
    /// See [`HandDiscardCostFrame`].
    HandDiscardCost(HandDiscardCostFrame),
    /// See [`WaitingWeaknessesFrame`].
    WaitingWeaknesses(WaitingWeaknessesFrame),
    /// See [`DelayedEffectsFrame`].
    DelayedEffects(DelayedEffectsFrame),
    /// See [`ClueAllocationFrame`].
    ClueAllocation(ClueAllocationFrame),
    /// See [`MythosPhaseFrame`].
    MythosPhase(MythosPhaseFrame),
    /// See [`InvestigationPhaseFrame`].
    InvestigationPhase(InvestigationPhaseFrame),
    /// See [`EnemyPhaseFrame`].
    EnemyPhase(EnemyPhaseFrame),
    /// See [`UpkeepPhaseFrame`].
    UpkeepPhase(UpkeepPhaseFrame),
    /// See [`InvestigatorTurnFrame`].
    InvestigatorTurn(InvestigatorTurnFrame),
    /// See [`AttackLoopFrame`].
    AttackLoop(AttackLoopFrame),
    /// See [`ActionResolutionFrame`].
    ActionResolution(ActionResolutionFrame),
    /// See [`DealDamageFrame`].
    DealDamage(DealDamageFrame),
    /// A node of an in-progress card-effect walk. The effect evaluator is
    /// frame-driven: each control-flow node parks here while its children
    /// resolve; the global `drive` loop steps the top frame. A node that needs a pick
    /// suspends *in place* (its `Leaf` is re-pushed carrying what it asks and
    /// stays on top — it *is* the prompt), so this variant can await input
    /// (routed in `resolve_input`, like [`Self::DealDamage`]). Carries its
    /// own [`EvalContext`] snapshot (its grouped
    /// bindings) so resume re-binds without replay.
    Effect(EffectFrame),
    /// See [`ScenarioEndFrame`].
    ScenarioEnd(ScenarioEndFrame),
    /// See [`EliminationFrame`].
    Elimination(EliminationFrame),
    /// See [`NativeTailFrame`].
    NativeTail(NativeTailFrame),
    /// See [`EffectBaseFrame`].
    EffectBase(EffectBaseFrame),
    /// See [`ScenarioSetupFrame`].
    ScenarioSetup(ScenarioSetupFrame),
}

// One `impl_frame!` per variant, in declaration order: the `Frame` downcasts
// and the `From` conversion from payload into frame.
impl_frame!(TimingPointWindow, TimingPointWindowFrame);
impl_frame!(FastWindow, FastWindowFrame);
impl_frame!(AdvanceReverse, AdvanceReverseFrame);
impl_frame!(AcknowledgeForced, AcknowledgeForcedFrame);
impl_frame!(AcknowledgeDraw, AcknowledgeDrawFrame);
impl_frame!(SkillTest, InFlightSkillTest);
impl_frame!(HunterMove, HunterChoice);
impl_frame!(EngagementTie, EngagementTieFrame);
impl_frame!(SpawnChoice, SpawnChoiceFrame);
impl_frame!(TurnChoice, TurnChoiceFrame);
impl_frame!(HandSizeDiscard, HandSizeDiscard);
impl_frame!(EmitEvent, EmitEventFrame);
impl_frame!(TimingPoint, TimingPointFrame);
impl_frame!(SubstitutionPrompt, SubstitutionPromptFrame);
impl_frame!(Mulligan, MulliganFrame);
impl_frame!(EncounterDraw, EncounterDrawFrame);
impl_frame!(EncounterCard, EncounterCardFrame);
impl_frame!(PlayFromHand, PlayFromHandFrame);
impl_frame!(MoveEnter, MoveEnterFrame);
impl_frame!(SlotDiscard, SlotDiscardFrame);
impl_frame!(AdditionalActionChoice, AdditionalActionChoiceFrame);
impl_frame!(HandDiscardCost, HandDiscardCostFrame);
impl_frame!(WaitingWeaknesses, WaitingWeaknessesFrame);
impl_frame!(DelayedEffects, DelayedEffectsFrame);
impl_frame!(ClueAllocation, ClueAllocationFrame);
impl_frame!(MythosPhase, MythosPhaseFrame);
impl_frame!(InvestigationPhase, InvestigationPhaseFrame);
impl_frame!(EnemyPhase, EnemyPhaseFrame);
impl_frame!(UpkeepPhase, UpkeepPhaseFrame);
impl_frame!(InvestigatorTurn, InvestigatorTurnFrame);
impl_frame!(AttackLoop, AttackLoopFrame);
impl_frame!(ActionResolution, ActionResolutionFrame);
impl_frame!(DealDamage, DealDamageFrame);
impl_frame!(Effect, EffectFrame);
impl_frame!(ScenarioEnd, ScenarioEndFrame);
impl_frame!(Elimination, EliminationFrame);
impl_frame!(NativeTail, NativeTailFrame);
impl_frame!(EffectBase, EffectBaseFrame);
impl_frame!(ScenarioSetup, ScenarioSetupFrame);

/// Step cursor for the [`Elimination`](Continuation::Elimination) frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EliminationStep {
    /// Before anyone's steps: ask each investigator this moment defeated by
    /// damage and horror at once which trauma they suffer
    /// (`glossary/Campaign_Play.md`). The frame is the prompt.
    ChooseTrauma {
        /// Who has still to choose, in player order. The first is the one
        /// being asked. Never empty: the last answer moves the step on.
        to_ask: Vec<InvestigatorId>,
    },
    /// Step 0 of the head investigator's elimination: emit the weakness-scoped
    /// game-end timing point. The emit only queues (ADR 0003), so the frame is
    /// kept at `RunSteps` beneath the frames it pushed (ADR 0025), and those
    /// resolve first.
    FireWeaknessGameEnd,
    /// Step 0's abilities have drained. Run the head investigator's steps 1–5
    /// (which remove those same weaknesses from the game) and go on to the next
    /// one's step 0. After the last one, step 6's check runs and the frame pops.
    RunSteps,
}

/// Step cursor for the [`ScenarioSetup`](Continuation::ScenarioSetup) frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScenarioSetupStep {
    /// The lead is asked to start setup. Taken only with
    /// [`GameState::interactive_acknowledge`](crate::state::GameState::interactive_acknowledge)
    /// on; a game with it off begins at [`Run`](Self::Run).
    AwaitConfirm,
    /// Run the scenario module's setup. Its frames resolve above this one.
    Run,
    /// Setup and everything it raised have resolved: pop the frame and begin
    /// round 1.
    BeginRoundOne,
}

/// Step cursor for the [`ScenarioEnd`](Continuation::ScenarioEnd) frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScenarioEndStep {
    /// Emit the `GameEnd` timing point. The emit only queues (ADR 0003), and
    /// its frames resolve above this one.
    EmitGameEnd,
    /// The game-end forced abilities have resolved: announce the ending, place
    /// the victory-point locations in the victory display, and run the scenario
    /// module's resolution. Its frames resolve above this one.
    Resolve,
    /// The resolution and everything it raised have resolved: count each
    /// investigator's experience. The frame leaves the stack, and the game is
    /// over.
    CountExperience,
}

/// How the framework disposes of a drawn encounter card after its Revelation's
/// whole sub-resolution completes.
///
/// Carried by [`Continuation::EncounterCard`] so the unified disposal step
/// (`dispose_encounter_card`) handles both encounter card types from one
/// frame, whatever drew the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EncounterDisposition {
    /// A treachery: discard to its owner's discard pile (or skip, if
    /// persistent — it placed itself during its Revelation).
    Discard,
    /// An enemy: spawn it into play at disposal, as its spawn instruction says,
    /// or engaged with its drawer if it has none.
    Spawn,
}

/// Step cursor for the [`EncounterCard`](Continuation::EncounterCard) frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EncounterCardStep {
    /// The card is in **limbo** on the frame while its draw is announced and
    /// its Revelation resolves. Re-exposed, the frame disposes of it.
    InLimbo,
    /// The card has left limbo: discarded, spawned, handed to the
    /// [`SpawnChoiceFrame`] that asks where it spawns, or removed from the
    /// game with its eliminated bearer. The frame only names it now.
    /// Re-exposed, the frame reads its surge.
    ReadSurge,
}

/// Step cursor for the [`EncounterDraw`](Continuation::EncounterDraw) frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EncounterDrawStep {
    /// The head drawer is asked to draw. The frame is the prompt.
    AwaitConfirm,
    /// The head drawer has drawn, and the card, with every card its surge
    /// draws, resolves above this frame. Re-exposed, the frame moves on to the
    /// next drawer.
    Drawing,
}

/// One node of a frame-driven card-effect walk. See
/// [`Continuation::Effect`]. Stepped by the evaluator's `step_effect_frame`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectFrame {
    /// A `Seq([..])` in progress: run `effects[next]`, advance `next` on each
    /// child pop, complete when `next == effects.len()`.
    Seq {
        /// The sequence's effects.
        effects: Vec<Effect>,
        /// Index of the next child to run.
        next: usize,
        /// The evaluation context for this sequence.
        ctx: EvalContext,
    },
    /// A `ForEach` in progress: the **walking** fan-out. Its target list
    /// is snapshotted when the walk starts, and `next` is the cursor into it.
    /// Each step re-checks `targets[next]` and skips one that has left the game
    /// in the meantime (an investigator no longer `Active`), so an investigator
    /// eliminated partway through is not reached. Otherwise it re-pushes itself
    /// with the cursor advanced and pushes `body` above, with that target bound
    /// as `ctx`'s [`EachBinding`]. The
    /// walk advances when the body's frames have all popped, and pops itself
    /// once the cursor runs off the end.
    ///
    /// **One after another, so only for a body whose intermediate state nobody
    /// can observe.** Anything that triggers on or reads a target's result sees
    /// the earlier targets resolved and the later ones not, where the rules
    /// resolve them all at once
    /// (`glossary/Priority_of_Simultaneous_Resolution.md`: *"Once all necessary
    /// choices have been made, the effect resolves simultaneously upon all
    /// affected entities."*). The two results that can be observed are resolved
    /// together by what owns them, so a card never walks for either: harm to
    /// several is one [deal](HarmDeal), and the defeat of several is one defeat
    /// ([`NativeCx::defeat_investigators`](crate::engine::NativeCx::defeat_investigators)).
    ///
    /// Generic over the kind of target: the list holds [`EachBinding`]s, and
    /// the arm that makes a binding is the only per-kind code.
    ForEach {
        /// The targets, resolved and ordered when the walk started.
        targets: Vec<EachBinding>,
        /// Index of the next target to run the body for.
        next: usize,
        /// The effect run once per target.
        body: Box<Effect>,
        /// The evaluation context the walk began in. Each body run gets a
        /// copy with its own target bound.
        ctx: EvalContext,
    },
    /// A single effect node to evaluate. A terminal effect runs and pops;
    /// `ChooseOne` pushes its chosen branch; `Effect::Deal` may push a
    /// `DealDamage`; `Effect::Native { tag }` runs the native fn.
    /// **Suspends in place** for a pick (`ChooseOne`, a `*::Chosen` target,
    /// a tie for `EnemyTarget::Nearest`, a native choice): the frame is
    /// re-pushed carrying the pick's [`EffectPrompt`], and stays on top — it *is* the prompt. Resume clears
    /// the prompt and re-steps it with `ctx.chosen_option` set; the node
    /// grounds/picks (checked indexing, validate-first) instead of suspending.
    Leaf {
        /// The effect node to evaluate.
        effect: Box<Effect>,
        /// The evaluation context for this node.
        ctx: EvalContext,
        /// What the node asks, while it rests suspended for a pick; `None`
        /// while it is still to be stepped.
        prompt: Option<EffectPrompt>,
    },
    /// The **designated action** of an activated ability, performed as the
    /// rules describe it but modified in the manner the ability carries
    /// (`glossary/Ability.md`). Machete 01020's *"\[action\]:
    /// **Fight.**"* is this frame with a `+1 [combat]` modification, not an
    /// effect that happens to fight.
    ///
    /// A frame rather than a call inside the activation handler because
    /// choosing among 2+ co-located enemies **suspends in place** exactly as
    /// [`Leaf`](Self::Leaf) does, and re-enters on resume with
    /// `ctx.chosen_option` set — the same target-grounding machinery, on the
    /// same evaluation context, so a native predicate reading the chosen enemy
    /// (Machete's `sole_engaged_target`) binds identically either way.
    Designated {
        /// The bold action designator, carrying the ability's modification.
        designator: Box<ActionDesignator>,
        /// The evaluation context for the designated action.
        ctx: EvalContext,
        /// What the action asks — which enemy — while it rests suspended for
        /// the pick; `None` while it is still to be stepped.
        prompt: Option<EffectPrompt>,
    },
}

/// What a suspended [`EffectFrame::Leaf`] or [`EffectFrame::Designated`] asks:
/// the payload of its `PickSingle`, stored on the frame when the node suspends.
///
/// A node's question can be computed only by running it, and for a native that
/// means running card code in the `cards` crate. Storing the answer on the
/// frame is what lets the engine show the prompt again from the frame alone:
/// the prompt table (`engine::dispatch::prompt`) reads it back, rather than
/// re-running the node. Option `i` is `options[i]`, `OptionId(i)` on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectPrompt {
    /// The prompt text.
    pub text: String,
    /// One `(label, anchor)` per offered option, in offered order. An anchor
    /// of `None` renders in the prompt banner (ADR 0011).
    pub options: Vec<(String, Option<OptionTarget>)>,
    /// The board surface the prompt itself renders on, for a decision printed
    /// on one card (ADR 0015); `None` otherwise.
    pub target: Option<OptionTarget>,
    /// Whether the options are board entities or alternatives printed on one
    /// card (ADR 0015).
    pub nature: PromptNature,
    /// Who answers (ADR 0019).
    pub answered_by: Answerer,
}

/// Who answers an [`EffectPrompt`]. The prompt table resolves it to the
/// request's `Responder`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Answerer {
    /// The controller of the frame's evaluation context, whose choice an
    /// effect's is unless the card or a rule gives it to someone else.
    Controller,
    /// The lead investigator, whoever controls the effect, for a tie the card
    /// leaves open, such as two enemies equally near.
    /// `glossary/Choices_and_the_Grim_Rule.md`: *"When investigators are forced
    /// to make a choice and there are multiple valid options, the lead
    /// investigator decides between those options."* It is resolved to
    /// `Responder::Lead`, so a host can show that the lead is deciding
    /// (ADR 0019).
    Lead,
    /// A named investigator. A search is answered by the investigator whose
    /// deck it searches (`glossary/Search.md`: *"that player is permitted to
    /// look at all of the cards in the searched area"*), who may not be the
    /// controller: Old Book of Lore 01031 lets its controller choose another
    /// investigator.
    Investigator(InvestigatorId),
}

/// The rest of an action once its costs are paid.
///
/// It is what a parked [`Continuation::ActionResolution`] frame runs once its
/// attack-of-opportunity loop completes, or what taking an action that provokes
/// none performs at once. The basic-action variants carry only the action's
/// *parameters*; board-dependent values (Investigate difficulty, enemy
/// presence) are re-derived live on resume so a mid-action board change is
/// reflected. The exception is
/// [`ActivateAbility`](ActionResume::ActivateAbility), which snapshots its
/// resolved effect (fixed at activation, not board-dependent) — see its docs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionResume {
    /// Relocate the investigator (and engaged enemies) to `destination`.
    Move { destination: LocationId },
    /// Begin the Investigate skill test on the investigator's location.
    Investigate,
    /// Gain 1 resource.
    Resource,
    /// Engage `enemy`.
    Engage { enemy: EnemyId },
    /// Draw 1 card (with the empty-deck penalty path).
    Draw,
    /// Fight `enemy`. Never parked: a basic Fight provokes no attack of
    /// opportunity, so taking it performs it at once.
    Fight { enemy: EnemyId },
    /// Evade `enemy`. Never parked, for the same reason as
    /// [`Fight`](ActionResume::Fight).
    Evade { enemy: EnemyId },
    /// Resolve the activated ability for `source` after its `AoO` loop:
    /// perform its designated action, then run its residual `effect`. Unlike
    /// the basic actions, this snapshots both rather than re-deriving them: an
    /// ability's declaration is fixed at activation (not board-dependent), and
    /// the source may have self-discarded as a cost (First Aid 01019 depleting
    /// its last supply), so a live re-resolution by source would be fragile.
    /// `source`, `code` and `address` are kept only for the eval context.
    ActivateAbility {
        /// The ability source — the eval context's `source` on resume.
        source: AbilitySource,
        /// The source's printed code — the eval context's origin on resume.
        /// Taken before the costs are paid, since one of them may discard the
        /// card (Knife 01086).
        code: CardCode,
        /// Where the ability is printed. The eval context's
        /// [granting card](EvalContext::granting_card) comes from it on resume.
        address: AbilityAddress,
        /// The bold action designator the ability prints, if any — what
        /// **performs the action**, snapshotted at activation exactly as
        /// `effect` is. Flashlight 01087's **Investigate** is performed here,
        /// after the loop; a designated **Fight** or **Resign** never reaches
        /// this frame at all, being AoO-exempt.
        designator: Option<ActionDesignator>,
        /// The ability's residual effect, resolved at activation, run after the
        /// designated action. Empty for every ability implemented today.
        effect: Box<Effect>,
    },
    /// Complete a non-fast card play after its `AoO` loop: run the card's
    /// `OnPlay` effects and, for an asset, move it into play. The card has
    /// already been announced (`PlayCommenced`) and has left hand — it rides this
    /// frame across the whole `AoO` suspension, and its code re-derives the
    /// destination + `OnPlay` abilities from the registry on resume.
    PlayCard {
        /// The card mid-play — see [`Continuation::take_limbo_cards`].
        card: Option<CardCode>,
    },
}

impl Continuation {
    /// True if this is a `*Phase` anchor: an
    /// [Inert](FrameActivity::Inert) framework frame the main loop's `drive`
    /// wakes when a child frame pops, never one that awaits player input
    /// itself.
    ///
    /// A *kind* predicate, not an activity: it is what the ADR 0003 check
    /// against [queued abilities](Self::is_queued_ability) keys on, and is
    /// separate from the [profile](Self::profile) for that reason.
    #[must_use]
    pub fn is_phase_anchor(&self) -> bool {
        matches!(
            self,
            Continuation::MythosPhase(_)
                | Continuation::InvestigationPhase(_)
                | Continuation::EnemyPhase(_)
                | Continuation::UpkeepPhase(_)
        )
    }

    /// True if this frame is something a timing-point emit queued and the
    /// `drive` loop still owes resolution: the ability's effect frame, its
    /// interactive acknowledge, an open window / forced ordering run, or the
    /// `when → at → after` coordinator pair.
    ///
    /// Emitting a timing point queues rather than resolves (ADR 0003), so such a
    /// frame appearing *beneath* a [phase anchor](Self::is_phase_anchor) means a
    /// transition was pushed over work that had not happened yet — and since
    /// anchors pop-and-push rather than drain, that frame is stranded for the
    /// rest of the scenario. [`ContinuationStack`]'s checked push
    /// debug-asserts against it.
    #[must_use]
    pub fn is_queued_ability(&self) -> bool {
        matches!(
            self,
            Continuation::Effect(_)
                | Continuation::AcknowledgeForced(_)
                | Continuation::TimingPointWindow(_)
                | Continuation::EmitEvent(_)
                | Continuation::TimingPoint(_)
                // Not queued *by* an emit — `elimination::eliminate` pushes
                // it — but it owes the loop the emit itself plus steps 1–6, and
                // burying it strands an elimination mid-sequence exactly as it
                // would strand an ability. Nothing can bury it today (an anchor
                // is only ever pushed with an anchor on top, i.e. beneath this
                // frame); it is included so that stays true by assertion rather
                // than by luck.
                | Continuation::Elimination(_)
                // Not queued by an emit either, but the rest of a native's
                // effect is owed work the same way (ADR 0020).
                | Continuation::NativeTail(_)
                // Sits above a queued draw condition, whose card it shows.
                | Continuation::AcknowledgeDraw(_)
                // Marks an effect that is still resolving above it, so it is
                // owed work exactly as that effect's frames are.
                | Continuation::EffectBase(_)
                // Owes the resolution of the weaknesses still waiting.
                | Continuation::WaitingWeaknesses(_)
                // Owes the delayed effects and waiting tests that have come due.
                | Continuation::DelayedEffects(_)
                // Owes the scenario's setup, or the start of round 1.
                | Continuation::ScenarioSetup(_)
        )
    }

    /// This frame's [`FrameProfile`]: how play treats it while it is the top
    /// frame, and what a latched scenario resolution does to it.
    ///
    /// **The one per-frame decision.** [`awaits_input`](Self::awaits_input),
    /// input routing's gate, the `drive` loop's idle arms and the scenario-end
    /// gate ([`cancelled_by_scenario_end`](Self::cancelled_by_scenario_end)) are
    /// all derived from it, so they cannot disagree. Exhaustive with no wildcard,
    /// so a new [`Continuation`] variant does not compile until it is classified.
    ///
    /// What a Prompt frame *asks* is the other per-frame decision, and lives
    /// beside the engine code it needs: the prompt table,
    /// `engine::dispatch::prompt::request`, the same exhaustive match over
    /// every kind, which builds the request from the frame.
    ///
    /// Computed from the frame's *value*, not just its variant: an event window
    /// is a prompt only while it has candidates, the open turn only while it is
    /// not ending, a deal of damage only while it distributes, an attack loop
    /// only at its order pick, a timing cell only while it asks how the scenario
    /// ends, an elimination only while it asks which trauma to suffer.
    ///
    /// The scenario-end disposition is ADR 0004's classification. Rules
    /// Reference: *"Some instructions in the act and agenda decks (as well as on
    /// other encounter cardtypes) contain resolution points, in the format of:
    /// '(→R#).' If a resolution point is reached, the scenario ends."* A frame
    /// that is an **opportunity to act** or part of the **framework sequence**
    /// is cancelled when it reaches the top; a frame that is **mandatory
    /// resolution already under way** completes. See
    /// `docs/adr/0004-a-latched-resolution-cancels-opportunities-not-resolutions.md`.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "one exhaustive match arm per `Continuation` kind"
    )]
    pub fn profile(&self) -> FrameProfile {
        let (activity, scenario_end) = match self {
            // An event window or forced run is the prompt while it has
            // candidates; empty, the `drive` loop closes it on sight, unless a
            // reaction window's re-scan adds a play to it. A reaction window is an
            // opportunity the ended scenario cancels — act 01110's ruling that
            // its Forced objective "will trigger as soon as you defeat the Ghoul
            // Priest, before any 'After you defeat an enemy' reactions can be
            // used" is only honoured if Roland Banks' window never opens at all.
            // The forced run is the 2+-simultaneous half of the dispatch that
            // queues a lone forced ability's `AcknowledgeForced`, so the two
            // travel together as mandatory resolution.
            Continuation::TimingPointWindow(TimingPointWindowFrame {
                mode, candidates, ..
            }) => (
                if candidates.is_empty() {
                    FrameActivity::Driven
                } else {
                    FrameActivity::Prompt
                },
                match mode {
                    TimingMode::Reaction => ScenarioEndDisposition::Cancel,
                    TimingMode::Forced => ScenarioEndDisposition::Complete,
                },
            ),
            // Mandatory resolution that rests as its own prompt (the `drive`
            // loop surfaces it, or steps it until it rests): the advance's flip
            // acknowledge, the forced acknowledge, a drawn encounter card's
            // acknowledge, the skill test's commit window and result pause, a
            // substitution choice, a slot make-room pick, a spawn choice, an effect node's
            // pick, a defeat's `at` cell asking how the scenario ends,
            // an elimination asking which trauma to suffer (at their other steps
            // those two are sequencing, below).
            Continuation::AdvanceReverse(_)
            | Continuation::TimingPoint(TimingPointFrame {
                sub: TimingSub::ChooseEnding(_),
                ..
            })
            | Continuation::Elimination(EliminationFrame {
                step: EliminationStep::ChooseTrauma { .. },
                ..
            })
            | Continuation::AcknowledgeForced(_)
            | Continuation::AcknowledgeDraw(_)
            | Continuation::SkillTest(_)
            | Continuation::SubstitutionPrompt(_)
            | Continuation::Effect(_)
            // A cost being paid: the ability is initiated, its use recorded and
            // its other costs paid, with its effect parked beneath — under way.
            | Continuation::HandDiscardCost(_)
            // A group's clue cost being paid for an act advance that has
            // started: nothing is spent until every share is settled, and the
            // advance runs from it.
            | Continuation::ClueAllocation(_)
            // Holds the asset mid-entry, in no zone (ADR 0002): discarding the
            // frame would leak the card out of every zone.
            | Continuation::SlotDiscard(_)
            // Holds the drawn enemy, in no zone either. An engagement tie is
            // cancelled because its enemy is already in place, which isn't so
            // here.
            | Continuation::SpawnChoice(_) => (
                FrameActivity::Prompt,
                ScenarioEndDisposition::Complete,
            ),
            // Weaknesses drawn together are a prompt while two or more wait, and
            // the last one resolves unasked. Each *"must"* resolve, so they
            // complete.
            Continuation::WaitingWeaknesses(weaknesses) => (
                if weaknesses.asks_the_order() {
                    FrameActivity::Prompt
                } else {
                    FrameActivity::Driven
                },
                ScenarioEndDisposition::Complete,
            ),
            // Delayed effects and waiting tests: a prompt while two or more
            // different ones wait. None of those still on the frame has started, so an ended scenario
            // drops them; one that has started sits above, and completes.
            Continuation::DelayedEffects(delayed) => (
                if delayed.asks_the_order() {
                    FrameActivity::Prompt
                } else {
                    FrameActivity::Driven
                },
                ScenarioEndDisposition::Cancel,
            ),
            // A deal of damage is an assign prompt while it distributes; its
            // other steps are sequencing the loop dispatches on sight. Under way
            // either way: half of it is the placement, and abandoning it would
            // leave an assignment that never lands.
            Continuation::DealDamage(DealDamageFrame { step, .. }) => (
                match step {
                    DealDamageStep::Distribute { .. } => FrameActivity::Prompt,
                    DealDamageStep::Announce | DealDamageStep::Finish => FrameActivity::Driven,
                },
                ScenarioEndDisposition::Complete,
            ),
            // Framework prompts. Hunter movement and engagement ties are board
            // maintenance whose prompt would otherwise be put to a player after
            // the game is over, and whose outcome no longer reaches state anyone
            // reads; the rest are the framework sequence, in which nothing
            // further in the round happens.
            //
            // A framework Fast window is a prompt with or without candidates:
            // `ResolveInput::Skip` closes it, and the loop surfaces its
            // eligible plays as a skippable choice. An opportunity, so cancelled.
            //
            // The additional-action choice is put before the action is paid
            // for, so nothing of the action is under way yet: an opportunity.
            Continuation::FastWindow(_)
            | Continuation::AdditionalActionChoice(_)
            | Continuation::HunterMove(_)
            | Continuation::EngagementTie(_)
            | Continuation::TurnChoice(_)
            | Continuation::HandSizeDiscard(_)
            | Continuation::Mulligan(_) => (
                FrameActivity::Prompt,
                ScenarioEndDisposition::Cancel,
            ),
            // The encounter-draw loop asks its head drawer to draw, then waits
            // beneath what they drew. Framework sequence either way.
            Continuation::EncounterDraw(EncounterDrawFrame { step, .. }) => (
                match step {
                    EncounterDrawStep::AwaitConfirm => FrameActivity::Prompt,
                    EncounterDrawStep::Drawing => FrameActivity::Driven,
                },
                ScenarioEndDisposition::Cancel,
            ),
            // The open turn surfaces its legal-action menu. Once an action
            // was taken, it is driven instead: the loop reopens the turn's
            // player window above it. Once `ending`, it is the rotation tail
            // the loop drives after a suspending `EndOfTurn` forced resolved.
            Continuation::InvestigatorTurn(turn) => {
                let activity = if turn.awaits_menu() {
                    FrameActivity::Prompt
                } else {
                    FrameActivity::Driven
                };
                (activity, ScenarioEndDisposition::Cancel)
            }
            // The attack loop is the attack-order pick at `PickOrder` and
            // otherwise re-exposed beneath the head attacker's coordinator, which
            // owns any prompt the attack raises.
            Continuation::AttackLoop(AttackLoopFrame { stage, .. }) => (
                match stage {
                    AttackLoopStage::PickOrder => FrameActivity::Prompt,
                    AttackLoopStage::Attacking => FrameActivity::Driven,
                },
                ScenarioEndDisposition::Cancel,
            ),
            // A drawn encounter card holds a card in no zone (ADR 0002) until it
            // is disposed of, so it completes. All that is left after that is
            // its surge, a new draw, which is cancelled.
            Continuation::EncounterCard(EncounterCardFrame { step, .. }) => (
                FrameActivity::Driven,
                match step {
                    EncounterCardStep::InLimbo => ScenarioEndDisposition::Complete,
                    EncounterCardStep::ReadSurge => ScenarioEndDisposition::Cancel,
                },
            ),
            // Setup's frame asks the lead to start it, then only says what
            // follows: setup itself, then round 1, neither of which happens
            // once the scenario has ended. What a running setup still owes sits
            // above it and completes.
            Continuation::ScenarioSetup(ScenarioSetupFrame { step }) => (
                match step {
                    ScenarioSetupStep::AwaitConfirm => FrameActivity::Prompt,
                    ScenarioSetupStep::Run | ScenarioSetupStep::BeginRoundOne => {
                        FrameActivity::Driven
                    }
                },
                ScenarioEndDisposition::Cancel,
            ),
            // Internal sequencing that pushes the prompt above itself rather
            // than being it: the `when → at → after` coordinators, and the
            // frames awaiting the framework's disposal of a card in no zone (ADR
            // 0002) or the rest of an action already taken (ADR 0004 — half-
            // resolving it is harder to reason about than completing it).
            Continuation::EmitEvent(_)
            | Continuation::TimingPoint(_)
            | Continuation::PlayFromHand(_)
            | Continuation::MoveEnter(_)
            | Continuation::ActionResolution(_)
            // An elimination at its steps: the acknowledge its step-0 emit queues
            // is the prompt, and steps 1–6 ask nothing. `glossary/Elimination.md`
            // runs them "Any time a player is eliminated", and the weaknesses
            // whose game-end abilities drain above it are still in play until it
            // resumes.
            | Continuation::Elimination(_)
            // The rest of a native's effect, waiting on what its earlier exits
            // pushed: the effect is under way, and its prompts sit above it.
            | Continuation::NativeTail(_)
            // The bottom of an effect that is under way above it.
            | Continuation::EffectBase(_)
            // The ending itself.
            | Continuation::ScenarioEnd(_) => (
                FrameActivity::Driven,
                ScenarioEndDisposition::Complete,
            ),
            // Phase anchors wake only when a child frame pops; the framework
            // sequence they carry is over once the scenario has ended.
            Continuation::MythosPhase(_)
            | Continuation::InvestigationPhase(_)
            | Continuation::EnemyPhase(_)
            | Continuation::UpkeepPhase(_) => (
                FrameActivity::Inert,
                ScenarioEndDisposition::Cancel,
            ),
        };
        FrameProfile {
            activity,
            scenario_end,
        }
    }

    /// True if a latched scenario resolution cancels this frame: its
    /// [profile](Self::profile)'s disposition is
    /// [`Cancel`](ScenarioEndDisposition::Cancel).
    #[must_use]
    pub fn cancelled_by_scenario_end(&self) -> bool {
        self.profile().scenario_end == ScenarioEndDisposition::Cancel
    }

    /// True if this frame is a prompt: its [profile](Self::profile)'s activity
    /// is [`Prompt`](FrameActivity::Prompt), so it may rest on top at an `apply`
    /// boundary and `resolve_input` accepts a response for it.
    #[must_use]
    pub fn awaits_input(&self) -> bool {
        self.profile().activity == FrameActivity::Prompt
    }

    /// The resolution candidates of an open window/run on the stack —
    /// a [`TimingPointWindow`](Self::TimingPointWindow) (event windows and the
    /// forced-ability run) or a [`FastWindow`](Self::FastWindow) (framework
    /// windows). Lets the shared resolution driver read candidates without
    /// caring which window frame it is. `None` for any other frame.
    #[must_use]
    pub fn pending_candidates(&self) -> Option<&Vec<ResolutionCandidate>> {
        match self {
            Continuation::TimingPointWindow(TimingPointWindowFrame { candidates, .. })
            | Continuation::FastWindow(FastWindowFrame { candidates, .. }) => Some(candidates),
            _ => None,
        }
    }

    /// Mutable counterpart to [`Self::pending_candidates`].
    pub fn pending_candidates_mut(&mut self) -> Option<&mut Vec<ResolutionCandidate>> {
        match self {
            Continuation::TimingPointWindow(TimingPointWindowFrame { candidates, .. })
            | Continuation::FastWindow(FastWindowFrame { candidates, .. }) => Some(candidates),
            _ => None,
        }
    }

    /// The investigators who have passed an open window or framework Fast
    /// window since an option last resolved in it (ADR 0019). `None` for any
    /// other frame.
    #[must_use]
    pub fn window_passes(&self) -> Option<&[InvestigatorId]> {
        match self {
            Continuation::TimingPointWindow(TimingPointWindowFrame { passed, .. })
            | Continuation::FastWindow(FastWindowFrame { passed, .. }) => Some(passed),
            _ => None,
        }
    }

    /// Mutable counterpart to [`Self::window_passes`].
    pub fn window_passes_mut(&mut self) -> Option<&mut Vec<InvestigatorId>> {
        match self {
            Continuation::TimingPointWindow(TimingPointWindowFrame { passed, .. })
            | Continuation::FastWindow(FastWindowFrame { passed, .. }) => Some(passed),
            _ => None,
        }
    }

    /// Take every **limbo** card of `investigator`'s off this frame, each with
    /// its owner, leaving the frame in place holding nothing of theirs.
    ///
    /// A card in limbo is in no zone (`glossary/Limbo.md`), so elimination's
    /// hand/deck/discard drain cannot reach it: its sweep asks this of every
    /// frame on the stack. Exhaustive with no wildcard, over the frames and over
    /// the [`ActionResume`] inside an action resolution, so a new one does not
    /// compile until it has answered. A frame that only *names* a card
    /// that is somewhere else (a window candidate, a test's origin card, an
    /// advancing act's code) holds none. A [`NativeTail`](Self::NativeTail) can
    /// carry a card an op has yet to place, but only one the encounter deck
    /// owns, so it answers none for every investigator.
    ///
    /// Three kinds of card are in limbo:
    ///
    /// - an **in-progress play**, between Rules Reference Appendix I steps 3 and
    ///   4, which is the player's own card. One frame at a time holds it, and
    ///   each hand-off pops the frame it came from:
    ///   [`ActionResolution`](Self::ActionResolution) across the
    ///   attack-of-opportunity loop, then [`PlayFromHand`](Self::PlayFromHand)
    ///   across the `OnPlay` effect, then [`SlotDiscard`](Self::SlotDiscard)
    ///   across a make-room prompt. TODO(#649): the rules put a play in limbo
    ///   only after its attacks of opportunity. A `SlotDiscard` also holds an
    ///   asset that is entering without being played (see [`AssetEntry`]), so
    ///   its card comes back with the owner the instance records: Lita Chantler
    ///   01117, whose control is being taken, is the scenario's.
    /// - a **committed card**, on the [`SkillTest`](Self::SkillTest) it was
    ///   committed to, whoever is performing it. It is its committer's, so other
    ///   committers' cards stay for the test's teardown. Its
    ///   [destination](CommittedCard::destination) is dropped: elimination
    ///   removes it from the game wherever ST.8 would have sent it.
    /// - a **resolving encounter card**, on its
    ///   [`EncounterCard`](Self::EncounterCard), if `investigator` owns it: an
    ///   encounter-cardtype weakness they drew. One the encounter deck owns
    ///   stays, and the frame's own disposal files it. An enemy moves on to a
    ///   [`SpawnChoice`](Self::SpawnChoice) while where it spawns is asked, and
    ///   the same goes for it there.
    ///
    /// Taking rather than copying is what keeps the frame's own disposal from
    /// placing a card elimination has already removed from the game. Nothing
    /// but elimination empties an `ActionResolution` or a `SlotDiscard` frame in
    /// place, which is what lets their resume paths treat "emptied" and
    /// "controller is no longer `Active`" as the same condition. See
    /// `docs/adr/0002-in-progress-play-lives-on-its-frame.md`.
    pub fn take_limbo_cards(&mut self, investigator: InvestigatorId) -> Vec<(CardCode, Owner)> {
        let own = Owner::Investigator(investigator);
        let held = match self {
            Continuation::ActionResolution(ActionResolutionFrame {
                investigator: player,
                resume,
            }) => match resume {
                ActionResume::PlayCard { card } => card
                    .take_if(|_| *player == investigator)
                    .map(|code| (code, own)),
                ActionResume::Move { .. }
                | ActionResume::Investigate
                | ActionResume::Resource
                | ActionResume::Engage { .. }
                | ActionResume::Draw
                | ActionResume::Fight { .. }
                | ActionResume::Evade { .. }
                | ActionResume::ActivateAbility { .. } => None,
            },
            Continuation::PlayFromHand(PlayFromHandFrame {
                investigator: player,
                card,
            }) => card
                .take_if(|_| *player == investigator)
                .map(|code| (code, own)),
            Continuation::SlotDiscard(SlotDiscardFrame {
                investigator: player,
                card,
                entry: _,
            }) => card
                .take_if(|_| *player == investigator)
                .map(|asset| (asset.code, asset.owner)),
            Continuation::EncounterCard(frame) => {
                let taken = frame.in_limbo().filter(|_| frame.owner == own).cloned();
                if taken.is_some() {
                    frame.step = EncounterCardStep::ReadSurge;
                }
                taken.map(|code| (code, own))
            }
            Continuation::SpawnChoice(SpawnChoiceFrame { card, owner, .. }) => {
                card.take_if(|_| *owner == own).map(|code| (code, own))
            }
            Continuation::SkillTest(test) => {
                let (theirs, others): (Vec<_>, Vec<_>) = mem::take(&mut test.committed)
                    .into_iter()
                    .partition(|c| c.committer == investigator);
                test.committed = others;
                return theirs.into_iter().map(|c| (c.code, own)).collect();
            }
            Continuation::TimingPointWindow(_)
            | Continuation::FastWindow(_)
            | Continuation::AdvanceReverse(_)
            | Continuation::AcknowledgeForced(_)
            | Continuation::AcknowledgeDraw(_)
            | Continuation::HunterMove(_)
            | Continuation::EngagementTie(_)
            | Continuation::TurnChoice(_)
            | Continuation::HandSizeDiscard(_)
            | Continuation::EmitEvent(_)
            | Continuation::TimingPoint(_)
            | Continuation::SubstitutionPrompt(_)
            | Continuation::Mulligan(_)
            | Continuation::EncounterDraw(_)
            | Continuation::MoveEnter(_)
            | Continuation::AdditionalActionChoice(_)
            | Continuation::HandDiscardCost(_)
            | Continuation::WaitingWeaknesses(_)
            | Continuation::DelayedEffects(_)
            | Continuation::ClueAllocation(_)
            | Continuation::MythosPhase(_)
            | Continuation::InvestigationPhase(_)
            | Continuation::EnemyPhase(_)
            | Continuation::UpkeepPhase(_)
            | Continuation::InvestigatorTurn(_)
            | Continuation::AttackLoop(_)
            | Continuation::DealDamage(_)
            | Continuation::Effect(_)
            | Continuation::ScenarioEnd(_)
            | Continuation::Elimination(_)
            | Continuation::NativeTail(_)
            | Continuation::EffectBase(_)
            | Continuation::ScenarioSetup(_) => None,
        };
        held.into_iter().collect()
    }

    /// Whether the frame is the mandatory forced-ability run. `false` for reaction
    /// windows and non-window frames.
    #[must_use]
    pub fn is_forced(&self) -> bool {
        matches!(
            self,
            Continuation::TimingPointWindow(TimingPointWindowFrame {
                mode: TimingMode::Forced,
                ..
            })
        )
    }

    /// The [`TimingEvent`] that opened this frame,
    /// if it is a [`TimingPointWindow`](Self::TimingPointWindow) (event window
    /// or forced run). `None` for [`FastWindow`](Self::FastWindow) framework
    /// windows (no timing event) and non-window frames. Lets the driver bind
    /// event-specific `EvalContext` (the attacking enemy, the would-be discovery
    /// count) directly from the timing event.
    #[must_use]
    pub fn window_timing_event(&self) -> Option<&TimingEvent> {
        match self {
            Continuation::TimingPointWindow(TimingPointWindowFrame { event, .. }) => Some(event),
            _ => None,
        }
    }

    /// Whether this frame is an open window that admits Fast plays: a
    /// [`FastWindow`](Self::FastWindow) player window or a
    /// [`TimingPointWindow`](Self::TimingPointWindow) reaction window. Forced
    /// runs and non-window frames admit none. It does not depend on who asks:
    /// who may act is the turn checks' question, in legality.
    #[must_use]
    pub fn permits_fast(&self) -> bool {
        matches!(
            self,
            Continuation::FastWindow(_)
                | Continuation::TimingPointWindow(TimingPointWindowFrame {
                    mode: TimingMode::Reaction,
                    ..
                })
        )
    }
}

/// A frame's one classification — see [`Continuation::profile`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameProfile {
    /// How play treats the frame while it is on top.
    pub activity: FrameActivity,
    /// What a latched scenario resolution does to the frame (ADR 0004).
    pub scenario_end: ScenarioEndDisposition,
}

/// How play treats a frame while it is the top of the stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameActivity {
    /// The `drive` loop advances it; it never rests on top at an `apply`
    /// boundary, and `resolve_input` rejects it.
    Driven,
    /// It may rest on top at an `apply` boundary, and `resolve_input` accepts a
    /// response for it. The `drive` loop may still step it — the open turn
    /// surfaces its menu, a skill test advances to its commit window — but it is
    /// the one activity a frame can be waiting in when `apply` returns.
    Prompt,
    /// Neither the loop's step nor input advances it: a phase anchor, woken
    /// only when a child frame pops.
    Inert,
}

/// What a latched scenario resolution does to a frame when it reaches the top
/// (ADR 0004: a latched resolution cancels opportunities, not resolutions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScenarioEndDisposition {
    /// An opportunity to act, or the framework sequence: discarded.
    Cancel,
    /// Mandatory resolution already under way: completes.
    Complete,
}

/// The Mythos-phase child-pop boundary an anchor resumes at.
/// Names the framework window whose close re-enters the Mythos driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MythosResume {
    /// Just entered: the loop's `advance` runs the phase opening
    /// (round bump, `PhaseStarted`, steps 1.1–1.4) and replaces this with the
    /// running anchor.
    Entry,
    /// Step 1.1's `PhaseStarted { Mythos }` forced abilities are *queued* above
    /// this anchor. On re-exposure, run steps 1.2/1.3 (place doom, check
    /// the threshold) and re-park at [`Draws`](Self::Draws). Set by
    /// `mythos_phase` before it emits, per ADR 0003.
    AfterPhaseStartForced,
    /// After step 1.2/1.3 (doom + agenda advance, incl. a suspending reverse)
    /// have resolved: run the step-1.4 encounter draws. `mythos_phase` parks the
    /// anchor here and the 1.4 draws run from `anchor_on_child_pop` once any
    /// `AdvanceReverse` frame above the anchor pops.
    Draws,
    /// Post-step-1.4 (encounter draws done) window closed; run `mythos_phase_end`.
    AfterDraws,
    /// Step 1.5's `PhaseEnded { Mythos }` forced abilities are *queued* above
    /// this anchor — Wizard of the Order 01170 prints one. On
    /// re-exposure, run the Mythos → Investigation transition. Set by
    /// `mythos_phase_end` before it emits, per ADR 0003.
    AfterPhaseEndForced,
}

/// The Investigation-phase child-pop boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InvestigationResume {
    /// Just entered: the loop's `advance` runs the phase opening.
    Entry,
    /// Step 2.1's `PhaseStarted { Investigation }` forced abilities are *queued*
    /// above this anchor. On re-exposure, open the post-2.1 player
    /// window and re-park at [`Begins`](Self::Begins). Set by
    /// `investigation_phase` before it emits, per ADR 0003.
    AfterPhaseStartForced,
    /// Post-2.1 window closed; run step 2.2 for the round's first turn.
    Begins,
    /// Step 2.2's `TurnBegan` sequence is *queued* above this anchor — its
    /// `after` cell, where On the Lam 01010 is played. On re-exposure, open
    /// the post-2.2 player window and re-park at [`TurnBegins`](Self::TurnBegins).
    /// Set by `begin_investigator_turn` before it emits, per ADR 0003.
    AfterTurnBegan,
    /// Post-2.2 turn-begins window closed; the investigator now acts, in an
    /// `InvestigatorTurn` frame pushed above this anchor.
    TurnBegins,
    /// Step 2.3's `PhaseEnded { Investigation }` forced abilities are *queued*
    /// above this anchor. On re-exposure, run the Investigation → Enemy
    /// transition. Set by `investigation_phase_end` before it emits, per ADR
    /// 0003.
    AfterPhaseEndForced,
}

/// The Enemy-phase child-pop boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EnemyResume {
    /// Just entered: the loop's `advance` runs the phase opening.
    Entry,
    /// Step 3.1's `PhaseStarted { Enemy }` forced abilities are *queued* above
    /// this anchor — Dunwich's Hunting Horror 02141, Peter Clover 02079
    /// and agenda 02065 all print one. On re-exposure, run step 3.2 (hunter
    /// movement) and the step-3.3 attack-loop kickoff. Set by `enemy_phase`
    /// before it emits, per ADR 0003.
    AfterPhaseStartForced,
    /// Step 3.2: hunter enemies are moving, and this hunter is the last one
    /// processed. Parked before each hunter moves (ADR 0003), so a choice it
    /// leaves (a [direction tie](HunterChoice) or an
    /// [engagement tie](EngagementTieFrame) on arrival) resolves above this
    /// anchor. On re-exposure, the next eligible hunter in enemy-id order
    /// moves; after the last, the step-3.3 attack loop starts.
    HuntersAfter(EnemyId),
    /// This investigator's before-attacked window closed; resolve their
    /// engaged enemies' attacks (step 3.3). Set by `open_attack_window`.
    BeforeInvestigatorAttacked(InvestigatorId),
    /// After-all-investigators-attacked window closed; run `enemy_phase_end`.
    AfterAllAttacked,
    /// Step 3.4's `PhaseEnded { Enemy }` forced abilities (agenda 01107's Ghoul
    /// move) are *queued* above this anchor. On re-exposure — once those frames
    /// have resolved — run the Enemy → Upkeep transition. Set by
    /// `enemy_phase_end` before it emits, so the transition can never be pushed
    /// on top of an ability the emit just queued (ADR 0003).
    AfterPhaseEndForced,
}

/// The Upkeep-phase child-pop boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpkeepResume {
    /// Just entered: the loop's `advance` runs the phase opening.
    Entry,
    /// Step 4.1's `PhaseStarted { Upkeep }` forced abilities are *queued* above
    /// this anchor. On re-exposure, open the post-4.1 player window and
    /// re-park at [`Begins`](Self::Begins). Set by `upkeep_phase` before it
    /// emits, per ADR 0003.
    AfterPhaseStartForced,
    /// Post-4.1 window closed; run `upkeep_resume` (steps 4.2–4.6).
    Begins,
    /// Step 4.3 readied enemies into engagement ties, and their
    /// [`EngagementTie`](Continuation::EngagementTie) frame sits above this
    /// anchor for the lead to answer. On re-exposure — once every tie is
    /// answered — run the step-4.4 draws from the first investigator, then 4.5
    /// and 4.6. Parked before 4.3 runs; with no tie, 4.4 follows 4.3 inline and
    /// its draws re-park the anchor at once.
    AfterReady,
    /// Step 4.4's per-investigator cursor: `drew` has drawn their card, and the
    /// draw pushed frames above this anchor (the deck-out horror's deal, a drawn
    /// weakness's Revelation) that ceded to the drive loop. On re-exposure —
    /// once `drew`'s draw has completely resolved — the next active investigator
    /// in player order draws, or, after the last, each investigator gains 1
    /// resource and 4.5 + 4.6 run. Appendix II 4.4: *"In player order, each
    /// investigator draws 1 card. Once those cards have been drawn, each
    /// investigator gains 1 resource."*
    Drawing {
        /// The investigator whose draw is resolving above the anchor.
        drew: InvestigatorId,
    },
    /// Step 4.4 is complete (every draw and resource): on re-exposure of the
    /// anchor, run 4.5 (hand size) + 4.6 (phase end). The engine runs 4.5
    /// inline once 4.4 completes, so only a staged state rests here
    /// (`GameStateBuilder::ending_upkeep_phase`).
    AfterDraw,
    /// Step 4.6's `PhaseEnded { Upkeep }` forced abilities are *queued* above
    /// this anchor. On re-exposure — once those frames have resolved — expire
    /// round-lifetime lasting effects, then emit `RoundEnded` (the mirror of
    /// [`EnemyResume::AfterPhaseEndForced`]).
    /// The round-end emit lives in this arm rather than inline after the
    /// phase-end emit precisely because the latter queues rather than resolves.
    AfterPhaseEndForced,
    /// The round-end `EmitEvent` coordinator (the `when` act advance + the `at`
    /// doom) popped; run `upkeep_round_end_teardown` (Upkeep → Mythos). Set
    /// before the coordinator is queued.
    AfterRoundEnd,
}

/// The cursor of a [`Continuation::EmitEvent`] walk: one triggering condition's
/// timing sequence.
///
/// The Rules Reference puts the condition's own resolution *inside* the
/// sequence — `glossary/Nested_Sequences.md`: *"Each time a triggering condition
/// occurs, the following sequence is followed: 1) execute "when..." effects that
/// interrupt that triggering condition, (2) resolve the triggering condition,
/// and then, (3) execute "after..." effects in response to that triggering
/// condition."* [`ResolveCondition`](Self::ResolveCondition) is that step 2; the
/// `At` cell sits between it and `After` per `glossary/At.md`.
///
/// Who performs step 2 is the engine-internal `ConditionResolution` classification,
/// dispatched from the timing event's own value — the frame is serialized, so
/// the step cannot hold a closure. See
/// `docs/adr/0008-a-triggering-condition-resolves-inside-its-own-sequence.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EmitStep {
    /// The `when` cell: abilities that interrupt the condition, resolving
    /// before its impact lands. Walked only for a coordinator-owned condition —
    /// a caller-owned one has already mutated, so an interrupt here would
    /// resolve *after* the thing it meant to interrupt.
    When,
    /// Step 2: resolve the triggering condition itself. A no-op for a
    /// caller-owned condition (the emitting caller already mutated).
    ResolveCondition,
    /// The `at` cell: `at …` / `if …` abilities, between the when and after
    /// cells.
    At,
    /// The `after` cell: abilities responding to the fully-resolved condition.
    After,
}

impl EmitStep {
    /// The timing cell this step scans for abilities, or `None` for the
    /// resolve step (which scans nothing — it resolves the condition).
    #[must_use]
    pub fn cell(self) -> Option<EventTiming> {
        match self {
            EmitStep::When => Some(EventTiming::When),
            EmitStep::ResolveCondition => None,
            EmitStep::At => Some(EventTiming::At),
            EmitStep::After => Some(EventTiming::After),
        }
    }

    /// The next step in the sequence, or `None` once `After` is done (the
    /// coordinator pops).
    #[must_use]
    pub fn next(self) -> Option<Self> {
        match self {
            EmitStep::When => Some(EmitStep::ResolveCondition),
            EmitStep::ResolveCondition => Some(EmitStep::At),
            EmitStep::At => Some(EmitStep::After),
            EmitStep::After => None,
        }
    }

    /// Every cell of the sequence, in order: the cursor walked from its start,
    /// keeping the steps that are cells.
    ///
    /// For a caller asking about the **whole sequence** rather than about one
    /// cell — *"does this investigator own a weakness with any game-end
    /// ability?"* — where scanning a single hardcoded cell answers a different
    /// question. That mistake does not reject; it drops the ability silently.
    ///
    /// **Derived, not listed.** A fourth cell has to be an `EmitStep` before the
    /// coordinator can walk it at all, and both [`cell`](Self::cell) and
    /// [`next`](Self::next) are exhaustive matches — so it arrives here on its
    /// own rather than waiting to be remembered. That is the same reason ADR
    /// 0008 keeps `ConditionResolution` an exhaustive match instead of a table:
    /// *a table is a thing a new variant can be forgotten from*.
    pub fn cells() -> impl Iterator<Item = EventTiming> {
        iter::successors(Some(EmitStep::When), |step| step.next()).filter_map(EmitStep::cell)
    }
}

/// The forced-then-reaction sub-cursor of a [`Continuation::TimingPoint`].
///
/// `ChooseEnding` comes first at an enemy defeat's `at` cell when nobody is
/// left to play on.
/// `Forced` fires the bucket's forced abilities (0/1 inline, 2+ via the
/// ordered forced run), `Reaction` opens the bucket's reaction window, `Done`
/// finishes the bucket (advance the parent `EmitEvent`'s cursor + pop).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimingSub {
    /// Ask how the scenario ends, before the forced abilities it holds fire:
    /// nobody is left, and one of them is the objective the same enemy's defeat
    /// accomplished. The answer moves the cursor to [`Forced`](Self::Forced),
    /// without the objective if the scenario ends at no resolution instead.
    ChooseEnding(Vec<ResolutionCandidate>),
    /// Fire these forced abilities: the ones the coordinator's scan found when
    /// it decided to push the point. Nothing can change state between that
    /// scan and this sub-step (the drive loop dispatches the pushed frame
    /// next), so they are the cell's forced answer, not a guess at it; the
    /// `Reaction` sub-step scans afresh, since a forced ability resolved in
    /// between can change what reacts.
    Forced(Vec<ResolutionCandidate>),
    /// Open the bucket's reaction window.
    Reaction,
    /// Bucket resolved; advance the parent `EmitEvent` cursor and pop.
    Done,
}

/// A card committed to an in-flight skill test, held in limbo on
/// [`InFlightSkillTest::committed`] until RR ST.8 sends it on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommittedCard {
    /// The committed card.
    pub code: CardCode,
    /// The investigator who committed it, from their own hand — so also the
    /// card's owner, whose discard pile ST.8 sends it to.
    pub committer: InvestigatorId,
    /// Where ST.8 sends it.
    pub destination: CommittedCardDestination,
}

impl CommittedCard {
    /// A freshly committed card, bound for the discard pile as RR ST.8 says:
    /// *"Discard all cards that were committed to this skill test."*
    #[must_use]
    pub fn new(code: CardCode, committer: InvestigatorId) -> Self {
        Self {
            code,
            committer,
            destination: CommittedCardDestination::Discard,
        }
    }
}

/// A card's zero-based position in an in-flight test's committed list
/// ([`InFlightSkillTest::committed`]).
///
/// Its own type so it cannot be mixed up with an [`AdditionIndex`], which
/// counts result additions rather than committed cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CommittedIndex(pub u8);

impl CommittedIndex {
    /// The position as a `usize`, to index the committed list with.
    #[must_use]
    pub fn to_usize(self) -> usize {
        usize::from(self.0)
    }
}

/// Where RR ST.8 sends a [`CommittedCard`].
///
/// A card's own success effect overrides the discard: Opportunist 01053's
/// *"return Opportunist to your hand after this test instead of discarding
/// it."* That replacement is the card's own, so it is a field here rather than
/// a general replacement effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommittedCardDestination {
    /// Its owner's discard pile — the default.
    Discard,
    /// Back to the hand it was committed from.
    Hand,
}

/// A skill test paused mid-resolution at the commit window.
///
/// Pushed by the skill-test initiator (a plain skill test, `Investigate`,
/// `Fight`, `Evade`) after [`SkillTestStarted`] fires; consumed by the
/// [`ResolveInput`](crate::action::PlayerAction::ResolveInput) dispatch
/// once each commit prompt (each helper's, then the performer's) is
/// answered. The follow-up describes the action-specific success path:
/// discover a clue (Investigate), deal damage (Fight), disengage and exhaust
/// (Evade), or nothing (a bare plain skill test).
///
/// [`SkillTestStarted`]: crate::event::Event::SkillTestStarted
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct InFlightSkillTest {
    /// This test's identity, minted from
    /// [`GameState::skill_test_ids`](crate::state::game_state::GameState::skill_test_ids) at initiation.
    ///
    /// What a test-scoped [`RecordedModifier`](crate::state::game_state::RecordedModifier) is stamped with, and what its
    /// expiry sweep matches on at teardown — so a buff bought "for this
    /// skill test" applies to *this* one and to no other. Monotonic and
    /// never reused, so a row that outlived its test (it cannot today, but
    /// the guarantee is what makes that structural rather than a matter of
    /// draining diligently) is inert rather than misattributed.
    pub id: SkillTestId,
    /// Investigator taking the test.
    pub investigator: InvestigatorId,
    /// Skill the test is against.
    pub skill: SkillKind,
    /// Test kind (Investigate / Fight / Evade / Plain). Answers
    /// [`Condition::SkillTestKind`](card_dsl::dsl::Condition::SkillTestKind)
    /// during resolution.
    pub kind: SkillTestKind,
    /// What this test's difficulty is read *from* — never a number
    /// computed when the test started.
    ///
    /// The difficulty is a query —
    /// [`ModifiedQuantity::Difficulty`](crate::engine::modified_value::ModifiedQuantity::Difficulty)
    /// over [`ModifierTarget::Test`](crate::state::game_state::ModifierTarget::Test), which resolves this basis and reads
    /// the underlying location's shroud or enemy's fight/evade as the board
    /// stands at ST.6. [`DifficultyBasis`] carries the rule.
    pub difficulty_basis: DifficultyBasis,
    /// The cards committed to the test, in commit order, each with its
    /// [committer](CommittedCard::committer) — **held here, not in hand**.
    /// Rules Reference glossary "Limbo": *"A skill card enters limbo as it is
    /// committed to a skill test. … It is no longer considered to be in any
    /// investigator's hand, but it has not yet been placed in any discard
    /// pile."*
    ///
    /// Populated on the [`ResolveInput`](crate::action::PlayerAction::ResolveInput)
    /// dispatch, which removes the named cards from the hand and moves them
    /// here; the ST.8 teardown moves them on to the discard pile (or back to hand). **Load-
    /// bearing for resolution**: the frame-driven steps read the committed
    /// codes off this field (e.g. `collect_result_contributions` /
    /// `discard_committed_cards` via `in_flight.committed`), so it
    /// must stay accurate across suspensions — don't treat it as
    /// inspection-only metadata.
    ///
    /// Storing the codes rather than the hand positions they came from is
    /// what makes the ST.2→ST.3 player window safe: a Fast play
    /// resolved inside that window mutates the hand, and any parked hand
    /// index would then denote a different card (or none at all).
    ///
    /// Each entry carries where ST.8 sends the card
    /// ([`CommittedCard::destination`]), which a committed card's own success
    /// effect may change (Opportunist 01053).
    pub committed: Vec<CommittedCard>,
    /// The location the test is associated with, snapshotted at skill-test
    /// start (`engine::dispatch::start_skill_test`) from the investigator's
    /// current location. Used by
    /// [`LocationTarget::TestedLocation`](card_dsl::dsl::LocationTarget::TestedLocation)
    /// during
    /// [`Trigger::OnSkillTestResolution`](card_dsl::dsl::Trigger::OnSkillTestResolution)
    /// firing so "at that location" resolves to the location the test was
    /// originally taken against, even if the investigator has since moved.
    /// `None` when the investigator was between locations at test start — only
    /// reachable via a bare plain skill test (the
    /// [`TestSession::test_skill`](crate::test_support::TestSession::test_skill)
    /// synthetic entry point) from outside an Investigate path.
    pub tested_location: Option<LocationId>,
    /// Action-specific resolution to apply on success.
    pub follow_up: SkillTestFollowUp,
    /// Effect to run **on failure** after the chaos token resolves,
    /// with the failure margin available via
    /// [`EvalContext::failed_by`](crate::engine::evaluator::EvalContext::failed_by).
    /// Carried by treachery-Revelation tests (`Effect::SkillTest`);
    /// `None` for action tests, which have only the success-side
    /// [`follow_up`](Self::follow_up). Orthogonal to `follow_up` —
    /// success and margin-keyed-failure are separate axes.
    pub on_fail: Option<Effect>,
    /// Effect to run **on success** after the chaos token resolves (the
    /// success-side mirror of [`on_fail`](Self::on_fail)). Carried by
    /// `Effect::SkillTest` with a success branch — Frozen in Fear 01164's
    /// end-of-turn willpower test discards the card on success. `None` for
    /// action tests and failure-only card tests.
    pub on_success: Option<Effect>,
    /// The firing ability's source, parked so the `on_success` / `on_fail`
    /// eval-contexts are rebuilt with it after the suspension. `None` for basic
    /// action tests and for effects with no originating source.
    ///
    /// The whole [`AbilitySource`] rides here, not its
    /// [`instance`](AbilitySource::instance) projection, because the anchor
    /// would otherwise be destroyed at exactly this boundary: an act's
    /// `on_fail: ChooseOne` would be anchored before the chaos draw and
    /// un-anchored after it. The projection is what
    /// [`Effect::DiscardSelf`] reads back
    /// out to find itself.
    pub source: Option<AbilitySource>,
    /// The printed code of the card whose effect started this test, for a
    /// client to show. `None` for a basic action's test, which no card starts.
    ///
    /// Recorded at the start, and apart from [`source`](Self::source), because
    /// the source doesn't always lead to it. An event played from hand
    /// (Backstab 01051) and a Revelation have no ability source, and Knife
    /// 01086's *"Discard Knife: **Fight.**"* pays its discard before the test
    /// starts.
    ///
    /// The card's effects later in the test, its `on_success` / `on_fail` and
    /// its [`reveal_clause`](Self::reveal_clause), are named after it
    /// ([`EvalContext::origin`]). The engine computes nothing from it.
    pub origin_card: Option<CardCode>,
    /// The printed code of the card that grants the ability this test comes
    /// from, for a client to show. `None` unless it is a granted ability
    /// (`GLOSSARY.md`): for Lita Chantler 01117's Parley, the Parlor 01115,
    /// which prints it, while [`origin_card`](Self::origin_card) is Lita, who
    /// gains it.
    ///
    /// The engine computes nothing from it.
    pub granting_card: Option<CardCode>,
    /// The printed code of what this test is made against, for a client to
    /// show: the enemy fought or evaded, or the location investigated. `None`
    /// for a test with neither.
    ///
    /// Recorded at the start, because an enemy the attack defeats leaves play
    /// before the test ends. The engine computes nothing from it: what it
    /// reads is on [`difficulty_basis`](Self::difficulty_basis) and
    /// [`follow_up`](Self::follow_up).
    pub target_card: Option<CardCode>,
    /// The investigator an enclosing
    /// [`Effect::ChooseInvestigator`]
    /// picked before this test started, parked beside
    /// [`source`](Self::source) so the `on_success` / `on_fail` eval-context
    /// rebuilt at ST.7 still reads it as *"that investigator"* (Medical Texts
    /// 01035: *"Choose an investigator at your location and test \[intellect\]
    /// (2). If you succeed, heal 1 damage from that investigator."*). `None`
    /// for every test not started under one.
    ///
    /// It is the only part of the starting [`EvalContext`] besides the source
    /// and the [`origin_card`](Self::origin_card) that ST.7 reads back. ST.7
    /// builds the `on_success` / `on_fail` context fresh, so every other
    /// binding on it is gone by construction: each belongs to a moment that
    /// ends before ST.7, and carrying one over would revive a closed binding.
    pub kept_investigator: Option<InvestigatorId>,
    /// Where the resolution driver should resume on the next call to
    /// `advance`. Initialized to
    /// [`SkillTestStep::AwaitingCommit`] at
    /// `start_skill_test`; advanced in lock-step as the resolution
    /// sequence runs. The test outcome lives on [`resolved`](Self::resolved)
    /// (set at ST.5–ST.6, one step later than the commit window closes — see
    /// that field), not in the cursor payloads.
    pub continuation: SkillTestStep,
    /// Bonus damage added to this attack, accumulated by a result modifier's
    /// [`Effect::BoostAttackDamage`]
    /// (Vicious Blow 01025). Read **only** by the `Fight` follow-up, which
    /// deals `1 + extra_damage + bonus_attack_damage` on success — so it
    /// is inert for non-Fight tests. `0` for every test that no
    /// attack buff touches (regression-safe).
    pub bonus_attack_damage: u8,
    /// Bonus clues added to this investigation's discovery, accumulated by a
    /// result modifier's
    /// [`Effect::DiscoverAdditionalClues`]
    /// (Deduction 01039). Read **only** by the `Investigate` follow-up, which
    /// makes **one** discovery of `1 + bonus_clues_discovered` on success — so
    /// it is inert for non-Investigate tests. The sibling of
    /// [`bonus_attack_damage`](Self::bonus_attack_damage); `0` for every test
    /// no clue buff touches.
    ///
    /// Raising one discovery's count is not interchangeable with adding a
    /// second discovery: Cover Up 01007 replaces one discovery of 2, not two
    /// of 1. See the **Discovery** entry in `GLOSSARY.md`.
    pub bonus_clues_discovered: u8,
    /// The test's determination, set at the
    /// [`DetermineOutcome`](SkillTestStep::DetermineOutcome) step (RR ST.5–ST.6)
    /// and read by every later step, through [`resolved`](Self::resolved),
    /// instead of threading `succeeded`/`failed_by` through each cursor variant.
    /// It is set at `DetermineOutcome` rather than at `Resolving`, so the ST.5
    /// sum sees the board the ST.4 chaos-symbol effects left behind.
    ///
    /// [`Provisional`](Verdict::Provisional) until the `SkillTestResolved`
    /// condition's resolve step re-totals and logs it, and
    /// [`Final`](Verdict::Final) from then on (`GLOSSARY.md`, **Provisional
    /// verdict / final verdict**). See [`Verdict`] for what the distinction is
    /// for.
    pub verdict: Verdict,
    /// The chaos token drawn at ST.3, the token it counts as, and its
    /// resolution, as the
    /// [`ChaosTokenRevealed`](crate::event::Event::ChaosTokenRevealed) event
    /// announced them — for a scenario symbol, the modifier evaluated once at
    /// reveal. [`Pending`](TestToken::Pending) from the draw until the
    /// `ChaosTokenRevealed` condition's resolve step, and
    /// [`Revealed`](TestToken::Revealed) from then on. A redraw (Wendy Adams
    /// 01005) replaces a pending token. [`NotDrawn`](TestToken::NotDrawn) until
    /// the draw, and for the whole test when a determination known before ST.3
    /// skips it.
    ///
    /// Engine code reads it through [`revealed`](Self::revealed), which sees
    /// only a [`Revealed`](TestToken::Revealed) token. See [`TestToken`] for
    /// why.
    pub token: TestToken,
    /// The initiating card's *"If a \<symbol\> is revealed during this test"*
    /// clause (Shrivelling 01060), set when the test starts and fired at ST.3
    /// against the token [`revealed`](Self::revealed) returns.
    ///
    /// Carried rather than looked up again from [`source`](Self::source), as
    /// the elder sign's outcome is: an event's `OnPlay` starts its test with
    /// no source, so an event printing one (Blinding Light 01066) has nowhere
    /// else to keep it. `None` for every test whose initiator prints none.
    pub reveal_clause: Option<RevealClause>,
    /// The effects waiting until this test is over
    /// ([`Effect::AfterThisTest`]), and the skill tests that would have started
    /// inside it while it is part of no action, in the order they were queued.
    /// A test inside an action's test waits on the turn instead
    /// ([`InvestigatorTurnFrame::waiting_tests`]). The teardown moves them to a
    /// [`DelayedEffectsFrame`], however the test ended.
    pub delayed: Vec<DelayedEffect>,
}

impl InFlightSkillTest {
    /// The test's verdict, provisional or final, or `None` before
    /// [`DetermineOutcome`](SkillTestStep::DetermineOutcome) has run.
    ///
    /// `resolved().is_some()` is the structural witness for "the test is past
    /// [`DetermineOutcome`](SkillTestStep::DetermineOutcome)". It stays
    /// `Some` when a flipped verdict rewinds the cursor there.
    #[must_use]
    pub fn resolved(&self) -> Option<&ResolvedTest> {
        match &self.verdict {
            Verdict::Undetermined => None,
            Verdict::Provisional(resolved) | Verdict::Final(resolved) => Some(resolved),
        }
    }

    /// The chaos token this test revealed, or `None` while none has been, a
    /// drawn token still [pending](TestToken::Pending) included.
    ///
    /// Every engine read of the token goes through here, so a token cancelled
    /// in its `when` cell is invisible to all of them. Wendy Adams 01005's
    /// ruling (<https://arkhamdb.com/card/01005>): *"treat it as if you've
    /// never revealed that token, for purposes of effects that trigger if a
    /// specific symbol is revealed"*.
    #[must_use]
    pub fn revealed(&self) -> Option<RevealedToken> {
        match self.token {
            TestToken::Revealed(revealed) => Some(revealed),
            TestToken::NotDrawn | TestToken::Pending(_) => None,
        }
    }
}

/// The chaos token a skill test drew, and whether it has been revealed yet.
///
/// The token is drawn at ST.3 and then sits in the
/// [`ChaosTokenRevealed`](crate::event::Event::ChaosTokenRevealed) condition's
/// `when` cell, where Wendy Adams 01005 can cancel it: *"When you reveal a
/// chaos token, choose and discard 1 card from your hand: Cancel that chaos
/// token and return it to the bag. Reveal a new chaos token."* Only once that
/// cell has closed is it revealed for the engine.
///
/// [`Pending`](Self::Pending) is a display record (ADR 0005, ADR 0007): the
/// client shows the drawn token while the player decides whether to cancel it,
/// and the engine never reads it. [`InFlightSkillTest::revealed`] is the only
/// engine read, so a new reader can't see a pending token by forgetting to
/// check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestToken {
    /// No token drawn yet, or none at all: a determination known before ST.3
    /// skips the draw.
    NotDrawn,
    /// Drawn, with its `when` cell still to close. A redraw replaces it.
    Pending(RevealedToken),
    /// Revealed: the `ChaosTokenRevealed` condition's resolve step has run.
    ///
    /// The counted token ([`counts_as`](RevealedToken::counts_as)) is
    /// engine-read: it identifies the chaos symbol effect whose
    /// result-conditional parts the
    /// [`ApplyResults`](SkillTestStep::ApplyResults) step (RR ST.7) looks up
    /// again — the investigator card's `[elder_sign]` ability, or the
    /// scenario reference card's. Which token came out of the bag, and what it
    /// counted as when it did, are fixed facts of this test, not snapshots of a
    /// live value, so ADR 0005's ban on re-reading a stored value in place of
    /// live state does not reach them; the parts they name are read live at
    /// ST.7. The drawn token and the resolution are display only for the
    /// client: the total computation reads the token's recorded row instead
    /// (ADR 0007).
    Revealed(RevealedToken),
}

impl TestToken {
    /// The token drawn, pending or revealed, as a client shows it. `None`
    /// before the draw, and when none is drawn. Engine code reads
    /// [`InFlightSkillTest::revealed`] instead.
    #[must_use]
    pub fn drawn(self) -> Option<RevealedToken> {
        match self {
            Self::NotDrawn => None,
            Self::Pending(drawn) | Self::Revealed(drawn) => Some(drawn),
        }
    }
}

/// A skill test's verdict, and whether it can still change
/// (`GLOSSARY.md`, **Provisional verdict / final verdict**).
///
/// Lucky! 01080 (*"Play when you would fail a skill test. Get +2 to your skill
/// value for that test."*) is played in the `SkillTestResolved` condition's
/// `when` cell, after the verdict is worked out at ST.6 and before it is
/// logged. Until that cell closes the verdict is
/// [`Provisional`](Self::Provisional), and a play there can flip it. The
/// condition's resolve step logs it as the test's success or failure and makes
/// it [`Final`](Self::Final).
///
/// The distinction is a display record (ADR 0005, ADR 0007): the client shows
/// a provisional verdict as the one the player is deciding on, and a final one
/// as the logged result. The engine reads either through
/// [`InFlightSkillTest::resolved`]. Only the resolve step writes `Final`, and
/// nothing writes over it, so the client's result never contradicts the
/// logged one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    /// Not worked out yet: the test is before ST.6.
    Undetermined,
    /// Worked out at ST.6, and still open to change in the
    /// `SkillTestResolved` condition's `when` cell.
    Provisional(Box<ResolvedTest>),
    /// Logged as the test's success or failure. It does not change again.
    Final(Box<ResolvedTest>),
}

impl Verdict {
    /// The verdict while it can still change, the one a player deciding on
    /// Lucky! 01080 sees. `None` once it is final, and before it is worked out.
    #[must_use]
    pub fn provisional(&self) -> Option<&ResolvedTest> {
        match self {
            Self::Provisional(resolved) => Some(resolved),
            Self::Undetermined | Self::Final(_) => None,
        }
    }

    /// The verdict logged as the test's success or failure. `None` until then.
    #[must_use]
    pub fn final_verdict(&self) -> Option<&ResolvedTest> {
        match self {
            Self::Final(resolved) => Some(resolved),
            Self::Undetermined | Self::Provisional(_) => None,
        }
    }
}

/// The outcome of a skill test's chaos-token resolution (RR ST.6), stored on
/// [`InFlightSkillTest::verdict`] once computed and read by every subsequent
/// driver step.
///
/// One source of truth, rather than routing the same fields through each
/// [`SkillTestStep`] payload. The revealed token's result-conditional *effects*
/// are looked up again at ST.7 from [`InFlightSkillTest::revealed`].
///
/// [`verdict_as_it_stands`](crate::engine::verdict_as_it_stands) returns one
/// too, unstored: the verdict as it would be if it were determined at that
/// read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedTest {
    /// Whether the test passed: the test's determination where it has one,
    /// and `total >= difficulty` otherwise.
    pub succeeded: bool,
    /// The signed margin `total - difficulty`: ≥ 0 on success, ≤ 0 on failure.
    /// Supplied to the logged
    /// [`SkillTestSucceeded`](crate::event::Event::SkillTestSucceeded) at the
    /// `SkillTestResolved` resolve step; read back at ST.7 through
    /// [`succeeded_by`](Self::succeeded_by) and [`failed_by`](Self::failed_by),
    /// which split it by outcome.
    ///
    /// Reading it back is not a stale snapshot: "succeed by" is the ST.6
    /// comparison's own result, fixed once the verdict is, and the ST.5 sum it
    /// came from already counted every modifier added during the test.
    pub margin: i8,
    /// The determination that decided the test, or `None` when the ST.6
    /// comparison did. Supplied to the logged event as its `reason`.
    ///
    /// A display record like [`total`](Self::total): a later step that needs
    /// the determination queries the recorded rows (ADR 0007).
    pub determination: Option<Determination>,
    /// The ST.5 modified skill value the ST.6 comparison used, the revealed
    /// token's contribution and the substitution included (an automatic
    /// failure makes it 0).
    ///
    /// A display record: the logged event and the client show it, and the
    /// engine never computes with it. ADR 0005 makes every modified quantity a
    /// read over live state, so a later step that needs the total re-reads it
    /// rather than this field. ADR 0007 keeps no stored token resolution for
    /// the same reason.
    pub total: i8,
    /// The difficulty the ST.6 comparison used, the substitution included (an
    /// automatic success makes it 0). A display record like
    /// [`total`](Self::total), and supplied to the logged event with it.
    pub difficulty: i8,
    /// What [`total`](Self::total) is made of, from the same calculation:
    /// every modifier, committed card and, in a client's read, previewed card
    /// that counted. A display record like the number itself; on the stored
    /// verdict it is what the test was decided by, whatever has left play
    /// since.
    pub total_breakdown: ModifierBreakdown,
    /// What [`difficulty`](Self::difficulty) is made of. A display record like
    /// [`total_breakdown`](Self::total_breakdown).
    pub difficulty_breakdown: ModifierBreakdown,
}

impl ResolvedTest {
    /// Points the test was failed by (`difficulty - total`, ≥ 0), or `None` if
    /// it succeeded. Read by `IntExpr::Count(Quantity::SkillTestFailedBy)` in an
    /// `on_fail` effect (Grasping Hands 01162, Rotting Remains 01163).
    #[must_use]
    pub fn failed_by(&self) -> Option<u8> {
        (!self.succeeded).then(|| u8::try_from(-i16::from(self.margin)).unwrap_or(0))
    }

    /// Points the test was succeeded by (`total - difficulty`, ≥ 0), or `None`
    /// if it failed. Read by `IntExpr::Count(Quantity::SkillTestSucceededBy)`
    /// (Switchblade 01044).
    #[must_use]
    pub fn succeeded_by(&self) -> Option<u8> {
        self.succeeded
            .then(|| u8::try_from(self.margin).unwrap_or(0))
    }
}

/// Where the skill-test resolution driver should resume on the next
/// call to `advance`.
///
/// The driver (`advance`, with the resolution body in `run_resolution`)
/// walks these stages, the variants below giving each step:
///
/// 1. Validate commits, reveal the chaos token, and emit
///    [`SkillTestSucceeded`](crate::event::Event::SkillTestSucceeded) /
///    [`SkillTestFailed`](crate::event::Event::SkillTestFailed) (ST.2–ST.6).
/// 2. At ST.7, in fixed positions, the committed cards' result modifiers,
///    then the action-specific [`SkillTestFollowUp`] (Investigate / Fight /
///    Evade / None) — this is where `damage_enemy` may queue an enemy's
///    defeat, which resolves in full before the next stage.
/// 3. The rest of ST.7, the **ST.7 results** (`GLOSSARY.md`): the card
///    result, the token result, and each committed card's result addition
///    ([`OnSkillTestResolution`](card_dsl::dsl::Trigger::OnSkillTestResolution)).
///    RR ST.7: *"If there are multiple results to be applied during this
///    step, the investigator performing the test applies those results in the
///    order of his or her choice."* So they apply one at a time, in the order
///    the performer picks.
/// 4. A failed Fight's Retaliate, then ST.8: discard committed cards, emit
///    [`SkillTestEnded`](crate::event::Event::SkillTestEnded), and drain
///    pending modifiers.
///
/// After each step that *can* queue a reaction window, the driver checks
/// whether that window is now the top frame; if so it suspends with
/// [`AwaitingInput`](crate::engine::EngineOutcome::AwaitingInput) and yields to the
/// `drive` loop, which dispatches the window. On the window's close the loop
/// re-dispatches this `SkillTest` frame, which reads its cursor and jumps to
/// the matching step. This is the rules-correct shape per
/// the Rules Reference's *"A \[reaction\] ability with a triggering condition
/// beginning with the word "after..." may be used immediately after that
/// triggering condition's impact upon the game state has resolved"* clause
/// (`glossary/Ability.md`): the reaction fires between steps 2 and 3, not
/// after the entire action ends.
///
/// The test outcome (`succeeded`/`margin`/`determination`) is
/// determined once at [`DetermineOutcome`](Self::DetermineOutcome) (ST.5–ST.6)
/// and stored on [`InFlightSkillTest::verdict`]; every subsequent step reads it
/// from there rather than carrying it in the cursor. `resolved().is_some()` is the
/// witness for "the test is past `DetermineOutcome`."
///
/// Variants:
///
/// - [`PreCommitWindow`](Self::PreCommitWindow) — initial state; `advance` opens
///   the ST.1→ST.2 player window, then pre-advances to `NextHelper`.
/// - [`NextHelper`](Self::NextHelper) /
///   [`AwaitingHelperCommit`](Self::AwaitingHelperCommit) — ST.2's commit
///   queue: each co-located helper, in player order, commits at most one card.
/// - [`AwaitingCommit`](Self::AwaitingCommit) — `advance`'s `AwaitingCommit` arm
///   emits the commit-window
///   [`ResolveInput`](crate::action::PlayerAction::ResolveInput)
///   prompt with a [`PickMultiple`](crate::action::InputResponse::PickMultiple)
///   response (each `OptionId` one of the hand cards the window offers).
/// - [`PreTokenWindow`](Self::PreTokenWindow) — set after the commit; `advance`
///   opens the ST.2→ST.3 player window, then pre-advances to `Resolving`.
/// - [`Resolving`](Self::Resolving) — set by `finish_skill_test` once the
///   commit is validated and stored. The next driver iteration draws the chaos
///   token (`run_resolution`, ST.3), pre-advances to
///   [`DetermineOutcome`](Self::DetermineOutcome) and queues the
///   `ChaosTokenRevealed` condition, whose resolve step records the token and
///   pushes the ST.4 symbol effects. A `when`-cell redraw sets it back here.
/// - [`DetermineOutcome`](Self::DetermineOutcome) — the ST.6→ST.7 boundary:
///   emit the logged success/failure events, then the `SkillTestResolved`
///   timing point, **before** any ST.7 consequence resolves.
/// - [`ApplyResultModifiers`](Self::ApplyResultModifiers) — the ST.7 head:
///   the committed cards' result modifiers, before the consequence they change.
/// - [`ApplyFollowUp`](Self::ApplyFollowUp) — the action's own ST.7
///   consequence (the clue discovery), before any ST.7 result.
/// - [`CollectResults`](Self::CollectResults) /
///   [`ApplyResults`](Self::ApplyResults) — settle the pending **ST.7
///   results** once, then apply them one per visit. Each effect is pushed for
///   the global drive loop and cursor-sequenced, so each resolves before the
///   next is applied.
/// - [`AwaitingResultOrder`](Self::AwaitingResultOrder) — the performer's
///   "which next" pick, while two or more results are pending.
/// - [`PostRetaliate`](Self::PostRetaliate) — a failed Fight's Retaliate
///   attack, after every ST.7 result.
/// - [`PostOnResolution`](Self::PostOnResolution) — terminal teardown (ST.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SkillTestStep {
    /// The RR p.26 player window after ST.1 (skill determined) and before ST.2
    /// (commit). The initial state at skill-test start. `advance` opens the
    /// window here, pre-advancing to
    /// [`NextHelper { after: None }`](Self::NextHelper).
    PreCommitWindow,
    /// RR ST.2's **commit queue**: find the next helper to ask, after `after`
    /// (`None`: from the start). Appendix II, ST.2: *"Each other investigator
    /// at the same location as the investigator performing the skill test may
    /// commit one card with an appropriate skill icon to this test."* A
    /// **helper** is such an investigator, Active, holding at least one card
    /// they could commit. Helpers are asked one at a time in player order
    /// (`glossary/In_Player_Order.md`: *"the lead investigator performs his
    /// or her part of the sequence first, followed by the other players in
    /// clockwise order"*), and the performer last, at
    /// [`AwaitingCommit`](Self::AwaitingCommit), so they spend their own cards
    /// knowing what help has come. The rules don't order ST.2's two
    /// permissions.
    ///
    /// The queue is not stored. Each visit walks player order past `after`
    /// and re-checks each investigator's candidates now, so a helper whose
    /// candidates an earlier commit emptied is skipped rather than asked.
    /// `advance` sets [`AwaitingHelperCommit`](Self::AwaitingHelperCommit) for
    /// the first one found, or `AwaitingCommit` when none is left.
    ///
    /// The follow-up, if playtests show the fixed order getting in the way, is
    /// a **shared commit window**: every eligible investigator answers once,
    /// in any order, under
    /// [`Responder::Several`](crate::engine::Responder::Several). It is not
    /// built because it needs a several-answerer `PickMultiple` with a
    /// different limit per answerer ("any number" for the performer, "one"
    /// for a helper), and a request's single
    /// [`PickCount`](crate::engine::PickCount) can't say that.
    NextHelper {
        /// The helper last asked, or `None` before the first.
        after: Option<InvestigatorId>,
    },
    /// Waiting on `helper`'s commit of at most one card: a
    /// [`PickMultiple`](crate::action::InputResponse::PickMultiple) addressed
    /// to them alone. The answer appends the card to the test's committed
    /// list and sets [`NextHelper`](Self::NextHelper) after them.
    AwaitingHelperCommit {
        /// The helper being asked.
        helper: InvestigatorId,
    },
    /// Waiting on the performer's commit-window
    /// [`ResolveInput`](crate::action::PlayerAction::ResolveInput), after
    /// every helper has answered.
    AwaitingCommit,
    /// The RR p.26 player window after ST.2 (commit) and before ST.3 (reveal
    /// chaos token). Set by `finish_skill_test` once the commit is stored;
    /// `advance` opens the window here, pre-advancing to
    /// [`Resolving`](Self::Resolving).
    PreTokenWindow,
    /// Commit submitted: the next driver iteration draws and announces the
    /// chaos token (RR ST.3), pre-advances to
    /// [`DetermineOutcome`](Self::DetermineOutcome), and queues the
    /// `ChaosTokenRevealed` condition. Its resolve step, after the
    /// `when` cell, records the token's modifier (or the elder sign's
    /// expression) as a
    /// [`RecordedModifier`](crate::state::game_state::RecordedModifier) scoped to this test — an `[auto_fail]` records a
    /// [`Determination`] instead — and pushes the
    /// outcome's `immediate` part, a scenario symbol's or the elder sign's (RR
    /// ST.4). Nothing computes a total, margin, or verdict: those are ST.5/ST.6
    /// and belong after the symbol effects have resolved.
    /// The outcome's result-conditional parts are not kept either: the token
    /// goes on [`InFlightSkillTest::revealed`], and
    /// [`ApplyResults`](Self::ApplyResults) looks its outcome up again at ST.7.
    ///
    /// **A cancelled token comes back here.** A `when`-cell cancel skips the
    /// resolve step, so the token writes nothing, and
    /// [`Effect::RevealChaosToken`]
    /// sets the cursor back to this step to draw again (Wendy Adams 01005).
    ///
    /// **The reveal is conditional.** A determination already latched
    /// when the driver arrives here skips ST.3 and ST.4 outright — *"No chaos
    /// token(s) are revealed from the chaos bag, and the investigator
    /// immediately moves to Step 5"* (`glossary/Automatic_Failure_Success.md`)
    /// — while the `[auto_fail]` token's own determination, latched *at* this
    /// step, skips nothing, per the same entry. Both clauses are the one
    /// question asked at two moments (ADR 0007); the driver arm is documented
    /// on `dispatch::skill_test`.
    Resolving,
    /// RR ST.5–ST.7 boundary. Sum the modified skill value (ST.5) from the
    /// board as it stands *now* — after the ST.4 symbol effects — compare it
    /// against the difficulty (ST.6), then fire the general
    /// skill-test-outcome timing point (`TimingEvent::SkillTestResolved`) for
    /// **every** test and both outcomes — "after you successfully investigate"
    /// (Obscuring Fog 01168 forced + Dr. Milan 01033 reaction) is the
    /// `{ Investigate, Success }` narrowing. Fires before any ST.7 consequence;
    /// an empty forced/reaction candidate set opens no window. Stores the
    /// provisional outcome on [`InFlightSkillTest::verdict`]; pre-advances to
    /// [`AcknowledgeOutcome`](Self::AcknowledgeOutcome).
    ///
    /// **The condition's resolve step comes back here when the verdict
    /// flipped.** It re-totals after the `when` cell, and logs the
    /// [`SkillTestSucceeded`](crate::event::Event::SkillTestSucceeded) /
    /// [`SkillTestFailed`](crate::event::Event::SkillTestFailed) if the verdict
    /// stands. If a `when`-cell modifier (Lucky! 01080) turned it into the other
    /// verdict, it voids the rest of the sequence and sets the cursor back to
    /// this step, which announces the fresh verdict. The revealed token and its
    /// row stay, so ST.3 and ST.4 do not run again.
    ///
    /// **Firing here rather than at ST.7 is the published rule, twice over.**
    /// `data/official-faq/Rulings_and_Clarifications.md`, section 1.7:
    ///
    /// > \[reaction\] or Forced abilities with a triggering condition dependent
    /// > upon the skill test being successful or unsuccessful (such as "After
    /// > you successfully investigate," or "After you fail a skill test by 2 or
    /// > more") do not trigger at this time. These abilities are triggered
    /// > during Step 6, "Determine success/failure of skill test."
    ///
    /// ("At this time" is Step 7.) The FAQ's Q&A works the same case in the
    /// other direction, separating what belongs to this step from what belongs
    /// to ST.7: *"The effects of a successful skill test are applied during
    /// step 7 \[…\] Dr. Milan Christopher's ability is a reaction to
    /// succeeding at a skill test, and therefore is triggered and resolved
    /// during step 6, after success is determined."*
    /// (`data/official-faq/Frequently_Asked_Questions.md`.) So Obscuring Fog
    /// 01168 and Dr. Milan 01033 resolve **before** the clue moves, and it is
    /// the ST.7 half — the discovery itself, and any *"if this test is
    /// successful"* clause — that a doubling effect would double.
    DetermineOutcome,
    /// Cosmetic acknowledgment pause. The result events are already
    /// emitted — `ChaosTokenRevealed` at [`Resolving`](Self::Resolving),
    /// `SkillTestSucceeded`/`Failed` at the resolve step of the
    /// `SkillTestResolved` condition [`DetermineOutcome`](Self::DetermineOutcome)
    /// emitted; when
    /// [`GameState::interactive_acknowledge`](crate::state::GameState::interactive_acknowledge)
    /// is set, `advance` suspends here with an `AwaitingInput { InputKind::Confirm }`
    /// so an interactive host can show the player the result before the ST.7
    /// consequence resolves. The cursor stays here across the suspension;
    /// `acknowledge_outcome` advances it to
    /// [`ApplyResultModifiers`](Self::ApplyResultModifiers) on the Confirm resume
    /// (mirroring the `AwaitingCommit` / `finish_skill_test` handshake). When the
    /// flag is off, `advance` advances straight to `ApplyResultModifiers` without
    /// pausing.
    AcknowledgeOutcome,
    /// RR ST.7 head — push the committed cards' [result
    /// modifiers](card_dsl::dsl::ResultContribution::Modifies) whose outcome
    /// matches the resolved test (Vicious Blow 01025's `BoostAttackDamage`,
    /// Deduction 01039's `DiscoverAdditionalClues`). A modifier changes a
    /// consequence the test already produces, so it sits **before**
    /// [`ApplyFollowUp`](Self::ApplyFollowUp), which reads the accumulators the
    /// modifiers populate. Collected into one [`Effect::Seq`] and pushed for the
    /// drive loop (nothing pushed if none matches); pre-advances to
    /// [`ApplyFollowUp`](Self::ApplyFollowUp).
    ApplyResultModifiers,
    /// RR ST.7 part 1 — apply the action-specific
    /// [`SkillTestFollowUp`]. On success the Investigate follow-up
    /// pushes its `discover_clue` effect and the Evade follow-up its
    /// `EnemyEvaded` timing event, each yielding to the drive loop; Fight and
    /// None run synchronously. On failure the follow-up is skipped, except a
    /// Fight's: the attack's damage is dealt to the investigator engaged with
    /// the attacked enemy, if that is someone other than the fighter, and the
    /// deal's frame yields the same way. Pre-advances to
    /// [`CollectResults`](Self::CollectResults).
    ApplyFollowUp,
    /// RR ST.7 — settle which **ST.7 results** (`GLOSSARY.md`) are pending,
    /// once, after the follow-up and everything it pushed have resolved: the
    /// card result (the test's own `on_success` / `on_fail`), the token result
    /// (the revealed token's result-conditional part), and one entry per
    /// committed card's [result
    /// addition](card_dsl::dsl::ResultContribution::Adds) whose outcome
    /// matches. One that is only an [`Effect::AfterThisTest`] is queued on the
    /// test instead. Pushes nothing; sets [`ApplyResults`](Self::ApplyResults)
    /// with the set.
    CollectResults,
    /// RR ST.7 — apply the pending ST.7 results one at a time. Each visit takes
    /// one entry out of `pending`, pre-advances to `ApplyResults` with the rest
    /// **before** pushing its effect, and yields, so a result that suspends
    /// (a sanity soak, Holy Rosary 01059, on an [`Effect::Deal`]) resumes at the
    /// next entry. An entry records only which result it is: its effect is
    /// looked up and evaluated when it is applied, with the test's margin bound.
    /// When nothing is pending, advances to [`PostRetaliate`](Self::PostRetaliate).
    ///
    /// RR ST.7: *"If there are multiple results to be applied during this
    /// step, the investigator performing the test applies those results in the
    /// order of his or her choice."* So while two or more results are pending,
    /// the visit takes none and sets
    /// [`AwaitingResultOrder`](Self::AwaitingResultOrder) to ask the performer
    /// which comes next. The last one applies without asking.
    ApplyResults {
        /// The ST.7 results not yet applied.
        pending: PendingResults,
    },
    /// RR ST.7 — the performer picks which pending ST.7 result applies next,
    /// a "which next" [`PickSingle`](crate::engine::InputKind::PickSingle)
    /// offering one option per [pending](PendingResults::iter) result. The
    /// cursor stays here across the suspension; the answer applies the picked
    /// result and sets [`ApplyResults`](Self::ApplyResults) with the rest, so
    /// the prompt comes back while two or more results remain. An
    /// answer naming no offered option is rejected and the prompt stays up.
    AwaitingResultOrder {
        /// The ST.7 results not yet applied, the picked one among them.
        pending: PendingResults,
    },
    /// Step 3 (`OnSkillTestResolution`) is complete. The next driver
    /// iteration fires a Retaliate attack if the test was a failed Fight
    /// against a ready retaliate enemy (Rules Reference p.18 — "after
    /// applying all results for that skill test"), then advances to
    /// teardown.
    PostRetaliate,
    /// Step 3 (`OnSkillTestResolution`) is complete. The next driver
    /// iteration discards committed cards, emits
    /// [`SkillTestEnded`](crate::event::Event::SkillTestEnded), and clears
    /// the in-flight record.
    PostOnResolution,
}

/// Where an in-flight skill test stands, by the rules' own steps.
///
/// One of Appendix II's eight numbered skill-test steps, or one of its two
/// player windows. Read with [`SkillTestPosition::of`]. Display-only; no rule
/// reads it.
///
/// `data/rules-reference/rules/Appendix_II_Timing_and_Gameplay.md`, *Skill
/// Test Timing*:
///
/// > ST.1 Determine skill of test. Skill test of that type begins.\
/// > \[free\] PLAYER WINDOW\
/// > ST.2 Commit cards from hand to skill test.\
/// > \[free\] PLAYER WINDOW\
/// > ST.3 Reveal chaos token.\
/// > ST.4 Resolve chaos symbol effect(s).\
/// > ST.5 Determine investigator's modified skill value.\
/// > ST.6 Determine success/failure of skill test.\
/// > ST.7 Apply skill test results.\
/// > ST.8 Skill test ends.
///
/// One variant per row. A reaction or forced window opened inside a step (Dr.
/// Milan 01033 after a success, Lucky! 01080's `when` cell) leaves the test at
/// that step: only the two framework player windows are positions of their
/// own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SkillTestPosition {
    /// ST.1 Determine skill of test.
    DetermineSkill,
    /// The player window after ST.1, before any card is committed.
    WindowBeforeCommits,
    /// ST.2 Commit cards from hand to skill test: a helper's commit or the
    /// performer's.
    CommitCards,
    /// The player window after ST.2, before the chaos token is revealed.
    WindowBeforeToken,
    /// ST.3 Reveal chaos token, including the token's `when` cell, where a
    /// reveal can still be cancelled (Wendy Adams 01005).
    RevealToken,
    /// ST.4 Resolve chaos symbol effect(s).
    ResolveSymbol,
    /// ST.5 Determine investigator's modified skill value. The engine totals
    /// and compares in one go, so no stop rests here.
    DetermineSkillValue,
    /// ST.6 Determine success/failure of skill test, including the outcome's
    /// reaction windows and the acknowledge pause after the verdict, before
    /// any ST.7 consequence applies.
    DetermineResult,
    /// ST.7 Apply skill test results, including the performer's pick of which
    /// result applies next.
    ApplyResults,
    /// ST.8 Skill test ends.
    TestEnds,
}

impl SkillTestPosition {
    /// The position of the in-flight skill test, or `None` when no test is in
    /// flight.
    ///
    /// The test's [`SkillTestStep`] cursor names what the engine runs *next*,
    /// and the engine pre-advances it before opening a window, so the cursor
    /// alone can't say whether a player window is open: while the window after
    /// ST.1 is open it already reads [`NextHelper`](SkillTestStep::NextHelper),
    /// and after ST.2, [`Resolving`](SkillTestStep::Resolving). So the read
    /// also looks for the framework window's
    /// [`FastWindow`](Continuation::FastWindow) frame among the frames above
    /// the test (a card played in the window can push frames of its own above
    /// it).
    #[must_use]
    pub fn of(state: &GameState) -> Option<Self> {
        let mut open_window = None;
        let test = state
            .continuations
            .iter()
            .rev()
            .find_map(|frame| match frame {
                Continuation::SkillTest(test) => Some(test),
                Continuation::FastWindow(FastWindowFrame {
                    kind: FastWindowKind::SkillTest { before_token },
                    ..
                }) => {
                    open_window = Some(*before_token);
                    None
                }
                _ => None,
            })?;
        Some(match test.continuation {
            SkillTestStep::PreCommitWindow => Self::DetermineSkill,
            SkillTestStep::NextHelper { .. } if open_window == Some(false) => {
                Self::WindowBeforeCommits
            }
            SkillTestStep::NextHelper { .. }
            | SkillTestStep::AwaitingHelperCommit { .. }
            | SkillTestStep::AwaitingCommit
            | SkillTestStep::PreTokenWindow => Self::CommitCards,
            SkillTestStep::Resolving if open_window == Some(true) => Self::WindowBeforeToken,
            SkillTestStep::Resolving => Self::RevealToken,
            // The token's `when` cell runs before its resolve step reveals it
            // on `token`; the symbol effects that resolve step pushes run
            // after.
            SkillTestStep::DetermineOutcome if test.revealed().is_none() => Self::RevealToken,
            SkillTestStep::DetermineOutcome => Self::ResolveSymbol,
            SkillTestStep::AcknowledgeOutcome => Self::DetermineResult,
            SkillTestStep::ApplyResultModifiers
            | SkillTestStep::ApplyFollowUp
            | SkillTestStep::CollectResults
            | SkillTestStep::ApplyResults { .. }
            | SkillTestStep::AwaitingResultOrder { .. }
            | SkillTestStep::PostRetaliate => Self::ApplyResults,
            SkillTestStep::PostOnResolution => Self::TestEnds,
        })
    }

    /// The number of the rules step this position is at or follows: `n` in
    /// ST.`n`. A player window reports the step before it.
    #[must_use]
    pub const fn step(self) -> u8 {
        match self {
            Self::DetermineSkill | Self::WindowBeforeCommits => 1,
            Self::CommitCards | Self::WindowBeforeToken => 2,
            Self::RevealToken => 3,
            Self::ResolveSymbol => 4,
            Self::DetermineSkillValue => 5,
            Self::DetermineResult => 6,
            Self::ApplyResults => 7,
            Self::TestEnds => 8,
        }
    }
}

/// One **ST.7 result** (`GLOSSARY.md`): which consequence it is, not the
/// effect itself, which [`ApplyResults`](SkillTestStep::ApplyResults) looks up
/// when it applies the entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum St7Result {
    /// The `on_success` / `on_fail` printed on the card or rule that
    /// initiated the test (Rotting Remains 01163's horror).
    Card,
    /// The revealed chaos token's result-conditional part (the elder sign's
    /// *"If you succeed, gain 2 resources."* on Skids O'Toole 01003).
    Token,
    /// A committed card's [result
    /// addition](card_dsl::dsl::ResultContribution::Adds), by its position
    /// among the additions matching the outcome, in committed-card order.
    Addition {
        /// Position in the flattened (committed card, matching ability) list.
        index: AdditionIndex,
    },
}

/// A result addition's zero-based position in the flattened list of (committed
/// card, matching [`Adds`](card_dsl::dsl::ResultContribution::Adds) ability)
/// pairs, in committed-card order.
///
/// Its own type because it differs from the card's [`CommittedIndex`] as soon
/// as a card without a matching addition is committed ahead of one. The
/// result-order prompt anchors the option to the `CommittedIndex`
/// ([`OptionTarget::CommittedCard`]), so a card printing two matching additions
/// would offer two options with the same anchor and label, which replay could
/// not tell apart (ADR 0022). No card in the corpus prints two.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AdditionIndex(pub u8);

impl AdditionIndex {
    /// The position as a `usize`, to index the flattened list with.
    #[must_use]
    pub fn to_usize(self) -> usize {
        usize::from(self.0)
    }
}

/// The ST.7 results a test has still to apply.
///
/// Held in the [`ApplyResults`](SkillTestStep::ApplyResults) cursor as a
/// `Copy` set: whether the card and token results are pending, and one bit per
/// [`St7Result::Addition`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PendingResults {
    card: bool,
    token: bool,
    additions: u64,
}

impl PendingResults {
    /// The set holding the card result if `card`, the token result if
    /// `token`, and the first `additions` additions.
    ///
    /// # Panics
    ///
    /// If `additions` exceeds 64. Each addition is printed on a card committed
    /// from a hand, so a test never reaches that many.
    #[must_use]
    pub(crate) fn new(card: bool, token: bool, additions: usize) -> Self {
        let count = u32::try_from(additions)
            .ok()
            .filter(|&count| count <= u64::BITS)
            .expect("a skill test's result additions fit the 64-entry set");
        Self {
            card,
            token,
            additions: 1u64.checked_shl(count).map_or(u64::MAX, |bit| bit - 1),
        }
    }

    /// The pending results, in the order the result-order prompt offers them:
    /// the card result, the token result, then the additions in committed-card
    /// order. Every one is the performer's to order; this order only lays out
    /// the prompt.
    pub fn iter(self) -> impl Iterator<Item = St7Result> {
        let additions = (0..u64::BITS)
            .zip(0u8..)
            .filter(move |&(bit, _)| self.additions & (1u64 << bit) != 0)
            .map(|(_, index)| St7Result::Addition {
                index: AdditionIndex(index),
            });
        self.card
            .then_some(St7Result::Card)
            .into_iter()
            .chain(self.token.then_some(St7Result::Token))
            .chain(additions)
    }

    /// This set without `result`.
    #[must_use]
    pub(crate) fn without(self, result: St7Result) -> Self {
        match result {
            St7Result::Card => Self {
                card: false,
                ..self
            },
            St7Result::Token => Self {
                token: false,
                ..self
            },
            St7Result::Addition { index } => Self {
                additions: self.additions & !(1u64 << index.0),
                ..self
            },
        }
    }
}

/// What to do after the bracketing skill test resolves, depending on
/// which player action initiated it.
///
/// All variants are no-ops on failure (Fight / Evade / Investigate's
/// on-success effects only fire when the test succeeds; the bare
/// `PerformSkillTest` has no follow-up either way). The success-path
/// effect is what each variant captures.
///
/// Not `Copy`: the Fight follow-up carries its damage bonus as an unevaluated
/// [`IntExpr`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SkillTestFollowUp {
    /// No action-specific follow-up. Used by a bare plain skill test (the
    /// [`TestSession::test_skill`](crate::test_support::TestSession::test_skill)
    /// synthetic entry point), and by an investigation whose card replaces its
    /// discovery (Burglary 01045): the discovery is
    /// [`Investigate`](Self::Investigate)'s whole content, and the replacement
    /// rides the test's `on_success` instead.
    None,
    /// On success, make **one** discovery of
    /// `1 + `[`bonus_clues_discovered`](InFlightSkillTest::bonus_clues_discovered)
    /// clues at the test's
    /// [`tested_location`](InFlightSkillTest::tested_location) (via the
    /// [`DiscoverClue`](card_dsl::dsl::Effect::DiscoverClue) evaluator path).
    /// Used by `Investigate`. A committed "discover 1 additional clue"
    /// (Deduction 01039) raises this discovery's count rather than adding a
    /// second discovery — see the **Discovery** entry in `GLOSSARY.md`.
    Investigate,
    /// On success, deal 1 damage to the named enemy (and defeat it if
    /// damage reaches `max_health`). Used by
    /// `Fight`.
    Fight {
        /// The enemy the Fight action targeted.
        enemy: EnemyId,
        /// Bonus damage beyond the base 1 (weapons), `None` for a basic
        /// Fight, which contributes nothing. Unevaluated until the follow-up
        /// runs at RR ST.7, against the test's success margin and the board
        /// the damage lands on (Switchblade 01044, Machete 01020).
        extra_damage: Option<IntExpr>,
    },
    /// On success, disengage the named enemy from the investigator and
    /// exhaust it. Used by `Evade`.
    Evade {
        /// The enemy the Evade action targeted.
        enemy: EnemyId,
    },
}

/// The framework step a [`FastWindow`](Continuation::FastWindow) gates — the
/// discriminant for the engine's framework player windows. Routes the close
/// continuation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FastWindowKind {
    /// A Rules-Reference timing-step player window. Close routes to the
    /// `*Phase` anchor beneath via `anchor_on_child_pop`; the [`PhaseStep`]
    /// names the timing point (the anchor's `resume` is the real continuation
    /// key).
    Phase(PhaseStep),
    /// A skill-test player window. Close re-enters the skill-test
    /// driver.
    SkillTest {
        /// ST.1 (pre-commit) vs ST.2 (pre-token) — distinguishes the two
        /// skill-test windows for routing.
        before_token: bool,
    },
}

/// Whether a [`TimingPointWindow`](Continuation::TimingPointWindow) is a
/// skippable reaction window or the mandatory forced-ability run.
///
/// A forced run admits no Fast plays and drains all candidates. It carries
/// **no** resume continuation: on close it returns `Done` and the `drive` loop
/// re-dispatches whatever frame is exposed beneath it (the coordinator's
/// `TimingPoint`, the `InvestigatorTurn { ending }` frame, the move's
/// `ActionResolution`, …). The invariant is that any emit site capable of a
/// 2+-forced run resumes via its own frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimingMode {
    /// A reaction/fast window: skippable, admits Fast plays.
    Reaction,
    /// The forced run: mandatory, no Fast plays. Carries no resume
    /// continuation; the loop re-dispatches the exposed parent frame on close.
    Forced,
}

/// The Rules-Reference timing step a [`FastWindowKind::Phase`] window sits at.
///
/// Each step uniquely determines its phase, so the phase is not carried
/// separately (the engine reads
/// [`GameState::phase`](crate::state::game_state::GameState::phase)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhaseStep {
    /// The player window between Rules Reference p.24 step 1.4
    /// (each investigator draws an encounter card) and step 1.5
    /// (Mythos phase ends). Carries no payload — there is no
    /// `EventPattern` today that matches against this specifically;
    /// the variant exists so the rule's printed timing point is
    /// addressable when a future card binds to it.
    MythosAfterDraws,
    /// The player window between Rules Reference p.25 step 4.1 (upkeep
    /// phase begins) and step 4.2 (reset actions). Carries no payload —
    /// no `EventPattern` matches against it specifically today; the
    /// variant exists so the rule's printed timing point is addressable
    /// when a future card binds to it. Mirror of `MythosAfterDraws`.
    UpkeepBegins,
    /// The player window opened before an investigator's engaged
    /// enemies resolve their attacks (Rules Reference p.25 step 3.3,
    /// the "previous player window" investigators "return to" between
    /// resolutions). The investigator to be attacked next is carried
    /// on the [`EnemyPhase`](Continuation::EnemyPhase) anchor's resume,
    /// [`EnemyResume::BeforeInvestigatorAttacked`], not in this variant —
    /// mirror of [`MythosAfterDraws`] (the encounter-draw loop's analog lives
    /// on the [`EncounterDraw`](Continuation::EncounterDraw) frame).
    ///
    /// Continuation (in `anchor_on_child_pop`): read the investigator off
    /// the resume, resolve their engaged ready enemies in [`EnemyId`] order,
    /// exhaust each, find the next Active investigator in [player order]
    /// (or none), open the next window (`BeforeInvestigatorAttacked` if
    /// one remains, `AfterAllInvestigatorsAttacked` if not).
    ///
    /// One window per Active investigator, in player order.
    ///
    /// [`MythosAfterDraws`]: PhaseStep::MythosAfterDraws
    /// [player order]: crate::engine::player_order
    BeforeInvestigatorAttacked,
    /// The player window after all investigators have resolved their
    /// engaged enemies' attacks (Rules Reference p.25 step 3.3, the
    /// "next player window" entered after the final investigator).
    /// Continuation runs `enemy_phase_end` (step 3.4 + transition).
    /// Mirror of [`MythosAfterDraws`]'s end-of-step shape.
    ///
    /// [`MythosAfterDraws`]: PhaseStep::MythosAfterDraws
    AfterAllInvestigatorsAttacked,
    /// The player window between Rules Reference p.24 step 2.1
    /// (Investigation phase begins) and step 2.2 (the first
    /// investigator's turn begins). Bare variant — no `EventPattern`
    /// matches it today; it exists so the printed timing point is
    /// addressable and so step 2.2's rotation runs in this window's
    /// continuation (preserving the printed 2.1 → window → 2.2 order).
    InvestigationBegins,
    /// The turn's player window: the window that opens after Rules
    /// Reference p.24 step 2.2 (next investigator's turn begins), and the
    /// "previous player window" that step 2.2.1 returns to after each
    /// action (`Appendix_II_Timing_and_Gameplay.md`):
    ///
    /// > 2.2.1 Active investigator may take an action, if able. If an
    /// > action was taken, return to previous player window. If no action
    /// > was taken, proceed to 2.2.2.
    ///
    /// Bare variant. Its continuation depends on what lies beneath it. After
    /// 2.2 that is the Investigation phase anchor, which pushes the open turn.
    /// After an action it is the open turn itself, which comes back as the
    /// active investigator's menu, or as the rotation if the turn is ending.
    TurnPlayerWindow,
}

/// A suspended Hunter-movement choice awaiting input during Enemy-phase step
/// 3.2 (Rules Reference p.12 / p.10 / p.17).
///
/// The rules give a tie to the lead: *"If multiple equidistant investigators
/// meet the prey criteria, the lead investigator decides among those
/// investigators"* (`glossary/Prey.md`). See **Lead investigator** in
/// `GLOSSARY.md`.
///
/// Only the hunter's direction is asked here. Whom it engages on arrival is an
/// engagement tie like any other, and goes on an [`EngagementTieFrame`].
/// Movement offers destinations rather than investigators because a hunter
/// able to move must move: FFG's Game Rules Specialist, on two prey-tied
/// investigators one of whom is behind a Barricade, *"it will have to move
/// toward the other investigator"*
/// (<https://boardgamegeek.com/thread/3073397/exhausted-enemies-whunter-movement>).
/// Offering the tied investigators would let the lead pick the blocked one and
/// keep the hunter in place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HunterChoice {
    /// The pick of the hunter's destination among tied
    /// prey-legal shortest-path next steps (Rules Reference p.12).
    Move {
        /// The hunter being moved.
        enemy: EnemyId,
        /// Legal destinations to choose among (the validated option set).
        candidates: Vec<LocationId>,
    },
}

/// The lead's choice of whom an enemy engages, for each engagement tie one
/// step left, answered in enemy-id order.
///
/// An engagement tie is a ready unengaged enemy beside two or more
/// investigators its prey can't separate (**Prey tie / engagement tie** in
/// `GLOSSARY.md`), however it got there: spawning, a hunter's arrival, a
/// relocation, readying in Upkeep 4.3, an elimination, a stranding move, or a
/// card that disengaged it. `glossary/Prey.md` gives it to the lead: *"if
/// multiple investigators are tied in meeting these instructions, the lead
/// investigator may decide among them"*.
///
/// Each answer engages the head's chosen investigator and drops the head. The
/// frame pops once the queue is empty, and the frame beneath continues, for
/// example the spawned enemy's [`EncounterCard`](Continuation::EncounterCard)
/// frame, which reads its surge, the Enemy-phase anchor's hunter cursor, the
/// Upkeep anchor at 4.4, the move's `LeftLocation` cells, or a native's
/// [`NativeTail`](Continuation::NativeTail).
/// The frame holds only the picks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct EngagementTieFrame {
    /// The ties still to answer, the head first. Never empty on the stack.
    pub ties: Vec<TiedEngagement>,
}

impl EngagementTieFrame {
    /// The ties `ties` leaves, answered in the order given. The constructor
    /// for code outside the crate, such as a test staging the prompt, where
    /// `#[non_exhaustive]` blocks the struct literal.
    #[must_use]
    pub fn new(ties: Vec<TiedEngagement>) -> Self {
        Self { ties }
    }
}

/// One enemy's engagement tie: the enemy, and the investigators its prey
/// leaves tied, in player order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TiedEngagement {
    /// The enemy awaiting an engagement target.
    pub enemy: EnemyId,
    /// The tied investigators to choose among, two or more.
    pub candidates: Vec<InvestigatorId>,
}

impl TiedEngagement {
    /// `enemy`'s tie among `candidates`. The constructor for code outside the
    /// crate, as [`EngagementTieFrame::new`] is.
    #[must_use]
    pub fn new(enemy: EnemyId, candidates: Vec<InvestigatorId>) -> Self {
        Self { enemy, candidates }
    }
}

/// The choice of where a drawn enemy spawns, asked before it enters play.
///
/// `glossary/Spawn.md`: *"An enemy's spawn instruction resolves as the enemy
/// enters play"* and *"If an enemy's spawn instruction has multiple valid
/// locations, the investigator spawning that enemy decides among those
/// locations."* So the card stays in **limbo**, on this frame, until the pick
/// (ADR 0002). Pushed only for two or more [`candidates`](Self::candidates):
/// none discards the card and one is taken unasked. Answering it pops the frame
/// and spawns the enemy, and the enemy's
/// [`EncounterCard`](Continuation::EncounterCard) frame beneath reads its surge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SpawnChoiceFrame {
    /// The drawn enemy: see [`Continuation::take_limbo_cards`].
    pub card: Option<CardCode>,
    /// The card's owner, as on its [`EncounterCardFrame`].
    pub owner: Owner,
    /// What is chosen among, and by whom.
    pub candidates: SpawnCandidates,
}

impl SpawnChoiceFrame {
    /// The choice among `candidates` for `card`, owned by `owner`. The
    /// constructor for code outside the crate, as [`EngagementTieFrame::new`]
    /// is.
    #[must_use]
    pub fn new(card: CardCode, owner: Owner, candidates: SpawnCandidates) -> Self {
        Self {
            card: Some(card),
            owner,
            candidates,
        }
    }
}

/// What a drawn enemy's Spawn instruction leaves open: the locations it may
/// spawn at, or the investigators it may spawn engaged with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpawnCandidates {
    /// The legal locations, by id.
    Locations {
        /// The investigator spawning the enemy, who drew it and answers.
        spawner: InvestigatorId,
        /// The locations.
        locations: Vec<LocationId>,
    },
    /// The investigators its prey leaves tied, in player order. The lead
    /// answers (`glossary/Prey.md`).
    Investigators(Vec<InvestigatorId>),
}

impl SpawnCandidates {
    /// How many there are.
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Locations { locations, .. } => locations.len(),
            Self::Investigators(investigators) => investigators.len(),
        }
    }

    /// The candidate at `index`, in the order they are offered.
    pub(crate) fn get(&self, index: usize) -> Option<SpawnSite> {
        match self {
            Self::Locations { locations, .. } => {
                locations.get(index).copied().map(SpawnSite::Location)
            }
            Self::Investigators(investigators) => investigators
                .get(index)
                .copied()
                .map(SpawnSite::EngagedWith),
        }
    }
}

/// One of a [`SpawnCandidates`]: where an enemy spawns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SpawnSite {
    /// At this location.
    Location(LocationId),
    /// Engaged with this investigator, at their location.
    EngagedWith(InvestigatorId),
}

/// The lead's choice of who takes the next Investigation turn.
///
/// Pushed above the [`InvestigationPhase`](Continuation::InvestigationPhase)
/// anchor at step 2.2 while two or more investigators are still waiting for a
/// turn this phase.
///
/// Appendix II 2.2: *"The investigators may take their turns in any order. The
/// investigators choose among themselves who (among the investigators) will
/// take this turn, and making this choice begins that investigator's turn."*
/// The group decision is the lead's, `glossary/Lead_Investigator.md`: *"the
/// lead investigator is the final arbiter in choosing among those options"*
/// (ADR 0019). Answering it pops the frame and begins the chosen
/// investigator's turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TurnChoiceFrame {
    /// The Active investigators who have not yet taken a turn this phase, in
    /// player order.
    pub candidates: Vec<InvestigatorId>,
}

impl TurnChoiceFrame {
    /// The choice among `candidates`. The constructor for code outside the
    /// crate, such as a test staging the prompt, where `#[non_exhaustive]`
    /// blocks the struct literal.
    #[must_use]
    pub fn new(candidates: Vec<InvestigatorId>) -> Self {
        Self { candidates }
    }
}

/// Suspended upkeep maximum-hand-size discard. `Some` only while
/// the upkeep phase is paused at step 4.5 waiting for an over-cap
/// investigator to choose discards; cleared once the queue drains.
///
/// `remaining[0]` is the investigator currently prompted. The queue is
/// the player-order list of over-cap investigators, precomputed once
/// when step 4.5 fires — discarding only ever shrinks the discarding
/// investigator's own hand, so no other investigator's over-cap status
/// can change mid-resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct HandSizeDiscard {
    /// Over-cap investigators in player order; front = currently prompted.
    pub remaining: Vec<InvestigatorId>,
}

/// Where a [`ResolutionCandidate`] comes from — which decides how it
/// *resolves* when picked.
///
/// An [`Ability`](Self::Ability) candidate **fires an ability's effect** in
/// place, from the [`AbilitySource`] it names; a [`Hand`](Self::Hand) candidate
/// is a Fast event **played** from hand (RR Appendix I —
/// `PlayCommenced`, run the matched ability's effect, discard), not fired in
/// place, and a [`TopOfDiscardPile`](Self::TopOfDiscardPile) candidate is the
/// same play made from the top of the discard pile under a permission
/// (Wendy's Amulet 01014). [`is_play`](Self::is_play) names the two
/// play sources. That is the whole of the distinction, which is why the firing
/// half is not a set of kinds of its own: **where an ability comes from is
/// [`AbilitySource`]**, the same vocabulary an activation names (ADR
/// 0010).
///
/// Wrapping instead of merging is what keeps `Hand` out of
/// `AbilitySource`: a card played from hand is **not** an ability source in the
/// rules' sense (`glossary/Triggered_Abilities.md` lists sources of *triggered
/// abilities*), and `AbilitySource` is what the reachability predicate
/// enumerates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CandidateSource {
    /// An ability fired in place, from the source that carries it: an in-play
    /// instance (reaction trigger, weapon, the investigator card), a location
    /// (the Attic's forced horror), an enemy (Silver Twilight Acolyte 01102's
    /// forced doom), the current act or the current agenda.
    Ability(AbilitySource),
    /// A card in the controller's hand. In a reaction window it is a Fast event,
    /// *played* rather than fired; in a forced run it is a forced
    /// ability that works from hand (Dark Memory 01013), fired with the
    /// card left in hand. No instance until it would enter play (events never
    /// do), and not an ability source: no bullet of
    /// `glossary/Triggered_Abilities.md` names a card in hand.
    Hand,
    /// The topmost card of the controller's discard pile — the pile's last
    /// element — a Fast event *played* from there as if it were in hand, under
    /// the play permission on the in-play card `permission`: Wendy's Amulet
    /// 01014, *"You may play the topmost event in your discard pile as if it
    /// were in your hand."* Reaction windows only: under `glossary/As_If.md`
    /// the card counts as in hand for its own play and nothing else, so a
    /// forced run never reads it. Not an ability source, as
    /// [`Hand`](Self::Hand) is not. The option anchors on the controller's
    /// discard pile; the permission's instance is carried so the label can
    /// name the card that grants it and so the lapse probe can ask whether
    /// that permission still holds.
    TopOfDiscardPile {
        /// The in-play card whose permission the play is made under.
        permission: CardInstanceId,
    },
}

impl CandidateSource {
    /// The firing in-play instance, if any — `Some` only for an
    /// [`Ability`](Self::Ability) candidate whose source names one (a card in
    /// play, a threat-area card, or the investigator card, which is a real
    /// `CardInPlay`). `None` for [`Hand`](Self::Hand) (event not yet
    /// in play) and for a location / enemy / act / agenda source, none of which
    /// carries a [`CardInstanceId`]. Feeds
    /// [`EvalContext::for_controller_with_optional_source`](crate::engine::EvalContext::for_controller_with_optional_source).
    #[must_use]
    pub fn instance(self) -> Option<CardInstanceId> {
        self.ability().and_then(AbilitySource::instance)
    }

    /// The [`AbilitySource`] this candidate fires from — `None` only for the
    /// two play sources, [`Hand`](Self::Hand) and
    /// [`TopOfDiscardPile`](Self::TopOfDiscardPile). Unlike
    /// [`instance`](Self::instance) this keeps the board sources (the act, the
    /// agenda, a location, an enemy), which is what lets a choice inside the
    /// effect anchor to the card it is printed on. Feeds
    /// [`EvalContext::for_controller_with_optional_source`](crate::engine::EvalContext::for_controller_with_optional_source),
    /// which is the *only* source an eval context carries.
    #[must_use]
    pub fn ability(self) -> Option<AbilitySource> {
        match self {
            CandidateSource::Ability(source) => Some(source),
            CandidateSource::Hand | CandidateSource::TopOfDiscardPile { .. } => None,
        }
    }

    /// Whether this candidate is a card **played** rather than an ability
    /// fired in place: a Fast event in hand or on top of the discard pile.
    /// (A [`Hand`](Self::Hand) candidate in a forced run is fired, not played —
    /// the run's mode decides that, not the source.)
    #[must_use]
    pub fn is_play(self) -> bool {
        self.ability().is_none()
    }
}

/// A single pending ability/play waiting to resolve in a
/// window frame.
///
/// The **unified candidate** for the forced run, a reaction window's in-play
/// triggers, *and* a Fast event playable from hand: abilities resolve
/// by `code` (registry lookup), so the same shape serves in-play instances,
/// scenario board cards (act / agenda), and hand events. How a picked
/// candidate resolves is decided by its [`source`](Self::source)
/// ([`CandidateSource`]). Whether a candidate is mandatory vs. optional is a
/// property of the *frame*, not the candidate — forced and reaction are
/// separate resolution runs.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ResolutionCandidate {
    /// Printed code of the card whose ability fires (or which is played, for
    /// a [`CandidateSource::Hand`] event). Abilities are looked up by code.
    pub code: CardCode,
    /// The investigator the effect resolves under (controller / player).
    pub controller: InvestigatorId,
    /// **Which ability fires / runs**, named by where it is printed rather
    /// than by where it currently sits in the card's merged ability list.
    /// A candidate is minted by a scan and re-resolved when it fires,
    /// possibly several suspensions later, and a merged position is not an
    /// identity once anything grants abilities to the card — see
    /// [`AbilityAddress`].
    pub address: AbilityAddress,
    /// Where the candidate comes from, deciding how it resolves — see
    /// [`CandidateSource`].
    pub source: CandidateSource,
    /// **Which defeat it answers**, at an enemy's defeat: one moment can defeat
    /// several, and an ability answers each of them once. `None` at every other
    /// condition, which is met once each time it is announced.
    pub defeated_enemy: Option<EnemyId>,
}

impl ResolutionCandidate {
    /// Construct a [`ResolutionCandidate`] that answers no enemy's defeat.
    /// Provided so integration tests
    /// outside the crate (where `#[non_exhaustive]` blocks struct-literal
    /// construction) can build a window's pending candidates directly.
    #[must_use]
    pub fn new(
        code: CardCode,
        controller: InvestigatorId,
        address: AbilityAddress,
        source: CandidateSource,
    ) -> Self {
        Self {
            code,
            controller,
            address,
            source,
            defeated_enemy: None,
        }
    }

    /// Whether resolving `other` would be the same choice as resolving this
    /// one: the same ability of the same card under the same investigator,
    /// whichever defeat each answers. Two copies of a card in hand are
    /// interchangeable too, since a hand holds codes.
    #[must_use]
    pub fn interchangeable_with(&self, other: &Self) -> bool {
        // Destructured so that a new field has to say which side it is on.
        let Self {
            code,
            controller,
            address,
            source,
            defeated_enemy: _,
        } = self;
        *code == other.code
            && *controller == other.controller
            && *address == other.address
            && *source == other.source
    }
}

// --- Phase, turn and action frame payloads ---

/// The entered-location half of a Move, parked beneath the whole `LeftLocation`
/// sequence.
///
/// Pushed by `move::perform` immediately before it emits `LeftLocation`. That
/// emit carries the relocation too, which the coordinator performs at the
/// condition's own resolve step *above* this frame, so Barricade 01038's
/// self-discard resolves before the departure lands. When the loop re-exposes
/// this frame it pops, reveals the destination, auto-engages its ready enemies,
/// and emits `EnteredLocation` in tail position.
///
/// Exists because the emit queues rather than resolves (ADR 0003): running
/// the engage + entered-location emit inline after it would push them *above*
/// the left-location abilities, inverting the two. Framework-internal:
/// [Driven](FrameActivity::Driven), only ever momentarily on top inside
/// `drive`, so it never awaits input and `resolve_input` rejects it.
/// Deliberately narrow rather than a resumable `ActionResolution`: no other
/// primary needs one today. TODO(#612): fold it into a resumable
/// `ActionResolution` once a second primary needs one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveEnterFrame {
    /// The investigator who moved.
    pub investigator: InvestigatorId,
    /// The location they entered.
    pub destination: LocationId,
}

/// The Mythos phase anchor.
///
/// Pushed at Mythos entry; sits beneath the phase's framework windows. On a
/// child window's close the framework routes to the anchor's `on_child_pop`
/// (keyed by `resume`). Never awaits input; popped when the phase transitions
/// away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MythosPhaseFrame {
    /// Which child-pop boundary the anchor resumes at.
    pub resume: MythosResume,
}

/// The Investigation phase anchor. See
/// [`MythosPhaseFrame`].
///
/// It also records who has taken a turn this phase, the record Appendix II
/// 2.2.2 reads: *"If an investigator has not yet taken a turn this phase,
/// return to 2.2. If each investigator has taken a turn this phase, proceed to
/// 2.3."* A fresh anchor is pushed each phase, so the record needs no reset.
/// Build one with [`at`](Self::at).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvestigationPhaseFrame {
    /// Which child-pop boundary the anchor resumes at.
    pub resume: InvestigationResume,
    /// The investigators whose turn has ended this phase, at 2.2.2, in the
    /// order their turns ended. A turn ended by elimination counts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) turns_taken: Vec<InvestigatorId>,
}

impl InvestigationPhaseFrame {
    /// The anchor at `resume`, with nobody recorded as having taken a turn.
    pub fn at(resume: InvestigationResume) -> Self {
        Self {
            resume,
            turns_taken: Vec::new(),
        }
    }

    /// Record that `investigator`'s turn has ended this phase, at 2.2.2.
    pub(crate) fn record_turn(&mut self, investigator: InvestigatorId) {
        self.turns_taken.push(investigator);
    }

    /// Whether `investigator` has yet to take a turn this phase.
    pub(crate) fn is_waiting(&self, investigator: InvestigatorId) -> bool {
        !self.turns_taken.contains(&investigator)
    }
}

/// The Enemy phase anchor. See [`MythosPhaseFrame`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnemyPhaseFrame {
    /// Which child-pop boundary the anchor resumes at. During step 3.3 it
    /// carries the investigator whose engaged enemies attack next
    /// ([`EnemyResume::BeforeInvestigatorAttacked`]).
    pub resume: EnemyResume,
}

/// The Upkeep phase anchor. See [`MythosPhaseFrame`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpkeepPhaseFrame {
    /// Which child-pop boundary the anchor resumes at.
    pub resume: UpkeepResume,
}

/// The active investigator's open turn — Rules Reference step 2.2.1.
///
/// Pushed *above* the [`Continuation::InvestigationPhase`]
/// anchor once the `TurnPlayerWindow` closes; the anchor spans the
/// whole phase beneath it. The player takes basic actions (each a typed
/// `PlayerAction`) while
/// it is on top; `EndTurn` pops it via
/// [`resume_end_turn`](crate::engine). A prompt while open, and driven once
/// `ending` or `player_window_owed` (see [`Continuation::profile`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvestigatorTurnFrame {
    /// Whose turn this is. Mirrors [`GameState::active_investigator`](crate::state::game_state::GameState::active_investigator) while on
    /// top; the durable source for the end-of-turn rotation.
    pub investigator: InvestigatorId,
    /// `true` once `end_turn`'s `EndOfTurn` forced effect suspended into a
    /// skill test before rotation (a single Frozen in Fear 01164), stranding
    /// the turn. The skill-test commit resume reads this
    /// to decide the resolved test triggers rotation; an ordinary mid-turn
    /// test leaves it `false`.
    pub ending: bool,
    /// `true` while the turn owes its player window: from the moment an action
    /// is paid for (taking an action, see `GLOSSARY.md`) until the turn is back
    /// on top with that action fully resolved. The drive loop then starts
    /// the [tests waiting for the action](Self::waiting_tests), and after them
    /// clears it and reopens the turn's player window ([`PhaseStep::TurnPlayerWindow`])
    /// above the turn, as step 2.2.1's *"If an action was taken, return to
    /// previous player window"* asks.
    ///
    /// Left out of the wire when unset and defaulted on read, so a stack
    /// serialized before the field existed reads back unchanged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub player_window_owed: bool,
    /// The skill tests waiting for the action in progress, in the order they
    /// would have started (`glossary/Nested_Skill_Tests.md`: *"If the first
    /// skill test was part of an action, the second skill test does not
    /// initiate until that action has finished resolving."*).
    ///
    /// The drive loop moves them to a [`DelayedEffectsFrame`] above the turn
    /// once it is back on top, ahead of the player window it owes. On the wire
    /// as [`player_window_owed`](Self::player_window_owed) is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waiting_tests: Vec<DelayedEffect>,
    /// `true` while the [waiting tests](Self::waiting_tests) released by a
    /// resolved action run: the turn still owes its player window, but no
    /// action is in progress, so a test that starts inside one of them waits
    /// for that test alone. On the wire as
    /// [`player_window_owed`](Self::player_window_owed) is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub action_resolved: bool,
}

impl InvestigatorTurnFrame {
    /// `investigator`'s turn as it opens: not ending, no action taken.
    #[must_use]
    pub fn open(investigator: InvestigatorId) -> Self {
        Self {
            investigator,
            ending: false,
            player_window_owed: false,
            waiting_tests: Vec::new(),
            action_resolved: false,
        }
    }

    /// Whether an action is in progress: paid for, and not fully resolved.
    #[must_use]
    pub fn action_in_progress(&self) -> bool {
        self.player_window_owed && !self.action_resolved
    }

    /// Whether the turn, on top, surfaces its legal-action menu: it is neither
    /// ending nor owed a player window. Otherwise the drive loop drives it.
    #[must_use]
    pub fn awaits_menu(&self) -> bool {
        !self.ending && !self.player_window_owed
    }
}

/// An action or an activated ability paused over something that must resolve
/// before its effect, with the effect gated on the actor still being `Active`.
///
/// Two pushers:
///
/// - **An action over its attack-of-opportunity loop.** Pushed above
///   [`Continuation::InvestigatorTurn`] when an AoO-provoking action is
///   taken; the `AoO` [`Continuation::AttackLoop`] is its child.
/// - **A zero-action activated ability over its harm cost.** A zero-action
///   ability is not an action, so this may sit above a fast window rather
///   than the turn; the harm's [`Continuation::DealDamage`] is its child, and `resume`
///   is always [`ActionResume::ActivateAbility`].
///
/// On the child's pop the `drive` loop resumes this frame: it re-validates
/// (actor still active + the primary's precondition) and runs the primary
/// effect, then pops. Transient — it persists across an `apply()` boundary
/// only while its child suspends. Never awaits input itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionResolutionFrame {
    /// The acting investigator.
    pub investigator: InvestigatorId,
    /// Which primary effect to run when the `AoO` loop completes.
    pub resume: ActionResume,
}

// --- Combat, damage and resolution frame payloads ---

/// An act/agenda is advancing.
///
/// A small resumable sub-process that pushes the observable `…Advanced` event,
/// for a forced advance in interactive mode pauses for a one-option on-card
/// flip pick, fires the leaving card's Forced on-advance reverse (which may
/// itself suspend — 01105's interactive `ChooseOne`), then bumps the deck
/// cursor *after* the reverse resolves (RR order). Driven by the `drive` loop
/// and resumed via `resolve_input` (mirrors the `SkillTest` frame). A frame
/// rather than an emit-then-bump, because bookkeeping run after the emit would
/// strand a suspending reverse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdvanceReverseFrame {
    /// Which deck is advancing.
    pub deck: AdvanceDeck,
    /// Cursor index of the leaving card (before the bump).
    pub from: usize,
    /// Printed code of the leaving card (its reverse fires).
    pub leaving_code: CardCode,
    /// Where in the sub-process we are.
    pub step: AdvanceStep,
    /// Whether this advance was forced (prompts the flip pick) or
    /// deliberate (the ack is skipped).
    pub trigger: AdvanceTrigger,
}

/// A parked enemy-attack loop: the attackers of one investigator, resolved one
/// at a time (`Appendix_II_Timing_and_Gameplay.md` 3.3).
///
/// The loop parks itself on this frame around **every** attack rather than only
/// around a reaction window: the head attacker's `EnemyAttacks` condition walks
/// the [`EmitEvent`](Continuation::EmitEvent) coordinator pushed above this
/// frame, and the `drive` loop re-exposes this one when that coordinator pops.
/// So the loop never reads the stack after emitting (ADR 0003) and an attack
/// may suspend anywhere inside its own sequence.
///
/// Never awaits player input at [`AttackLoopStage::Attacking`] — the
/// coordinator above it owns any prompt; at
/// [`AttackLoopStage::PickOrder`] it *is* the prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttackLoopFrame {
    /// The investigator whose engaged enemies are attacking.
    pub investigator: InvestigatorId,
    /// Attackers not yet resolved, in resolution order. At
    /// [`AttackLoopStage::Attacking`] the attacker whose sequence is running
    /// is still at the head — the loop removes it (and exhausts it) when the
    /// coordinator pops.
    pub remaining_attackers: Vec<EnemyId>,
    /// Which loop to re-enter.
    pub source: EnemyAttackSource,
    /// Where in the per-attacker sequence the loop stands.
    pub stage: AttackLoopStage,
}

/// One deal of damage and/or horror, in progress.
///
/// It walks the Rules Reference's two numbered steps and the window between
/// them (`glossary/Dealing_Damage_Horror.md`) with the
/// [`step`](DealDamageStep) cursor `Distribute → Announce → Finish`.
///
/// **This frame owns the live deal**; each of the two conditions
/// snapshots it into its own event, so both events are true when emitted and
/// there is no write-back protocol — `DamageDealt`'s resolve step simply
/// re-reads this frame after `DamageDealt`'s `when` cell has had its chance to
/// edit it, and emits `DamagePlaced` with what it finds. The placement empties
/// it, so what the frame holds is exactly what is assigned and not yet placed.
/// See `docs/adr/0009-damage-is-assigned-then-placed.md`.
///
/// Awaits input only at [`Distribute`](DealDamageStep::Distribute), where it
/// is the top frame and *is* one investigator's assign prompt at a time
/// (resumed by `resume_damage_distribution`); at every other step the `drive`
/// loop dispatches it the moment it is exposed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DealDamageFrame {
    /// The live deal. At `Distribute` an investigator still to assign holds only
    /// what no asset can take. It is whole from `Announce` on, and has no
    /// recipients left once it has been placed.
    pub deal: HarmDeal,
    /// **Direct** harm: `Distribute` offers no asset the soak, so every point
    /// drains onto the investigator card with no prompt.
    /// `glossary/Direct_Damage_Direct_Horror.md`: *"that damage or horror must
    /// be assigned directly to the specified card, and cannot be assigned or
    /// re-assigned elsewhere."*
    pub direct: bool,
    /// Where in the two-step procedure this deal stands.
    pub step: DealDamageStep,
}

/// The scenario's ending, in progress.
///
/// Pushed at the **bottom** of the stack by the engine's `end_scenario` the
/// moment the resolution latches, so it is reached only once every frame above
/// it has either completed or been cancelled
/// ([`cancelled_by_scenario_end`](Continuation::cancelled_by_scenario_end)). It
/// then emits the [`GameEnd`](crate::engine::TimingEvent::GameEnd) timing point
/// — Cover Up 01007's *"Forced – When the game ends, if there are any clues on
/// Cover Up: You suffer 1 mental trauma"* — whose forced abilities drain
/// *above* it, possibly across an `apply` boundary (the interactive
/// acknowledge). When it is exposed again at
/// [`Resolve`](ScenarioEndStep::Resolve) it announces the ending, places the
/// victory-point locations and runs the scenario module's resolution, whose
/// frames resolve above it too. When they have, it counts each investigator's
/// experience and leaves the stack.
///
/// That shape is also what makes `GameEnd` a **bare milestone**, and so
/// coordinator-owned with a no-op resolve step: the ending's teardown
/// belongs to this frame's `Resolve` step, *after* the whole timing
/// sequence, rather than to the condition. So the `when` cell is safe to
/// walk, which is the cell Cover Up's *"When the game ends"* prints. See
/// `docs/adr/0008-a-triggering-condition-resolves-inside-its-own-sequence.md`.
///
/// Never awaits input (what it is waiting for above it is the prompt). Pushed
/// once per scenario, and each step runs once, so no flag is needed to resolve
/// the scenario only once:
/// [`GameState::ending`](crate::state::game_state::GameState::ending) answers "did the scenario end", this
/// frame answers "has the ending finished". See
/// `docs/adr/0004-a-latched-resolution-cancels-opportunities-not-resolutions.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScenarioEndFrame {
    /// Where in the ending we are.
    pub step: ScenarioEndStep,
}

/// The eliminations of one moment, in progress: everyone a deal or a card
/// ability defeats together, or one investigator who resigns.
///
/// Pushed by `elimination::eliminate` once all of them are off
/// `Status::Active`. It takes them one at a time, in player order, because each
/// one's **step 0** has to resolve before their step 1
/// (`glossary/Elimination.md`):
///
/// > For the purpose of resolving weakness cards, the game has ended for the
/// > eliminated investigator. Trigger any "when the game ends" abilities on
/// > each weakness the eliminated investigator owns that is in play. Then,
/// > remove those weaknesses from the game.
///
/// Cover Up 01007's *"Forced - When the game ends, if there are any clues
/// on Cover Up: You suffer 1 mental trauma"* reads the clues still sitting
/// on its own instance, and emitting a timing point only *queues* (ADR
/// 0003) — so the remaining steps ride this frame while the queued abilities
/// drain above it, and the loop re-exposes it to run them.
///
/// Before the first one's step 0, it asks each of them defeated by damage and
/// horror at once which trauma they suffer
/// ([`ChooseTrauma`](EliminationStep::ChooseTrauma)).
///
/// With nobody to ask, `eliminate` drives the frame itself first, so it is then
/// on the stack at all only while something waits above it: a step-0 ability, or
/// an engagement tie the lead settles before the next investigator's steps. An
/// elimination with neither is finished when `eliminate` returns.
///
/// **No remaining players** (step 6) is asked once, after the last of them.
///
/// Same shape, same conclusion as [`ScenarioEnd`](ScenarioEndFrame):
/// `EliminationGameEnd` is a **bare milestone** too. Steps 1–6 —
/// including step 0's own *"Then, remove those weaknesses from the game"*
/// tail — ride this frame and run at `RunSteps`, after the whole sequence,
/// so they are not the condition's impact and its `when` cell is safe to
/// walk.
///
/// Awaits input only while it asks for a trauma (at step 0 the interactive
/// acknowledge above it is the prompt), and is never cancelled by a latched
/// resolution: elimination is mandatory resolution already under way (ADR 0004).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EliminationFrame {
    /// Who still has elimination steps to run, in player order. The first is the
    /// one whose steps are running.
    pub remaining: Vec<InvestigatorId>,
    /// Where in the first one's elimination we are.
    pub step: EliminationStep,
}

/// What a game started from creation inputs does once its mulligans are done:
/// ask the lead to start the scenario's setup, run it, then begin round 1.
///
/// The lead is asked only with
/// [`GameState::interactive_acknowledge`](crate::state::GameState::interactive_acknowledge)
/// on.
///
/// Placed beneath the [`Mulligan`](Continuation::Mulligan) frame when the game
/// starts, so it is exposed once the last hand is answered. Rules Reference,
/// `Appendix_III_Setting_Up_The_Game.md`: opening hands are step 8, *"Read the
/// scenario introduction in the campaign guide."* step 9, where the lead is
/// asked, and *"Perform the scenario setup instructions indicated by the campaign
/// guide."* step 10. A seated start on a board a test staged has no such frame,
/// and goes from its mulligans straight to round 1.
///
/// Setup is one effect (ADR 0021): it resolves above an
/// [`EffectBase`](Continuation::EffectBase) marker, so every *"after…"* ability
/// it raises waits for the whole of it, and this frame is exposed again once
/// those have resolved too. Only frames setup's exits pushed can pause it, so a
/// paused setup is never run again (ADR 0020). A prompt while it awaits the lead
/// and Driven after, and cancelled by a latched resolution: a scenario that ended
/// during setup has no round 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScenarioSetupFrame {
    /// What happens when the frame is next on top.
    pub step: ScenarioSetupStep,
}

/// Whose exits a [`NativeTail`](Continuation::NativeTail) frame holds. Displayed
/// as a rejection names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TailSource {
    /// The card-local native with this tag.
    Native(String),
    /// The scenario's setup.
    Setup,
    /// The scenario's resolution.
    Resolution,
}

impl fmt::Display for TailSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Native(tag) => write!(f, "Native effect {tag:?}"),
            Self::Setup => write!(f, "The scenario's setup"),
            Self::Resolution => write!(f, "The scenario's resolution"),
        }
    }
}

/// The rest of a card-local native's effect, or of a scenario's setup or
/// resolution.
///
/// Holds the exits it called after an earlier exit left work pending, as ops to
/// run in the order it called them (ADR 0020).
///
/// Sits directly beneath the frame that started the deferral, so it is
/// re-exposed once that work has resolved. The `drive` loop then runs the ops
/// from `next` on; one that leaves work pending again re-parks the frame
/// beneath that work, with `next` advanced. Driven, never a prompt, and never
/// cancelled by a latched resolution: the effect is already under way (ADR
/// 0004).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeTailFrame {
    /// Whose exits these are, for a rejection to name.
    pub source: TailSource,
    /// The deferred exit calls, in call order.
    pub ops: Vec<NativeOp>,
    /// The index in `ops` of the next one to run.
    pub next: usize,
}

/// The bottom of one effect: every push of an effect's root frame places this
/// marker beneath it, so the marker is exposed once the whole effect has
/// resolved, and then pops.
///
/// "One effect" is one resolution of a card's text: a triggered ability, an
/// event played, a Revelation, an activated ability, or a skill-test clause.
/// An activated ability's designated action and its residual effect are one
/// effect under one marker (`glossary/Ability.md`: *"Activating such an
/// ability performs the designated action as described in the rules, but
/// modified in the manner described by the ability."*). The `Seq`, `ForEach`,
/// `If` and `ChooseOne` frames nested inside an effect are not marked.
///
/// `parked` holds the timing coordinators of conditions the effect raised,
/// held at their `at` cell until the effect has resolved in full
/// (`glossary/Effects.md`: *"All aspects of an effect have timing priority over
/// all "after..." triggering conditions that might arise as a consequence of
/// that effect."*). Once exposed, the marker pops and puts them back on the
/// stack, the first parked on top (ADR 0021). Driven, never a prompt, and never
/// cancelled by a latched resolution: the effect above it is already under way
/// (ADR 0004). The coordinators it releases meet that resolution's gate one by
/// one, as they reach the top.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectBaseFrame {
    /// Timing coordinators parked on this effect, in the order they parked.
    pub parked: Vec<EmitEventFrame>,
}

// --- Window and timing frame payloads ---

/// An event reaction window or the forced-ability run, keyed by the
/// [`TimingEvent`] that opened it.
///
/// The [`mode`](TimingMode) distinguishes a skippable reaction window from the
/// mandatory forced run (which carries no resume continuation — on close the
/// `drive` loop re-dispatches the exposed parent frame). The `TimingEvent` is
/// referenced in place rather than relocated — [`Effect`](Continuation::Effect)
/// already holds a `crate::engine` type ([`EvalContext`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimingPointWindowFrame {
    /// The timing event that opened this window/run.
    pub event: TimingEvent,
    /// The timing cell whose scan produced `candidates` — the cell the
    /// `when → at → after` coordinator was resolving, or the cell the caller
    /// that opened the window collected at.
    /// Carried so the fire-time re-validation of a reaction window can
    /// re-ask the scan the *same* question it was first asked; re-deriving it
    /// from `event` would answer for the wrong cell.
    pub bucket: EventTiming,
    /// Reaction window vs. forced run.
    pub mode: TimingMode,
    /// The candidates still on offer, in the order the scan produced them. A
    /// play that joins an open reaction window goes after the ones it holds.
    pub candidates: Vec<ResolutionCandidate>,
    /// The investigators who have passed since an option last resolved here,
    /// in the order they passed. Their options are left out of the prompt
    /// (ADR 0019). Always empty for the forced run, which cannot be passed.
    pub passed: Vec<InvestigatorId>,
}

/// A framework "red-box" player window — a Rules-Reference timing step
/// that gates Fast actions and runs a per-step continuation on close.
///
/// The [`FastWindowKind`] discriminant
/// routes the close continuation (`Phase` → the `*Phase`
/// anchor's `on_child_pop`; `SkillTest` → the skill-test driver). Carries no
/// `TimingEvent` — framework windows are not event-driven.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FastWindowFrame {
    /// Fast-play candidates (hand Fast events admitted at this window).
    /// Usually empty (a pure Fast-gate) — non-empty only for a
    /// hand play offered at a framework step.
    pub candidates: Vec<ResolutionCandidate>,
    /// The framework step this window gates (and its event-payload kind).
    pub kind: FastWindowKind,
    /// The investigators who have passed since a play last resolved here, in
    /// the order they passed. Their plays are left out of the prompt
    /// (ADR 0019).
    pub passed: Vec<InvestigatorId>,
}

/// A no-choice forced ability is about to resolve and the game is in
/// interactive mode (`interactive_acknowledge`): surface it as a one-option
/// pick so the player "performs" it before it lands.
///
/// Pushed by `queue_forced_triggers` (the single-hit path) *above* the forced
/// effect's root frame; the `drive` loop suspends here, and on resume pops,
/// letting the effect frame beneath resolve. `candidate` is the forced
/// ability's [`ResolutionCandidate`] — its `code` names the prompt and its
/// `source` anchors the option to its ability source (an in-play instance, or
/// the act).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcknowledgeForcedFrame {
    /// The forced ability being acknowledged.
    pub candidate: ResolutionCandidate,
}

/// An encounter card has been drawn and the game is in interactive mode
/// (`interactive_acknowledge`): show it to the drawer as a one-option pick
/// before anything on it happens.
///
/// Pushed by `resolve_encounter_card` *above* the draw condition it has just
/// queued, so the pause comes before any `when` ability is offered (Ward of
/// Protection 01065) and before the Revelation. The resume pops it and the
/// `drive` loop walks the condition beneath. The card itself is not copied
/// here: it rides the [`EncounterCardFrame`] below
/// ([`GameState::resolving_encounter_card`](crate::state::game_state::GameState::resolving_encounter_card)).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcknowledgeDrawFrame {
    /// The investigator who drew the card, who answers.
    pub investigator: InvestigatorId,
}

/// Coordinator: walk one triggering condition's timing sequence — the three
/// cells `When → At → After` with the condition's *own* resolution between the
/// first two.
///
/// `step` is the cursor. Pushed by `queue_event` for **every** triggering
/// condition, with no exceptions; the `drive` loop dispatches it, pushing a
/// [`TimingPoint`](TimingPointFrame) per populated cell and re-scanning each
/// cell fresh. Suspends wherever a cell opens a window — the round-end `when`
/// act-advance, a clue discovery's `when` replacement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmitEventFrame {
    /// The game event whose timing cells are being walked.
    pub event: TimingEvent,
    /// The sequence cursor (`When` → `ResolveCondition` → `At` → `After`).
    ///
    /// Never persisted: the server stores no game state, only a game's
    /// creation inputs plus its action log (`crates/server/src/session.rs`),
    /// so no persisted artifact can carry this field.
    pub step: EmitStep,
    /// Whether a `when`-cell ability has **prevented** this condition — set by
    /// [`Effect::Cancel`] on the topmost frame still at [`EmitStep::When`]
    /// (Cover Up 01007's *"…instead"*, Dodge 01023, Ward of
    /// Protection 01065). The coordinator reads it at the resolve step rather
    /// than at the window's close: the check belongs between the `when` cell and
    /// step 2, which is where the sequence puts the chance to prevent the
    /// condition from resolving.
    ///
    /// While set, **the whole rest of the sequence** is abandoned, not just
    /// step 2: the rest of the `when` cell, the resolve step, and the
    /// `at` and `after` cells. Dodge 01023's ruling,
    /// `data/arkhamdb-faq/core/01023.md`, verbatim:
    ///
    /// > If the attacking enemy has a **Forced** ability that says "When attacks" or
    /// > "After attacks", that ability does not trigger if an attack is Dodged.
    ///
    /// `glossary/After.md` agrees from the other side — after is *"the moment
    /// immediately after the specified timing point or triggering condition
    /// **has fully resolved**"*, and a prevented condition never fully resolves
    /// — as does `glossary/Instead.md` for the nature-changing case: *"If a
    /// replacement effect that uses the word "would" changes the nature of a
    /// triggering condition, the original triggering condition is replaced with
    /// the new triggering condition. No further abilities referencing the
    /// original triggering condition may be used."* Cover Up 01007 (*"When you
    /// would discover 1 or more clues at your location: Discard that many clues
    /// from Cover Up instead."*) is exactly that.
    ///
    /// **One signal, two suppressing arms.** A cancel (`glossary/Cancel.md`:
    /// *"Cancel abilities interrupt the initiation of an effect, and prevent the
    /// effect from initiating."*) and a nature-changing replacement suppress
    /// identically, so the engine does not distinguish them. The third arm — a
    /// replacement that resolves the condition *by other means*, whose later
    /// cells presumably do still run — is **not** modelled: no corpus card wants
    /// one. TODO(#366): replace-with-different-impact. See ADR 0008.
    ///
    /// **The flag is the condition's own**, so the cancel names the
    /// condition it prevents. Ward of Protection 01065's *"Cancel that card's
    /// revelation effect. Then, take 1 horror."* emits the horror's conditions
    /// while the cancel is live; each is a frame of its own, starts unprevented,
    /// and resolves, and the cancelled revelation stays cancelled. Nothing needs
    /// clearing, because the flag leaves with the frame it sits on. A flag
    /// rather than a stack position, because positions shift when a scenario
    /// ending is inserted at the bottom mid-sequence. Same wire story as `step`:
    /// the frame lives only in memory, mid-sequence.
    pub prevented: bool,
}

/// Coordinator: one timing bucket of an [`EmitEvent`](EmitEventFrame) walk,
/// running forced then reaction (`sub` cursor). Child of an `EmitEvent` frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimingPointFrame {
    /// The game event (carried for the forced/reaction scans).
    pub event: TimingEvent,
    /// Which bucket this point resolves.
    pub bucket: EventTiming,
    /// The forced-then-reaction sub-cursor.
    pub sub: TimingSub,
}

// --- Draw, encounter and play frame payloads ---

/// A skill test paused on its Mind-over-Matter "use X in place of Y?" prompt at
/// initiation.
///
/// Pushed *above* the `SkillTest` frame, so top-frame dispatch routes it before
/// the commit window; resumed by [`resume_substitution_choice`](crate::engine).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubstitutionPromptFrame {
    /// The investigator taking the test.
    pub investigator: InvestigatorId,
}

/// The setup mulligan loop (Rules Reference p.27).
///
/// `remaining[0]` is the investigator currently prompted to mulligan; the queue
/// is the Active investigators in
/// [player order](crate::engine::player_order). Pushed by
/// `start_scenario`, advanced by `resume_mulligan` as each investigator submits
/// their `PickMultiple` redraw indices, popped when drained — at which point
/// setup ends and the Investigation phase begins. While present, the engine
/// rejects every non-`ResolveInput` action. Read the prompted investigator via
/// [`GameState::current_mulligan`](crate::state::game_state::GameState::current_mulligan).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MulliganFrame {
    /// Active investigators yet to mulligan, in player order; front =
    /// currently prompted.
    pub remaining: Vec<InvestigatorId>,
}

/// The Mythos step-1.4 encounter-draw loop
/// (`Appendix_II_Timing_and_Gameplay.md`).
///
/// `remaining[0]` is the investigator currently prompted to draw; the queue
/// is the Active investigators in [player order](crate::engine::player_order).
/// Pushed by `mythos_phase`. A confirm draws for the head drawer, and the
/// drawn card's [`EncounterCard`](Continuation::EncounterCard) frame resolves
/// above this one, with each card its surge draws. The loop then moves on to
/// the next drawer, and pops when drained, at which point the post-1.4
/// `MythosAfterDraws` window opens. While present, the engine rejects every
/// non-`ResolveInput` action. Read the head drawer via
/// [`GameState::current_encounter_drawer`](crate::state::game_state::GameState::current_encounter_drawer).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncounterDrawFrame {
    /// Active investigators whose draw isn't finished, in player order; front
    /// = currently prompted, or drawing.
    pub remaining: Vec<InvestigatorId>,
    /// Whether the head is being asked, or is drawing.
    pub step: EncounterDrawStep,
}

impl EncounterDrawFrame {
    /// The loop over `remaining`, about to ask its head to draw.
    #[must_use]
    pub fn new(remaining: Vec<InvestigatorId>) -> Self {
        Self {
            remaining,
            step: EncounterDrawStep::AwaitConfirm,
        }
    }
}

/// A drawn encounter card, from its draw until its surge has been read.
///
/// The one frame of an encounter draw, whatever drew the card: the Mythos draw,
/// a card effect's, or the draw of an encounter-cardtype weakness from its
/// bearer's deck (`glossary/Weakness.md`: *"resolve that card as if it were just
/// drawn from the encounter deck"*).
///
/// Pushed by `resolve_encounter_card` *before* it announces the draw, whose
/// resolve step runs the Revelation; sits beneath the draw condition's sequence
/// and any suspension the Revelation opens (a skill test, a choice, a nested
/// effect). When that sequence completes and this frame is top again, the
/// **framework** disposes of the card per its [`EncounterDisposition`]: a
/// treachery (`Discard`) goes to its owner's discard pile (or — if persistent
/// and its Revelation ran — is skipped, having placed itself); an enemy
/// (`Spawn`) is minted into play, owned by `owner`, or moves on to a
/// [`SpawnChoiceFrame`] while where it spawns is asked. The frame stays beneath
/// that, and once it is top a third time it reads [`surges`](Self::surges): the
/// next card takes this frame's place on the stack, so whatever waits beneath
/// waits for it too. Never emits `AwaitingInput`.
///
/// While [`step`](Self::step) says so the card is in **limbo** on this frame,
/// in no zone, so elimination takes a bearer's weakness off it
/// ([`take_limbo_cards`](Continuation::take_limbo_cards)). The frame names the
/// card for as long as it lasts, whether it still holds it or not: read the
/// card held through [`in_limbo`](Self::in_limbo).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncounterCardFrame {
    /// The drawer.
    pub investigator: InvestigatorId,
    /// The drawn card's code, whether or not it is still in limbo.
    pub card: CardCode,
    /// The card's owner: [`Owner::EncounterDeck`] for a card drawn from the
    /// encounter deck, and its bearer for a weakness drawn from a player deck.
    /// It binds the Revelation's owner, owns a spawned enemy, and picks the
    /// discard pile a one-shot treachery goes to.
    pub owner: Owner,
    /// How the framework disposes of the card once its Revelation resolves.
    pub disposition: EncounterDisposition,
    /// Where the card's resolution stands.
    pub step: EncounterCardStep,
    /// Whether the card's Revelation ran — set by the draw condition's resolve
    /// step, and left `false` when a `when` ability cancelled it (Ward of
    /// Protection 01065). A persistent treachery whose Revelation was
    /// cancelled never placed itself, so disposal discards it.
    pub revelation_resolved: bool,
    /// Whether the card surges: its printed keyword, set at the draw, or surge it
    /// gained while resolving. Read once the card has resolved.
    pub surges: bool,
    /// Whether the card has peril: its printed keyword, set at the draw. While
    /// this frame is on the stack, the investigators other than its drawer are
    /// barred ([`GameState::is_barred_by_peril`](crate::state::GameState::is_barred_by_peril)).
    pub peril: bool,
    /// Where the card stands in its chain of surges.
    pub surge_chain: SurgeChain,
}

/// Where a drawn encounter card stands in its chain of surges.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurgeChain {
    /// How many cards the chain has drawn, this one included: 1 for a card no
    /// surge drew. Capped at [`MAX_SURGE_CHAIN`](crate::engine).
    pub length: usize,
    /// The card whose surge drew this one, or `None` for a card no surge drew.
    pub surged_from: Option<CardCode>,
}

impl SurgeChain {
    /// A card no surge drew.
    pub const START: Self = Self {
        length: 1,
        surged_from: None,
    };
}

impl EncounterCardFrame {
    /// The card, while this frame holds it in limbo.
    #[must_use]
    pub fn in_limbo(&self) -> Option<&CardCode> {
        match self.step {
            EncounterCardStep::InLimbo => Some(&self.card),
            EncounterCardStep::ReadSurge => None,
        }
    }
}

/// A card being played from hand, mid-resolution.
///
/// Pushed **below** the card's pushed `OnPlay`/`OnEvent` effect; when that
/// effect pops, the drive loop's `PlayFromHand` arm runs
/// `dispose_play_from_hand` (event → discard the held card; asset → enter play,
/// emit `EnteredPlay`). Single-shot: `dispose_play_from_hand` pops the frame
/// before emitting `EnteredPlay`, so the loop opens any after-enters-play
/// window itself. Framework-internal: [Driven](FrameActivity::Driven), so it
/// never awaits input, as for `EncounterCard`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayFromHandFrame {
    /// The playing investigator.
    pub investigator: InvestigatorId,
    /// The card mid-play — see [`Continuation::take_limbo_cards`].
    pub card: Option<CardCode>,
}

/// A slot-conflicting asset entry paused for the player to choose which
/// occupying asset to discard to make room (RR p.19).
///
/// Pushed by `slots::enter_asset_making_room` when 2+ co-controlled assets
/// occupy a slot type the new asset needs; the asset stays mid-entry, riding
/// this frame until the deficit is cleared, then enters the area its
/// [`entry`](Self::entry) names. Pushed from a play, from a take-control, or
/// from inside a Revelation putting the card into the threat area; the frames
/// below it resume once it pops. Resumed by `slots::resume_slot_discard` via a
/// `PickSingle(OptionId)` indexing the candidate list. A
/// [Prompt](FrameActivity::Prompt); not a phase anchor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotDiscardFrame {
    /// The investigator playing the asset, taking control of it, or having it
    /// put into their threat area.
    pub investigator: InvestigatorId,
    /// The asset mid-entry — see [`Continuation::take_limbo_cards`].
    ///
    /// A whole [`CardInPlay`] rather than a bare code: the frame's
    /// job is to hold the card that is in no zone (ADR 0002), and the
    /// instance serves that strictly better than the code once
    /// [`TakeControl`](card_dsl::dsl::Effect::TakeControl) can be what put it
    /// there. Lita Chantler 01117 arrives here mid-Parley carrying her
    /// accumulated damage and horror, her uses and her usage counters, and
    /// a code would drop all four.
    pub card: Option<CardInPlay>,
    /// Why the asset is entering — which decides the area it lands in and
    /// whether it is announced as *entering play* once the deficit clears.
    pub entry: AssetEntry,
}

/// An action-cost activation paused, before anything is paid, for the player to
/// choose which additional action pays for it.
///
/// FAQ 1.10 (`glossary/Action.md`): *"If an action qualifies as more than one
/// of an investigator’s additional actions, he or she may choose which
/// additional action is used."* Pushed by the take step when the additional
/// actions the activation qualifies as carry more than one restriction; resumed
/// by a `PickSingle(OptionId)` that re-runs the activation paid for with the
/// chosen one. A [Prompt](FrameActivity::Prompt); not a phase anchor.
///
/// It holds an activation because only an activation can be asked: the one
/// restriction an additional action carries,
/// [`ActivatedAbilityOn`](card_dsl::dsl::AdditionalActionRestriction::ActivatedAbilityOn),
/// admits nothing else, and an action admitted only by unrestricted ones has
/// nothing to choose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdditionalActionChoiceFrame {
    /// The investigator taking the action.
    pub investigator: InvestigatorId,
    /// The source of the ability being activated.
    pub source: AbilitySource,
    /// Which of the source's abilities.
    pub address: AbilityAddress,
    /// The additional actions offered, in offered order, each as the card in
    /// play granting it, or `None` for one an effect granted this turn: option
    /// `i` is `offered[i]`. Stored so the prompt is a function of the frame.
    /// The resume re-quotes the activation, which nothing can change while the
    /// prompt is open, so it indexes the same list.
    pub offered: Vec<Option<CardInstanceId>>,
}

/// A [`Cost::DiscardCardFromHand`](card_dsl::dsl::Cost::DiscardCardFromHand)
/// being paid: Wendy Adams 01005's *"choose and discard 1 card from your
/// hand"*.
///
/// Pushed **above** the ability's effect, which is parked beneath it with its
/// event bindings already in its context, so the cost is paid before the effect
/// resolves — Appendix I step 2, *"Pay the cost(s)"*, ahead of the effect at
/// step 4. A triggered ability and a zero-action activated one both park this
/// way.
///
/// The `drive` loop meets it on top and offers the investigator's hand cards
/// that are not weaknesses, or discards the lone one with no prompt
/// (`hand_discard_cost::drive`); a `PickSingle(OptionId)` naming one of the
/// offered cards resumes it. A [Prompt](FrameActivity::Prompt); not a phase
/// anchor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandDiscardCostFrame {
    /// The investigator paying the cost: the ability's controller.
    pub investigator: InvestigatorId,
    /// The card whose ability the cost is for, which the prompt names.
    pub code: CardCode,
}

/// Weaknesses that entered an investigator's hand together, still to be
/// revealed and resolved, in the order that investigator picks.
///
/// Pushed once the whole draw is in hand, or a search has taken its card. The
/// `drive` loop meets it on top after the draw completes and again after each
/// weakness has resolved in full (`cards::waiting_weaknesses::drive`): with two
/// or more to pick from it asks which resolves next, and it starts a lone one
/// unasked. Copies of one card in the discard pile are one pick.
///
/// It only names the weaknesses. The cards stay in their zones, a player's
/// cards in hand, until each starts to resolve, so the frame holds none in
/// limbo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingWeaknessesFrame {
    /// Whose weaknesses they are, and who picks their order.
    pub investigator: InvestigatorId,
    /// The codes of the weaknesses still to resolve, in the order drawn. Two
    /// copies of one card are two entries.
    pub waiting: Vec<CardCode>,
}

impl WaitingWeaknessesFrame {
    /// Whether the frame may rest as a prompt: two or more weaknesses wait. Its
    /// driver still starts one unasked if all that wait are copies of one card
    /// in the discard pile, which leave nothing to pick between.
    pub(crate) fn asks_the_order(&self) -> bool {
        self.waiting.len() > 1
    }
}

/// One effect created during a skill test that resolves later: a **delayed
/// effect** or a **waiting test** (both in `GLOSSARY.md`), the latter as the
/// [`Effect::SkillTest`] that starts it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelayedEffect {
    /// What resolves.
    pub effect: Effect,
    /// The context it was queued with: its controller, its source, what it is
    /// named after, and the test's margin where one was bound.
    pub ctx: EvalContext,
}

/// The delayed effects and waiting tests whose moment has come, still to
/// resolve, in the order the lead picks.
///
/// Pushed by a skill test's teardown in the test's place, or above the turn
/// once an action that tests waited for has resolved. No test is in flight
/// either way.
/// The `drive` loop meets it on top then, and again after each effect has
/// resolved in full with everything it caused
/// (`skill_test::delayed_effects::drive`): it drops the effects of anyone no
/// longer in the game, asks the lead which is next while two or more different
/// ones wait, and starts one unasked otherwise. It stays beneath the last one too, so it bounds
/// what that effect causes (ADR 0021).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelayedEffectsFrame {
    /// The effects that have not started, in the order they were queued.
    pub waiting: Vec<DelayedEffect>,
}

impl DelayedEffectsFrame {
    /// The effects the lead picks between, each by its index in
    /// [`waiting`](Self::waiting). Identical ones are offered once: their order
    /// decides nothing, and a stored game finds the option picked by its label
    /// and anchor, which they share (ADR 0022). Entering Arkham Woods 01150
    /// twice during one action leaves two.
    pub(crate) fn offers(&self) -> Vec<usize> {
        (0..self.waiting.len())
            .filter(|&i| !self.waiting[..i].contains(&self.waiting[i]))
            .collect()
    }

    /// Whether the frame may rest as a prompt: two or more different effects
    /// wait.
    pub(crate) fn asks_the_order(&self) -> bool {
        self.offers().len() > 1
    }
}

/// An act's clues being paid as a group: who contributes how many.
///
/// `glossary/Act_Deck_and_Agenda_Deck.md`: *"Any or all investigators may
/// contribute any number of clues towards the total number of clues required
/// to advance the act."* Pushed by the `AdvanceAct` action and by the
/// round-end group spend once the contributors can afford the act's
/// threshold. Each contributor in turn settles a share
/// (`clue_allocation::drive`): one with a single amount that keeps the advance
/// affordable for those after them gets it unasked, and one with a choice is
/// asked. Once every share is settled, the clues come off together
/// (`glossary/Costs.md`: *"If multiple costs for a single card or ability
/// require payment, those costs must be paid simultaneously."*) and the act
/// advances. A [Prompt](FrameActivity::Prompt); not a phase anchor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ClueAllocationFrame {
    /// The contributors in asking order: player order with the investigator
    /// who started the advance moved last, so that investigator covers what
    /// the others leave.
    pub contributors: Vec<InvestigatorId>,
    /// The shares settled so far, one per contributor from the front of
    /// [`contributors`](Self::contributors).
    pub shares: Vec<u8>,
    /// The clues the act needs.
    pub threshold: u8,
}

impl ClueAllocationFrame {
    /// The allocation of `threshold` clues among `contributors`, in asking
    /// order, with nothing settled yet.
    #[must_use]
    pub fn new(contributors: Vec<InvestigatorId>, threshold: u8) -> Self {
        Self {
            contributors,
            shares: Vec::new(),
            threshold,
        }
    }
}

#[cfg(test)]
mod tests;
