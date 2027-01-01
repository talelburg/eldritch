//! The card-effect evaluator: it steps an [`Effect`] tree on the continuation
//! stack, and evaluates the [`Condition`]s and [`IntExpr`]s the tree reads.
//!
//! An effect runs as frames on the stack, not as a recursive call.
//! `push_effect` parks its root frame, and the global `drive` loop steps it one
//! node at a time through `step_effect_frame`. A `Seq` keeps its own
//! [`EffectFrame::Seq`] cursor, and a `ForEach` becomes an
//! [`EffectFrame::ForEach`] walk once its targets are read off the board. Every
//! other node is an [`EffectFrame::Leaf`], which `step_leaf` evaluates in one
//! match with an arm for every [`Effect`] variant. A constant ability's effect is
//! a [`ConstantEffect`](card_dsl::dsl::ConstantEffect), which queries read and
//! nothing here executes.
//!
//! # Choices
//!
//! A leaf that needs a choice, an [`Effect::ChooseOne`], an
//! [`Effect::ChooseInvestigator`] or a `*::Chosen` target, resolves without a
//! prompt when it has fewer than two candidates (outside interactive play,
//! which surfaces a lone candidate as a one-option pick). With two or more it
//! suspends: its [`EffectFrame::Leaf`] stays on top of the stack as the
//! prompt, and the answer re-steps that frame with the choice bound.
//! `ground_chosen_targets` says which candidates each target's scope offers.
//! The enemies tied for [`EnemyTarget::Nearest`] suspend it the same way, but
//! the lead answers, and a lone nearest enemy is never prompted.
//! So do an [`Effect::MoveToLocation`]'s destinations, which the controller
//! picks among, and a lone one is never prompted either.
//!
//! # State-mutation contract
//!
//! A leaf validates before it mutates, and returns [`EngineOutcome::Rejected`]
//! when it can't resolve. A rejection partway through a tree leaves no partial
//! state, because `apply_via` (`engine/mod.rs`) restores the state, the events
//! and the RNG position on `Rejected`. So validate-first here buys a cheap,
//! precise reason, not state safety.

use std::collections::BTreeSet;

use card_dsl::card_data::{CardCode, CardType, SkillKind};
use card_dsl::dsl::{
    ActionClass, ActionDesignator, CardFilter, ChoiceBranch, CmpOp, Condition, ControlStatus,
    Determination, DoomTarget, Effect, EncounterDrawSource, EnemyScope, EnemyTarget,
    ForEachTargets, HarmKind, IntExpr, InvestigatorConstant, InvestigatorTarget,
    InvestigatorTargetSet, LocationScope, LocationSet, LocationTarget, ModifierScope, Quantity,
    RevealClause, SearchScope, Stat,
};
use serde::{Deserialize, Serialize};

use crate::card_registry::{self, CardRegistry};
use crate::engine::abilities_in_effect;
use crate::engine::board::{self, LeavingCard, NotLeft, Placement};
use crate::engine::dispatch::actions::evade::EvadeModification;
use crate::engine::dispatch::actions::fight::FightModification;
use crate::engine::dispatch::actions::investigate::InvestigateModification;
use crate::engine::dispatch::actions::take;
use crate::engine::dispatch::choice::{ChoiceResolution, Grounded, Suspension};
use crate::engine::dispatch::emit::TimingEvent;
use crate::engine::dispatch::skill_test::SkillTestSpec;
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::dispatch::{
    self, act_agenda, actions, cards, choice, clues, combat, elimination, emit, encounter,
    engagement, movement, prompt, skill_test, threat_area,
};
use crate::engine::modified_value;
use crate::engine::outcome::{EngineOutcome, HarmAmount, OptionId, OptionTarget};
use crate::engine::{Cx, NativeCx};
use crate::event::Event;
use crate::scenario::{ResolutionId, ScenarioEnding};
use crate::state::{
    AbilityAddress, AbilitySource, AdvanceTrigger, Answerer, CardInstanceId, Continuation,
    DamageSource, DeckIndex, DiscardIndex, EffectBaseFrame, EffectFrame, EffectOrigin,
    EffectPrompt, EmitStep, EncounterCardFrame, EnemyId, Frame as _, GameState, InvestigatorId,
    Lifetime, LocationId, Owner, PlayFromHandFrame, RecordedModifier, ResolvedTest,
    SkillTestFollowUp, Status, SurgeChain,
};

/// Margin of the just-resolved skill test, bound only while running one of its
/// RR ST.7 results, or an effect one of them delayed until after the test.
///
/// It is the failure margin for an `on_fail` effect, and the success margin for
/// the attack's damage and an `on_success` effect. Innermost-only:
/// same-kind test nesting is carried by the per-frame snapshot stack, not
/// multiple slots here (corpus-verified moot — no card reads a non-innermost
/// margin).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkillTestBinding {
    /// The test failed, by this many points.
    Failed {
        /// Points the test was failed by.
        by: u8,
    },
    /// The test succeeded, by this many points.
    Succeeded {
        /// Points the test was succeeded by.
        by: u8,
    },
}

/// The clue count of the discovery an ability is responding to.
///
/// Bound only while resolving a `DiscoverClues` ability's effect, in any of the
/// three cells: a `when` replacement reads it to know how many clues it is
/// replacing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveryBinding {
    /// Clues the discovery moves — what a `when` replacement is replacing.
    pub clue_discovery_count: u8,
}

/// The owner of the card whose Revelation is resolving (bound only while
/// resolving a Revelation).
///
/// A Revelation that puts its own card into play —
/// [`Effect::PutIntoThreatArea`] — reads it to state the instance's owner,
/// because the effect is shared by encounter treacheries (the encounter deck's)
/// and weaknesses like Cover Up 01007 (their bearer's), and only the site that
/// revealed the card knows which deck it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevelationBinding {
    /// Who owns the revealed card.
    pub revealed_card_owner: Owner,
}

/// The committed card a result addition (`ResultContribution::Adds`) is printed
/// on, bound only while resolving one at RR ST.7.
///
/// The effect names its own card through it: Opportunist 01053 returns itself
/// to hand. Result modifiers run combined into one `Seq` and get no binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommittedCardBinding {
    /// The card's position among the in-flight test's committed cards
    /// ([`InFlightSkillTest::committed`](crate::state::InFlightSkillTest::committed)).
    pub index: u8,
}

/// Attacking enemy bound while resolving a `DamageDealt` reaction whose
/// source is an enemy attack (Guard Dog 01021's retaliate).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnemyAttackBinding {
    /// The enemy whose attack is being reacted to.
    pub attacking_enemy: EnemyId,
}

/// Picks bound while grounding `*::Chosen` targets and `EnemyTarget::Nearest`.
///
/// Cohesive: the `*::Chosen` kinds compose on one binding (a single effect
/// may pick an investigator *and* an enemy). `Default` is all-`None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ChoiceBinding {
    /// `InvestigatorTarget::Chosen` pick.
    pub investigator: Option<InvestigatorId>,
    /// `EnemyTarget::Chosen` pick, or the enemy `EnemyTarget::Nearest` found.
    pub enemy: Option<EnemyId>,
    /// Native-leaf option pick.
    pub option: Option<OptionId>,
}

/// The target an [`Effect::ForEach`] body is currently running for, bound per
/// iteration by the walking frame ([`EffectFrame::ForEach`]).
///
/// One arm per kind of entity a fan-out can walk; the body names it through
/// that kind's `Each` target ([`InvestigatorTarget::Each`],
/// [`EnemyTarget::Each`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EachBinding {
    /// An investigator, from an
    /// [`InvestigatorTargetSet`].
    Investigator(InvestigatorId),
    /// An enemy, from an [`EnemyScope`].
    Enemy(EnemyId),
}

/// Per-evaluation context the effect needs to resolve targets and
/// reference in-flight game state (current skill test, etc.).
///
/// Keep the surface narrow: add a field only when an effect's evaluator
/// actually reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct EvalContext {
    /// The investigator whose card-effect we're resolving — the
    /// "you" in card text. Resolves [`InvestigatorTarget::You`]
    /// and [`LocationTarget::YourLocation`].
    pub controller: InvestigatorId,
    /// Skill-test margin binding, bound only while running an ST.7 result, or
    /// an effect one delayed until after the test
    /// ([`Effect::AfterThisTest`]). Read via [`Self::failed_by`] and
    /// [`Self::succeeded_by`]. `None` outside those.
    pub skill_test: Option<SkillTestBinding>,
    /// Clue-discovery binding, bound only while resolving a `DiscoverClues`
    /// ability's effect (any cell). Read via [`Self::clue_discovery_count`].
    /// `None` outside that window.
    pub discovery: Option<DiscoveryBinding>,
    /// Enemy-attack reaction binding, bound only while resolving an
    /// enemy-attack `DamageDealt` reaction. Read via [`Self::attacking_enemy`].
    /// `None` outside that window.
    pub enemy_attack: Option<EnemyAttackBinding>,
    /// Revealed-card binding, bound only while resolving a Revelation. Read via
    /// [`Self::revealed_card_owner`]. `None` outside that window.
    pub revelation: Option<RevelationBinding>,
    /// Committed-card binding, bound only while resolving a committed card's
    /// result addition. Read via [`Self::committed_card`].
    /// `None` outside that window.
    pub committed_card: Option<CommittedCardBinding>,
    /// Grounded `*::Chosen` picks, bound during a grounded-choice evaluation.
    /// Read via [`Self::chosen_investigator`] / [`Self::chosen_enemy`] /
    /// [`Self::chosen_option`]. `None` outside a grounded choice.
    pub choice: Option<ChoiceBinding>,
    /// **Where the effect acts from** — the ability source it is *printed on*,
    /// when the dispatch site knows it. What the effect is *named after* is
    /// [`origin`](Self::origin), and the two can differ.
    ///
    /// Two things read it, and they read it at different widths. The board home
    /// an effect-internal [`Effect::ChooseOne`] anchors its options to
    /// wants the whole descriptor, act and agenda included; the in-play
    /// instance [`Effect::DiscardSelf`] removes, and that a
    /// [`RecordedModifier`]'s expression is evaluated from, wants the
    /// [`source_instance`](Self::source_instance) projection.
    /// One field carries both because the narrow reading is a function of the
    /// wide one.
    ///
    /// A dispatch site that does not know its source leaves this `None` and its
    /// choices stay un-anchored, rendering in the prompt banner. One case is
    /// not a missing anchor but a missing *address*: a card played from hand
    /// (`play_fast_event`, `complete_play`) has no descriptor to carry, because
    /// [`OptionTarget::HandCard`] needs
    /// a `hand_index` and neither [`AbilitySource`]
    /// nor `CandidateSource` carries one.
    pub ability_source: Option<AbilitySource>,
    /// What this effect is named after: the card it was used, played or
    /// revealed from, or the chaos token drawn. A modifier it records and a
    /// deal of damage or horror it makes keep it, and a skill test it starts
    /// names the same card ([`origin_card`](Self::origin_card)).
    ///
    /// Apart from [`ability_source`](Self::ability_source) because neither
    /// follows from the other. A card played from hand has an origin and no
    /// source. An elder sign's effect acts from the investigator card and is
    /// named after the token. And the source of an ability that discarded
    /// itself as a cost (Knife 01086) no longer leads to a card, so the code
    /// is captured here before the costs are paid.
    ///
    /// `None` where the dispatch site sets none. A row recorded there has no
    /// name, and neither has a deal made there.
    pub origin: Option<EffectOrigin>,
    /// The printed code of the card that grants the ability being resolved, for
    /// a granted ability (`GLOSSARY.md`). `None` for an ability its own card
    /// prints, and for an effect that is no ability in play.
    ///
    /// Beside [`origin`](Self::origin), which is the card that gained the
    /// ability, and never in its place. `glossary/Gains.md`: *"the card
    /// functions as if it possesses the gained characteristic."* Only a skill
    /// test the effect starts reads it, to name the card for a client to show.
    pub granting_card: Option<CardCode>,
    /// The target the enclosing [`Effect::ForEach`] body is running for, bound
    /// only inside that body. Read via [`Self::each_investigator`]. Kept apart
    /// from [`controller`](Self::controller) so "you" still means the card's
    /// controller inside a fan-out.
    pub each: Option<EachBinding>,
    /// The investigator an enclosing [`Effect::ChooseInvestigator`] picked,
    /// bound only inside its `then`. Read via [`Self::kept_investigator`].
    ///
    /// Kept apart from [`choice`](Self::choice), which holds the picks of
    /// `*::Chosen` targets, so a `Chosen` target nested under a
    /// `ChooseInvestigator` still grounds as its own choice rather than
    /// silently reusing this pick.
    ///
    /// A skill test parks it and gives it back to its `on_success` /
    /// `on_fail`; [`InFlightSkillTest::kept_investigator`](crate::state::InFlightSkillTest::kept_investigator)
    /// says why it is the one binding besides the source and the origin they
    /// get back.
    pub kept_investigator: Option<InvestigatorId>,
}

impl EvalContext {
    /// Construct a context for the given controller with no source
    /// card. Use [`for_controller_with_source`](Self::for_controller_with_source)
    /// when the effect originates from a known ability source.
    #[must_use]
    pub fn for_controller(controller: InvestigatorId) -> Self {
        Self {
            controller,
            skill_test: None,
            discovery: None,
            enemy_attack: None,
            revelation: None,
            committed_card: None,
            choice: None,
            ability_source: None,
            origin: None,
            granting_card: None,
            each: None,
            kept_investigator: None,
        }
    }

    /// Construct a context for the Revelation of a card owned by
    /// `revealed_card_owner`, resolved by `controller` (the investigator who
    /// drew it). See [`Self::revealed_card_owner`].
    #[must_use]
    pub fn for_revelation(controller: InvestigatorId, revealed_card_owner: Owner) -> Self {
        Self {
            revelation: Some(RevelationBinding {
                revealed_card_owner,
            }),
            ..Self::for_controller(controller)
        }
    }

    /// Construct a context for an effect resolving from a known
    /// [`AbilitySource`] — the activation, forced
    /// and reaction paths, which all hold one. The source is what a nested
    /// [`Effect::ChooseOne`] anchors to and what [`Self::source_instance`] projects for
    /// `DiscardSelf` and a recorded modifier's source.
    #[must_use]
    pub fn for_controller_with_source(controller: InvestigatorId, source: AbilitySource) -> Self {
        Self::for_controller_with_optional_source(controller, Some(source))
    }

    /// Construct a context for `controller`, threading `source` when present.
    /// The common shape where a candidate / pending suspension carries an
    /// *optional* source (an ability ⇒ `Some`; a hand-played event ⇒ `None`).
    /// Pair with
    /// [`CandidateSource::ability`](crate::state::CandidateSource::ability)
    /// when the source is a `CandidateSource`.
    #[must_use]
    pub fn for_controller_with_optional_source(
        controller: InvestigatorId,
        source: Option<AbilitySource>,
    ) -> Self {
        Self {
            ability_source: source,
            ..Self::for_controller(controller)
        }
    }

    /// This context, with its effect named after `origin`.
    #[must_use]
    pub fn with_origin(self, origin: EffectOrigin) -> Self {
        Self {
            origin: Some(origin),
            ..self
        }
    }

    /// This context, with its effect named after the card `code`. Its in-play
    /// instance is the [source](Self::source_instance)'s, so a card played from
    /// hand has none.
    #[must_use]
    pub fn with_card_origin(self, code: CardCode) -> Self {
        let instance = self.source_instance();
        self.with_origin(EffectOrigin::Card { code, instance })
    }

    /// This context, for the ability at `address` on the card `code`: named
    /// after that card as [`with_card_origin`](Self::with_card_origin) has it,
    /// and holding the [card that grants](Self::granting_card) the ability where
    /// the address is a granted one.
    #[must_use]
    pub fn with_ability_origin(self, code: CardCode, address: &AbilityAddress) -> Self {
        Self {
            granting_card: address.granter().cloned(),
            ..self.with_card_origin(code)
        }
    }

    /// The printed code of the card whose effect is resolving, where its
    /// [`origin`](Self::origin) is a card.
    #[must_use]
    pub fn origin_card(&self) -> Option<&CardCode> {
        match self.origin.as_ref()? {
            EffectOrigin::Card { code, .. } => Some(code),
            EffectOrigin::ChaosToken(_) => None,
        }
    }
}

impl EvalContext {
    /// **The source's instance** — this evaluation's
    /// [`ability_source`](Self::ability_source) narrowed through
    /// [`AbilitySource::instance`](crate::state::AbilitySource::instance).
    /// Named for the narrow reading rather than for the descriptor, which
    /// `GLOSSARY.md`'s *Ability source* entry keeps the bare word for, and
    /// mirroring the two sibling accessors that already spell the narrowing
    /// this way.
    ///
    /// `None` for exactly the board sources (a location, an enemy, the act, the
    /// agenda), which carry no [`CardInstanceId`]
    /// — so a reader wanting *"the card this effect is printed on, as a thing
    /// with per-instance state"* gets an honest `None` rather than a fabricated
    /// id. Read by [`Effect::DiscardSelf`] and by the recorded-modifier rows,
    /// which are evaluated from it.
    #[must_use]
    pub fn source_instance(&self) -> Option<CardInstanceId> {
        self.ability_source.and_then(AbilitySource::instance)
    }

