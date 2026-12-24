//! Top-level game state.

use std::collections::{BTreeMap, VecDeque};

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, ClueValue, SkillKind};
use card_dsl::dsl::{CardFilter, Determination, IntExpr, Stat};
use serde::{Deserialize, Serialize};

use crate::rng::RngState;
use crate::scenario::{ScenarioEnding, ScenarioId};
use crate::state::continuation::{
    AdvanceDeck, AdvanceReverseFrame, AdvanceStep, Assignment, Continuation, ContinuationStack,
    DealDamageFrame, EncounterCardFrame, EncounterDrawFrame, Frame as _, HandSizeDiscard,
    InFlightSkillTest, MulliganFrame, ScenarioSetupFrame, ScenarioSetupStep,
};
use crate::state::{
    CampaignRecord, CardInstanceId, ChaosBag, ChaosToken, Counter, Enemy, EnemyId, InPlayState,
    Investigator, InvestigatorId, Location, LocationId, Phase, RoundPosition, ScenarioResult,
    TokenModifiers,
};

/// The full state of a scenario at a single point in time.
///
/// `GameState` is the world the engine mutates by applying actions.
/// In the event-sourced model, the canonical state is *derived* by
/// replaying the action log; `GameState` is the materialized cache.
///
/// It holds one scenario, and the [campaign record](Self::campaign_record)
/// that outlasts it.
///
/// Investigators and locations are stored in [`BTreeMap`]s keyed by ID
/// rather than [`Vec`]s. This makes iteration order deterministic
/// (sorted by ID) regardless of insertion order — important for replay
/// equality — and gives O(log n) lookup. The seating is tracked
/// separately in [`seating`](Self::seating); the storage map's
/// iteration order is *not* the seating, nor player order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct GameState {
    /// All investigators currently in the scenario, keyed by ID.
    pub investigators: BTreeMap<InvestigatorId, Investigator>,
    /// All locations laid out (revealed and unrevealed alike), keyed by ID.
    pub locations: BTreeMap<LocationId, Location>,
    /// Cards set aside, out of play (`glossary/Set_Aside.md`),
    /// recorded by printed code only — one zone for every cardtype that
    /// can be set aside, because a card's stats are minted when it enters
    /// play, not when it is set aside. An enemy's per-investigator health depends
    /// on the live investigator count, and a location's [`LocationId`] is
    /// minted at entry, so nothing here can be pre-built.
    ///
    /// Brought into play by card effects, via
    /// [`put_set_aside_card_into_play`], which dispatches on the card's
    /// [`CardKind`], or its location-only sibling
    /// [`put_set_aside_location_into_play`], which returns the minted
    /// [`LocationId`]: The Gathering's Act-1 reverse puts the four house
    /// locations into play through the sibling (the `01108:board-build`
    /// native effect) and its Act-2 reverse spawns the Ghoul Priest (01116)
    /// in the Hallway through the generic call (the `01109:reverse` native
    /// effect).
    ///
    /// [`put_set_aside_card_into_play`]: crate::engine::NativeCx::put_set_aside_card_into_play
    /// [`put_set_aside_location_into_play`]: crate::engine::NativeCx::put_set_aside_location_into_play
    pub set_aside_cards: Vec<CardCode>,
    /// All enemies currently in play, keyed by ID. Defeated enemies are
    /// removed; the map is the source of truth for "this enemy exists."
    pub enemies: BTreeMap<EnemyId, Enemy>,
    /// The chaos bag this scenario draws from. The campaign's own is in the
    /// [campaign record](Self::campaign_record).
    pub chaos_bag: ChaosBag,
    /// What the campaign carries from one scenario to the next, with an entry
    /// for every seated investigator. Crate-private, so that only the engine's
    /// exits write it; read it through
    /// [`campaign_record`](Self::campaign_record). Required on the wire.
    pub(crate) campaign_record: CampaignRecord,
    /// What this scenario leaves beside the campaign record, empty until
    /// something is written to it. Crate-private, so that only the engine
    /// writes it; read it through [`scenario_result`](Self::scenario_result).
    /// Required on the wire.
    pub(crate) scenario_result: ScenarioResult,
    /// Per-scenario numeric values for the four symbol tokens
    /// (Skull/Cultist/Tablet/ElderThing). Set at scenario setup,
    /// immutable for the scenario.
    pub token_modifiers: TokenModifiers,
    /// Current round phase.
    pub phase: Phase,
    /// 1-based round counter, incremented on each Mythos phase entry.
    pub round: u32,
    /// Where the round stands: the Appendix II step or player window the game
    /// is in. `None` until the scenario's setup, and everything it raised, has
    /// resolved and round 1 begins, and never again after: what
    /// [`setup_has_finished`](Self::setup_has_finished) reads. See
    /// [`RoundPosition`].
    pub round_position: Option<RoundPosition>,
    /// Whose turn it is during the [`Investigation`] phase, if any.
    /// `None` outside of Investigation.
    ///
    /// [`Investigation`]: Phase::Investigation
    pub active_investigator: Option<InvestigatorId>,
    /// The seating: every investigator, eliminated ones included, in the
    /// clockwise order they sat down. Player order is this rotated to start at
    /// the [`lead`](Self::lead); walk it through `engine::player_order`, not
    /// directly.
    ///
    /// It is not the order the Investigation phase's turns are taken in: *"The
    /// investigators may take their turns in any order"* (Appendix II, step
    /// 2.2), and the lead chooses who takes each.
    pub seating: Vec<InvestigatorId>,
    /// The lead investigator chosen at game creation, Appendix III step 3:
    /// *"Choose one of those investigators to be the lead investigator for
    /// this game."* Player order is [`seating`](Self::seating) rotated to
    /// start here.
    ///
    /// Never rewritten after creation, elimination included: who leads *now*
    /// is derived, as the first Active investigator in player order (ADR 0019),
    /// so a player-order walk in flight keeps its rotation when the lead is
    /// eliminated. `None` only before seating, and in a hand-built state with
    /// no seats.
    ///
    /// Required on the wire, `null` for `None`: a payload without it is
    /// refused rather than loaded with player order unrotated.
    #[serde(deserialize_with = "crate::wire::required_option")]
    pub lead: Option<InvestigatorId>,
    /// Who led when the engine last noted it, which is who led last once nobody
    /// is left (ADR 0019). While anyone is still playing it can be out of date,
    /// so it is crate-private: read it through
    /// [`the_lead_or_last`](crate::engine::the_lead_or_last). Only
    /// `elimination::note_lead` writes it.
    ///
    /// Required on the wire, `null` for `None`.
    #[serde(deserialize_with = "crate::wire::required_option")]
    pub(crate) led_last: Option<InvestigatorId>,
    /// Deterministic RNG state. Carries `(seed, draws)` only; the
    /// underlying [`rand_chacha::ChaCha8Rng`] is reconstructed on
    /// demand by [`RngState`] methods.
    pub rng: RngState,
    /// Allocator for [`CardInstanceId`]s, minted when cards enter play.
    /// Deterministic across replays; serializes as a bare `u32`.
    pub card_instance_ids: Counter<CardInstanceId>,
    /// Allocator for [`EnemyId`]s, minted when enemies enter play via the
    /// encounter deck (see `crate::engine::dispatch::spawn_enemy`).
    /// Independent of [`card_instance_ids`](Self::card_instance_ids) — the
    /// phantom-typed [`Counter`] mints only `EnemyId`s.
    pub enemy_ids: Counter<EnemyId>,
    /// Allocator for [`LocationId`]s, minted as scenarios build their board.
    pub location_ids: Counter<LocationId>,
    /// Allocator for [`SkillTestId`]s, minted at
    /// `engine::dispatch::start_skill_test`. Monotonic and never reused, so
    /// a [`RecordedModifier`] stamped with a test's id is inert once that
    /// test ends even if a later test occupies the same frame slot.
    pub skill_test_ids: Counter<SkillTestId>,
    /// The **recorded** half of the modifier population: rows whose
    /// lifetime is decoupled from any card's zone, and which therefore
    /// cannot be found by the modified-value sweep over the board.
    ///
    /// Written by the evaluator's `Modify` arm, for as long as its
    /// [`ModifierScope`] says, and by skill-test initiation for
    /// the one-shot modifier an initiating effect grants the test it
    /// starts (a weapon's *"+N \[combat\] for this attack"*, Flashlight
    /// 01087's *"-2 shroud for this investigation"*). Read by
    /// [`modified_value`](crate::engine::modified_value::modified_value)
    /// alongside the swept population, and expired by whichever boundary
    /// its [`Lifetime`] names — for
    /// [`Lifetime::SkillTest`], the teardown of the test whose id it
    /// carries.
    ///
    /// A row stores its delta as an **expression**, evaluated at read
    /// time like every swept modifier (ADR 0005): Esoteric Formula 02254's
    /// *"You get +2 \[willpower\] for this attack for each clue on the
    /// attacked enemy"* is why a resolved integer is not enough.
    ///
    /// [`ModifierScope`]: card_dsl::dsl::ModifierScope
    pub recorded_modifiers: Vec<RecordedModifier>,
    /// The single suspend/resume stack: the top frame is resumed by
    /// `resolve_input`. The in-flight skill test, the setup mulligan and every
    /// other pending prompt live here as frames, and so do open reaction and
    /// fast windows, as `TimingPointWindow` / `FastWindow` frames. Window
    /// nesting is therefore structural: one effect that queues two windows in
    /// the same apply pushes twice, and drive resumes them in reverse open
    /// order. Required on the wire. Inspect windows via
    /// [`Self::open_windows`] / [`Self::top_window`]. The stack checks its own
    /// invariants; see [`ContinuationStack`].
    pub continuations: ContinuationStack,
    /// Identifier of the scenario this state belongs to, if any.
    ///
    /// `None` for tests and fixtures that don't care about scenario
    /// resolution; in that case none runs. `Some(id)` is the normal case: when
    /// the scenario ends, the engine runs the resolution of the module the
    /// apply's scenario registry gives for this id.
    ///
    /// Serializable so action-log replay reproduces the lookup
    /// deterministically across host restarts.
    pub scenario_id: Option<ScenarioId>,
    /// Active lasting effects that are not modifiers: each one a
    /// [`LastingEffectKind`] and the [`Lifetime`] that ends it.
    ///
    /// `glossary/Lasting_Effects.md`: *"A lasting effect persists beyond the
    /// resolution of the ability that created it, for the duration specified
    /// by the effect."* Modifiers with a lasting duration live in
    /// [`recorded_modifiers`](Self::recorded_modifiers) instead, because the
    /// modified-value fold reads them; everything else a lasting effect does
    /// (Mind over Matter 01036's skill substitution, On the Lam 01010's
    /// protection from attacks) lives here. Dropped by
    /// [`expire_lasting_effects`](Self::expire_lasting_effects) when the
    /// boundary its lifetime names is reached. Required on the wire.
    pub lasting_effects: Vec<LastingEffect>,
    /// Shared encounter deck (top = front). Built at scenario setup
    /// from encounter-set codes; drawn from during Mythos. When the
    /// deck runs out, `draw_encounter_top` (in `engine::dispatch`)
    /// transparently reshuffles [`encounter_discard`](Self::encounter_discard)
    /// back in via the deterministic RNG path.
    ///
    /// Empty at the start of every scenario; populated by scenario
    /// setup.
    pub encounter_deck: VecDeque<CardCode>,
    /// Encounter discard pile. Treacheries land here after Revelation
    /// resolves; defeated enemies (and other "discarded from play"
    /// encounter content) land here in later issues.
    ///
    /// Drained back into [`encounter_deck`](Self::encounter_deck) by
    /// `reshuffle_encounter_discard` (in `engine::dispatch`) when
    /// the deck runs empty.
    pub encounter_discard: Vec<CardCode>,
    /// The agenda deck (the doom-fueled lose track). `agenda_deck[agenda_index]`
    /// is the current agenda. Empty for tests/fixtures that don't model
    /// agendas — every agenda helper short-circuits on an empty deck.
    pub agenda_deck: Vec<Agenda>,
    /// Cursor into [`agenda_deck`](Self::agenda_deck): the current agenda.
    pub agenda_index: usize,
    /// The act deck (the investigator-driven win track). `act_deck[act_index]`
    /// is the current act. Empty for tests/fixtures that don't model acts.
    pub act_deck: Vec<Act>,
    /// Cursor into [`act_deck`](Self::act_deck): the current act.
    pub act_index: usize,
    /// Fire-once scenario-ending latch: **did the scenario end, and how?**
    /// `None` until the scenario ends; set by `end_scenario` at the
    /// act/agenda resolution point or the no-remaining-players elimination
    /// step, which pushes a [`ScenarioEnd`](Continuation::ScenarioEnd) frame
    /// with it.
    ///
    /// The two `None`s in play here are different questions, which is why this
    /// is not an `Option<ResolutionId>`: *this* `None` means the scenario has
    /// not ended, while [`ScenarioEnding::NoResolution`] means it ended without
    /// reaching a resolution point. Nothing here says whether the players
    /// *won* — that is a standalone-mode projection computed where the ending
    /// is displayed.
    ///
    /// [`ScenarioEnding::NoResolution`]: crate::scenario::ScenarioEnding::NoResolution
    ///
    /// While `Some`, the `drive` loop cancels every frame that is only an
    /// opportunity or a framework step
    /// ([`cancelled_by_scenario_end`](Continuation::cancelled_by_scenario_end))
    /// and lets mandatory resolution finish. *Has the ending finished?* is the
    /// `ScenarioEnd` frame's question, not this field's: that frame leaves the
    /// stack once the scenario's resolution, and everything it raised, has
    /// resolved and experience is counted. See
    /// `docs/adr/0004-a-latched-resolution-cancels-opportunities-not-resolutions.md`.
    pub ending: Option<ScenarioEnding>,
    /// The victory display (`glossary/Victory_Display_Victory_Points.md`): an
    /// out-of-play zone of cards worth experience. Victory-point locations are placed here when
    /// the scenario resolves (in play + revealed + no clues); victory-point
    /// enemies enter as they are defeated. The scenario's last step counts them
    /// as experience, into the [scenario result](Self::scenario_result).
    pub victory_display: Vec<CardCode>,
    /// Cards removed from the game that no investigator owns —
    /// scenario-owned and encounter cards — sitting beside
    /// [`victory_display`](Self::victory_display) because removal is a property
    /// of the *card* rather than of any player's area. The leave-play exits in
    /// [`board`](crate::engine::board) file them here.
    ///
    /// `glossary/Removed_from_Game.md`: *"A card that has been removed from the
    /// game is placed away from the game area and has no further interaction
    /// with the game in any manner for the duration of its removal."*
    ///
    /// **Not** [`Investigator::removed_from_game`](crate::state::Investigator::removed_from_game),
    /// which is a different thing wearing the same words: the pile elimination
    /// step 1 sweeps an *eliminated investigator's own deck's* cards into. A
    /// card a player controls but does not own has no business in it — which is
    /// exactly Lita Chantler 01117 after a Parley, whose ruling puts her here
    /// instead of in anyone's discard (<https://arkhamdb.com/card/01117>).
    pub removed_from_game: Vec<CardCode>,
    /// When set, the engine suspends with an `AwaitingInput { InputKind::Confirm }`
    /// at skill-test resolution (after the result events are emitted, before the
    /// ST.7 consequence resolves) so an interactive host can show the player the
    /// result and wait for an acknowledgment. A *cosmetic* pause — it
    /// makes no game decision — so it is gated: the server sets it for human play,
    /// while tests and non-interactive/headless consumers leave it `false` and
    /// resolve straight through.
    ///
    /// It also gates the one-option "Resolve" pauses: a lone forced ability's
    /// ([`AcknowledgeForcedFrame`](crate::state::AcknowledgeForcedFrame)) and a
    /// drawn encounter card's
    /// ([`AcknowledgeDrawFrame`](crate::state::AcknowledgeDrawFrame)). And it
    /// gates the `Confirm` with which the lead starts the scenario's setup once
    /// the mulligans are done
    /// ([`ScenarioSetupFrame`]).
    pub interactive_acknowledge: bool,
}

