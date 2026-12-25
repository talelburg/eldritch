//! Game state types.
//!
//! The engine's data model: top-level [`GameState`] plus the entities it
//! contains ([`Investigator`], [`Location`], [`ChaosBag`], [`Phase`]).
//! These are pure data with no engine logic — they describe the world,
//! they don't run the game.

pub mod ability_source;
pub mod builder;
pub mod campaign;
pub mod card;
pub mod chaos_bag;
pub mod continuation;
pub mod counter;
pub mod enemy;
mod engagement;
pub mod game_state;
pub mod in_play;
pub mod investigator;
pub mod location;
pub mod phase;
pub mod scenario_result;
pub(crate) mod staged;

pub use ability_source::{AbilityAddress, AbilitySource};
pub use builder::GameStateBuilder;
pub use campaign::{
    CampaignListName, CampaignLog, CampaignNote, CampaignRecord, Difficulty, InvestigatorFate,
    InvestigatorRecord, LoggedList, LoggedNote,
};
pub use card::{
    CardInPlay, CardInstanceId, Deck, DeckIndex, DiscardIndex, DiscardPile, Owner, UseKind, Zone,
};
pub use card_dsl::card_data::{SkillKind, Skills};
pub use chaos_bag::{
    resolve_token, ChaosBag, ChaosToken, RevealedToken, TokenModifiers, TokenResolution,
};
pub(crate) use continuation::SpawnSite;
pub use continuation::{
    AcknowledgeDrawFrame, AcknowledgeForcedFrame, ActionResolutionFrame, ActionResume,
    AdditionIndex, AdditionalActionChoiceFrame, AdvanceDeck, AdvanceReverseFrame, AdvanceStep,
    AdvanceTrigger, Answerer, AssetEntry, Assignment, AttackLoopFrame, AttackLoopStage,
    CandidateSource, ClueAllocationFrame, CommittedCard, CommittedCardDestination, CommittedIndex,
    Continuation, ContinuationStack, DamageSource, DealDamageFrame, DealDamageStep, DefeatedEnemy,
    Defeats, DelayedEffect, DelayedEffectsFrame, EffectBaseFrame, EffectFrame, EffectPrompt,
    EliminationFrame, EliminationStep, EmitEventFrame, EmitStep, EncounterCardFrame,
    EncounterCardStep, EncounterDisposition, EncounterDrawFrame, EncounterDrawStep,
    EnemyAttackSource, EnemyPhaseFrame, EnemyResume, EnemyShare, EngagementTieFrame,
    FastWindowFrame, FastWindowKind, Frame, FrameActivity, FrameProfile, HandDiscardCostFrame,
    HandSizeDiscard, HarmDeal, HunterChoice, InFlightSkillTest, InvestigationPhaseFrame,
    InvestigationResume, InvestigatorElimination, InvestigatorShare, InvestigatorTurnFrame,
    MoveEnterFrame, MulliganFrame, MythosPhaseFrame, MythosResume, NativeTailFrame, PendingResults,
    PhaseStep, PlayFromHandFrame, ResolutionCandidate, ResolvedTest, ScenarioEndDisposition,
    ScenarioEndFrame, ScenarioEndStep, ScenarioSetupFrame, ScenarioSetupStep, SkillTestFollowUp,
    SkillTestPosition, SkillTestStep, SlotDiscardFrame, SpawnCandidates, SpawnChoiceFrame,
    St7Result, SubstitutionPromptFrame, SurgeChain, TailSource, TestToken, TiedEngagement,
    TimingMode, TimingPointFrame, TimingPointWindowFrame, TimingSub, TurnChoiceFrame,
    UpkeepPhaseFrame, UpkeepResume, Verdict, WaitingWeaknessesFrame,
};
pub use counter::Counter;
// `define_id!` is used by the id submodules; kept crate-internal.
pub(crate) use counter::define_id;
pub use enemy::{Enemy, EnemyId};
pub use game_state::{
    Act, Agenda, DifficultyBasis, EffectOrigin, GameState, LastingEffect, LastingEffectKind,
    Lifetime, ModifierTarget, RecordedModifier, RecordedModifierKind, SkillSubstitution,
    SkillTestId,
};
pub use in_play::{AbilityUsageRecord, InPlayState, UsageClock};
pub use investigator::{
    AdditionalActionGrant, Capacity, EliminationCause, Investigator, InvestigatorId, Status,
};
pub use location::{Location, LocationId};
pub use phase::{Phase, RoundPosition};
pub use scenario_result::{
    AdjustmentSource, EarnedExperience, ExperienceLine, Offer, ScenarioResult,
};