    /// Just-resolved skill test's failure margin (bound only while running an
    /// `on_fail` effect, or what one delayed). Consumed by `IntExpr::Count(Quantity::SkillTestFailedBy)`.
    #[must_use]
    pub fn failed_by(&self) -> Option<u8> {
        match self.skill_test {
            Some(SkillTestBinding::Failed { by }) => Some(by),
            _ => None,
        }
    }
    /// Just-resolved skill test's success margin (bound only while running a
    /// passed test's ST.7 results, or what one delayed). Consumed by
    /// `IntExpr::Count(Quantity::SkillTestSucceededBy)`.
    #[must_use]
    pub fn succeeded_by(&self) -> Option<u8> {
        match self.skill_test {
            Some(SkillTestBinding::Succeeded { by }) => Some(by),
            _ => None,
        }
    }
    /// The clue count of the discovery this ability is responding to — what a
    /// `when` replacement is replacing (Cover Up 01007's "that many"). Bound
    /// only while resolving a `DiscoverClues` ability's effect.
    #[must_use]
    pub fn clue_discovery_count(&self) -> Option<u8> {
        self.discovery.map(|b| b.clue_discovery_count)
    }
    /// Owner of the card whose Revelation is resolving (bound only while
    /// resolving a Revelation).
    #[must_use]
    pub fn revealed_card_owner(&self) -> Option<Owner> {
        self.revelation.map(|b| b.revealed_card_owner)
    }
    /// Position, among the in-flight test's committed cards, of the card whose
    /// result addition is resolving.
    #[must_use]
    pub fn committed_card(&self) -> Option<u8> {
        self.committed_card.map(|b| b.index)
    }
    /// Attacking enemy bound while resolving an enemy-attack `DamageDealt`
    /// reaction (Guard Dog 01021's retaliate).
    #[must_use]
    pub fn attacking_enemy(&self) -> Option<EnemyId> {
        self.enemy_attack.map(|b| b.attacking_enemy)
    }
    /// Investigator picked for an `InvestigatorTarget::Chosen`.
    #[must_use]
    pub fn chosen_investigator(&self) -> Option<InvestigatorId> {
        self.choice.and_then(|c| c.investigator)
    }
    /// Enemy picked for an `EnemyTarget::Chosen`, or found for an
    /// `EnemyTarget::Nearest`.
    #[must_use]
    pub fn chosen_enemy(&self) -> Option<EnemyId> {
        self.choice.and_then(|c| c.enemy)
    }
    /// Option picked for a native leaf that suspended for a choice.
    #[must_use]
    pub fn chosen_option(&self) -> Option<OptionId> {
        self.choice.and_then(|c| c.option)
    }
    /// The investigator an enclosing [`Effect::ForEach`] body is running for —
    /// what [`InvestigatorTarget::Each`] resolves to, and what a card-local
    /// native body reads to know whom it acts on. `None` outside such a body.
    #[must_use]
    pub fn each_investigator(&self) -> Option<InvestigatorId> {
        match self.each? {
            EachBinding::Investigator(id) => Some(id),
            EachBinding::Enemy(_) => None,
        }
    }

    /// The enemy an enclosing [`Effect::ForEach`] body is running for — what
    /// [`EnemyTarget::Each`] resolves to. `None` outside such a body.
    #[must_use]
    pub fn each_enemy(&self) -> Option<EnemyId> {
        match self.each? {
            EachBinding::Enemy(id) => Some(id),
            EachBinding::Investigator(_) => None,
        }
    }

    /// The investigator the nearest enclosing [`Effect::ChooseInvestigator`]
    /// picked: what a card-local native under it reads to know whose deck,
    /// hand or card it acts on (Scrying 01061's *"any investigator's deck"*).
    /// `None` outside such an effect.
    #[must_use]
    pub fn kept_investigator(&self) -> Option<InvestigatorId> {
        self.kept_investigator
    }

    /// Keep `id` as the [`Effect::ChooseInvestigator`] pick (see
    /// [`Self::kept_investigator`]). The evaluator binds it when the choice is
    /// made; a unit test calling a native directly binds it by hand.
    pub fn set_kept_investigator(&mut self, id: InvestigatorId) {
        self.kept_investigator = Some(id);
    }

    /// Bind the target a [`Effect::ForEach`] body runs for (see
    /// [`Self::each_investigator`]). The walking frame binds it; a unit test
    /// calling a per-target native directly binds it by hand.
    pub fn set_each(&mut self, target: EachBinding) {
        self.each = Some(target);
    }

    /// Bind the skill-test failure margin (see [`Self::failed_by`]).
    pub fn set_failed_by(&mut self, margin: u8) {
        self.skill_test = Some(SkillTestBinding::Failed { by: margin });
    }
    /// Bind the skill-test success margin (see [`Self::succeeded_by`]).
    pub fn set_succeeded_by(&mut self, margin: u8) {
        self.skill_test = Some(SkillTestBinding::Succeeded { by: margin });
    }
    /// Bind a resolved test's margin for its RR ST.7 results: the success
    /// margin on a pass, the failure margin on a failure.
    pub fn bind_resolved(&mut self, resolved: &ResolvedTest) {
        self.skill_test = Some(match (resolved.succeeded_by(), resolved.failed_by()) {
            (Some(by), _) => SkillTestBinding::Succeeded { by },
            (None, by) => SkillTestBinding::Failed {
                by: by.unwrap_or(0),
            },
        });
    }
    /// Bind the discovery's clue count (see [`Self::clue_discovery_count`]).
    pub fn set_clue_discovery_count(&mut self, count: u8) {
        self.discovery = Some(DiscoveryBinding {
            clue_discovery_count: count,
        });
    }
    /// Bind the committed card an effect is printed on (see
    /// [`Self::committed_card`]).
    pub fn set_committed_card(&mut self, index: u8) {
        self.committed_card = Some(CommittedCardBinding { index });
    }
    /// Bind the attacking enemy (see [`Self::attacking_enemy`]).
    pub fn set_attacking_enemy(&mut self, enemy: EnemyId) {
        self.enemy_attack = Some(EnemyAttackBinding {
            attacking_enemy: enemy,
        });
    }
    /// Bind the chosen investigator (see [`Self::chosen_investigator`]).
    pub fn set_chosen_investigator(&mut self, id: InvestigatorId) {
        self.choice
            .get_or_insert_with(Default::default)
            .investigator = Some(id);
    }
    /// Bind the chosen enemy (see [`Self::chosen_enemy`]).
    pub fn set_chosen_enemy(&mut self, id: EnemyId) {
        self.choice.get_or_insert_with(Default::default).enemy = Some(id);
    }
    /// Bind (or clear) the native-leaf chosen option (see [`Self::chosen_option`]).
    pub fn set_chosen_option(&mut self, opt: Option<OptionId>) {
        // A `None` pick must NOT materialize an otherwise-empty `choice` binding (which would make
        // `EvalContext` compare unequal to a never-touched one). Only create the
        // binding to store a `Some`; otherwise clear an existing slot in place.
        match opt {
            Some(_) => self.choice.get_or_insert_with(Default::default).option = opt,
            None => {
                if let Some(choice) = self.choice.as_mut() {
                    choice.option = None;
                }
            }
        }
    }
}

/// Push an effect's root [`EffectFrame`](crate::state::EffectFrame) onto the
/// continuation stack for the global `drive` loop to own (top-frame
/// dispatch), above the [`EffectBaseFrame`] that marks the bottom of the
/// effect. The caller returns [`EngineOutcome::Done`]; `drive` then steps
/// the pushed frame via its [`Continuation::Effect`](crate::state::Continuation::Effect)
/// arm.
///
/// Every effect comes through here, except an activated ability's or played
/// event's designated action, which comes through [`push_resolution`]
/// together with its residual effect.
pub(crate) fn push_effect(cx: &mut Cx, effect: &Effect, eval_ctx: EvalContext) {
    push_effect_base(cx);
    push_effect_frame(cx, effect, eval_ctx);
}

/// Push the resolution of an activated ability or a played card: its
/// `designator`'s designated action above its residual `effect` when its
/// text prints a bold action word ([`push_designated_action`]), otherwise
/// its `effect` alone ([`push_effect`]). With neither, nothing is pushed.
pub(crate) fn push_resolution(
    cx: &mut Cx,
    designator: Option<&ActionDesignator>,
    effect: Option<&Effect>,
    eval_ctx: EvalContext,
) {
    match (designator, effect) {
        (Some(designator), residual) => {
            push_designated_action(cx, designator, residual, eval_ctx);
        }
        (None, Some(effect)) => push_effect(cx, effect, eval_ctx),
        (None, None) => {}
    }
}

/// Push an effect's root [`EffectFrame`](crate::state::EffectFrame), with no
/// [`EffectBaseFrame`] beneath it: the caller has pushed that already.
fn push_effect_frame(cx: &mut Cx, effect: &Effect, eval_ctx: EvalContext) {
    cx.state
        .continuations
        .push(Continuation::Effect(frame_of(effect, eval_ctx)));
}

/// Push the marker for the bottom of one effect, beneath its root frame, or
/// beneath whatever a scenario's setup or resolution pushes. Every effect begins
/// here, so this is where who leads it is [noted](elimination::note_lead).
pub(crate) fn push_effect_base(cx: &mut Cx) {
    elimination::note_lead(cx);
    cx.state
        .continuations
        .push(EffectBaseFrame { parked: Vec::new() });
}

/// Pop the [`EffectBaseFrame`] on top, now that the effect above it has
/// resolved in full, and release the timing coordinators parked on it: each
/// goes back on the stack at its `at` cell, the first parked on top, so the
/// conditions open their `at` and `after` cells in the order they reached them
/// (ADR 0021).
pub(crate) fn close_effect_base(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, close_effect_base_owned)
}

/// [`close_effect_base`] on the frame it was handed (ADR 0025).
fn close_effect_base_owned(cx: &mut Cx, frame: EffectBaseFrame) -> Step<EffectBaseFrame> {
    for coordinator in frame.parked.into_iter().rev() {
        cx.state.continuations.push(coordinator);
    }
    Step::Done(EngineOutcome::Done)
}

/// Build the [`EffectFrame`](crate::state::EffectFrame) for an effect node:
/// control nodes get their own stateful frame; everything else (leaves, `If`,
/// `ChooseOne`, `SearchDeck`, `DrawEncounterCard`, `Native`) is a `Leaf`
/// evaluated by [`step_leaf`].
/// A `ForEach` starts as a `Leaf` too: its target list is read off the board
/// when it is stepped, not when it is pushed, and this builder has no board.
fn frame_of(effect: &Effect, ctx: EvalContext) -> EffectFrame {
    match effect {
        Effect::Seq(effects) => EffectFrame::Seq {
            effects: effects.clone(),
            next: 0,
            ctx,
        },
        _ => EffectFrame::Leaf {
            prompt: None,
            effect: Box::new(effect.clone()),
            ctx,
        },
    }
}

/// Step the top [`Continuation::Effect`](crate::state::Continuation::Effect)
/// frame once: advance a `Seq`/loop cursor (pushing the next child, with the
/// frame kept beneath it), or evaluate a `Leaf` (running it, pushing a chosen
/// branch, or suspending in place for a pick). Drops completed frames. Driven
/// by the global `drive` loop's `Continuation::Effect` arm (for effect frames
/// parked across an `apply()` boundary).
pub(crate) fn step_effect_frame(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, step_effect_frame_owned)
}

/// [`step_effect_frame`] on the frame it was handed (ADR 0025).
///
/// A `Leaf` resting at a prompt keeps its own re-push
/// ([`suspend_leaf_in_place`], shared with [`NativeCx::suspend`]), so its arm
/// returns `Done` with the outcome [`step_leaf`] reached.
fn step_effect_frame_owned(cx: &mut Cx, frame: EffectFrame) -> Step<EffectFrame> {
    match frame {
        EffectFrame::Seq { effects, next, ctx } => {
            if next >= effects.len() {
                return Step::Done(EngineOutcome::Done);
            }
            let child = frame_of(&effects[next], ctx.clone());
            cx.state.continuations.push(Continuation::Effect(child));
            Step::Keep(EffectFrame::Seq {
                effects,
                next: next + 1,
                ctx,
            })
        }
        EffectFrame::ForEach {
            targets,
            next,
            body,
            ctx,
        } => {
            // Skip past whoever has left the game since the walk began; pop
            // (push nothing) once the cursor runs off the end.
            let Some(at) = (next..targets.len()).find(|&i| still_targetable(cx.state, targets[i]))
            else {
                return Step::Done(EngineOutcome::Done);
            };
            let mut body_ctx = ctx.clone();
            body_ctx.set_each(targets[at]);
            let child = frame_of(&body, body_ctx);
            cx.state.continuations.push(Continuation::Effect(child));
            Step::Keep(EffectFrame::ForEach {
                targets,
                next: at + 1,
                body,
                ctx,
            })
        }
        EffectFrame::Leaf { effect, ctx, .. } => Step::Done(step_leaf(cx, &effect, ctx)),
        EffectFrame::Designated {
            designator, ctx, ..
        } => step_designated(cx, designator, ctx),
    }
}

/// Start an [`Effect::ForEach`]'s walk: resolve `targets` against the board as
/// it stands ([`for_each_targets`]) and push the [`EffectFrame::ForEach`] that
/// runs `body` once per target. The snapshot is the walk's list; each step only
/// re-checks it ([`still_targetable`]), never re-resolves it, so the body
/// cannot add a target to the walk it is part of.
fn start_for_each(cx: &mut Cx, targets: &ForEachTargets, body: &Effect, ctx: EvalContext) {
    let targets = for_each_targets(cx.state, cx.cards, &ctx, targets);
    cx.state
        .continuations
        .push(Continuation::Effect(EffectFrame::ForEach {
            targets,
            next: 0,
            body: Box::new(body.clone()),
            ctx,
        }));
}

/// The targets an [`Effect::ForEach`] over `targets` walks, read off the board
/// as it stands, in walk order. Read-only, so the change-state gate
/// ([`effect_can_change_state`]) and the walk agree on the set.
///
/// **Investigators walk in player order** ([`player_order`](crate::engine::player_order)),
/// starting at the lead, as the upkeep, mulligan and hand-size steps do:
/// `glossary/Priority_of_Simultaneous_Resolution.md`, *"these choices are made
/// in player order."* **Enemies walk in id order**: no card in the corpus orders
/// an enemy fan-out, and id order is deterministic for replay.
fn for_each_targets(
    state: &GameState,
    cards: &CardRegistry,
    ctx: &EvalContext,
    targets: &ForEachTargets,
) -> Vec<EachBinding> {
    match targets {
        ForEachTargets::Enemies(scope) => {
            combat::enemies_in_scope(state, cards, ctx.controller, scope)
                .into_iter()
                .map(EachBinding::Enemy)
                .collect()
        }
        ForEachTargets::Investigators(InvestigatorTargetSet::All) => {
            crate::engine::player_order(state)
                .into_iter()
                .map(EachBinding::Investigator)
                .collect()
        }
    }
}

/// Whether a [`ForEach`](EffectFrame::ForEach) walk still reaches `target`
/// when its turn comes: an investigator must still be `Active`, so one
/// eliminated by an earlier target's body is skipped, and an enemy must still
/// be in play, so one an earlier body defeated is skipped.
fn still_targetable(state: &GameState, target: EachBinding) -> bool {
    match target {
        EachBinding::Investigator(id) => state
            .investigators
            .get(&id)
            .is_some_and(|i| i.status == Status::Active),
        EachBinding::Enemy(id) => state.enemies.contains_key(&id),
    }
}

/// Push a [`EffectFrame::Designated`](crate::state::EffectFrame::Designated)
/// frame for the global `drive` loop to own — the designated action of an
/// activated ability or a played event — above the `residual` effect its text
/// prints beside the bold word, if any. The [`push_effect`] twin for an
/// ability whose resolution starts with a designated action.
///
/// Frames are LIFO, so the designated action goes on top and resolves first.
/// Both halves sit above one [`EffectBaseFrame`]: they are one effect
/// (`glossary/Ability.md`: *"Activating such an ability performs the
/// designated action as described in the rules, but modified in the manner
/// described by the ability."*).
fn push_designated_action(
    cx: &mut Cx,
    designator: &ActionDesignator,
    residual: Option<&Effect>,
    eval_ctx: EvalContext,
) {
    push_effect_base(cx);
    if let Some(residual) = residual {
        push_effect_frame(cx, residual, eval_ctx.clone());
    }
    cx.state
        .continuations
        .push(Continuation::Effect(EffectFrame::Designated {
            designator: Box::new(designator.clone()),
            ctx: eval_ctx,
            prompt: None,
        }));
}

/// Step a [`EffectFrame::Designated`](crate::state::EffectFrame::Designated)
/// frame: ground the target the designated action needs, then perform it.
///
/// A **Fight** or **Evade** whose target is not yet bound grounds against its
/// action's enemy list (co-located for a Fight, engaged for an Evade) — auto
/// on exactly one, suspend on 2+ (the frame, holding the prompt, *is* the
/// prompt). Everything else needs no grounding and performs immediately.
fn step_designated(
    cx: &mut Cx,
    designator: Box<ActionDesignator>,
    eval_ctx: EvalContext,
) -> Step<EffectFrame> {
    let target = match *designator {
        ActionDesignator::Fight { .. } => Some(DesignatedTarget::Fight),
        ActionDesignator::Evade { .. } => Some(DesignatedTarget::Evade),
        _ => None,
    };
    let eval_ctx = if let Some(target) = target.filter(|_| eval_ctx.chosen_enemy().is_none()) {
        match ground_designated_enemy(cx, &eval_ctx, target) {
            Ok(ctx) => ctx,
            Err(Unbound::Stop(outcome)) => return Step::Done(outcome),
            Err(Unbound::Ask(prompt)) => {
                return Step::Suspend(EffectFrame::Designated {
                    designator,
                    ctx: eval_ctx,
                    prompt: Some(prompt),
                });
            }
        }
    } else {
        eval_ctx
    };
    Step::Done(perform_designated(cx, &designator, &eval_ctx))
}