/// One agenda card's mechanically-relevant state: the doom needed to advance
/// it.
///
/// Card *effect* text is out of scope (per-scenario content), and so is the
/// printed `(→R#)` resolution point on its reverse — a terminal agenda reaches
/// its ending by *running*
/// [`Effect::ReachResolution`](card_dsl::dsl::Effect::ReachResolution) from
/// that reverse, and it is terminal because it is the last card in
/// [`GameState::agenda_deck`], not because it carries a flag. See
/// `docs/adr/0013-a-resolution-point-is-a-printed-effect.md`.
///
/// Deliberately NOT `#[non_exhaustive]`: scenario setup in the
/// `scenarios` crate constructs these with struct literals, which a
/// `#[non_exhaustive]` struct forbids cross-crate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agenda {
    /// The encounter-card code this agenda is printed on (e.g.
    /// `01105`). Lets the trigger dispatcher resolve the agenda's
    /// `Trigger::OnEvent` abilities through the card registry — the
    /// agenda owns its Forced effects like any other card.
    pub code: CardCode,
    /// Total doom in play required to advance
    /// (`Appendix_II_Timing_and_Gameplay.md` step 1.3). Flat value only for
    /// now; per-investigator scaling and `Objective –` overrides are deferred
    /// until a real scenario needs them.
    pub doom_threshold: u8,
    /// What the agenda has only while it is in play: its used limits and its
    /// doom. Required on the wire.
    pub in_play: InPlayState,
}