/// Perform the action a bold [`ActionDesignator`](card_dsl::dsl::ActionDesignator)
/// names, modified in the manner the ability carries.
/// `glossary/Ability.md`, verbatim:
///
/// > Some abilities have bold action designators (such as **Fight**, **Evade**,
/// > **Investigate**, or **Move**). Activating such an ability **performs the
/// > designated action** as described in the rules, but modified in the manner
/// > described by the ability.
///
/// Every arm routes through the **same primary the basic action uses**
/// (`actions::fight::perform` / `actions::evade::perform` /
/// `actions::investigate::perform` / `elimination::resign_investigator`),
/// passing the modification as its only
/// difference — so *"a designated Fight is a Fight action"* holds in code rather
/// than by parallel construction.
///
/// The eligibility every arm assumes was checked pre-cost by
/// [`can_perform`](crate::engine::designator::can_perform); the rejections here
/// are the state-shape residue of a board that changed underneath (an attack of
/// opportunity moved the actor), and `apply_via` rolls the whole activation back
/// with them.
fn perform_designated(
    cx: &mut Cx,
    designator: &ActionDesignator,
    eval_ctx: &EvalContext,
) -> EngineOutcome {
    match designator {
        ActionDesignator::Fight {
            combat_modifier,
            extra_damage,
            skill_override,
            reveal_clause,
        } => perform_designated_fight(
            cx,
            eval_ctx,
            combat_modifier,
            extra_damage,
            *skill_override,
            reveal_clause.as_ref(),
        ),
        ActionDesignator::Investigate {
            shroud_modifier,
            instead_of_discovery,
        } => {
            // Reject rather than reach `perform`'s lapse suppression: a board
            // that changed underneath the activation is a rejection here.
            if actions::investigate::candidates(cx.state, eval_ctx.controller).is_none() {
                return EngineOutcome::Rejected {
                    reason: "Investigate: no revealed location to investigate".into(),
                };
            }
            actions::investigate::perform(
                cx,
                eval_ctx.controller,
                InvestigateModification {
                    shroud_modifier: Some(shroud_modifier.clone()),
                    instead_of_discovery: instead_of_discovery.as_deref().cloned(),
                },
                Some(eval_ctx),
            )
        }
        ActionDesignator::Resign => {
            elimination::resign_investigator(cx, eval_ctx.controller);
            EngineOutcome::Done
        }
        // `glossary/Parley.md` in full: *"Some abilities are identified with a
        // **Parley** action designator. Such abilities are initiated using the
        // 'Activate' action."* No procedure, so nothing to perform — the
        // ability's whole content is its residual effect. Nor has an automatic
        // evasion one (the 01076 ruling, <https://arkhamdb.com/card/01076>:
        // *"no skill test is made for the evasion attempt whatsoever"*); its
        // residual `AutoEvade` does the evading.
        ActionDesignator::Parley | ActionDesignator::AutomaticEvade => EngineOutcome::Done,
        ActionDesignator::Evade {
            skill_override,
            reveal_clause,
            on_success,
        } => {
            // Bound by `step_designated` before this runs, and `can_perform`
            // rejected an empty candidate list pre-cost, so `None` is a
            // state-shape violation.
            let Some(enemy_id) = eval_ctx.chosen_enemy() else {
                return EngineOutcome::Rejected {
                    reason: "Evade: no engaged enemy chosen".into(),
                };
            };
            actions::evade::perform(
                cx,
                eval_ctx.controller,
                enemy_id,
                EvadeModification {
                    skill_override: *skill_override,
                    reveal_clause: reveal_clause.clone(),
                    on_success: on_success.as_deref().cloned(),
                },
                Some(eval_ctx),
            )
        }
        // Unreachable through the activation and play paths: `can_perform`
        // rejects it pre-cost, since no implemented card prints one. One helper
        // owns the rejection, so the two sites share a wording. TODO(#1059):
        // perform a designated Move.
        ActionDesignator::Move => EngineOutcome::Rejected {
            reason: actions::designated_unimplemented_move(),
        },
    }
}

/// The **Fight** arm of [`perform_designated`]: run the shared Fight primary
/// against the grounded target, testing `skill_override` if the card prints one
/// and carrying its `reveal_clause` onto the test.
///
/// Neither expression is evaluated here. `combat_modifier` travels into the
/// test as an unevaluated [`IntExpr`] so the row it becomes is recalculated at
/// every read (ADR 0005); `extra_damage` rides the Fight follow-up to RR ST.7,
/// where the attack's damage is determined against the test's success margin
/// (Switchblade 01044) and the board as it then stands (Machete 01020).
fn perform_designated_fight(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    combat_modifier: &IntExpr,
    extra_damage: &IntExpr,
    skill_override: Option<SkillKind>,
    reveal_clause: Option<&RevealClause>,
) -> EngineOutcome {
    // Bound by `step_designated` before this runs, and `can_perform` rejected
    // an empty candidate list pre-cost, so `None` is a state-shape violation.
    let Some(enemy_id) = eval_ctx.chosen_enemy() else {
        return EngineOutcome::Rejected {
            reason: "Fight: no co-located enemy chosen".into(),
        };
    };
    // `enemy_id` came from `enemies_in_scope` over this same map, so it is
    // present; its absence is a state-corruption invariant violation.
    assert!(
        cx.state.enemies.contains_key(&enemy_id),
        "Fight chosen_enemy returned an id absent from state.enemies",
    );
    actions::fight::perform(
        cx,
        eval_ctx.controller,
        enemy_id,
        FightModification {
            combat_modifier: Some(combat_modifier.clone()),
            extra_damage: Some(extra_damage.clone()),
            skill_override,
            reveal_clause: reveal_clause.cloned(),
        },
        Some(eval_ctx),
    )
}

/// Re-push a suspended `Leaf` carrying the `prompt` it asks, so resume re-steps
/// it with `ctx.chosen_option` set, and suspend on it. The frame *is* the
/// prompt, and the prompt table reads what it asks off the frame.
pub(crate) fn suspend_leaf_in_place(
    cx: &mut Cx,
    effect: &Effect,
    ctx: EvalContext,
    prompt: EffectPrompt,
) -> EngineOutcome {
    cx.state
        .continuations
        .push(Continuation::Effect(EffectFrame::Leaf {
            effect: Box::new(effect.clone()),
            ctx,
            prompt: Some(prompt),
        }));
    prompt::suspend(cx.state, cx.cards)
}

/// Whether the effect the running [`Leaf`](EffectFrame::Leaf) is part of has
/// anything left to resolve after it. Read with that leaf already off the
/// stack: what is left sits on the effect frames down to the
/// [`EffectBaseFrame`] beneath them.
fn ability_has_more_to_do(state: &GameState) -> bool {
    state
        .continuations
        .iter()
        .rev()
        .map_while(|frame| match frame {
            Continuation::Effect(frame) => Some(frame),
            _ => None,
        })
        .any(|frame| match frame {
            EffectFrame::Seq { effects, next, .. } => *next < effects.len(),
            EffectFrame::ForEach { targets, next, .. } => targets[*next..]
                .iter()
                .any(|target| still_targetable(state, *target)),
            EffectFrame::Leaf { .. } | EffectFrame::Designated { .. } => true,
        })
}

/// Evaluate one non-control effect node (the [`EffectFrame::Leaf`]
/// step). Grounds any `*::Chosen` or `EnemyTarget::Nearest` target, then
/// dispatches: a terminal effect runs; `If` pushes its chosen branch;
/// `ChooseOne`/`SearchDeck`/`DrawEncounterCard`/`Native` push a branch or
/// **suspend in place** (re-pushing this `Leaf` so resume re-steps it with
/// `ctx.chosen_option` set). Control nodes (`Seq`) are normally routed to
/// their own frames by [`frame_of`]; if one reaches here it is pushed as its
/// frame. The `Leaf` itself was already popped by the caller.
#[expect(
    clippy::too_many_lines,
    reason = "one exhaustive match arm per `Effect` variant"
)]
fn step_leaf(cx: &mut Cx, effect: &Effect, eval_ctx: EvalContext) -> EngineOutcome {
    // Ground any `Chosen` or `Nearest` target this node carries before running it. On a 2+
    // candidate suspension, re-push this Leaf (the prompt) and surface the
    // AwaitingInput; resume re-steps with `chosen_option` set.
    let eval_ctx = match ground_chosen_targets(cx, effect, &eval_ctx) {
        Ok(ctx) => ctx,
        Err(Unbound::Stop(outcome)) => return outcome,
        Err(Unbound::Ask(prompt)) => return suspend_leaf_in_place(cx, effect, eval_ctx, prompt),
    };
    match effect {
        Effect::GainResources { target, amount } => gain_resources(cx, &eval_ctx, *target, *amount),
        Effect::GainClues { target, amount } => gain_clues(cx, &eval_ctx, *target, *amount),
        Effect::PlaceClues { count } => {
            let n = eval_count(cx.state, cx.cards, &eval_ctx, count);
            clues::place(cx, eval_ctx.controller, n);
            EngineOutcome::Done
        }
        Effect::SpendClues(count) => {
            // All or nothing: short of `count`, nothing is spent.
            clues::spend(cx, eval_ctx.controller, *count);
            EngineOutcome::Done
        }
        Effect::GainSurge => gain_surge(cx),
        Effect::DiscoverClue { from, count } => discover_clue(cx, &eval_ctx, *from, *count),
        Effect::Deal {
            kind,
            target,
            amount,
            direct,
        } => {
            let n = eval_count(cx.state, cx.cards, &eval_ctx, amount);
            let harm = match kind {
                HarmKind::Damage => HarmAmount::new(n, 0),
                HarmKind::Horror => HarmAmount::new(0, n),
            };
            deal_effect(cx, &eval_ctx, *target, harm, *direct)
        }
        Effect::DealDamageAndHorror {
            target,
            damage,
            horror,
        } => {
            let harm = HarmAmount::new(*damage, *horror);
            deal_effect(cx, &eval_ctx, *target, harm, false)
        }
        Effect::DealDamageToEnemy { target, amount } => {
            deal_damage_to_enemy_effect(cx, &eval_ctx, target, *amount)
        }
        Effect::Disengage { target } => with_target_enemy(cx, &eval_ctx, target, |cx, enemy| {
            engagement::disengage_from(cx, enemy, eval_ctx.controller);
        }),
        Effect::AddEnemyToVictoryDisplay { target } => {
            with_target_enemy(cx, &eval_ctx, target, add_to_victory_display)
        }
        Effect::MoveToLocation(scope) => move_to_location(cx, eval_ctx, scope, effect),
        // The shared evade exit, which queues the coordinator-owned
        // `EnemyEvaded` (ADR 0003), with no work after it.
        Effect::AutoEvade { target } => with_target_enemy(cx, &eval_ctx, target, |cx, enemy| {
            actions::evade::evade_enemy(cx, eval_ctx.controller, enemy);
        }),
        Effect::Heal {
            kind,
            target,
            count,
        } => heal_effect(cx, &eval_ctx, *kind, *target, *count),
        Effect::HealEnemy { target, amount } => heal_enemy_effect(cx, &eval_ctx, target, *amount),
        Effect::Seq(_) => {
            cx.state
                .continuations
                .push(Continuation::Effect(frame_of(effect, eval_ctx)));
            EngineOutcome::Done
        }
        Effect::Modify { stat, delta, scope } => modify(cx, &eval_ctx, *stat, *delta, *scope),
        Effect::AutoResolve { determination } => auto_resolve(cx, &eval_ctx, *determination),
        Effect::If {
            condition,
            then,
            else_,
        } => {
            if eval_condition(cx.state, cx.cards, &eval_ctx, condition) {
                cx.state
                    .continuations
                    .push(Continuation::Effect(frame_of(then, eval_ctx)));
            } else if let Some(else_branch) = else_ {
                cx.state
                    .continuations
                    .push(Continuation::Effect(frame_of(else_branch, eval_ctx)));
            }
            EngineOutcome::Done
        }
        Effect::ForEach { targets, body } => {
            start_for_each(cx, targets, body, eval_ctx);
            EngineOutcome::Done
        }
        Effect::ChooseOne(branches) => step_choose_one(cx, branches, eval_ctx, effect),
        Effect::ChooseInvestigator { scope, then } => {
            step_choose_investigator(cx, *scope, then, eval_ctx, effect)
        }
        Effect::AdvanceCurrentAct => apply_advance_current_act(cx),
        Effect::ReachResolution(n) => apply_reach_resolution(cx, *n),
        Effect::PlaceDoom { count, target } => apply_place_doom(cx, &eval_ctx, count, target),
        Effect::Native { tag } => step_native(cx, tag, &eval_ctx, effect),
        Effect::SkillTest { .. } if cx.state.has_skill_test_in_flight() => {
            // TODO(#1816): the rest of an ability waits along with its test.
            // Resolving it now would put it before the test it follows.
            if ability_has_more_to_do(cx.state) {
                return EngineOutcome::Rejected {
                    reason: "This ability starts a skill test during another skill test and does \
                             more after it, which is not supported."
                        .into(),
                };
            }
            skill_test::wait_to_start(cx, effect, eval_ctx)
        }
        Effect::SkillTest {
            skill,
            difficulty,
            on_success,
            on_fail,
        } => skill_test::start_skill_test(
            cx,
            eval_ctx.controller,
            SkillTestSpec::Plain {
                skill: *skill,
                // A Revelation skill test takes its difficulty as printed:
                // the number is a base value on the card, not a snapshot of
                // anything on the board.
                difficulty: i8::try_from(*difficulty).unwrap_or(i8::MAX),
                on_success: on_success.as_ref().map(|b| (**b).clone()),
                on_fail: on_fail.as_ref().map(|b| (**b).clone()),
                // The one binding that crosses the test: a pick kept by an
                // enclosing `ChooseInvestigator` ("that investigator").
                kept_investigator: eval_ctx.kept_investigator(),
            },
            Some(&eval_ctx),
        ),
        Effect::DiscardSelf => discard_self(cx, &eval_ctx),
        Effect::AfterThisTest(body) => skill_test::delay_until_after_this_test(cx, body, eval_ctx),
        Effect::Cancel => cancel_current_impact(cx),
        Effect::RevealChaosToken => skill_test::reveal_new_token(cx),
        Effect::PutIntoThreatArea {
            code,
            clues,
            horror,
        } => {
            // The card going into play is the one being revealed, so its owner
            // is whoever owns the revealed card.
            let Some(owner) = eval_ctx.revealed_card_owner() else {
                return EngineOutcome::Rejected {
                    reason: format!(
                        "PutIntoThreatArea ({code}) resolved outside a Revelation: no owner \
                         for the card entering play"
                    )
                    .into(),
                };
            };
            // A card with a slot symbol makes room first, which can suspend on
            // the make-room prompt.
            threat_area::put_into_threat_area(
                cx,
                eval_ctx.controller,
                code.clone(),
                owner,
                *clues,
                *horror,
            )
        }
        Effect::TakeControl { code } => dispatch::take_control(cx, eval_ctx.controller, code),
        Effect::GainAdditionalAction { restriction } => {
            take::gain_additional_action(cx, eval_ctx.controller, restriction.clone());
            EngineOutcome::Done
        }
        Effect::LoseActions(count) => {
            take::lose_actions(cx, eval_ctx.controller, *count);
            EngineOutcome::Done
        }
        Effect::BoostAttackDamage(amount) => boost_attack_damage_effect(cx, *amount),
        Effect::DiscoverAdditionalClues(amount) => discover_additional_clues_effect(cx, *amount),
        Effect::DrawCards { target, count } => draw_cards_effect(cx, &eval_ctx, *target, count),
        Effect::SearchDeck {
            target,
            scope,
            filter,
        } => apply_search_deck(cx, eval_ctx, *target, *scope, filter.as_ref(), effect),
        Effect::DrawEncounterCard { source } => {
            apply_draw_encounter_card(cx, eval_ctx, source, effect)
        }
        Effect::AttachSelfToLocation => apply_attach_self_to_location(cx),
    }
}