/// One act card's mechanically-relevant state: the clues the group must spend
/// to advance it, read through [`Act::clues_to_advance`].
///
/// Its `(→R#)` resolution point is printed on its reverse and reached by
/// effect, exactly as [`Agenda`]'s is. Not `#[non_exhaustive]` for the same
/// cross-crate-construction reason as [`Agenda`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Act {
    /// The encounter-card code this act is printed on (e.g. `01108`).
    /// Lets the trigger dispatcher resolve the act's `Trigger::OnEvent`
    /// abilities through the card registry.
    pub code: CardCode,
    /// The clue value the act prints, unscaled: per investigator, fixed, or
    /// `None` for an act that advances on a non-clue objective. Stored as
    /// printed; [`Act::clues_to_advance`] scales it on read.
    pub printed_clues: Option<ClueValue>,
    /// What the act has only while it is in play: its used limits and its
    /// doom. Required on the wire.
    pub in_play: InPlayState,
}

impl Agenda {
    /// The agenda `metadata` prints, with its printed doom threshold. `None`
    /// when `metadata` is not an agenda card.
    ///
    /// The one place an agenda's threshold is read from its card: a
    /// scenario's setup builds its agenda deck with it, through
    /// [`SetupCx::set_agenda_deck`](crate::engine::SetupCx::set_agenda_deck),
    /// and so does the test-only `with_agenda_deck`.
    #[must_use]
    pub fn from_metadata(metadata: &CardMetadata) -> Option<Self> {
        let CardKind::Agenda { doom_threshold } = metadata.kind else {
            return None;
        };
        Some(Self {
            code: metadata.code.clone(),
            doom_threshold,
            in_play: InPlayState::default(),
        })
    }
}

impl Act {
    /// The act `metadata` prints, with its printed clue value. An act that
    /// advances on an objective rather than a clue spend prints none. `None`
    /// when `metadata` is not an act card.
    ///
    /// The one place an act's threshold is read from its card: a scenario's
    /// setup builds its act deck with it, through
    /// [`SetupCx::set_act_deck`](crate::engine::SetupCx::set_act_deck), and so
    /// does the test-only `with_act_deck`.
    #[must_use]
    pub fn from_metadata(metadata: &CardMetadata) -> Option<Self> {
        let CardKind::Act { printed_clues, .. } = metadata.kind else {
            return None;
        };
        Some(Self {
            code: metadata.code.clone(),
            printed_clues,
            in_play: InPlayState::default(),
        })
    }

    /// The clues the investigators must spend to advance this act in
    /// `state`, or `None` when it advances on a non-clue objective.
    ///
    /// A per-investigator value is multiplied by the number of investigators
    /// who started the scenario, eliminated ones included (`Per_Investigator`:
    /// *"that value is multiplied by the number of investigators who started
    /// the scenario"*; *"If investigators have been eliminated from the
    /// scenario, they still count toward \"per investigator\" values."*).
    /// The one reading of an act's requirement, for the engine and the web
    /// client alike.
    #[must_use]
    pub fn clues_to_advance(&self, state: &GameState) -> Option<u8> {
        self.printed_clues.map(|printed| match printed {
            ClueValue::PerInvestigator(n) => crate::engine::per_investigator(state, n),
            ClueValue::Fixed(n) => n,
        })
    }
}

/// One active lasting effect that is not a modifier: what it does, and when
/// it stops. Held in [`GameState::lasting_effects`].
///
/// Built only by the engine, at the exit that registers the effect, which is
/// also where its lifetime is stamped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LastingEffect {
    /// When the effect stops applying.
    pub lifetime: Lifetime,
    /// What the effect does while it lasts.
    pub kind: LastingEffectKind,
}

/// What a [`LastingEffect`] does while it lasts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LastingEffectKind {
    /// "Use X in place of Y" (Mind over Matter 01036), read at skill-test
    /// initiation.
    SkillSubstitution(SkillSubstitution),
    /// Enemies cannot attack `investigator`, unless their printed card passes
    /// `exempt` (On the Lam 01010: *"Until the end of the round, non-\[\[Elite\]\]
    /// enemies cannot attack you."*). Read where enemies are chosen to attack:
    /// an attack of opportunity, the Enemy phase's step 3.3 and a Retaliate
    /// each leave a covered enemy out, so it neither attacks nor exhausts.
    CannotBeAttacked {
        /// Whom the effect protects.
        investigator: InvestigatorId,
        /// Enemies whose printed card passes this filter may still attack.
        /// `None` stops every enemy. The filter is the declaring card's own:
        /// On the Lam supplies "has the Elite trait".
        exempt: Option<CardFilter>,
    },
}

/// A "use X in place of Y" skill substitution (Mind over Matter 01036).
///
/// While it lasts, the owning `investigator` may make a `for_skills` test as
/// a `use_skill` test instead — the choice is offered at test initiation. It
/// lasts as a [`LastingEffect`] with [`Lifetime::Round`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillSubstitution {
    /// Whose tests this substitution applies to.
    pub investigator: InvestigatorId,
    /// The skill used in place of `for_skills` (Mind over Matter: Intellect).
    pub use_skill: SkillKind,
    /// The skills that may be replaced (Mind over Matter: Combat, Agility).
    pub for_skills: Vec<SkillKind>,
}

crate::state::define_id! {
    /// Identity of one skill test, minted at
    /// `engine::dispatch::start_skill_test` and stamped onto the
    /// [`InFlightSkillTest`] frame.
    ///
    /// A test-scoped modifier is bought "for **this** skill test", so it has
    /// to be able to say which one: a [`RecordedModifier`] carries
    /// [`Lifetime::SkillTest`] with this id, and contributes only while the
    /// test in flight is the one it names. Hyperawareness 01034 (*"\[fast\]
    /// Spend 1 resource: You get +1 \[intellect\] for this skill test."*) is
    /// activatable at any player window and has no per-round limit
    /// (<https://arkhamdb.com/card/01034>: *"You can use \[fast\] fast
    /// actions as many times as you want, as long as you can pay the cost;
    /// there is no limit."*), so nothing else bounds the leak. (ADR 0005.)
    pub struct SkillTestId;
}

/// Which entity's quantity a modifier reaches, or a modified-value query
/// asks about.
///
/// Lives here rather than in the query module because a
/// [`RecordedModifier`] stores one: a row has to say *what* it modifies,
/// and a row is state (and therefore on the wire). The query module
/// re-exports it as
/// [`modified_value::ModifierTarget`](crate::engine::modified_value::ModifierTarget).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModifierTarget {
    /// An investigator's skills and capacities.
    Investigator(InvestigatorId),
    /// A location's shroud.
    Location(LocationId),
    /// An enemy's fight, evade or health.
    Enemy(EnemyId),
    /// The in-flight skill test itself. Its **difficulty** is not a
    /// quantity of its own: reading it resolves the test's
    /// [`DifficultyBasis`] and asks that target instead, so a card that
    /// wants a test to be harder or easier modifies the location or enemy
    /// the test is against rather than naming the test.
    ///
    /// What *does* target the test is a
    /// [`Determination`] row. An
    /// automatic success substitutes the test's total difficulty, and an
    /// automatic failure the tester's total skill value; neither belongs
    /// to the location or the enemy, and the precedence between them is a
    /// property of the test. So a determination row carries this target
    /// whichever of the two it is.
    Test,
}

/// What a skill test's difficulty **is**, rather than what it was when the
/// test started.
///
/// ADR 0005: *"An enemy's modified fight value **is** the difficulty of a
/// Fight action and its modified evade value **is** the difficulty of an
/// Evade action"*, and a location's modified shroud is the difficulty of an
/// investigation. `glossary/Skill_Tests.md`, "Variable Difficulty Skill
/// Tests" — the canonical statement of the rule, quoted here and linked
/// from everywhere else that depends on it:
///
/// > While performing a skill test whose difficulty is modified based on
/// > another aspect of the game, that difficulty changes whenever the
/// > corresponding aspect's status does.
/// >
/// > If an ability or game effect checks a variable difficulty, most
/// > commonly during a skill test's ST.6 to determine whether that test
/// > succeeded or failed, the value of that difficulty is set for the
/// > effect in question and is not re-evaluated if the variable difficulty
/// > continues to change.
///
/// So the in-flight test stores the *basis* — which quantity of which
/// entity its difficulty is read from — and never a number computed at
/// initiation. [`Fixed`](Self::Fixed) is the exception that proves it: a
/// treachery's printed difficulty is a base value on the card, not a
/// snapshot of anything on the board.
///
/// The second paragraph is what bounds the re-reading: the difficulty is
/// live *until* something checks it, and the ST.6 check is where it is set.
/// The engine matches that shape without a pinning step of its own — the
/// ST.6 read stores its verdict on
/// [`InFlightSkillTest::verdict`](InFlightSkillTest::verdict), and every
/// later step reads the verdict rather than re-comparing.
///
/// # When the basis names an entity that has left play
///
/// **A test whose difficulty target leaves play before ST.6 is abandoned**:
/// its frame is torn down, its committed cards are discarded, its test-scoped
/// modifier rows expire, [`SkillTestEnded`](crate::event::Event::SkillTestEnded)
/// fires, and no success or failure is ever declared. The gate is in
/// `skill_test::advance`'s loop preamble, beside the eliminated-tester one it
/// mirrors. Reachable solo: Beat Cop 01018's *"\[fast\] Discard Beat
/// Cop: Deal 1 damage to an enemy at your location"* can defeat a 1-health
/// enemy at the ST.2 player window while the attack against it is in flight.
///
/// **This is an engine decision, not a citation.** The vendored sources do not
/// settle what becomes of a skill test whose target leaves play:
/// `glossary/Fight_Action.md` and `glossary/Evade_Action.md` describe the
/// attack against a present enemy, `glossary/Leaves_Play.md` says what leaving
/// play means but not what happens to a test already resolving against the
/// departed card, and the Official FAQ's nearest question is about the
/// *investigator* moving rather than the target vanishing
/// (`data/official-faq/Frequently_Asked_Questions.md`):
///
/// > Q: If I initiate a skill test at a given location, then trigger an effect
/// > that causes me to move before that test finishes resolving, what happens
/// > to that skill test?
/// >
/// > A: Once you initiate a skill test or ability, you’ll resolve that test
/// > or ability as completely as possible, regardless of your location (unless
/// > another effect cancels or interrupts it). For example, if you attacked an
/// > elusive enemy with One-Two Punch (\[nat\] 17, 32), you could attack that
/// > same enemy with the card’s second fight, even though it has moved to a
/// > connecting location.
///
/// The example is quoted because it is the closest the FAQ comes to this case
/// and it cuts the *other* way — an attack continuing against an enemy that
/// moved. It does not decide the question: One-Two Punch’s elusive enemy is
/// still **in play**, and a target that is in play is exactly the case the
/// engine already handles. The word that decided it is *possible*: resolving
/// a Fight or an Evade against an enemy that is not in play at all is not.
///
/// The rejected alternative was to pin the difficulty at its last read —
/// closer to what a table would improvise, but it keeps a *result*, and
/// therefore every `"If you succeed"` rider on every committed card, attached
/// to a test whose whole subject is gone. Doing nothing is not among the
/// options: with no presence check the modified-value query finds no entity,
/// answers a base of 0, and the attack automatically succeeds against a
/// difficulty of 0.
///
/// The gate covers all three board-reading bases, not only the two the defect
/// was reported against: an investigation whose location has been removed
/// ([`Shroud`](Self::Shroud)) reads a difficulty of 0 for the same reason and
/// wants the same answer. No corpus card removes a location from inside a
/// skill test today — 01108’s removal of the Study 01111 happens at act
/// advancement — so that arm ships on the argument rather than on a test.
///
/// The gate is bounded to tests that have not yet been compared
/// (`resolved.is_none()`). Past ST.6 the verdict is set and the target leaving
/// play is *ordinary* — a successful Fight's own follow-up damage is what
/// defeats the enemy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DifficultyBasis {
    /// A number printed on the initiating card — a Revelation test's
    /// difficulty ([`Effect::SkillTest`](card_dsl::dsl::Effect::SkillTest)).
    Fixed(i8),
    /// A location's modified shroud (an investigation).
    Shroud(LocationId),
    /// An enemy's modified fight value (a Fight action).
    Fight(EnemyId),
    /// An enemy's modified evade value (an Evade action).
    Evade(EnemyId),
}