/// The [`Effect::ChooseOne`] step: auto-resolve / pick the branch (re-stepped
/// with `ctx.chosen_option` after a resume), or **suspend in place** by
/// re-pushing `node` as a `Leaf` and returning the prompt. No replay.
///
/// The offered branches are the **live** ones — those
/// [`effect_can_change_state`] cannot prove inert. RR "Ability" reads
/// per mode: *"A triggered ability can only be initiated if its effect has the
/// potential to change the game state"*, and RR "Target" makes a target with
/// nothing to change ineligible, so First Aid 01019's *"Heal 1 damage or horror
/// from an investigator at your location"* offers only the damage mode to a
/// party carrying no horror. Without the filter the controller could pick the
/// dead mode and spend the action and the supply on a sub-effect that skips.
/// The ability-level gate `effect_can_change_state` applies to a `ChooseOne`
/// with *any-branch* semantics, which is why the ability initiates while one of
/// its modes is dead.
///
/// `OptionId` is an index into the **filtered** list, and resume re-derives it
/// from the same read-only predicate before the branch mutates
/// anything, so replay is unaffected.
///
/// **Each option is offered under its branch's own label, anchored to the card
/// the effect is printed on**. The label comes from
/// [`ChoiceBranch::label`](card_dsl::dsl::ChoiceBranch::label) — authored from the
/// printed text — and the anchor from [`EvalContext::ability_source`], mapped
/// through the one `AbilitySource → OptionTarget` map. A dispatch site that
/// does not know its
/// ability source leaves the options un-anchored, which renders them in the
/// prompt banner exactly as every `ChooseOne` did before.
///
/// **This is the one construction site that raises a
/// [`Decision`](crate::engine::PromptNature::Decision)** (ADR 0015): its options
/// are alternatives printed on one card, so the anchor records *where the text
/// is printed* rather than *what is being selected*, and a host presents the
/// branches the moment they arise instead of behind a click on that card. The
/// other `PickSingle` sites keep the `Selection` default, which is the status
/// quo. The engine names the nature and never the presentation.
///
/// **The anchor is liveness-checked, because this one is a snapshot.**
/// `ability_source` is fixed when the ability is activated, but this prompt is
/// built after the costs are paid and after the `AoO` loop — so the source may
/// have left play in between. First Aid 01019 spending its *last* supply is the
/// case that bites: the depletion-discard fires during cost payment, and the
/// damage-or-horror prompt then anchored to a card in the discard pile, which no
/// board surface renders and no player could answer (ADR 0011 makes that a
/// deadlock, not a misplacement). [`OptionTarget::for_live_source`] degrades the
/// anchor to `None` in that case and the banner takes it. The ability itself
/// still resolves — RR Appendix I, *"the sequence does not stop from completing
/// if that card leaves play during the sequence"*.
///
/// **Filtered-to-empty is a skip, not a reject** — the convention
/// [`ground_investigator_choice`] established for the same reason. An
/// activation cannot reach here with every mode dead (the initiation gate
/// proved one live), but a `ChooseOne` nested under a `SkillTest` can: the test
/// has already resolved, and rejecting would unwind it, chaos draw included. A
/// `ChooseOne` with **no branches at all** still rejects — that is a malformed
/// effect, not a board state.
fn step_choose_one(
    cx: &mut Cx,
    branches: &[ChoiceBranch],
    eval_ctx: EvalContext,
    node: &Effect,
) -> EngineOutcome {
    let live: Vec<usize> = branches
        .iter()
        .enumerate()
        .filter(|(_, branch)| {
            effect_can_change_state(cx.state, cx.cards, &eval_ctx, &branch.effect)
        })
        .map(|(i, _)| i)
        .collect();
    if live.is_empty() && !branches.is_empty() {
        return EngineOutcome::Done;
    }
    let push_branch = |cx: &mut Cx, i: usize| {
        cx.state
            .continuations
            .push(Continuation::Effect(frame_of(&branches[i].effect, {
                let mut ctx = eval_ctx.clone();
                ctx.set_chosen_option(None);
                ctx
            })));
        EngineOutcome::Done
    };
    match choice::resolve_choice_count(live.len(), cx.state.interactive_acknowledge) {
        ChoiceResolution::Empty => EngineOutcome::Rejected {
            reason: "Effect::ChooseOne with no branches".into(),
        },
        ChoiceResolution::Auto(i) => push_branch(cx, live[i]),
        ChoiceResolution::Suspend => {
            if let Some(OptionId(i)) = eval_ctx.chosen_option() {
                let Some(&branch) = live.get(i as usize) else {
                    return EngineOutcome::Rejected {
                        reason: format!("ChooseOne pick {i} out of range (0..{})", live.len())
                            .into(),
                    };
                };
                push_branch(cx, branch)
            } else {
                let anchor = eval_ctx
                    .ability_source
                    .and_then(|s| OptionTarget::for_live_source(s, cx.state));
                let labels = live.iter().map(|&i| branches[i].label.clone()).collect();
                let prompt = choice::decision_prompt("Choose one", labels, anchor);
                suspend_leaf_in_place(cx, node, eval_ctx, prompt)
            }
        }
    }
}

/// The [`Effect::ChooseInvestigator`] step: pick one investigator in `scope`,
/// keep the pick, and push `then` with it bound
/// ([`EvalContext::kept_investigator`]).
///
/// The candidates are [`investigator_candidates`], with no eligibility filter
/// of the pick's own: RR *Target* bars a card *"if the resolution of that
/// ability's effect could not change the target's state"*, and that is a
/// question about `then`, which the initiation gate asks of the whole effect
/// ([`effect_can_change_state`]). The pick follows the grounded-choice
/// convention: no candidate rejects, one binds (or, under
/// [`interactive_acknowledge`](crate::state::GameState::interactive_acknowledge),
/// surfaces as a one-option pick), and two or more suspend this leaf in place
/// on a selection anchored on each investigator card.
///
/// The leaf's pick index is cleared before `then` is pushed, so a native first
/// in `then` does not read it as its own pick. The kept investigator rides in
/// every frame `then` pushes, since each frame parks its whole context, so it
/// survives a suspend anywhere inside `then`. A skill test in `then` carries
/// it across ST.7 too
/// ([`InFlightSkillTest::kept_investigator`](crate::state::InFlightSkillTest::kept_investigator)).
/// It is kept apart from the `*::Chosen` picks, so a `Chosen` target nested in
/// `then` still grounds as its own choice.
fn step_choose_investigator(
    cx: &mut Cx,
    scope: LocationSet,
    then: &Effect,
    eval_ctx: EvalContext,
    node: &Effect,
) -> EngineOutcome {
    let candidates = investigator_candidates(cx.state, eval_ctx.controller, scope);
    let picked = pick_investigator(
        cx,
        &eval_ctx,
        &candidates,
        "ChooseInvestigator: no investigator in scope",
        EvalContext::set_kept_investigator,
    );
    let ctx = match picked {
        Ok(ctx) => ctx,
        Err(Unbound::Stop(outcome)) => return outcome,
        Err(Unbound::Ask(prompt)) => return suspend_leaf_in_place(cx, node, eval_ctx, prompt),
    };
    cx.state
        .continuations
        .push(Continuation::Effect(frame_of(then, ctx)));
    EngineOutcome::Done
}

/// The [`Effect::MoveToLocation`] step: move the controller to one of the
/// [`movement::legal_destinations`]. Several suspend this leaf in place on a
/// selection anchored on each location. A lone one is taken without a prompt,
/// interactive play included. With none, the effect resolves and nothing moves.
fn move_to_location(
    cx: &mut Cx,
    eval_ctx: EvalContext,
    scope: &LocationScope,
    node: &Effect,
) -> EngineOutcome {
    let investigator = eval_ctx.controller;
    let candidates = movement::legal_destinations(cx.state, cx.cards, investigator, scope);
    let grounded = choice::resolve_choice_among_several(
        cx.state,
        cx.cards,
        &eval_ctx,
        &candidates,
        "Choose a location to move to",
        |id| OptionTarget::Location(*id),
    );
    match grounded {
        Grounded::Picked(destination) => {
            actions::r#move::move_by_effect(cx, investigator, destination)
        }
        Grounded::Empty => EngineOutcome::Done,
        Grounded::Suspend(suspension) => match suspension.into_prompt() {
            Ok(prompt) => suspend_leaf_in_place(cx, node, eval_ctx, prompt),
            Err(rejected) => rejected,
        },
    }
}

/// The [`Effect::Native`] step: dispatch to the card-local handler (threading
/// `ctx.chosen_option` so a resumed native receives its pick). If the native
/// suspends for a choice, [`NativeCx::suspend`] **suspends in place** (re-pushes
/// `node` so resume re-invokes the native with the pick). The native must choose *before* any
/// side effect (standalone contract) so re-invocation is idempotent up to the
/// suspension — no double-apply.
///
/// The contract is enforced in every build: the native gets a fresh
/// [`NativeCx`], which notes any exit call, and a native that suspends after
/// one is `Rejected`. So is one that read the game after an exit left work
/// pending. The apply's snapshot rollback then undoes its writes. Otherwise
/// the exits it called after that work are parked beneath it as the native's
/// tail (ADR 0020).
fn step_native(cx: &mut Cx, tag: &str, eval_ctx: &EvalContext, node: &Effect) -> EngineOutcome {
    let Some(f) = cx.cards.native_effect_for(tag) else {
        return EngineOutcome::Rejected {
            reason: format!("Native effect {tag:?}: no handler registered").into(),
        };
    };
    let mut native_cx = NativeCx::for_native(
        Cx {
            state: &mut *cx.state,
            events: &mut *cx.events,
            cards: cx.cards,
            scenario: cx.scenario,
        },
        node,
        eval_ctx.clone(),
    );
    let outcome = f(&mut native_cx, eval_ctx);
    let written = native_cx.written();
    let suspended = native_cx.suspended();
    if native_cx.read_after_deferral() {
        return EngineOutcome::Rejected {
            reason: format!(
                "Native effect {tag:?} read the game after one of its exits left work \
                 pending; the board it read is not yet the board that work will leave"
            )
            .into(),
        };
    }
    native_cx.park_tail();
    if matches!(outcome, EngineOutcome::AwaitingInput { .. }) {
        if written {
            return EngineOutcome::Rejected {
                reason: format!(
                    "Native effect {tag:?} changed the game and then suspended for a choice; \
                     a native must choose before it writes, since resuming re-runs it"
                )
                .into(),
            };
        }
        // No exit suspends, so a native's `AwaitingInput` is its own
        // `NativeCx::suspend`, which re-pushed this node as the prompt.
        if !suspended {
            return EngineOutcome::Rejected {
                reason: format!(
                    "Native effect {tag:?} suspended without asking through NativeCx::suspend"
                )
                .into(),
            };
        }
    }
    outcome
}

/// Resolve [`Effect::DrawCards`]: draw `count` cards for the resolved
/// target investigator via the engine's `draw_with_deckout` helper —
/// the same empty-deck path the Draw action and Upkeep step 4.4 use, so
/// a card-effect draw on an empty deck reshuffles the discard, completes
/// the draw, and takes 1 horror on completion. `count` is evaluated
/// as the effect resolves; one of 0 or below is a clean no-op (no target
/// resolution, no event).
fn draw_cards_effect(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    target: InvestigatorTarget,
    count: &IntExpr,
) -> EngineOutcome {
    let count = eval_count(cx.state, cx.cards, eval_ctx, count);
    if count == 0 {
        return EngineOutcome::Done;
    }
    let target_id = match resolve_investigator_target(cx.state, eval_ctx, target) {
        Ok(id) => id,
        Err(reason) => {
            return EngineOutcome::Rejected {
                reason: reason.into(),
            }
        }
    };
    if !cx.state.investigators.contains_key(&target_id) {
        return EngineOutcome::Rejected {
            reason: format!("DrawCards: investigator {target_id:?} is not in the state").into(),
        };
    }
    cards::draw_with_deckout(cx, target_id, count)
}

/// Resolve [`Effect::SearchDeck`]: the resolved investigator looks at a deck
/// region (`scope`) ∩ `filter`, takes one eligible card to hand (Rules
/// Reference p.18: obligated if any exist; 0 ⇒ find nothing), then shuffles
/// the deck. The select is a pick among cards in a deck, so it goes through
/// [`choice::resolve_card_choice`], as a native's would: each card anchored by
/// its deck position, and the prompt by the searched area, the top N
/// ([`OptionTarget::SearchedTopOfDeck`]) or the whole deck
/// ([`OptionTarget::PlayerDeck`]). A `Chosen` target is
/// already bound by [`ground_chosen_targets`]; the take + shuffle are the only
/// mutations and run after the pick resolves. A weakness taken then resolves
/// as if drawn ([`cards::queue_entering_weaknesses`]), last.
fn apply_search_deck(
    cx: &mut Cx,
    eval_ctx: EvalContext,
    target: InvestigatorTarget,
    scope: SearchScope,
    filter: Option<&CardFilter>,
    node: &Effect,
) -> EngineOutcome {
    // 1. Whose deck. `Chosen` is bound by ground_chosen_targets; You/Active
    //    resolve directly.
    let who = match resolve_investigator_target(cx.state, &eval_ctx, target) {
        Ok(id) => id,
        Err(reason) => {
            return EngineOutcome::Rejected {
                reason: reason.into(),
            }
        }
    };
    let Some(inv) = cx.state.investigators.get(&who) else {
        return EngineOutcome::Rejected {
            reason: format!("SearchDeck: investigator {who:?} is not in the state").into(),
        };
    };

    // 2. Enumerate eligible (deck-index, code) in deck order — deterministic,
    //    so OptionId indices replay across suspend/resume (the deck is not
    //    mutated until step 4).
    let region = match scope {
        SearchScope::Top(n) => usize::from(n).min(inv.deck.len()),
        SearchScope::EntireDeck => inv.deck.len(),
    };
    let eligible: Vec<(usize, CardCode)> = inv.deck[..region]
        .iter()
        .enumerate()
        .filter(|(_, code)| match filter {
            None => true,
            Some(f) => card_registry::card_matches(cx.cards, code, f),
        })
        .map(|(i, code)| (i, code.clone()))
        .collect();

    // 3. Choice convention — but 0 ⇒ find nothing (not reject). Each card is
    //    anchored by its deck position, and the prompt by the searched area:
    //    the region, which is already cut to the cards the deck holds.
    let anchors: Vec<OptionTarget> = eligible
        .iter()
        .map(|(i, _)| OptionTarget::DeckCard {
            investigator: who,
            index: DeckIndex::new(*i),
        })
        .collect();
    let area = match scope {
        SearchScope::Top(_) => OptionTarget::SearchedTopOfDeck {
            investigator: who,
            count: u8::try_from(region).expect("a top-N region is at most N, a u8"),
        },
        SearchScope::EntireDeck => OptionTarget::PlayerDeck(who),
    };
    let chosen_deck_index: Option<usize> = match choice::resolve_card_choice(
        cx.state,
        cx.cards,
        &eval_ctx,
        &anchors,
        area,
        // The searcher answers (`glossary/Search.md`: "that player is
        // permitted to look at all of the cards in the searched area"), who is
        // not the controller when Old Book of Lore 01031 chooses another
        // investigator.
        Answerer::Investigator(who),
        "Search: choose a card to take",
    ) {
        Grounded::Empty => None,
        Grounded::Picked(i) => Some(eligible[i].0),
        Grounded::Suspend(suspension) => {
            return match suspension.into_prompt() {
                Ok(prompt) => suspend_leaf_in_place(cx, node, eval_ctx, prompt),
                Err(rejected) => rejected,
            };
        }
    };

    // 4. Take chosen → hand.
    let taken_hand_index = chosen_deck_index.map(|idx| {
        let inv = cx.state.investigators.get_mut(&who).expect("checked above");
        let code = inv.deck.remove(idx);
        inv.hand.push(code.clone());
        cx.events.push(Event::CardSearchedToHand {
            investigator: who,
            code,
        });
        inv.hand.len() - 1
    });

    // 5. Shuffle (RR p.18 entire-deck mandatory; Old Book "shuffles the
    //    remaining cards into his or her deck"). RNG-replayable; no-op on <2
    //    cards.
    cards::shuffle_player_deck(cx, who);

    // 6. A weakness that entered hand resolves as if just drawn
    //    (`glossary/Weakness.md`; The Necronomicon 01009's ruling). Tail
    //    position: it is queued last, so it resolves after the search has
    //    finished shuffling. The card taken is the hand's last, so it is the
    //    only one scanned.
    if let Some(hand_index) = taken_hand_index {
        cards::queue_entering_weaknesses(cx, who, hand_index);
    }
    EngineOutcome::Done
}

/// Resolve [`Effect::DrawEncounterCard`]: take a card from `source`, then have
/// the controller draw it. Its resolution is left on the stack, so an enclosing
/// `Seq` steps on only once the card has resolved in full.
fn apply_draw_encounter_card(
    cx: &mut Cx,
    eval_ctx: EvalContext,
    source: &EncounterDrawSource,
    node: &Effect,
) -> EngineOutcome {
    let drawer = eval_ctx.controller;
    match source {
        EncounterDrawSource::TopOfDeck => {
            encounter::draw_encounter_card(cx, drawer, SurgeChain::START)
        }
        EncounterDrawSource::SearchDeckAndDiscard(filter) => {
            let found = match pick_searched_encounter_card(cx, &eval_ctx, filter) {
                Grounded::Picked(found) => Some(found),
                Grounded::Empty => None,
                Grounded::Suspend(suspension) => {
                    return match suspension.into_prompt() {
                        Ok(prompt) => suspend_leaf_in_place(cx, node, eval_ctx, prompt),
                        Err(rejected) => rejected,
                    };
                }
            };
            let taken = found.map(|card| match card {
                OptionTarget::EncounterDeckCard { index } => cx
                    .state
                    .encounter_deck
                    .remove(index.to_usize())
                    .expect("apply_draw_encounter_card: the card found is in the deck"),
                OptionTarget::EncounterDiscardCard { index } => {
                    cx.state.encounter_discard.remove(index.to_usize())
                }
                other => unreachable!(
                    "apply_draw_encounter_card: a search of the encounter piles offers only their \
                     cards, got {other:?}"
                ),
            });
            // `glossary/Search.md`: "If an effect searches an entire deck, the
            // deck must be shuffled upon completion of the search."
            encounter::shuffle_encounter_deck(cx);
            match taken {
                Some(code) => {
                    encounter::resolve_encounter_deck_card(cx, drawer, code, SurgeChain::START)
                }
                None => EngineOutcome::Done,
            }
        }
    }
}

/// Have the controller pick a card passing `filter` from the encounter deck and
/// the encounter discard pile, each different card offered once per pile: the
/// copy nearest its top. The deck's come first, and each pile's from its top.
/// Gives the picked card's anchor, which says where in which pile it is.
fn pick_searched_encounter_card(
    cx: &Cx,
    eval_ctx: &EvalContext,
    filter: &CardFilter,
) -> Grounded<OptionTarget> {
    let eligible = |code: &CardCode| card_registry::card_matches(cx.cards, code, filter);
    let in_deck = first_of_each_code(cx.state.encounter_deck.iter().enumerate(), eligible);
    let in_discard = first_of_each_code(
        cx.state.encounter_discard.iter().enumerate().rev(),
        eligible,
    );
    let deck_anchors = in_deck
        .into_iter()
        .map(|index| OptionTarget::EncounterDeckCard {
            index: DeckIndex::new(index),
        });
    let discard_anchors = in_discard
        .into_iter()
        .map(|index| OptionTarget::EncounterDiscardCard {
            index: DiscardIndex::new(index),
        });
    let anchors: Vec<OptionTarget> = deck_anchors.chain(discard_anchors).collect();
    match choice::resolve_card_choice(
        cx.state,
        cx.cards,
        eval_ctx,
        &anchors,
        OptionTarget::SearchedEncounterDeckAndDiscard,
        Answerer::Controller,
        "Search: choose a card to draw",
    ) {
        Grounded::Picked(i) => Grounded::Picked(anchors[i].clone()),
        Grounded::Empty => Grounded::Empty,
        Grounded::Suspend(suspension) => Grounded::Suspend(suspension),
    }
}