/// When a lasting effect — a [`RecordedModifier`] or a [`LastingEffect`] —
/// stops applying, with the boundary already resolved to a concrete identity.
///
/// The card author's vocabulary is [`ModifierScope`] over in `card-dsl` —
/// "this skill test", "this turn". `Lifetime` is the engine's counterpart,
/// and the two are separate types because a scope becomes a lifetime only
/// by being *stamped*: `ThisSkillTest` has no meaning until it names the
/// test in flight. The evaluator's `Modify` arm performs the translation,
/// and it is the point where a scope with nothing to stamp is refused.
///
/// [`ModifierScope`]: card_dsl::dsl::ModifierScope
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Lifetime {
    /// Until the skill test with this id finishes tearing down. Inert
    /// while any other test is in flight, and outside a test entirely.
    SkillTest(SkillTestId),
    /// "Until the end of the round": expires at Upkeep step 4.6, before
    /// `RoundEnded` is emitted, so no "at the end of the round" ability sees
    /// it (`glossary/Lasting_Effects.md`: *"A lasting effect expires as soon
    /// as the timing point specified by its duration is reached."*). There is
    /// one round boundary, so the lifetime needs no identity.
    ///
    /// Stamped today only by the engine exits that register a
    /// [`LastingEffect`]. The evaluator's `Modify` arm still refuses every
    /// scope but `ThisSkillTest`, so no [`RecordedModifier`] carries it yet;
    /// the remaining lifetimes ADR 0005 names — until end of turn, until end
    /// of phase (Encyclopedia 01042) — arrive with the effects that record
    /// them. TODO(#572): the turn-scoped one.
    Round,
}

impl Lifetime {
    /// Whether a row with this lifetime is active while the test identified
    /// by `in_flight` is running. A [`Round`](Self::Round) row is active in
    /// every test until the round ends.
    #[must_use]
    pub fn applies_during_test(self, in_flight: SkillTestId) -> bool {
        match self {
            Self::SkillTest(id) => id == in_flight,
            Self::Round => true,
        }
    }

    /// Whether this lifetime ends with the teardown of the test identified
    /// by `ending`. Drives the expiry sweep at ST.8 and at the abandonment
    /// of a test whose tester was eliminated. A [`Round`](Self::Round) row
    /// outlives every test; the round end sweeps it
    /// ([`GameState::expire_lasting_effects`]).
    #[must_use]
    pub fn ends_with_test(self, ending: SkillTestId) -> bool {
        match self {
            Self::SkillTest(id) => id == ending,
            Self::Round => false,
        }
    }
}

/// What a recorded row does to the quantity it names: add to it, or
/// replace it wholesale.
///
/// The two are different stages of ADR 0005's fold — the additive pass and
/// the stage-5 substitution — and they carry different payloads, so a row
/// is one or the other rather than a struct with fields that go unread.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RecordedModifierKind {
    /// A signed magnitude on one stat, folded into the additive pass.
    Delta {
        /// Which stat the modifier targets (the modified-value query maps
        /// `SkillKind` → `Stat` for matching).
        stat: Stat,
        /// The signed magnitude, as an **expression evaluated at read
        /// time** rather than a resolved integer — the same rule ADR 0005
        /// applies to the swept population. Esoteric Formula 02254 (*"You
        /// get +2 \[willpower\] for this attack for each clue on the
        /// attacked enemy"*) is the corpus consumer: freezing that to a
        /// number when the row is pushed reintroduces the stale-quantity
        /// bug one level down. Every row a `Modify` writes today carries a
        /// literal, since that is all the DSL's `Modify` can carry; the
        /// elder sign's row carries the investigator card's own expression.
        delta: IntExpr,
    },
    /// The test resolves a particular way whatever the numbers say — the
    /// fold's stage-5 whole-quantity substitution.
    ///
    /// Named against [`ModifierTarget::Test`], because the determination
    /// belongs to the test rather than to either quantity it substitutes,
    /// and read through the test-level query that resolves the precedence
    /// between the two (ADR 0007). Carries no stat: which quantity gets
    /// substituted follows from *which* determination it is, not from
    /// anything the row says.
    Determination(Determination),
}

/// What an effect is named after when a player is told where something came
/// from: a card or a chaos token (**Origin** in `GLOSSARY.md`).
///
/// A [`RecordedModifier`] and a deal of damage or horror
/// ([`DamageSource::Effect`](crate::state::DamageSource::Effect)) store it when
/// they are written rather than looking it up at the read, because either can
/// outlive the card. Knife 01086's *"Discard Knife: **Fight.** You get +2
/// \[combat\] for this attack."* pays its discard as a cost, so the card has
/// left play before the test its row belongs to has even started.
///
/// It answers a client's question, never the engine's: nothing is computed
/// from it. The card a row's expression is evaluated from is
/// [`RecordedModifier::source`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EffectOrigin {
    /// A card: the one an ability was used from, or the one played from hand.
    Card {
        /// The card's printed code.
        code: CardCode,
        /// The in-play instance, where the card had one. It need not still be
        /// in play.
        instance: Option<CardInstanceId>,
    },
    /// A chaos token: the one **drawn**, whatever it counts as (The
    /// Necronomicon 01009: *"Treat each \[elder_sign\] you reveal on a chaos
    /// token as a \[auto_fail\]."*).
    ChaosToken(ChaosToken),
}

/// One **recorded** modifier: a contribution whose lifetime is decoupled
/// from any card's zone, so the modified-value sweep over the board cannot
/// find it.
///
/// The decoupling is the printed rule, not an engine design choice.
/// `glossary/Lasting_Effects.md`: *"A lasting effect persists beyond the
/// resolution of the ability that created it, for the duration specified by
/// the effect. The effect continues to affect the game state for the
/// specified duration **regardless of whether the card that created the
/// lasting effect is or remains in play**."* The official FAQ says the same
/// on a worked case — Daring committed and then returned to hand mid-test:
/// *"The lasting effect … would continue for the duration of the skill
/// test, since it is a lasting effect, and lasting effects persist for the
/// specified duration regardless of whether the card that created the
/// lasting effect is or remains in play."*
/// (`data/official-faq/Frequently_Asked_Questions.md`.) A row that a
/// board sweep could find would be wrong for exactly that case, which is
/// why the two populations exist.
///
/// Pushed by the evaluator's `Modify` arm when an activated or triggered
/// ability resolves a `Modify`, whose [`ModifierScope`] today is only
/// [`ThisSkillTest`](card_dsl::dsl::ModifierScope::ThisSkillTest), which
/// stamps [`Lifetime::SkillTest`] with the id of the test in flight (and is
/// refused outright when there is none); by the evaluator's `AutoResolve`
/// arm, under the same "there must be a test to stamp" gate; and by the skill-test driver,
/// for the revealed chaos token's contribution and for the determination an
/// `[auto_fail]` token latches. Read at every modified-value query
/// alongside the swept population, and dropped by the boundary its
/// [`lifetime`](Self::lifetime) names.
///
/// [`ModifierScope`]: card_dsl::dsl::ModifierScope
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RecordedModifier {
    /// What the row modifies. An
    /// [`Investigator`](ModifierTarget::Investigator), the ability's
    /// controller, for a `Modify`; a [`Location`](ModifierTarget::Location) for
    /// the shroud reduction an
    /// [`Investigate`](card_dsl::dsl::ActionDesignator::Investigate) designator
    /// grants the investigation it performs (Flashlight 01087's *"Your location
    /// gets -2 shroud for this investigation."*).
    pub target: ModifierTarget,
    /// The "you" a
    /// [`Delta`](RecordedModifierKind::Delta)'s expression is evaluated
    /// against — the controller of the ability that wrote the row, which is
    /// also the investigator taking the test the row is scoped to. Distinct
    /// from [`target`](Self::target): Flashlight's row modifies a location
    /// but counts clues for *its controller* if it ever needs to.
    pub investigator: InvestigatorId,
    /// What the row does to the quantity it names.
    pub kind: RecordedModifierKind,
    /// When the row stops applying.
    pub lifetime: Lifetime,
    /// The in-play instance that produced the modifier, if any.
    /// `None` for modifiers from non-activated paths (e.g. an
    /// `OnPlay` ability that pushes a per-test buff). Limit-once-
    /// per-test logic in later cycles (Roland Banks, Hard Knocks
    /// upgrades) will key off this, as will Fire Axe 02032's *"(Limit three
    /// times per attack.)"*.
    ///
    /// It is what a [`Delta`](RecordedModifierKind::Delta)'s expression is
    /// evaluated from, not what the row is named after: an elder sign's row is
    /// evaluated from the investigator card and named after the token
    /// ([`origin`](Self::origin)).
    pub source: Option<CardInstanceId>,
    /// What the row is named after in a breakdown. `None` when the effect that
    /// wrote it had no known origin.
    pub origin: Option<EffectOrigin>,
}

impl RecordedModifier {
    /// Construct a [`RecordedModifier`] modifying `investigator`'s own
    /// quantity — the shape every row a `Modify` writes has. Provided so
    /// callers outside the crate (integration tests, where
    /// `#[non_exhaustive]` blocks struct-literal construction) can build a
    /// row directly.
    #[must_use]
    pub fn new(
        investigator: InvestigatorId,
        stat: Stat,
        delta: IntExpr,
        lifetime: Lifetime,
        source: Option<CardInstanceId>,
    ) -> Self {
        Self::targeting(
            ModifierTarget::Investigator(investigator),
            investigator,
            stat,
            delta,
            lifetime,
            source,
        )
    }

    /// Construct the row that latches a test's
    /// [`Determination`].
    ///
    /// Targets [`ModifierTarget::Test`] — the determination is a property
    /// of the test, not of either quantity it substitutes — with
    /// `investigator` naming the tester. `lifetime` is the caller's to
    /// stamp, exactly as for a `Modify`'s row: there is no determination
    /// without a test to scope it to.
    #[must_use]
    pub fn determination(
        investigator: InvestigatorId,
        determination: Determination,
        lifetime: Lifetime,
        source: Option<CardInstanceId>,
    ) -> Self {
        Self {
            target: ModifierTarget::Test,
            investigator,
            kind: RecordedModifierKind::Determination(determination),
            lifetime,
            source,
            origin: None,
        }
    }

    /// Construct a [`RecordedModifier`] over an arbitrary
    /// [`target`](Self::target), with `investigator` as the "you" its
    /// [`Delta`](RecordedModifierKind::Delta) expression reads. The shroud
    /// reduction an
    /// [`Investigate`](card_dsl::dsl::ActionDesignator::Investigate) designator
    /// grants (Flashlight 01087) is the one row today whose target is not its
    /// controller.
    #[must_use]
    pub fn targeting(
        target: ModifierTarget,
        investigator: InvestigatorId,
        stat: Stat,
        delta: IntExpr,
        lifetime: Lifetime,
        source: Option<CardInstanceId>,
    ) -> Self {
        Self {
            target,
            investigator,
            kind: RecordedModifierKind::Delta { stat, delta },
            lifetime,
            source,
            origin: None,
        }
    }

    /// This row, named after `origin`. The constructors leave a row unnamed.
    #[must_use]
    pub fn with_origin(self, origin: Option<EffectOrigin>) -> Self {
        Self { origin, ..self }
    }
}

impl GameState {
    /// The doom on the current agenda; 0 with no agenda deck. The agenda's
    /// threshold is compared with all the doom in play,
    /// [`board::doom_in_play`](crate::engine::board::doom_in_play), not with
    /// this alone.
    #[must_use]
    pub fn agenda_doom(&self) -> u8 {
        self.agenda_deck
            .get(self.agenda_index)
            .map_or(0, |agenda| agenda.in_play.doom)
    }