/// The index of the first copy of each different `eligible` card in `pile`, in
/// its order.
fn first_of_each_code<'a>(
    pile: impl Iterator<Item = (usize, &'a CardCode)>,
    eligible: impl Fn(&CardCode) -> bool,
) -> Vec<usize> {
    let mut seen = BTreeSet::new();
    pile.filter(|(_, code)| eligible(code) && seen.insert(*code))
        .map(|(index, _)| index)
        .collect()
}

/// Resolve [`Effect::AttachSelfToLocation`]: the currently-playing event
/// attaches itself to its controller's current location.
///
/// "*This* card" is the one on the **nearest enclosing**
/// [`PlayFromHand`](crate::state::Continuation::PlayFromHand) frame — the play
/// this effect is running inside. Reading the innermost frame rather than a
/// global slot is what makes the answer right when plays nest. The card is
/// **taken** off that frame, so its disposal does not also discard it — one card,
/// no duplicate. Rejects if no play is in progress or the controller is between
/// locations.
///
/// Only `PlayFromHand` frames are considered, and that is exact rather than
/// conservative: an `OnPlay`/`OnEvent` effect always runs above the
/// `PlayFromHand` frame `complete_play` pushed for it, so the nearest such frame
/// is always this effect's own play. The other frames that carry a card mid-play
/// ([`ActionResolution`](crate::state::Continuation::ActionResolution),
/// [`SlotDiscard`](crate::state::Continuation::SlotDiscard)) only ever sit
/// *below* it, and taking from one of those would strand a play that is still
/// going to run.
fn apply_attach_self_to_location(cx: &mut Cx) -> EngineOutcome {
    let Some((frame_idx, investigator)) =
        cx.state
            .continuations
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, frame)| match frame {
                Continuation::PlayFromHand(PlayFromHandFrame {
                    investigator,
                    card: Some(_),
                }) => Some((i, *investigator)),
                _ => None,
            })
    else {
        return EngineOutcome::Rejected {
            reason: "AttachSelfToLocation: no card is mid-play".into(),
        };
    };
    let Some(location) = cx
        .state
        .investigators
        .get(&investigator)
        .and_then(|i| i.current_location)
    else {
        return EngineOutcome::Rejected {
            reason: "AttachSelfToLocation: controller has no current location".into(),
        };
    };
    // Validated: take the card off its frame so it is re-homed, not discarded.
    let code = cx
        .state
        .continuations
        .frames_mut()
        .nth(frame_idx)
        .and_then(PlayFromHandFrame::downcast_mut)
        .and_then(|play| play.card.take())
        .expect("AttachSelfToLocation: the located frame still holds its card");
    threat_area::attach_to_location(cx, location, code, Owner::Investigator(investigator));
    EngineOutcome::Done
}

/// Add `amount` to the in-flight skill test's `bonus_attack_damage`
/// accumulator (Vicious Blow 01025). A no-op when there is no in-flight
/// test. The Fight follow-up is the only reader, so this is inert for
/// non-attack tests.
fn boost_attack_damage_effect(cx: &mut Cx, amount: u8) -> EngineOutcome {
    if let Some(test) = cx.state.current_skill_test_mut() {
        test.bonus_attack_damage = test.bonus_attack_damage.saturating_add(amount);
    }
    EngineOutcome::Done
}

/// Add `amount` to the in-flight skill test's `bonus_clues_discovered`
/// accumulator (Deduction 01039) — the clue-side twin of
/// [`boost_attack_damage_effect`]. A no-op when there is no in-flight test.
/// The Investigate follow-up is the only reader, and it *raises its single
/// discovery's count* rather than making a second discovery, so this is inert
/// for non-Investigate tests.
fn discover_additional_clues_effect(cx: &mut Cx, amount: u8) -> EngineOutcome {
    if let Some(test) = cx.state.current_skill_test_mut() {
        test.bonus_clues_discovered = test.bonus_clues_discovered.saturating_add(amount);
    }
    EngineOutcome::Done
}

/// Resolve [`Effect::DiscardSelf`]: discard the source from play through
/// [`board::discard_from_play`], wherever it sits, which files it by its
/// **owner** — Barricade 01038 to the player who played it, whoever's leaving
/// fired it, Obscuring Fog 01168 to the encounter discard, and Mob
/// Enforcer 01101, an enemy, to its bearer's discard. The source is
/// the in-play instance ([`EvalContext::source_instance`]) or an enemy
/// ([`AbilitySource::Enemy`]); an enemy discarded this way is not defeated, so
/// no [`Event::EnemyDefeated`](crate::event::Event::EnemyDefeated) is logged.
///
/// A source that has left play is discarded no further, and nothing is
/// announced. `glossary/Delayed_Effects.md`: *"A delayed effect affects all
/// specified entities that are in the specified game area and eligible at the
/// time the delayed effect resolves."* So Baseball Bat 01074, already gone when
/// its attack ends, stays where it went.
///
/// Rejects loudly if there is no such source, or it cannot leave play right now
/// (`glossary/Cannot.md`: *"The word "cannot" is absolute, and cannot be
/// countermanded by other abilities."*).
fn discard_self(cx: &mut Cx, eval_ctx: &EvalContext) -> EngineOutcome {
    let source: LeavingCard = match (eval_ctx.source_instance(), eval_ctx.ability_source) {
        (Some(instance), _) => instance.into(),
        (None, Some(AbilitySource::Enemy(enemy))) => enemy.into(),
        (None, _) => {
            return EngineOutcome::Rejected {
                reason: "DiscardSelf: no source instance or enemy in context".into(),
            };
        }
    };
    match board::discard_from_play(cx, source) {
        Ok(()) | Err(NotLeft::NotInPlay) => EngineOutcome::Done,
        Err(NotLeft::Refused) => EngineOutcome::Rejected {
            reason: format!("DiscardSelf: source {source:?} cannot leave play").into(),
        },
    }
}

/// Which side of the control split the card printed with `code` is on —
/// [`Condition::ControlStatus`]'s reader, and the one the grant sweep asks on
/// behalf of a recipient nobody controls.
///
/// Reads `cards_in_play` only. `glossary/Ownership_and_Control.md` splits the
/// two out-of-play cases — *"A player controls the cards located in his or her
/// out-of-play game areas"* against *"The scenario controls the cards in its
/// out-of-play game areas"* — and `glossary/In_Play_and_Out_of_Play.md` counts
/// *"each encounter card in a investigator's threat area **or at a location**"*
/// as in play. So an encounter card in a threat area sits in an investigator's
/// area while being the scenario's card, and a card put into play *at* a
/// location is under nobody's control at all. The Parlor's *"While Lita
/// Chantler is not controlled by a player"* is therefore true for as long as
/// Lita sits in `Location::cards_at_location`, and false the instant her Parley
/// moves her into a player's `cards_in_play`.
#[must_use]
pub(crate) fn card_control_status(state: &GameState, code: &CardCode) -> ControlStatus {
    let controlled = board::walk(state)
        .iter()
        .any(|card| matches!(card.placement, Placement::PlayArea(_)) && card.code() == code);
    if controlled {
        ControlStatus::ByAPlayer
    } else {
        ControlStatus::ByNoPlayer
    }
}

/// Resolve a [`Condition`] against the current state.
///
/// [`Condition::SkillTestKind`] with no skill test in flight is `false`:
/// "during a Fight test" doesn't hold when no test is happening.
///
/// A [`Condition::Native`] tag resolves in `reg`.
///
/// # Panics
///
/// Panics on a [`Condition::Native`] tag with no registered predicate. The
/// cards crate's `every_referenced_native_tag_resolves_in_its_own_namespace`
/// test proves every corpus tag is registered, so this is an engine
/// invariant rather than a content fault a played game can reach.
pub(crate) fn eval_condition(
    state: &GameState,
    reg: &CardRegistry,
    eval_ctx: &EvalContext,
    condition: &Condition,
) -> bool {
    match condition {
        // Board-global: it reads no "you", which is what lets the grant sweep
        // ask it on behalf of a recipient nobody controls (ADR 0014).
        Condition::ControlStatus { code, status } => card_control_status(state, code) == *status,
        Condition::SkillTestKind(kind) => {
            state.current_skill_test().is_some_and(|t| t.kind == *kind)
        }
        Condition::Compare {
            quantity,
            op,
            value,
        } => {
            let lhs = eval_quantity(state, reg, eval_ctx, quantity);
            let rhs = *value;
            match op {
                CmpOp::Eq => lhs == rhs,
                CmpOp::Lt => lhs < rhs,
                CmpOp::Le => lhs <= rhs,
                CmpOp::Gt => lhs > rhs,
                CmpOp::Ge => lhs >= rhs,
            }
        }
        Condition::Native { tag } => {
            let Some(predicate) = reg.native_condition_for(tag) else {
                unreachable!(
                    "eval_condition: Native condition {tag:?} must have a registered predicate, \
                     as every_referenced_native_tag_resolves_in_its_own_namespace proves for \
                     every corpus tag"
                )
            };
            predicate(state, reg, eval_ctx)
        }
    }
}

/// Resolve a [`Quantity`] against current state for the controller.
/// Always non-negative; returned as `i8` to compose in [`IntExpr`].
/// Used by [`IntExpr::Count`] and [`Condition::Compare`]. `cards` answers a
/// [`CardFilter`]'s trait and kind questions.
fn eval_quantity(
    state: &GameState,
    cards: &CardRegistry,
    eval_ctx: &EvalContext,
    q: &Quantity,
) -> i8 {
    let controller = eval_ctx.controller;
    let n: usize = match q {
        // Only the location's own `clues` count. Clues sitting on a *card* at
        // the location — Cover Up 01007's three, in the owner's threat area —
        // are not clues "at" that location, so they must not be swept in here.
        // `data/official-faq/Frequently_Asked_Questions.md`, asked about
        // exactly this pair (Cover Up under Roland's elder sign): *"No.
        // Generally speaking, cards (such as investigators, assets under your
        // control, enemies in your threat area, etc) are 'at' a location.
        // Clues are only 'at' a location if they are physically on that
        // location."* Guarded end-to-end by
        // `clues_on_a_threat_area_card_are_not_clues_at_the_location` in
        // `crates/cards/tests/integration/roland_elder_sign.rs`.
        Quantity::CluesAtControllerLocation => state
            .investigators
            .get(&controller)
            .and_then(|inv| inv.current_location)
            .and_then(|loc| state.locations.get(&loc))
            .map_or(0, |l| usize::from(l.clues)),
        Quantity::CluesOnController => state
            .investigators
            .get(&controller)
            .map_or(0, |inv| usize::from(inv.clues)),
        // `find_instance` reaches an investigator card too, so an elder sign
        // (sourced to the investigator card) reads the investigator's horror.
        Quantity::HorrorOnSource => eval_ctx
            .source_instance()
            .and_then(|id| board::find_instance(state, id))
            .map_or(0, |(card, _)| usize::from(card.accumulated_horror)),
        // On the other outcome (and outside a test) the margin reads 0. That
        // is right for every "by N or more" reader, since the clause cannot
        // fire, but wrong for "by exactly 0" and "by N or less": Book of Verse
        // 11005's *"If you succeed by exactly 0"* and Chemistry Set 10040's
        // *"succeed by exactly 0"* would fire on a failure. The exact-margin
        // cards (those two, Katana 10021, Correlate All Its Contents 11040) are
        // all outside the core corpus. TODO(#1084): read the outcome too.
        Quantity::SkillTestFailedBy => usize::from(eval_ctx.failed_by().unwrap_or(0)),
        Quantity::SkillTestSucceededBy => usize::from(eval_ctx.succeeded_by().unwrap_or(0)),
        // Play area and threat area only. `controlled_card_instances` would
        // also yield the investigator card, which no "for each <trait> you
        // control" card means to count.
        Quantity::ControlledCards(filter) => {
            state.investigators.get(&controller).map_or(0, |inv| {
                inv.play_and_threat_area()
                    .filter(|card| card_registry::card_matches(cards, &card.code, filter))
                    .count()
            })
        }
        Quantity::Enemies(scope) => combat::enemies_in_scope(state, cards, controller, scope).len(),
    };
    i8::try_from(n).unwrap_or(i8::MAX)
}

/// [`eval_int_expr`] as a count of things to deal, draw or place: a negative value is 0.
fn eval_count(
    state: &GameState,
    cards: &CardRegistry,
    eval_ctx: &EvalContext,
    expr: &IntExpr,
) -> u8 {
    u8::try_from(eval_int_expr(state, cards, eval_ctx, expr).max(0)).unwrap_or(u8::MAX)
}

/// Resolve an [`IntExpr`] against the current state for `controller`.
///
/// [`IntExpr::Cond`] evaluates its [`Condition`] through
/// [`eval_condition`]. An [`IntExpr::Native`] tag resolves in `cards`.
///
/// # Panics
///
/// Panics on an [`IntExpr::Native`] tag with no registered number, an engine
/// invariant for the reason [`eval_condition`] gives.
pub(crate) fn eval_int_expr(
    state: &GameState,
    cards: &CardRegistry,
    eval_ctx: &EvalContext,
    expr: &IntExpr,
) -> i8 {
    match expr {
        IntExpr::Lit(n) => *n,
        IntExpr::Cond {
            when,
            then,
            otherwise,
        } => {
            if eval_condition(state, cards, eval_ctx, when) {
                *then
            } else {
                *otherwise
            }
        }
        IntExpr::Count(q) => eval_quantity(state, cards, eval_ctx, q),
        IntExpr::Neg(expr) => eval_int_expr(state, cards, eval_ctx, expr).saturating_neg(),
        IntExpr::Native { tag } => {
            let Some(number) = cards.native_number_for(tag) else {
                unreachable!(
                    "eval_int_expr: Native number {tag:?} must have a registered fn, as \
                     every_referenced_native_tag_resolves_in_its_own_namespace proves for every \
                     corpus tag"
                )
            };
            number(state, cards, eval_ctx)
        }
    }
}

/// Apply an [`Effect::Modify`]: record it onto
/// [`GameState::recorded_modifiers`] as a [`RecordedModifier`] on the
/// controller.
///
/// This is where the card author's [`ModifierScope`] becomes the engine's
/// [`Lifetime`](crate::state::Lifetime), and therefore where a scope with
/// nothing to stamp is refused (see below). A [`ModifierScope::ThisSkillTest`]
/// row is stamped with the in-flight test's
/// [`SkillTestId`](crate::state::SkillTestId) and expired by that test's
/// teardown.
///
/// # A test-scoped modifier with no test
///
/// A buff bought "for this skill test" outside any test has no test to
/// attach to, so it is **rejected** rather than banked. Hyperawareness
/// 01034's *"\[fast\] Spend 1 resource: You get +1 \[intellect\] for this
/// skill test."* is usable at any player window and carries no per-round
/// limit (<https://arkhamdb.com/card/01034>: *"You can use \[fast\] fast
/// actions as many times as you want, as long as you can pay the cost; there
/// is no limit."*), so a row with no identity would surface an unexplained
/// bonus on whatever test came next, several actions or rounds later. The
/// activation paths never reach this rejection — the initiation gate
/// (`effect_can_change_state`) proves the effect inert outside a test and
/// keeps the menu from offering it — but a card whose `OnPlay` or forced
/// effect carries the scope still lands here.
fn modify(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    stat: Stat,
    delta: i8,
    scope: ModifierScope,
) -> EngineOutcome {
    match scope {
        ModifierScope::ThisSkillTest => {
            let Some(test) = cx.state.current_skill_test() else {
                return EngineOutcome::Rejected {
                    reason: format!(
                        "Modify with scope ThisSkillTest resolved with no skill test in flight: \
                         the modifier has no test to attach to, so it cannot be recorded. Stat = \
                         {stat:?}, delta = {delta}."
                    )
                    .into(),
                };
            };
            let lifetime = Lifetime::SkillTest(test.id);
            // "Your skill value for that test" names the test's skill, which
            // is fixed for the test, so it is resolved once, here (Lucky!
            // 01080).
            let stat = if stat == Stat::TestedSkill {
                modified_value::stat_for_skill(test.skill)
            } else {
                stat
            };
            cx.state.recorded_modifiers.push(
                RecordedModifier::new(
                    eval_ctx.controller,
                    stat,
                    // The DSL's `Modify` carries a literal delta, so every row
                    // written today is a `Lit`. The row is expression-valued
                    // regardless (ADR 0005): what is stored is evaluated at
                    // read time, not at push time.
                    IntExpr::Lit(delta),
                    lifetime,
                    eval_ctx.source_instance(),
                )
                .with_origin(eval_ctx.origin.clone()),
            );
            EngineOutcome::Done
        }
    }
}

/// Apply an [`Effect::AutoResolve`]: latch the in-flight test's
/// [`Determination`].
///
/// `data/rules-reference/rules/glossary/Automatic_Failure_Success.md`:
///
/// > Some card or token abilities may cause a skill test to automatically
/// > fail or to automatically succeed.
///
/// The determination is written as a
/// [`RecordedModifier`] row stamped with the
/// running test's [`SkillTestId`](crate::state::SkillTestId) — the same
/// population, the same identity check and the same teardown sweep the
/// `[auto_fail]` chaos token's row goes through, so a card-latched
/// determination is the one rule and not a second one. Precedence between a
/// simultaneous failure and success is resolved at *read* time, above the
/// fold, by
/// [`test_determination`](crate::engine::modified_value::test_determination):
/// this arm neither suppresses nor overwrites an existing row, so the answer
/// does not depend on the order two cards latched in (ADR 0007).
///
/// # No window list
///
/// The evaluator does not ask *when* the effect is resolving. The moment
/// comes from the declaring card's own trigger, exactly as
/// [`ModifierScope::ThisSkillTest`] does, and the snapshot's latch range is
/// wider than the rules' "before Step 3" skip clause: Possession 03340
/// latches on commit at ST.2, Delusory Evils 52065 reacts at ST.6.
///
/// # A determination with no test
///
/// **Rejected**, for want of a test identity to stamp — the structural
/// guard, not a defensive one. A determination banked with no test would
/// surface as an unexplained automatic result on whatever test came next,
/// which is the same failure mode a test-scoped `Modify` is refused for.
///
/// The row names the **performer**, not the effect's controller: the
/// determination belongs to the test, and a card may latch one on a test
/// another investigator is taking. `source` is the effect's own, so the
/// event and the row agree on it, and the row is named after the effect's
/// [`origin`](EvalContext::origin).
fn auto_resolve(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    determination: Determination,
) -> EngineOutcome {
    let Some(test) = cx.state.current_skill_test() else {
        return EngineOutcome::Rejected {
            reason: format!(
                "AutoResolve resolved with no skill test in flight: there is no test for the \
                 {determination:?} to attach to, so it cannot be recorded."
            )
            .into(),
        };
    };
    let (test_id, investigator) = (test.id, test.investigator);
    cx.state.recorded_modifiers.push(
        RecordedModifier::determination(
            investigator,
            determination,
            Lifetime::SkillTest(test_id),
            eval_ctx.source_instance(),
        )
        .with_origin(eval_ctx.origin.clone()),
    );
    cx.events.push(Event::SkillTestDeterminationLatched {
        investigator,
        determination,
        source: eval_ctx.source_instance(),
    });
    EngineOutcome::Done
}

// ---- leaf-effect implementations ------------------------------

fn gain_resources(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    target: InvestigatorTarget,
    amount: u8,
) -> EngineOutcome {
    if amount == 0 {
        // Zero-amount gain is a no-op: no state change, no event,
        // no target resolution. Matches DiscoverClue's zero-count
        // behavior and the rulebook intuition that "gain 0 resources"
        // isn't a state change worth narrating.
        return EngineOutcome::Done;
    }
    let target_id = match resolve_investigator_target(cx.state, eval_ctx, target) {
        Ok(id) => id,
        Err(reason) => {
            return EngineOutcome::Rejected {
                reason: reason.into(),
            }
        }
    };
    // Validate-first: confirm the investigator exists in state before
    // we touch anything. The "active" target may resolve to None if
    // outside the Investigation phase; that's a reject, not a panic.
    if !cx.state.investigators.contains_key(&target_id) {
        return EngineOutcome::Rejected {
            reason: format!("GainResources: investigator {target_id:?} is not in the state").into(),
        };
    }
    cards::grant_resources(cx, target_id, amount);
    EngineOutcome::Done
}

/// Resolve [`Effect::GainClues`]. Gaining 0 is a no-op before the target is
/// resolved, as [`gain_resources`] has it.
fn gain_clues(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    target: InvestigatorTarget,
    amount: u8,
) -> EngineOutcome {
    if amount == 0 {
        return EngineOutcome::Done;
    }
    let target_id = match resolve_investigator_target(cx.state, eval_ctx, target) {
        Ok(id) => id,
        Err(reason) => {
            return EngineOutcome::Rejected {
                reason: reason.into(),
            }
        }
    };
    if !cx.state.investigators.contains_key(&target_id) {
        return EngineOutcome::Rejected {
            reason: format!("GainClues: investigator {target_id:?} is not in the state").into(),
        };
    }
    clues::gain(cx, target_id, amount);
    EngineOutcome::Done
}

/// Resolve [`Effect::GainSurge`]: set the flag the
/// [resolving encounter card](GameState::resolving_encounter_card) reads once it
/// has resolved.
fn gain_surge(cx: &mut Cx) -> EngineOutcome {
    let Some(frame) = cx
        .state
        .continuations
        .topmost_of_mut::<EncounterCardFrame>()
    else {
        return EngineOutcome::Rejected {
            reason: "GainSurge: no encounter card is resolving".into(),
        };
    };
    frame.surges = true;
    EngineOutcome::Done
}

fn discover_clue(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    from: LocationTarget,
    count: u8,
) -> EngineOutcome {
    if count == 0 {
        // Zero-count is a no-op rather than an error; some card text
        // can resolve to "discover N clues" where N == 0 (e.g. via a
        // future Modify-on-effect that reduces count). Don't reject;
        // just emit nothing.
        return EngineOutcome::Done;
    }

    // Resolve the source location.
    let location_id = match resolve_location_target(cx.state, eval_ctx, from) {
        Ok(id) => id,
        Err(reason) => {
            return EngineOutcome::Rejected {
                reason: reason.into(),
            }
        }
    };

    // Validate-first: collect the data we need to mutate without
    // mutating yet, so a missing-investigator or empty-location case
    // doesn't leave state half-modified.
    let Some(location) = cx.state.locations.get(&location_id) else {
        return EngineOutcome::Rejected {
            reason: format!("DiscoverClue: location {location_id:?} is not in the state").into(),
        };
    };
    if location.clues == 0 {
        // A discover effect against an empty location is a no-op per
        // the rulebook ("if there are no clues, no clues are
        // discovered"). Don't reject; just do nothing.
        return EngineOutcome::Done;
    }
    if !cx.state.investigators.contains_key(&eval_ctx.controller) {
        return EngineOutcome::Rejected {
            reason: format!(
                "DiscoverClue: controller {:?} is not in the state",
                eval_ctx.controller
            )
            .into(),
        };
    }

    // A discovery is what you actually take, never what you requested: per the
    // Cover Up 01007 / Deduction 01039 FAQ, *"Deduction doesn't allow you to
    // discover clues that aren't at that location. If your location has 1 clue
    // at it, you can only discover 1 clue at most when you investigate it."*
    // Cap **here**, before the timing point, so the would-be-discovery count
    // every replacement effect reads is the real one — Cover Up's "discard that
    // many" derives from `DiscoverClues.count`.
    //
    // Locked at emission: `perform_discovery`'s own `min` stays as the
    // shrinkage backstop, so a mid-window reaction that *removes* clues shrinks
    // the discovery while one that *adds* clues does not grow it. The
    // `clues == 0` early return above precedes this, so `capped >= 1` and Cover
    // Up is never prompted for a 0-clue discard.
    let capped = count.min(location.clues);

    // Emit the clue-discovery triggering condition and stop: the condition is
    // **coordinator-owned**, so the clues move at the coordinator's
    // resolve step, between the `when` and `at` cells — not here. That is what
    // lets Cover Up 01007's *"\[reaction\] When you would discover 1 or more clues
    // at your location: Discard that many clues from Cover Up instead"* replace
    // a discovery that has not happened yet.
    //
    // In tail position with nothing after it: whether or not a `when` window
    // opens, the `drive` loop owns it. Peeking at the top frame here to tell
    // those apart is the shape ADR 0003 forbids.
    emit::queue_event(
        cx,
        &TimingEvent::DiscoverClues {
            investigator: eval_ctx.controller,
            location: location_id,
            count: capped,
        },
    );
    EngineOutcome::Done
}

/// Flag the condition [`Effect::Cancel`] prevents: the topmost
/// [`EmitEventFrame`](crate::state::EmitEventFrame) whose cursor is still at
/// [`EmitStep::When`], i.e. the condition whose `when` cell is open.
///
/// That is the cancelled condition's own frame. `Cancel` only resolves inside a
/// `when`-cell window (via `fire_pending_trigger` / `play_fast_event`), and a
/// condition's cursor stays at `When` until that cell finishes. A condition the
/// same effect emits *before* its `Cancel` has completed by then, and one it
/// emits after starts on a fresh, unflagged frame.
///
/// Two invariants, both of which a malformed card breaks: a resolution window
/// is open (scanned for by *presence*, not just the top, and ignoring whether
/// candidates remain — the fired candidate is already removed by the time its
/// effect runs), and a `when`-step condition sits beneath it.
fn cancel_current_impact(cx: &mut Cx) -> EngineOutcome {
    debug_assert!(
        cx.state
            .continuations
            .iter()
            .any(|c| c.pending_candidates().is_some()),
        "Effect::Cancel evaluated with no open resolution window — a card \
         cancelled outside a Before-timing window"
    );
    let prevented = cx
        .state
        .continuations
        .frames_mut()
        .rev()
        .find_map(|c| match c {
            Continuation::EmitEvent(emit) if emit.step == EmitStep::When => Some(emit),
            _ => None,
        });
    debug_assert!(
        prevented.is_some(),
        "Effect::Cancel evaluated with no condition at its `when` step — \
         nothing for the cancel to prevent"
    );
    if let Some(emit) = prevented {
        emit.prevented = true;
    }
    EngineOutcome::Done
}

/// Move `count` clues (capped at availability) from `location_id` to
/// `controller`, emitting `CluesDiscovered` + `LocationCluesChanged`.
///
/// The clue-discovery condition's **resolve step** — step 2 of
/// `glossary/Nested_Sequences.md`, called by the timing coordinator between the
/// `when` and `at` cells (`emit::resolve_clue_discovery`), never by
/// [`discover_clue`], which only caps the count and emits. Caller guarantees
/// both ids exist and the location has clues.
///
/// `count` arrives already capped at the location's clues as of the
/// would-be-discovery timing point ([`discover_clue`] caps before emitting, so
/// the count a replacement effect reads is the real one). The `min` here is the
/// **shrinkage backstop** for the gap between emission and this call: a `when`
/// ability that removed clues shrinks the discovery, while one that added clues
/// does not grow it — the quantity is fixed at the moment of the would-be
/// discovery.
pub(crate) fn perform_discovery(
    cx: &mut Cx,
    location_id: LocationId,
    count: u8,
    controller: InvestigatorId,
) {
    let location = cx
        .state
        .locations
        .get(&location_id)
        .expect("location exists");
    // Cap the discovery at the location's actual clue count — a card
    // can't pull more clues than exist.
    let actually_taken = count.min(location.clues);
    let new_location_count = location.clues - actually_taken;
    cx.state
        .locations
        .get_mut(&location_id)
        .expect("checked above")
        .clues = new_location_count;
    let investigator = cx
        .state
        .investigators
        .get_mut(&controller)
        .expect("checked above");
    investigator.clues = investigator.clues.saturating_add(actually_taken);
    cx.events.push(Event::CluesDiscovered {
        investigator: controller,
        count: actually_taken,
    });
    cx.events.push(Event::LocationCluesChanged {
        location: location_id,
        new_count: new_location_count,
    });
}

/// Resolve [`Effect::Deal`] or [`Effect::DealDamageAndHorror`]: ground the
/// target investigator and begin one deal of `harm` to them, `direct` if no
/// asset may soak it. Dealing nothing is a no-op.
fn deal_effect(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    target: InvestigatorTarget,
    harm: HarmAmount,
    direct: bool,
) -> EngineOutcome {
    // Dealing nothing is a no-op before the target is resolved, so a 0-amount
    // deal at a target that cannot be resolved stays a no-op rather than a
    // rejection. It is the same rule `combat::deal_harm` applies to a 0/0 deal.
    let HarmAmount { damage, horror } = harm;
    if damage == 0 && horror == 0 {
        return EngineOutcome::Done;
    }
    let target_id = match resolve_investigator_target(cx.state, eval_ctx, target) {
        Ok(id) => id,
        Err(reason) => {
            return EngineOutcome::Rejected {
                reason: reason.into(),
            }
        }
    };
    if !cx.state.investigators.contains_key(&target_id) {
        return EngineOutcome::Rejected {
            reason: format!("Deal: investigator {target_id:?} is not in the state").into(),
        };
    }
    // Dealing damage is the two-step procedure of ADR 0009, walked on a
    // `DealDamage` frame: distribution across soakers + self (in one
    // prompt, if a soaker can take any), then the `DamageDealt` condition with
    // `DamagePlaced` nested in its resolve step. This call is therefore **tail
    // position** — the effect walk is parked on its own frame beneath and
    // `Finish` resumes it.
    let source = DamageSource::Effect {
        origin: eval_ctx.origin.clone(),
    };
    combat::deal_harm(cx, target_id, damage, horror, source, direct)
}

/// Run `act` on the enemy `target` names (a chosen or nearest one is already
/// bound by `ground_chosen_targets`). One that has left play is a no-op, and a target
/// with no enemy to name is rejected.
fn with_target_enemy(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    target: &EnemyTarget,
    act: impl FnOnce(&mut Cx, EnemyId),
) -> EngineOutcome {
    match resolve_enemy_target(cx.state, eval_ctx, target) {
        Ok(Some(enemy)) => {
            act(cx, enemy);
            EngineOutcome::Done
        }
        Ok(None) => EngineOutcome::Done,
        Err(reason) => EngineOutcome::Rejected {
            reason: reason.into(),
        },
    }
}

/// Put `enemy` in the victory display, worth its printed Victory value. It is
/// not defeated, so nothing but its leaving play is logged.
fn add_to_victory_display(cx: &mut Cx, enemy: EnemyId) {
    let victory = cx.state.enemies.get(&enemy).and_then(|e| e.victory);
    // The exit refuses only a card instance that cannot leave play, never an
    // enemy, and one already gone is no longer there to add.
    let _left = board::place_in_victory_display(cx, enemy, victory.unwrap_or(0));
}

/// Resolve [`Effect::DealDamageToEnemy`]: deal direct damage to the target enemy
/// via `combat::deal_damage_to_enemy`, attributed to the controller so defeat
/// triggers fire. `amount == 0` is a no-op.
fn deal_damage_to_enemy_effect(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    target: &EnemyTarget,
    amount: u8,
) -> EngineOutcome {
    if amount == 0 {
        return EngineOutcome::Done;
    }
    with_target_enemy(cx, eval_ctx, target, |cx, enemy| {
        combat::deal_damage_to_enemy(cx, enemy, amount, Some(eval_ctx.controller));
    })
}

/// Resolve [`Effect::Heal`]: ground the chosen investigator and reduce its
/// `damage`/`horror` by `count`, saturating at 0. Emits [`Event::Healed`] only
/// when something was healed. `count == 0` (or nothing to heal) is a no-op.
fn heal_effect(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    kind: HarmKind,
    target: InvestigatorTarget,
    count: u8,
) -> EngineOutcome {
    if count == 0 {
        return EngineOutcome::Done;
    }
    let id = match resolve_investigator_target(cx.state, eval_ctx, target) {
        Ok(i) => i,
        Err(reason) => {
            return EngineOutcome::Rejected {
                reason: reason.into(),
            }
        }
    };
    let Some(inv) = cx.state.investigators.get_mut(&id) else {
        return EngineOutcome::Rejected {
            reason: format!("Heal: investigator {id:?} is not in the state").into(),
        };
    };
    let current = match kind {
        HarmKind::Damage => &mut inv.investigator_card.accumulated_damage,
        HarmKind::Horror => &mut inv.investigator_card.accumulated_horror,
    };
    let healed = (*current).min(count);
    *current -= healed;
    if healed > 0 {
        cx.events.push(Event::Healed {
            investigator: id,
            kind,
            amount: healed,
        });
    }
    EngineOutcome::Done
}

/// Resolve [`Effect::HealEnemy`]: take `amount` damage off the target enemy, or
/// all it has if that is less. Logs [`Event::EnemyHealed`] only when something
/// was healed.
fn heal_enemy_effect(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    target: &EnemyTarget,
    amount: u8,
) -> EngineOutcome {
    if amount == 0 {
        return EngineOutcome::Done;
    }
    with_target_enemy(cx, eval_ctx, target, |cx, id| {
        let Some(enemy) = cx.state.enemies.get_mut(&id) else {
            return;
        };
        let healed = enemy.damage.min(amount);
        if healed == 0 {
            return;
        }
        enemy.damage -= healed;
        cx.events.push(Event::EnemyHealed {
            enemy: id,
            amount: healed,
            new_damage: enemy.damage,
        });
    })
}

/// Resolve [`Effect::AdvanceCurrentAct`]: advance the act deck. A terminal act
/// advances like any other (ADR 0013) — its reverse is what ends the scenario.
fn apply_advance_current_act(cx: &mut Cx) -> EngineOutcome {
    if cx.state.act_deck.is_empty() {
        return EngineOutcome::Rejected {
            reason: "AdvanceCurrentAct: no act deck is modeled".into(),
        };
    }
    // AdvanceCurrentAct is only reached from a Forced ability (01110's
    // Ghoul-Priest-defeat advance) — a game-forced advance, so it prompts
    // the on-card flip.
    act_agenda::advance_act(cx, AdvanceTrigger::Forced);
    EngineOutcome::Done
}

/// Resolve [`Effect::ReachResolution`]: end the scenario at the printed
/// resolution point. The DSL carries the bare printed number (`card-dsl` has no
/// workspace dependencies); the conversion to
/// [`ResolutionId`](crate::scenario::ResolutionId) happens here, which is the
/// whole of what "converted at the evaluator" means (ADR 0013).
///
/// Latching goes through `end_scenario`, so it is first-writer-wins and pushes
/// the `ScenarioEnd` frame at the bottom of the stack — a resolution point
/// reached from a terminal card's reverse cancels nothing already under way
/// (ADR 0004), including the `AdvanceReverse` frame that fired the reverse.
fn apply_reach_resolution(cx: &mut Cx, n: u8) -> EngineOutcome {
    act_agenda::end_scenario(cx.state, ScenarioEnding::Resolution(ResolutionId::new(n)));
    EngineOutcome::Done
}