    /// Whether the scenario's setup, and everything it raised, has resolved and
    /// round 1 has begun, which gives the game its first
    /// [`round_position`](Self::round_position).
    #[must_use]
    pub fn setup_has_finished(&self) -> bool {
        self.round_position.is_some()
    }

    /// Whether the game is waiting for the lead investigator to start the
    /// scenario's setup: from the last mulligan until they confirm.
    ///
    /// A client recognises that prompt by this, since the prompt itself names
    /// no anchor (ADR 0011). Only the top frame counts: the setup frame is on
    /// the stack beneath the mulligans too.
    #[must_use]
    pub fn awaits_setup(&self) -> bool {
        self.continuations
            .top_of::<ScenarioSetupFrame>()
            .is_some_and(|frame| frame.step == ScenarioSetupStep::AwaitConfirm)
    }

    /// The campaign record: what the campaign carries from one scenario to the
    /// next, with an entry for every seated investigator.
    ///
    /// A state is built with a record
    /// ([`with_campaign_record`](crate::state::GameStateBuilder::with_campaign_record)),
    /// and from then on only the engine's exits write it. Holding the state
    /// mutably isn't enough:
    ///
    /// ```compile_fail,E0616
    /// # use game_core::state::{CampaignRecord, GameState};
    /// fn replace_it(state: &mut GameState, record: CampaignRecord) {
    ///     state.campaign_record = record;
    /// }
    /// ```
    ///
    /// ```compile_fail,E0594
    /// # use card_dsl::card_data::CardCode;
    /// # use game_core::state::GameState;
    /// fn write_an_entry(state: &mut GameState, code: &CardCode) {
    ///     state.campaign_record().investigators()[code].mental_trauma = 1;
    /// }
    /// ```
    #[must_use]
    pub fn campaign_record(&self) -> &CampaignRecord {
        &self.campaign_record
    }

    /// The scenario result: what this scenario leaves beside the
    /// [campaign record](Self::campaign_record). Complete once the scenario's
    /// ending has finished resolving.
    ///
    /// Only the engine writes it. Holding the state mutably isn't enough:
    ///
    /// ```compile_fail,E0616
    /// # use game_core::state::{GameState, ScenarioResult};
    /// fn replace_it(state: &mut GameState, result: ScenarioResult) {
    ///     state.scenario_result = result;
    /// }
    /// ```
    #[must_use]
    pub fn scenario_result(&self) -> &ScenarioResult {
        &self.scenario_result
    }

    /// The skill test currently in flight, if any; `None` outside a test. Reads
    /// the topmost `Continuation::SkillTest` frame — the continuation stack is
    /// the single source of truth for "a test is mid-resolution". Topmost
    /// (not the top) because a reaction window can sit above the test mid-
    /// resolution; "topmost `SkillTest` = the in-flight test".
    #[must_use]
    pub fn current_skill_test(&self) -> Option<&InFlightSkillTest> {
        self.continuations.topmost_of()
    }

    /// The drawn encounter card now resolving, on the topmost
    /// [`EncounterCardFrame`]: the card a live
    /// [`OptionTarget::DrawnEncounterCard`](crate::engine::OptionTarget::DrawnEncounterCard)
    /// anchors. It resolves until its surge has been read, so past its discard
    /// or its spawn. `None` when no drawn encounter card is resolving.
    #[must_use]
    pub fn resolving_encounter_card(&self) -> Option<&CardCode> {
        self.continuations
            .topmost_of::<EncounterCardFrame>()
            .map(|frame| &frame.card)
    }

    /// The card whose surge drew the
    /// [resolving encounter card](Self::resolving_encounter_card). `None` when
    /// no surge drew it, or no drawn encounter card is resolving.
    #[must_use]
    pub fn surged_from(&self) -> Option<&CardCode> {
        self.continuations
            .topmost_of::<EncounterCardFrame>()?
            .surge_chain
            .surged_from
            .as_ref()
    }

    /// Whether the [resolving encounter card](Self::resolving_encounter_card)
    /// has peril. `false` when no drawn encounter card is resolving.
    #[must_use]
    pub fn resolving_card_has_peril(&self) -> bool {
        self.continuations
            .topmost_of::<EncounterCardFrame>()
            .is_some_and(|frame| frame.peril)
    }

    /// Whether `investigator` is barred from playing cards and triggering
    /// abilities, because another investigator is resolving a card with peril.
    ///
    /// `glossary/Peril.md`: *"Those players cannot play cards, trigger
    /// abilities, or commit cards to that investigator's skill test(s) while
    /// the peril encounter is resolving."* Every peril card on the stack
    /// counts, not only the topmost drawn card: a card drawn inside a peril
    /// card's resolution doesn't end it. Commits are narrower, and ask
    /// [`drew_resolving_peril_card`](Self::drew_resolving_peril_card) of the performer.
    #[must_use]
    pub fn is_barred_by_peril(&self, investigator: InvestigatorId) -> bool {
        self.peril_drawers().any(|drawer| drawer != investigator)
    }

    /// Whether `investigator` drew a card with peril that is still resolving,
    /// so nobody else may commit to a skill test they perform.
    #[must_use]
    pub fn drew_resolving_peril_card(&self, investigator: InvestigatorId) -> bool {
        self.peril_drawers().any(|drawer| drawer == investigator)
    }