/// Resolve [`Effect::PlaceDoom`]: evaluate `count`, place that much doom on
/// `target`, and run the doom-threshold check **only for an agenda placement
/// whose card printed the advance clause**.
///
/// `data/rules-reference/rules/glossary/Doom.md`:
///
/// > Unless a card otherwise specifies that it can advance the agenda, this is
/// > the only time at which the agenda can advance.
///
/// "This" being the Mythos phase's own check-doom-threshold step, which
/// `phases.rs` runs at 1.3. So the branch here is the card-text distinction
/// itself — Ancient Evils 01166's *"This effect can cause the current agenda to
/// advance."* against Silver Twilight Acolyte 01102's bare placement — and it
/// lives at the card-effect boundary rather than inside a shared helper for
/// exactly that reason.
///
/// A `count` that evaluates to zero or negative is a **full no-op** — it
/// returns before the threshold check, so it cannot advance an agenda already
/// sitting at its threshold on the strength of doom it never placed. The
/// negative clamp is the same one [`Effect::Deal`] applies to its own
/// [`IntExpr`].
///
/// A target that has left play is a no-op, not a rejection, and so is an
/// unmodeled agenda deck, unlike in [`Effect::AdvanceCurrentAct`]: fixtures
/// without an agenda need that. An effect with no source card has no "this
/// card" to name, which is a content fault.
fn apply_place_doom(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    count: &IntExpr,
    target: &DoomTarget,
) -> EngineOutcome {
    let n = eval_count(cx.state, cx.cards, eval_ctx, count);
    if n == 0 {
        return EngineOutcome::Done;
    }
    match target {
        DoomTarget::ThisCard => {
            let Some(source) = eval_ctx.ability_source else {
                return EngineOutcome::Rejected {
                    reason: "PlaceDoom: the effect has no source card to place doom on".into(),
                };
            };
            board::place_doom(cx, source, n);
        }
        DoomTarget::Enemy(target) => {
            return with_target_enemy(cx, eval_ctx, target, |cx, enemy| {
                board::place_doom(cx, AbilitySource::Enemy(enemy), n);
            });
        }
        DoomTarget::CurrentAgenda { may_advance } => {
            board::place_doom(cx, AbilitySource::Agenda, n);
            if *may_advance {
                act_agenda::check_doom_threshold(cx);
            }
        }
    }
    EngineOutcome::Done
}

/// Ground any `Chosen` or `Nearest` target carried by `effect` before its
/// handler runs: enumerate candidates, apply the resolve convention
/// (auto 0/1, suspend on 2+, replay from `cursor`), and bind the choice into
/// the returned [`EvalContext`] (`chosen_investigator` / `chosen_enemy`)
/// that the handler's target resolver reads. A no-op (returns `eval_ctx`
/// unchanged) for effects with no such target, or when a `Chosen` target's
/// choice is already bound (re-entry within the same evaluation). A `Nearest`
/// target replaces a bound enemy with the one it finds.
///
/// **Candidate scope:** the [`Choose`](card_dsl::dsl::Choose) scope is forwarded
/// to a per-variety enumerator. On an investigator choice `Anywhere` offers
/// every investigator, and `Here` those co-located with the controller (none,
/// hence a reject, when the controller is between locations). An enemy choice
/// is grounded against its [`EnemyScope`] by `ground_enemy_choice`, and the
/// nearest enemy found in one by `ground_nearest_enemy`.
fn ground_chosen_targets(
    cx: &mut Cx,
    effect: &Effect,
    eval_ctx: &EvalContext,
) -> Result<EvalContext, Unbound> {
    let inv_target = match effect {
        Effect::GainResources { target, .. }
        | Effect::GainClues { target, .. }
        | Effect::Deal { target, .. }
        | Effect::DealDamageAndHorror { target, .. }
        | Effect::Heal { target, .. }
        | Effect::DrawCards { target, .. }
        | Effect::SearchDeck { target, .. } => Some(target),
        _ => None,
    };
    if let Some(InvestigatorTarget::Chosen(choose)) = inv_target {
        if eval_ctx.chosen_investigator().is_none() {
            return ground_investigator_choice(cx, eval_ctx, choose.scope, effect);
        }
    }

    let enemy_target = match effect {
        Effect::DealDamageToEnemy { target, .. }
        | Effect::Disengage { target }
        | Effect::AddEnemyToVictoryDisplay { target }
        | Effect::AutoEvade { target } => Some(target),
        // Placing no doom does nothing at all, so there is no enemy to ground.
        Effect::PlaceDoom {
            target: DoomTarget::Enemy(target),
            count,
        } if eval_count(cx.state, cx.cards, eval_ctx, count) > 0 => Some(target),
        // Nor does healing nothing.
        Effect::HealEnemy { target, amount } if *amount > 0 => Some(target),
        _ => None,
    };
    match enemy_target {
        // `glossary/Target.md`: *"A card is not an eligible target for an
        // ability if the resolution of that ability's effect could not change
        // the target's state."* The enemy choice has no such filter.
        Some(EnemyTarget::Chosen(_)) if matches!(effect, Effect::HealEnemy { .. }) => {
            Err(Unbound::Stop(EngineOutcome::Rejected {
                reason: "HealEnemy: choosing an enemy to heal is not implemented".into(),
            }))
        }
        Some(EnemyTarget::Chosen(choose)) if eval_ctx.chosen_enemy().is_none() => {
            ground_enemy_choice(cx, eval_ctx, &choose.scope)
        }
        // Dealing no damage does nothing either, so it asks nobody.
        Some(EnemyTarget::Nearest(scope))
            if !matches!(effect, Effect::DealDamageToEnemy { amount: 0, .. }) =>
        {
            ground_nearest_enemy(cx, eval_ctx, scope)
        }
        _ => Ok(eval_ctx.clone()),
    }
}

/// Why grounding a node's target did not bind it.
enum Unbound {
    /// End the step with this outcome: a skip (`Done`) or a rejection.
    Stop(EngineOutcome),
    /// Suspend the node in place on this prompt.
    Ask(EffectPrompt),
}

impl From<Suspension> for Unbound {
    fn from(suspension: Suspension) -> Self {
        match suspension.into_prompt() {
            Ok(prompt) => Unbound::Ask(prompt),
            Err(rejected) => Unbound::Stop(rejected),
        }
    }
}

/// Map a `*::Chosen` arm's [`Grounded`] result to the step's flow: the picked
/// candidate, or why it is unbound. An empty candidate list rejects with the
/// arm's own `empty_reason`.
fn picked_or_reject<T>(grounded: Grounded<T>, empty_reason: &'static str) -> Result<T, Unbound> {
    match grounded {
        Grounded::Picked(c) => Ok(c),
        Grounded::Empty => Err(Unbound::Stop(EngineOutcome::Rejected {
            reason: empty_reason.into(),
        })),
        Grounded::Suspend(suspension) => Err(suspension.into()),
    }
}

/// Ground an `InvestigatorTarget::Chosen` against its [`LocationSet`]:
/// candidates are the matching `Active` investigators
/// ([`investigator_candidates`]) in sorted `BTreeMap` order (so the
/// `OptionId` index re-derives deterministically). Binds `chosen_investigator`,
/// or suspends in place.
///
/// The scoped list is then filtered by [`investigator_target_eligible`] for the
/// consuming `effect` (RR "Target"): an investigator with nothing to heal
/// is not offered as a heal target. The predicate is pure over `&GameState` and
/// the pick is taken before the effect mutates anything, so the filtered list
/// re-derives identically on resume.
///
/// **Filtered-to-empty is a skip, not a reject.** RR "Target" makes an
/// unsatisfiable target requirement a bar on *initiation* — which is
/// `check_activate_ability`'s gate, upstream of here. Reaching resolution with
/// every in-scope candidate ineligible means the ability was legitimately
/// initiated and only this sub-effect has nowhere to land: a skill test whose
/// `on_success` heals a `Chosen` investigator passes with nobody in scope
/// damaged, and the heal finds no target. Rejecting there would unwind the whole
/// action — chaos draw included — via `apply_via`'s snapshot restore, so the
/// effect is skipped (`Err(Unbound::Stop(EngineOutcome::Done))`, which `step_leaf` returns
/// after having already popped the leaf) instead. An *empty scope* still
/// rejects.
fn ground_investigator_choice(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    scope: LocationSet,
    effect: &Effect,
) -> Result<EvalContext, Unbound> {
    let in_scope = investigator_candidates(cx.state, eval_ctx.controller, scope);
    let candidates: Vec<_> = in_scope
        .iter()
        .copied()
        .filter(|id| investigator_target_eligible(cx.state, effect, *id))
        .collect();
    if candidates.is_empty() && !in_scope.is_empty() {
        return Err(Unbound::Stop(EngineOutcome::Done));
    }
    pick_investigator(
        cx,
        eval_ctx,
        &candidates,
        "Chosen investigator: no candidate in scope",
        EvalContext::set_chosen_investigator,
    )
}

/// Pick one of `candidates` on a selection anchored on each investigator card,
/// then return `eval_ctx` with the pick stored by `bind` and the leaf's pick
/// index cleared, so the next native does not read it as its own pick. Shared
/// by [`step_choose_investigator`] and [`ground_investigator_choice`], which
/// differ only in where the pick is kept. An empty `candidates` rejects with
/// `empty_reason`.
fn pick_investigator(
    cx: &Cx,
    eval_ctx: &EvalContext,
    candidates: &[InvestigatorId],
    empty_reason: &'static str,
    bind: fn(&mut EvalContext, InvestigatorId),
) -> Result<EvalContext, Unbound> {
    let id = picked_or_reject(
        choice::resolve_grounded_choice(
            cx.state,
            cx.cards,
            eval_ctx,
            candidates,
            "Choose an investigator",
            |id| cx.state.investigators[id].card_anchor(),
        ),
        empty_reason,
    )?;
    let mut ctx = eval_ctx.clone();
    bind(&mut ctx, id);
    ctx.set_chosen_option(None);
    Ok(ctx)
}

/// `eval_ctx` with `id` bound as `chosen_enemy` and the leaf's pick index
/// cleared, so the next native does not read it as its own pick.
fn with_chosen_enemy(eval_ctx: &EvalContext, id: EnemyId) -> EvalContext {
    let mut ctx = eval_ctx.clone();
    ctx.set_chosen_enemy(id);
    ctx.set_chosen_option(None);
    ctx
}

/// Ground an `EnemyTarget::Chosen` against its [`EnemyScope`]: candidates from
/// `combat::enemies_in_scope`. Binds `chosen_enemy`, or suspends in place.
fn ground_enemy_choice(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    scope: &EnemyScope,
) -> Result<EvalContext, Unbound> {
    let candidates = combat::enemies_in_scope(cx.state, cx.cards, eval_ctx.controller, scope);
    let id = picked_or_reject(
        choice::resolve_grounded_choice(
            cx.state,
            cx.cards,
            eval_ctx,
            &candidates,
            "Choose an enemy",
            |id| OptionTarget::Enemy(*id),
        ),
        "Chosen enemy: no candidate in scope",
    )?;
    Ok(with_chosen_enemy(eval_ctx, id))
}

/// Ground an `EnemyTarget::Nearest` against its [`EnemyScope`]: the lone
/// nearest enemy, or the lead's pick among those tied
/// (`combat::nearest_enemies_in_scope`). Binds `chosen_enemy`, or suspends in
/// place. With no enemy in the scope the effect is skipped rather than
/// rejected, because the card asked nobody to choose one.
fn ground_nearest_enemy(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    scope: &EnemyScope,
) -> Result<EvalContext, Unbound> {
    let controller = eval_ctx.controller;
    let candidates = combat::nearest_enemies_in_scope(cx.state, cx.cards, controller, scope);
    let prompt = format!(
        "Choose one of the enemies nearest to {}.",
        choice::investigator_name(cx.state, controller)
    );
    let grounded =
        choice::resolve_lead_tie(cx.state, cx.cards, eval_ctx, &candidates, &prompt, |id| {
            OptionTarget::Enemy(*id)
        });
    let id = match grounded {
        Grounded::Picked(id) => id,
        Grounded::Empty => return Err(Unbound::Stop(EngineOutcome::Done)),
        Grounded::Suspend(suspension) => return Err(suspension.into()),
    };
    Ok(with_chosen_enemy(eval_ctx, id))
}

/// The designated actions that target an enemy, which [`step_designated`]
/// grounds before performing.
#[derive(Clone, Copy)]
enum DesignatedTarget {
    Fight,
    Evade,
}

/// Ground a designated **Fight**'s or **Evade**'s target against its action's
/// own enemy list.
///
/// Candidates are the basic action's own `candidates`, in ascending [`EnemyId`]
/// order, the list the basic action validates against: for a Fight
/// [`fight::candidates`](crate::engine::dispatch::actions::fight::candidates),
/// every enemy *at the controller's location* (not engaged-only); for an
/// Evade [`evade::candidates`](crate::engine::dispatch::actions::evade::candidates),
/// every enemy *engaged with the controller*. Unlike the basic action, the
/// grounding does not also filter out a malformed fight or evade value.
/// Delegates to [`choice::resolve_grounded_choice`]:
/// - 0 candidates → `Rejected`.
/// - 1 candidate → auto-bind (no suspend; preserves single-enemy behaviour).
/// - 2+ candidates → suspend `AwaitingInput { PickSingle }`.
///
/// On resume the evaluator re-enters the same
/// [`Designated`](crate::state::EffectFrame::Designated) step; `chosen_option`
/// is set and `resolve_grounded_choice` picks from the same deterministic list.
fn ground_designated_enemy(
    cx: &mut Cx,
    eval_ctx: &EvalContext,
    target: DesignatedTarget,
) -> Result<EvalContext, Unbound> {
    let (candidates, prompt, none) = match target {
        DesignatedTarget::Fight => (
            actions::fight::candidates(cx.state, eval_ctx.controller),
            "Choose an enemy to attack",
            "Fight: no enemy at your location",
        ),
        DesignatedTarget::Evade => (
            actions::evade::candidates(cx.state, eval_ctx.controller),
            "Choose an enemy to evade",
            "Evade: no enemy engaged with you",
        ),
    };
    let id = picked_or_reject(
        choice::resolve_grounded_choice(cx.state, cx.cards, eval_ctx, &candidates, prompt, |id| {
            OptionTarget::Enemy(*id)
        }),
        none,
    )?;
    Ok(with_chosen_enemy(eval_ctx, id))
}

/// The `Active` investigators at a location in a
/// [`LocationSet`](card_dsl::dsl::LocationSet), in `BTreeMap` (id) order so the
/// `OptionId` index replays deterministically.
///
/// An eliminated investigator is never a candidate. RR *Elimination*: *"The
/// only manner in which eliminated investigators interact with the game is
/// when establishing "per investigator" values."*
fn investigator_candidates(
    state: &GameState,
    controller: InvestigatorId,
    at: LocationSet,
) -> Vec<InvestigatorId> {
    let here = match at {
        LocationSet::Anywhere => None,
        LocationSet::Here => match state
            .investigators
            .get(&controller)
            .and_then(|i| i.current_location)
        {
            Some(here) => Some(here),
            // controller is between locations ⇒ no "your location"
            None => return Vec::new(),
        },
    };
    state
        .investigators
        .iter()
        .filter(|(_, inv)| inv.status == Status::Active)
        .filter(|(_, inv)| here.is_none_or(|here| inv.current_location == Some(here)))
        .map(|(id, _)| *id)
        .collect()
}

// ---- target resolution ----------------------------------------

/// Resolve an [`InvestigatorTarget`] to a concrete id given the
/// current evaluation context.
///
/// **`Active` semantics:** rejects when no investigator is active
/// (outside the Investigation phase). Card authors reaching for
/// `Active` from a Mythos- or Enemy-phase reaction will silently
/// fail until reaction windows wire an active-investigator-equivalent
/// into `EvalContext`. Use [`InvestigatorTarget::You`] for
/// "the player who triggered this" — it doesn't depend on phase.
fn resolve_investigator_target(
    state: &GameState,
    ctx: &EvalContext,
    target: InvestigatorTarget,
) -> Result<InvestigatorId, &'static str> {
    match target {
        InvestigatorTarget::You => Ok(ctx.controller),
        InvestigatorTarget::Active => state
            .active_investigator
            .ok_or("InvestigatorTarget::Active but no active investigator (outside Investigation)"),
        InvestigatorTarget::Chosen(_) => ctx.chosen_investigator().ok_or(
            "InvestigatorTarget::Chosen resolved before target-grounding bound it \
             (ground_chosen_targets should run first)",
        ),
        InvestigatorTarget::Each => ctx
            .each_investigator()
            .ok_or("InvestigatorTarget::Each outside a ForEach body over investigators"),
        InvestigatorTarget::That => ctx
            .kept_investigator()
            .ok_or("InvestigatorTarget::That outside a ChooseInvestigator"),
    }
}