    /// The drawer of each card with peril now resolving.
    fn peril_drawers(&self) -> impl Iterator<Item = InvestigatorId> + '_ {
        self.continuations.iter().filter_map(|frame| {
            EncounterCardFrame::downcast_ref(frame)
                .filter(|card| card.peril)
                .map(|card| card.investigator)
        })
    }

    /// Mutable counterpart to [`Self::current_skill_test`]. Crate-private:
    /// the stack is mutated only by the engine.
    pub(crate) fn current_skill_test_mut(&mut self) -> Option<&mut InFlightSkillTest> {
        self.continuations.topmost_of_mut()
    }

    /// Remove and return the in-flight skill test (popping its frame off the
    /// continuation stack). Called at test teardown.
    pub(crate) fn take_skill_test(&mut self) -> Option<InFlightSkillTest> {
        self.continuations.remove_topmost()
    }

    /// Drop every [`RecordedModifier`] whose [`Lifetime`] ends with the
    /// teardown of the test identified by `ending`.
    ///
    /// Keyed on the test's identity rather than on the tester, so it catches
    /// every row bought for that test — including, once other investigators
    /// can commit to it, rows a teammate bought — and leaves rows belonging
    /// to any other test alone.
    pub fn expire_modifiers_for_test(&mut self, ending: SkillTestId) {
        self.recorded_modifiers
            .retain(|m| !m.lifetime.ends_with_test(ending));
    }

    /// Expire every lasting effect whose [`Lifetime`] is `ending` — both the
    /// [`lasting_effects`](Self::lasting_effects) and the
    /// [`recorded_modifiers`](Self::recorded_modifiers) carrying it.
    ///
    /// Called as the timing point the lifetime names is reached, ahead of any
    /// ability that point lets initiate (`glossary/Lasting_Effects.md`: *"an
    /// "until the end of the phase" lasting effect expires before an "at the
    /// end of the phase" ability or delayed effect may initiate."*). No event
    /// announces the expiry.
    pub fn expire_lasting_effects(&mut self, ending: Lifetime) {
        self.lasting_effects.retain(|e| e.lifetime != ending);
        self.recorded_modifiers.retain(|m| m.lifetime != ending);
    }

    /// The investigator currently prompted to mulligan, if a setup mulligan is
    /// in progress; `None` otherwise. Reads the top
    /// [`Continuation::Mulligan`] frame's `remaining[0]` — the continuation
    /// stack is the single source of truth for "a mulligan is pending". The frame is only ever
    /// the top during setup, so the top (not a topmost search) is correct.
    #[must_use]
    pub fn current_mulligan(&self) -> Option<InvestigatorId> {
        self.continuations
            .top_of::<MulliganFrame>()
            .and_then(|m| m.remaining.first().copied())
    }

    /// The investigator currently prompted to discard down to the hand-size
    /// limit, if an upkeep hand-size discard is in progress; `None` otherwise.
    /// Reads the top [`Continuation::HandSizeDiscard`] frame's `remaining[0]`
    /// — the frame is only the top while the discard is pending, so the top
    /// is correct (mirrors [`current_mulligan`](Self::current_mulligan)).
    #[must_use]
    pub fn current_hand_size_discard(&self) -> Option<InvestigatorId> {
        self.continuations
            .top_of::<HandSizeDiscard>()
            .and_then(|h| h.remaining.first().copied())
    }

    /// The investigator prompted to draw their Mythos step-1.4 encounter card,
    /// or whose draw is resolving, if an encounter-draw loop is in progress;
    /// `None` otherwise. Reads the topmost [`Continuation::EncounterDraw`] frame's
    /// `remaining[0]` — the continuation stack is the single source of truth
    /// for "an encounter draw is pending". Topmost (not the top) because the
    /// drawn card's [`EncounterCard`](Continuation::EncounterCard) frame, and
    /// whatever its resolution raises, sit above the loop frame.
    #[must_use]
    pub fn current_encounter_drawer(&self) -> Option<InvestigatorId> {
        self.continuations
            .topmost_of::<EncounterDrawFrame>()
            .and_then(|d| d.remaining.first().copied())
    }

    /// Where the advance of `deck`'s current card stands, or `None` while that
    /// deck isn't advancing. Finds the deck's own
    /// [`Continuation::AdvanceReverse`] frame rather than the topmost, which
    /// may be the other deck's.
    #[must_use]
    pub fn advance_step(&self, deck: AdvanceDeck) -> Option<AdvanceStep> {
        self.continuations
            .iter()
            .filter_map(AdvanceReverseFrame::downcast_ref)
            .find(|frame| frame.deck == deck)
            .map(|frame| frame.step)
    }

    /// What each deal in progress against `investigator` has assigned and not
    /// yet placed, in stack order. Several, because one deal can interrupt
    /// another between its assignment and its placement. A deal that also hits
    /// others answers with this investigator's share, and a
    /// [`Continuation::DealDamage`] frame whose deal has been placed has none
    /// (ADR 0009).
    pub fn unplaced_assignments(
        &self,
        investigator: InvestigatorId,
    ) -> impl Iterator<Item = &Assignment> {
        self.continuations
            .iter()
            .filter_map(DealDamageFrame::downcast_ref)
            .filter_map(move |frame| frame.deal.assignment(investigator))
    }

    /// Whether a skill test is currently in flight.
    #[must_use]
    pub fn has_skill_test_in_flight(&self) -> bool {
        self.continuations
            .topmost_of::<InFlightSkillTest>()
            .is_some()
    }

    /// Every open window/run frame on the stack, in stack order —
    /// [`FastWindow`](Continuation::FastWindow) framework windows **and**
    /// [`TimingPointWindow`](Continuation::TimingPointWindow) event windows /
    /// forced runs. A frame is a window/run iff it carries a candidate
    /// list ([`Continuation::pending_candidates`]).
    fn windows(&self) -> impl DoubleEndedIterator<Item = &Continuation> {
        self.continuations
            .iter()
            .filter(|c| c.pending_candidates().is_some())
    }

    /// The open windows as a `Vec` of references, in stack order. Read
    /// accessor for callers (and tests) that inspect the window stack.
    #[must_use]
    pub fn open_windows(&self) -> Vec<&Continuation> {
        self.windows().collect()
    }

    /// The topmost open window regardless of its candidates, e.g. for the
    /// Fast-play `permissive_window` timing gate — including a pure-Fast gate
    /// with no candidates.
    #[must_use]
    pub fn top_window(&self) -> Option<&Continuation> {
        self.windows().next_back()
    }

    /// Add a location **into play** from its card metadata, returning the
    /// minted [`LocationId`]. The id is deterministic (construction order),
    /// so scenarios never hand-pick id literals.
    ///
    /// # Panics
    ///
    /// Panics if `metadata` is not a `Location` card (a build-time invariant
    /// — scenarios hand their own location cards).
    pub fn add_location(&mut self, metadata: &CardMetadata) -> LocationId {
        let id = self.location_ids.mint();
        let loc = Location::from_metadata(id, metadata).unwrap_or_else(|| {
            panic!(
                "add_location: card {} is not a Location ({:?})",
                metadata.code, metadata.kind
            )
        });
        self.locations.insert(id, loc);
        id
    }

    /// Add a card to the **set-aside** (out-of-play) zone, recording its
    /// printed code only. Nothing is minted here — the cardtype is read
    /// back from the metadata when a card effect brings the card into play
    /// (see [`put_set_aside_card_into_play`]), which is where an enemy's
    /// per-investigator health and a location's [`LocationId`] can be
    /// resolved against the live board.
    ///
    /// [`put_set_aside_card_into_play`]: crate::engine::NativeCx::put_set_aside_card_into_play
    pub fn add_set_aside_card(&mut self, metadata: &CardMetadata) {
        self.set_aside_cards.push(metadata.code.clone());
    }

    /// Wire a **bidirectional** connection between two in-play locations
    /// (each gains the other in its `connections`).
    ///
    /// # Panics
    ///
    /// Panics if either `a` or `b` is not an in-play location — a build-time
    /// invariant (callers connect ids they just put into play).
    pub fn connect(&mut self, a: LocationId, b: LocationId) {
        self.locations
            .get_mut(&a)
            .unwrap_or_else(|| panic!("connect: location {a:?} not found"))
            .connections
            .push(b);
        self.locations
            .get_mut(&b)
            .unwrap_or_else(|| panic!("connect: location {b:?} not found"))
            .connections
            .push(a);
    }
}

#[cfg(test)]
mod tests;