/// Whether `effect`, resolved against the current `state` and binding `ctx`, has
/// the potential to change the game state.
///
/// This is the generic encoding of the initiation rule (`glossary/Ability.md`:
/// *"If a forced ability does not have the potential to change the game state,
/// the ability does not initiate."* and *"A triggered ability can only be
/// initiated if its effect has the potential to change the game state, …"*). It
/// gates both the forced-trigger scan and the reaction/fast-window scan, so a
/// no-op ability — forced or triggered — never initiates.
///
/// **Conservative by construction:** returns `true` unless it can *prove* the
/// effect is inert. A meaningful ability is therefore never wrongly suppressed;
/// only provable no-ops are. The proven-no-op set starts with `DiscoverClue`
/// (Roland 01001 at a 0-clue location) and grows one arm per recurring
/// pattern. Opaque [`Effect::Native`] effects fall through to `true` — their
/// no-op detection stays with the card's `eligibility` predicate.
///
/// `cards` answers an [`EnemyScope`]'s card filters, so the check and the effect
/// agree on the set of enemies.
pub(crate) fn effect_can_change_state(
    state: &GameState,
    cards: &CardRegistry,
    ctx: &EvalContext,
    effect: &Effect,
) -> bool {
    match effect {
        // Discovering 0 clues moves nothing. Otherwise the discovery is inert iff
        // its source location resolves to one with no clues — or genuinely doesn't
        // resolve (a between-locations `YourLocation`, an out-of-test
        // `TestedLocation`).
        Effect::DiscoverClue { from, count } => {
            *count > 0
                && resolve_location_target(state, ctx, *from)
                    .ok()
                    .and_then(|id| state.locations.get(&id))
                    .is_some_and(|loc| loc.clues > 0)
        }
        Effect::GainClues { amount, .. } => *amount > 0,
        Effect::PlaceClues { count } => {
            let n = eval_count(state, cards, ctx, count);
            clues::placeable(state, ctx.controller, n).is_some()
        }
        // All or nothing, so inert short of the whole amount. That is what
        // leaves Hunting Shadow 01135's *"Spend 1 clue"* off the choice.
        Effect::SpendClues(count) => {
            *count > 0 && clues::spendable(state, ctx.controller) >= *count
        }
        // Investigator-targeted effects whose no-op case is a property of the
        // *target*: inert iff no investigator the target could resolve to
        // is an eligible one. The per-effect judgement lives in
        // [`investigator_target_eligible`] — the single place that decides what
        // "eligible" means — so adding an arm there is all a new such effect
        // needs. Today: `Heal` (nobody carries that harm — First Aid 01019
        // activated by an unharmed solo investigator) and `SearchDeck` (an empty
        // deck finds nothing, draws nothing, and shuffles nothing, since
        // `shuffle_player_deck` is a no-op below 2 cards — Old Book of Lore
        // 01031 on a spent deck).
        Effect::Heal { target, .. } | Effect::SearchDeck { target, .. } => {
            any_eligible_investigator_target(state, ctx, effect, *target)
        }
        // A modifier bought "for this skill test" needs a test to attach to:
        // with none in flight there is no identity to stamp onto the
        // recorded row, so `modify` refuses it and nothing changes. Proving it
        // inert *here* is what keeps the turn menu and the fast-window
        // enumerator from offering Hyperawareness 01034 at a window where
        // clicking it would only cost a resource and reject — the same
        // menu/validator agreement the activation gate keeps.
        //
        // `AutoResolve` shares the arm for the same reason on the same gate: a
        // determination latched with no test in flight has no identity to stamp
        // either, so `auto_resolve` refuses it and nothing changes. So does
        // `RevealChaosToken`: with no test there is no draw step to return to.
        Effect::Modify {
            scope: ModifierScope::ThisSkillTest,
            ..
        }
        | Effect::AutoResolve { .. }
        | Effect::RevealChaosToken => state.current_skill_test().is_some(),
        // Waiting on a test needs one in flight, on the same terms, and is inert
        // if what waits is.
        Effect::AfterThisTest(body) => {
            state.current_skill_test().is_some() && effect_can_change_state(state, cards, ctx, body)
        }
        // Dealing damage to or automatically evading a chosen enemy needs an
        // enemy to choose: with none in the scope grounding would find no
        // candidate and reject, so the ability is provably inert. Agnes Baker
        // 01004's *"Deal 1 damage to an enemy at your location"* is not offered
        // with no enemy there. Scans the candidates `ground_enemy_choice`
        // enumerates. Once an enemy is bound (re-entry within an evaluation)
        // it is the target. Beat Cop 01018's and Stray Cat 01076's activations
        // keep their own pre-cost check
        // (`legality::check_activation_target_available`), which runs first
        // and words the rejection.
        //
        // The nearest enemy is there to affect on the same terms, except that
        // an enemy already bound is not it.
        Effect::DealDamageToEnemy { target, amount } => {
            *amount > 0 && enemy_target_available(state, cards, ctx, target)
        }
        Effect::AutoEvade { target }
        | Effect::Disengage {
            target: target @ EnemyTarget::Nearest(_),
        } => enemy_target_available(state, cards, ctx, target),
        // Placing no doom changes nothing, whatever the target. A chosen or
        // nearest enemy must also be there, as for damage.
        Effect::PlaceDoom { count, target } => {
            eval_count(state, cards, ctx, count) > 0
                && match target {
                    DoomTarget::Enemy(target) => enemy_target_available(state, cards, ctx, target),
                    DoomTarget::ThisCard | DoomTarget::CurrentAgenda { .. } => true,
                }
        }
        Effect::AddEnemyToVictoryDisplay { target } => {
            enemy_target_available(state, cards, ctx, target)
        }
        // Healing needs an amount, and damage on the enemy. One not found yet is
        // some enemy in its scope, so a damaged one there is enough.
        Effect::HealEnemy { target, amount } => {
            let damaged = |id: &EnemyId| state.enemies.get(id).is_some_and(|e| e.damage > 0);
            let any_damaged = |scope| {
                let enemies = combat::enemies_in_scope(state, cards, ctx.controller, scope);
                enemies.iter().any(damaged)
            };
            *amount > 0
                && match target {
                    EnemyTarget::Chosen(choose) => any_damaged(&choose.scope),
                    EnemyTarget::Nearest(scope) => any_damaged(scope),
                    EnemyTarget::Each | EnemyTarget::JustEvaded | EnemyTarget::ThisEnemy => {
                        match resolve_enemy_target(state, ctx, target) {
                            Ok(enemy) => enemy.as_ref().is_some_and(damaged),
                            // Unknown, not inert: the effect rejects it.
                            Err(_) => true,
                        }
                    }
                }
        }
        // Disengaging changes state iff the enemy is engaged with the
        // controller. Of the targets bound before the effect resolves, the
        // fan-out's and the ability's own enemy are provable; a `Chosen` one is
        // not grounded yet. A fan-out's enemy missing from state answers true
        // here, unlike `is_engaged_with`'s false.
        Effect::Disengage {
            target: target @ (EnemyTarget::Each | EnemyTarget::ThisEnemy),
        } => match resolve_enemy_target(state, ctx, target) {
            Ok(Some(id)) => {
                !state.enemies.contains_key(&id) || state.is_engaged_with(id, ctx.controller)
            }
            Ok(None) => false,
            Err(_) => true,
        },
        // A move changes state iff there is somewhere to go.
        Effect::MoveToLocation(scope) => {
            !movement::legal_destinations(state, cards, ctx.controller, scope).is_empty()
        }
        // A fan-out changes state iff its body can for some target it would
        // walk: over an empty set it is inert (Elusive 01050 with no enemy
        // engaged with you disengages nothing).
        Effect::ForEach { targets, body } => for_each_targets(state, cards, ctx, targets)
            .into_iter()
            .any(|target| {
                let mut body_ctx = ctx.clone();
                body_ctx.set_each(target);
                effect_can_change_state(state, cards, &body_ctx, body)
            }),
        // Choosing an investigator changes state iff `then` can with some
        // candidate kept: with none in scope grounding rejects, so the ability
        // is provably inert.
        Effect::ChooseInvestigator { scope, then } => {
            investigator_candidates(state, ctx.controller, *scope)
                .into_iter()
                .any(|id| {
                    let mut then_ctx = ctx.clone();
                    then_ctx.set_kept_investigator(id);
                    effect_can_change_state(state, cards, &then_ctx, then)
                })
        }
        // A draw needs a card in the encounter deck or its discard pile, which
        // also refills an empty deck. A search that would find nothing is not
        // proven inert, since it shuffles the deck.
        Effect::DrawEncounterCard { .. } => {
            !state.encounter_deck.is_empty() || !state.encounter_discard.is_empty()
        }
        // A sequence changes state iff any step can (an empty `Seq` is inert).
        Effect::Seq(steps) => steps
            .iter()
            .any(|step| effect_can_change_state(state, cards, ctx, step)),
        // A choice changes state iff some branch can (the controller could pick it).
        Effect::ChooseOne(branches) => branches
            .iter()
            .any(|branch| effect_can_change_state(state, cards, ctx, &branch.effect)),
        // Conservative default: anything not provably inert is assumed to change
        // state, so meaningful abilities are never suppressed.
        _ => true,
    }
}

/// Whether `target` can name an enemy (see the `DealDamageToEnemy` arm of
/// [`effect_can_change_state`]): for a chosen one, the bound enemy or some
/// enemy in the scope; for the nearest, some enemy in the scope; for the
/// ability's own, that it is still in play. The other targets are bound by what
/// the effect resolves inside, so they are assumed to.
fn enemy_target_available(
    state: &GameState,
    cards: &CardRegistry,
    ctx: &EvalContext,
    target: &EnemyTarget,
) -> bool {
    let any_in = |scope| !combat::enemies_in_scope(state, cards, ctx.controller, scope).is_empty();
    match target {
        EnemyTarget::Chosen(choose) => ctx.chosen_enemy().is_some() || any_in(&choose.scope),
        EnemyTarget::Nearest(scope) => any_in(scope),
        EnemyTarget::Each | EnemyTarget::JustEvaded => true,
        // An ability on no enemy is a content fault, left for the effect to
        // reject.
        EnemyTarget::ThisEnemy => !matches!(resolve_enemy_target(state, ctx, target), Ok(None)),
    }
}

/// Whether *some* investigator `target` could resolve to is an eligible target
/// of `effect` (per [`investigator_target_eligible`]).
///
/// A `Chosen` target is not yet grounded when the initiation gate asks, so this
/// scans the same candidate list [`ground_investigator_choice`] will enumerate
/// — the two must agree, or the gate would admit an ability whose grounding
/// then rejects for want of a candidate. Once grounding *has* bound a pick
/// (re-entry within an evaluation), the bound investigator is the only one that
/// matters, which is what `resolve_investigator_target` returns.
///
/// A target that does not resolve at all is **unknown, not inert** — same
/// reading the `DiscoverClue` arm gives an ungrounded `Chosen` location — so it
/// stays permitted. Reading a resolution failure as "provably a no-op" would
/// invert the conservative posture and silently suppress a meaningful ability.
fn any_eligible_investigator_target(
    state: &GameState,
    ctx: &EvalContext,
    effect: &Effect,
    target: InvestigatorTarget,
) -> bool {
    match target {
        InvestigatorTarget::Chosen(choose) if ctx.chosen_investigator().is_none() => {
            investigator_candidates(state, ctx.controller, choose.scope)
                .into_iter()
                .any(|id| investigator_target_eligible(state, effect, id))
        }
        _ => match resolve_investigator_target(state, ctx, target) {
            Ok(id) => investigator_target_eligible(state, effect, id),
            Err(_) => true,
        },
    }
}

/// Whether investigator `id` is an eligible target of `effect`, per RR
/// "Target": *"A card is not an eligible target for an ability if the
/// resolution of that ability's effect could not change the target's state."*
///
/// Conservative in the same direction as [`effect_can_change_state`]: an effect
/// with no arm here keeps every investigator eligible. Used both by the
/// initiation gate (is there *any* eligible target?) and by
/// [`ground_investigator_choice`] (which ones do we offer?), so the answer is
/// the same in both places.
fn investigator_target_eligible(state: &GameState, effect: &Effect, id: InvestigatorId) -> bool {
    let Some(inv) = state.investigators.get(&id) else {
        return false;
    };
    match effect {
        Effect::Heal { kind, count, .. } => {
            *count > 0
                && match kind {
                    HarmKind::Damage => inv.damage() > 0,
                    HarmKind::Horror => inv.horror() > 0,
                }
        }
        Effect::SearchDeck { .. } => !inv.deck.is_empty(),
        _ => true,
    }
}

fn resolve_location_target(
    state: &GameState,
    ctx: &EvalContext,
    target: LocationTarget,
) -> Result<LocationId, &'static str> {
    match target {
        LocationTarget::YourLocation => state
            .investigators
            .get(&ctx.controller)
            .and_then(|i| i.current_location)
            .ok_or("LocationTarget::YourLocation but the controller is between locations"),
        LocationTarget::TestedLocation => state
            .current_skill_test()
            .ok_or("LocationTarget::TestedLocation but no skill test is in flight")
            .and_then(|t| {
                t.tested_location.ok_or(
                    "LocationTarget::TestedLocation but the test's location is unset \
                     (investigator was between locations at test start)",
                )
            }),
    }
}

/// Resolve an [`EnemyTarget`] to the enemy it names. `Ok(None)` is an enemy
/// that has left play, so the effect on it does nothing.
fn resolve_enemy_target(
    state: &GameState,
    ctx: &EvalContext,
    target: &EnemyTarget,
) -> Result<Option<EnemyId>, &'static str> {
    match target {
        EnemyTarget::Chosen(_) | EnemyTarget::Nearest(_) => ctx.chosen_enemy().map(Some).ok_or(
            "EnemyTarget::Chosen or Nearest resolved before target-grounding bound it \
             (ground_chosen_targets should run first)",
        ),
        EnemyTarget::Each => ctx
            .each_enemy()
            .map(Some)
            .ok_or("EnemyTarget::Each outside a ForEach body over enemies"),
        EnemyTarget::JustEvaded => match state.current_skill_test().map(|test| &test.follow_up) {
            Some(SkillTestFollowUp::Evade { enemy }) => {
                Ok(Some(*enemy).filter(|enemy| state.enemies.contains_key(enemy)))
            }
            _ => Err("EnemyTarget::JustEvaded with no evade test in flight"),
        },
        EnemyTarget::ThisEnemy => match ctx.ability_source {
            Some(AbilitySource::Enemy(enemy)) => {
                Ok(Some(enemy).filter(|enemy| state.enemies.contains_key(enemy)))
            }
            _ => Err("EnemyTarget::ThisEnemy in an ability that is not on an enemy"),
        },
    }
}

/// Whether `investigator` is currently forbidden from playing a card of
/// `card_type`.
///
/// The prohibition is a [`InvestigatorConstant::CannotPlay`] that reaches them,
/// from whatever card on the board has it (Dissonant Voices 01165 in their
/// threat area: assets and events). Checked in `play_card` validation.
#[must_use]
pub fn play_is_prohibited(
    state: &GameState,
    registry: &CardRegistry,
    investigator: InvestigatorId,
    card_type: CardType,
) -> bool {
    abilities_in_effect::any_reaching_investigator(state, registry, investigator, |effect| {
        *effect == InvestigatorConstant::CannotPlay(card_type)
    })
}

/// The extra action cost `investigator` pays to perform `action_class`,
/// plus the `first_each_round` source instances to mark spent on commit.
///
/// Sums the [`InvestigatorConstant::ExtraActionCost`]s (1 each) that reach the
/// investigator and whose `actions` include `action_class` (Frozen in Fear
/// 01164: move / fight / evade). A `first_each_round` source already in
/// `action_surcharge_spent_this_round` contributes 0; the returned
/// instance list is the set the caller marks spent **after** the action
/// commits (so cost-peek stays read-only for validate-first). Always-on
/// (`first_each_round == false`) surcharges always contribute and are not
/// returned for marking.
///
/// **"Actions performed" and "actions paid for" are the same number here, and
/// the rules say they need not be.** One activation is charged one surcharge
/// because every corpus ability that designates an action performs exactly one
/// of it. The official FAQ: *"When resolving an ability, the investigator is
/// considered to have performed as many actions as specified by the effect.
/// \[…\] Regardless of the cost paid to initiate the ability, you have
/// performed 3 actions (assuming you took each available action). Conversely,
/// an investigator activating the second ability on Sledgehammer has only
/// performed one action, although they spent two actions to do so."* (`data/official-faq/Frequently_Asked_Questions.md`.) Nothing in
/// Core or Dunwich prints such an ability, so the count is not modelled —
/// whoever adds one must give the surcharge a *performed* count to read rather
/// than inferring it from the action cost paid.
#[must_use]
pub fn pending_action_surcharge(
    state: &GameState,
    registry: &CardRegistry,
    investigator: InvestigatorId,
    action_class: ActionClass,
) -> (u8, Vec<CardInstanceId>) {
    let Some(inv) = state.investigators.get(&investigator) else {
        return (0, Vec::new());
    };
    let mut extra: u8 = 0;
    let mut to_mark = Vec::new();
    let surcharges =
        abilities_in_effect::reaching_investigator(state, registry, investigator, |effect| {
            match effect {
                InvestigatorConstant::ExtraActionCost {
                    actions,
                    first_each_round,
                } if actions.contains(&action_class) => Some(*first_each_round),
                _ => None,
            }
        });
    for surcharge in surcharges {
        let first_each_round = surcharge.value;
        if first_each_round {
            let instance = surcharge.marked_instance();
            if inv.action_surcharge_spent_this_round.contains(&instance) {
                continue;
            }
            to_mark.push(instance);
        }
        extra = extra.saturating_add(1);
    }
    (extra, to_mark)
}

/// Find the in-play location whose printed code equals `code`; `None` if
/// no in-play location carries it. Public so card-local
/// [`Effect::Native`] handlers can resolve a board location by its
/// printed code.
pub fn location_id_by_code(state: &GameState, code: &CardCode) -> Option<LocationId> {
    state
        .locations
        .iter()
        .find(|(_, loc)| loc.code == *code)
        .map(|(id, _)| *id)
}

#[cfg(test)]
mod tests;
