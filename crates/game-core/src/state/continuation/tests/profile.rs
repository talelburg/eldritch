use super::*;
use crate::engine::SetupOp;
use crate::state::{AbilitySource, ChaosToken, TokenResolution};
use crate::test_support;

fn candidate() -> ResolutionCandidate {
    ResolutionCandidate::new(
        CardCode::new("01022"),
        InvestigatorId(1),
        AbilityAddress::Printed(0),
        CandidateSource::Hand,
    )
}

fn timing_point_window(candidates: Vec<ResolutionCandidate>) -> Continuation {
    Continuation::TimingPointWindow(TimingPointWindowFrame {
        event: TimingEvent::RoundEnded,
        bucket: EventTiming::After,
        mode: TimingMode::Reaction,
        candidates,
        passed: Vec::new(),
    })
}

fn fast_window(candidates: Vec<ResolutionCandidate>) -> Continuation {
    Continuation::FastWindow(FastWindowFrame {
        candidates,
        kind: FastWindowKind::Phase(PhaseStep::MythosAfterDraws),
        passed: Vec::new(),
    })
}

fn attack_loop(stage: AttackLoopStage) -> Continuation {
    Continuation::AttackLoop(AttackLoopFrame {
        investigator: InvestigatorId(1),
        remaining_attackers: vec![EnemyId(2), EnemyId(3)],
        source: EnemyAttackSource::EnemyPhase,
        stage,
    })
}

fn deal_damage(step: DealDamageStep) -> Continuation {
    Continuation::DealDamage(DealDamageFrame {
        deal: test_support::deal_to_one(
            DamageSource::Effect { origin: None },
            InvestigatorId(1),
            Assignment::default(),
        ),
        direct: false,
        step,
    })
}

fn investigator_turn(ending: bool) -> Continuation {
    Continuation::InvestigatorTurn(InvestigatorTurnFrame {
        ending,
        ..InvestigatorTurnFrame::open(InvestigatorId(1))
    })
}

// --- Eight answers a phase-anchor catch-all gets wrong ----------------------
//
// A `!is_phase_anchor()` catch-all would answer `true` for six
// framework-internal frames input routing rejects, and `false` for two frames
// routing accepts. Each is pinned here so its answer is explicit rather than a
// side effect.

#[test]
fn an_encounter_card_disposal_does_not_await_input() {
    let f = Continuation::EncounterCard(test_support::test_encounter_card(
        InvestigatorId(1),
        "01163",
    ));
    assert!(!f.awaits_input());
}

#[test]
fn a_hand_play_disposal_does_not_await_input() {
    let f = Continuation::PlayFromHand(PlayFromHandFrame {
        investigator: InvestigatorId(1),
        card: Some(CardCode::new("01022")),
    });
    assert!(!f.awaits_input());
}

#[test]
fn the_entered_location_half_of_a_move_does_not_await_input() {
    let f = Continuation::MoveEnter(MoveEnterFrame {
        investigator: InvestigatorId(1),
        destination: LocationId(2),
    });
    assert!(!f.awaits_input());
}

#[test]
fn the_emit_event_coordinator_does_not_await_input() {
    let f = Continuation::EmitEvent(EmitEventFrame {
        event: TimingEvent::RoundEnded,
        step: EmitStep::When,
        prevented: false,
    });
    assert!(!f.awaits_input());
}

#[test]
fn the_timing_point_coordinator_does_not_await_input() {
    let f = Continuation::TimingPoint(TimingPointFrame {
        event: TimingEvent::RoundEnded,
        bucket: EventTiming::When,
        sub: TimingSub::Forced(Vec::new()),
    });
    assert!(!f.awaits_input());
}

#[test]
fn a_timing_point_asking_how_the_scenario_ends_awaits_input() {
    let f = Continuation::TimingPoint(TimingPointFrame {
        event: TimingEvent::RoundEnded,
        bucket: EventTiming::At,
        sub: TimingSub::ChooseEnding(Vec::new()),
    });
    assert_eq!(f.profile(), profile(PROMPT, COMPLETE));
}

#[test]
fn an_attack_loop_at_its_order_pick_awaits_input() {
    assert!(attack_loop(AttackLoopStage::PickOrder).awaits_input());
}

/// A framework Fast window is a prompt whether or not it holds candidates —
/// `Skip` closes it through `resolve_input`.
#[test]
fn an_empty_fast_window_awaits_input() {
    assert!(fast_window(Vec::new()).awaits_input());
}

// --- Value-level splits ----------------------------------------------------
//
// Frames whose profile depends on their payload, not just their variant.

const DRIVEN: FrameActivity = FrameActivity::Driven;
const PROMPT: FrameActivity = FrameActivity::Prompt;
const INERT: FrameActivity = FrameActivity::Inert;
const CANCEL: ScenarioEndDisposition = ScenarioEndDisposition::Cancel;
const COMPLETE: ScenarioEndDisposition = ScenarioEndDisposition::Complete;

fn profile(activity: FrameActivity, scenario_end: ScenarioEndDisposition) -> FrameProfile {
    FrameProfile {
        activity,
        scenario_end,
    }
}

/// An event window with candidates is the prompt; an empty one is closed by the
/// `drive` loop on sight (its candidates are exhausted only by firing).
#[test]
fn a_timing_point_window_is_a_prompt_only_while_it_has_candidates() {
    assert_eq!(
        timing_point_window(vec![candidate()]).profile().activity,
        PROMPT
    );
    assert_eq!(timing_point_window(Vec::new()).profile().activity, DRIVEN);
}

/// The candidates split is the event window's alone.
#[test]
fn a_fast_window_is_a_prompt_with_or_without_candidates() {
    assert_eq!(fast_window(vec![candidate()]).profile().activity, PROMPT);
    assert_eq!(fast_window(Vec::new()).profile().activity, PROMPT);
}

#[test]
fn the_open_turn_is_a_prompt_and_its_ending_tail_is_driven() {
    assert_eq!(investigator_turn(false).profile().activity, PROMPT);
    assert_eq!(investigator_turn(true).profile().activity, DRIVEN);
}

#[test]
fn a_deal_of_damage_is_a_prompt_only_while_distributing() {
    let distribute = DealDamageStep::Distribute {
        to_assign: vec![(InvestigatorId(1), HarmAmount::new(1, 0))],
    };
    assert_eq!(deal_damage(distribute).profile().activity, PROMPT);
    for step in [DealDamageStep::Announce, DealDamageStep::Finish] {
        assert_eq!(
            deal_damage(step.clone()).profile().activity,
            DRIVEN,
            "{step:?}"
        );
    }
}

#[test]
fn an_attack_loop_is_a_prompt_at_its_order_pick_and_driven_while_attacking() {
    assert_eq!(
        attack_loop(AttackLoopStage::PickOrder).profile().activity,
        PROMPT
    );
    assert_eq!(
        attack_loop(AttackLoopStage::Attacking).profile().activity,
        DRIVEN
    );
}

/// ADR 0004: the reaction window is an opportunity, its forced-run twin is
/// mandatory resolution — the disposition's one value-level split.
#[test]
fn a_reaction_window_cancels_and_its_forced_run_twin_completes() {
    let window = |mode| {
        Continuation::TimingPointWindow(TimingPointWindowFrame {
            event: TimingEvent::GameEnd,
            bucket: EventTiming::After,
            mode,
            candidates: vec![candidate()],
            passed: Vec::new(),
        })
    };
    assert_eq!(window(TimingMode::Reaction).profile().scenario_end, CANCEL);
    assert_eq!(window(TimingMode::Forced).profile().scenario_end, COMPLETE);
}

// --- Every variant ---------------------------------------------------------

/// One row per variant (and per value-level split), so each profile is pinned
/// here as well as decided by the exhaustive match in `profile`.
///
/// Shared with the stack's wire-format test (`stack.rs`), whose fixture is
/// these frames serialised.
#[expect(
    clippy::too_many_lines,
    reason = "one table row per `Continuation` variant, which reads better flat than split by role"
)]
pub(super) fn every_variant_rows() -> Vec<(Continuation, FrameProfile)> {
    let ctx = EvalContext::for_controller(InvestigatorId(1));
    let delayed = DelayedEffect {
        effect: Effect::DiscardSelf,
        ctx: ctx.clone(),
    };
    vec![
        // Windows.
        (timing_point_window(Vec::new()), profile(DRIVEN, CANCEL)),
        (
            timing_point_window(vec![candidate()]),
            profile(PROMPT, CANCEL),
        ),
        // A Fast event played from the top of the discard pile under a
        // permission (Wendy's Amulet 01014).
        (
            timing_point_window(vec![ResolutionCandidate::new(
                CardCode::new("01079"),
                InvestigatorId(1),
                AbilityAddress::Printed(0),
                CandidateSource::TopOfDiscardPile {
                    permission: CardInstanceId(7),
                },
            )]),
            profile(PROMPT, CANCEL),
        ),
        (
            Continuation::TimingPointWindow(TimingPointWindowFrame {
                event: TimingEvent::RoundEnded,
                bucket: EventTiming::When,
                mode: TimingMode::Forced,
                candidates: vec![candidate(), candidate()],
                passed: Vec::new(),
            }),
            profile(PROMPT, COMPLETE),
        ),
        (fast_window(Vec::new()), profile(PROMPT, CANCEL)),
        (fast_window(vec![candidate()]), profile(PROMPT, CANCEL)),
        // Mandatory resolution that surfaces its own prompt.
        (
            Continuation::AdvanceReverse(AdvanceReverseFrame {
                deck: AdvanceDeck::Agenda,
                from: 0,
                leaving_code: CardCode::new("01105"),
                step: AdvanceStep::AwaitAck,
                trigger: AdvanceTrigger::Forced,
            }),
            profile(PROMPT, COMPLETE),
        ),
        (
            Continuation::AcknowledgeForced(AcknowledgeForcedFrame {
                candidate: candidate(),
            }),
            profile(PROMPT, COMPLETE),
        ),
        (
            Continuation::AcknowledgeDraw(AcknowledgeDrawFrame {
                investigator: InvestigatorId(1),
            }),
            profile(PROMPT, COMPLETE),
        ),
        (
            // At a helper's commit prompt, with a card already committed by
            // another helper, so the wire pins both the committer and the step.
            Continuation::SkillTest(InFlightSkillTest {
                committed: vec![CommittedCard::new(
                    CardCode::new("01093"),
                    InvestigatorId(3),
                )],
                continuation: SkillTestStep::AwaitingHelperCommit {
                    helper: InvestigatorId(2),
                },
                ..test_support::test_skill_test(
                    SkillTestId(0),
                    InvestigatorId(1),
                    SkillKind::Willpower,
                    SkillTestKind::Plain,
                    3,
                )
            }),
            profile(PROMPT, COMPLETE),
        ),
        (
            Continuation::SubstitutionPrompt(SubstitutionPromptFrame {
                investigator: InvestigatorId(1),
            }),
            profile(PROMPT, COMPLETE),
        ),
        (
            Continuation::SlotDiscard(SlotDiscardFrame {
                investigator: InvestigatorId(1),
                card: None,
                entry: AssetEntry::PlayedFromHand,
            }),
            profile(PROMPT, COMPLETE),
        ),
        // A drawn enemy in limbo, unlike an engagement tie's.
        (
            Continuation::SpawnChoice(SpawnChoiceFrame::new(
                CardCode::new("01169"),
                Owner::EncounterDeck,
                SpawnCandidates::Locations {
                    spawner: InvestigatorId(1),
                    locations: vec![LocationId(1), LocationId(2)],
                },
            )),
            profile(PROMPT, COMPLETE),
        ),
        (
            Continuation::HandDiscardCost(HandDiscardCostFrame {
                investigator: InvestigatorId(1),
                code: CardCode::new("01005"),
            }),
            profile(PROMPT, COMPLETE),
        ),
        // Which waiting weakness is next is a question only while two wait.
        (
            Continuation::WaitingWeaknesses(WaitingWeaknessesFrame {
                investigator: InvestigatorId(1),
                waiting: vec![CardCode::new("01096"), CardCode::new("01015")],
            }),
            profile(PROMPT, COMPLETE),
        ),
        (
            Continuation::WaitingWeaknesses(WaitingWeaknessesFrame {
                investigator: InvestigatorId(1),
                waiting: vec![CardCode::new("01015")],
            }),
            profile(DRIVEN, COMPLETE),
        ),
        // Which delayed effect is next is a question only while two different
        // ones wait (`two_different_delayed_effects_are_a_prompt`), and one that
        // has not started is dropped once the scenario has ended.
        (
            Continuation::DelayedEffects(DelayedEffectsFrame {
                waiting: vec![delayed.clone(), delayed.clone()],
            }),
            profile(DRIVEN, CANCEL),
        ),
        (
            Continuation::DelayedEffects(DelayedEffectsFrame {
                waiting: vec![delayed],
            }),
            profile(DRIVEN, CANCEL),
        ),
        (
            Continuation::ClueAllocation(ClueAllocationFrame {
                contributors: vec![InvestigatorId(2), InvestigatorId(1)],
                shares: vec![1],
                threshold: 4,
            }),
            profile(PROMPT, COMPLETE),
        ),
        (
            Continuation::Effect(EffectFrame::Leaf {
                effect: Box::new(Effect::Seq(vec![])),
                ctx: ctx.clone(),
                prompt: None,
            }),
            profile(PROMPT, COMPLETE),
        ),
        (
            Continuation::Effect(EffectFrame::Seq {
                effects: vec![],
                next: 0,
                ctx: ctx.clone(),
            }),
            profile(PROMPT, COMPLETE),
        ),
        (
            Continuation::Effect(EffectFrame::ForEach {
                targets: vec![],
                next: 0,
                body: Box::new(Effect::Seq(vec![])),
                ctx,
            }),
            profile(PROMPT, COMPLETE),
        ),
        (
            deal_damage(DealDamageStep::Distribute {
                to_assign: vec![(InvestigatorId(1), HarmAmount::new(0, 1))],
            }),
            profile(PROMPT, COMPLETE),
        ),
        // Framework prompts the ended scenario cancels.
        (
            Continuation::HunterMove(HunterChoice::Move {
                enemy: EnemyId(3),
                candidates: vec![LocationId(2), LocationId(3)],
            }),
            profile(PROMPT, CANCEL),
        ),
        (
            Continuation::EngagementTie(EngagementTieFrame::new(vec![TiedEngagement::new(
                EnemyId(2),
                vec![InvestigatorId(1), InvestigatorId(2)],
            )])),
            profile(PROMPT, CANCEL),
        ),
        (
            Continuation::TurnChoice(TurnChoiceFrame::new(vec![
                InvestigatorId(2),
                InvestigatorId(1),
            ])),
            profile(PROMPT, CANCEL),
        ),
        (
            Continuation::HandSizeDiscard(HandSizeDiscard {
                remaining: vec![InvestigatorId(1)],
            }),
            profile(PROMPT, CANCEL),
        ),
        (
            Continuation::Mulligan(MulliganFrame {
                remaining: vec![InvestigatorId(1)],
            }),
            profile(PROMPT, CANCEL),
        ),
        (
            Continuation::EncounterDraw(EncounterDrawFrame::new(vec![InvestigatorId(1)])),
            profile(PROMPT, CANCEL),
        ),
        (investigator_turn(false), profile(PROMPT, CANCEL)),
        (
            attack_loop(AttackLoopStage::PickOrder),
            profile(PROMPT, CANCEL),
        ),
        // Framework sequence the loop drives.
        (investigator_turn(true), profile(DRIVEN, CANCEL)),
        (
            Continuation::InvestigatorTurn(InvestigatorTurnFrame {
                player_window_owed: true,
                ..InvestigatorTurnFrame::open(InvestigatorId(1))
            }),
            profile(DRIVEN, CANCEL),
        ),
        (
            attack_loop(AttackLoopStage::Attacking),
            profile(DRIVEN, CANCEL),
        ),
        (
            Continuation::EncounterDraw(EncounterDrawFrame {
                step: EncounterDrawStep::Drawing,
                ..EncounterDrawFrame::new(vec![InvestigatorId(1)])
            }),
            profile(DRIVEN, CANCEL),
        ),
        // A drawn card already disposed of, its surge still to be read.
        (
            Continuation::EncounterCard(EncounterCardFrame {
                step: EncounterCardStep::ReadSurge,
                ..test_support::test_encounter_card(InvestigatorId(1), "01116")
            }),
            profile(DRIVEN, CANCEL),
        ),
        // Internal sequencing the loop drives, which completes.
        (
            Continuation::EmitEvent(EmitEventFrame {
                event: TimingEvent::RoundEnded,
                step: EmitStep::After,
                prevented: false,
            }),
            profile(DRIVEN, COMPLETE),
        ),
        // A condition carrying a payload: the revealed token rides the event.
        (
            Continuation::EmitEvent(EmitEventFrame {
                event: TimingEvent::ChaosTokenRevealed {
                    investigator: InvestigatorId(1),
                    token: RevealedToken {
                        token: ChaosToken::Skull,
                        counts_as: ChaosToken::Skull,
                        resolution: TokenResolution::Modifier(-1),
                    },
                },
                step: EmitStep::When,
                prevented: false,
            }),
            profile(DRIVEN, COMPLETE),
        ),
        (
            Continuation::TimingPoint(TimingPointFrame {
                event: TimingEvent::RoundEnded,
                bucket: EventTiming::After,
                sub: TimingSub::Reaction,
            }),
            profile(DRIVEN, COMPLETE),
        ),
        (
            Continuation::EncounterCard(test_support::test_encounter_card(
                InvestigatorId(1),
                "01116",
            )),
            profile(DRIVEN, COMPLETE),
        ),
        (
            Continuation::PlayFromHand(PlayFromHandFrame {
                investigator: InvestigatorId(1),
                card: None,
            }),
            profile(DRIVEN, COMPLETE),
        ),
        (
            Continuation::MoveEnter(MoveEnterFrame {
                investigator: InvestigatorId(1),
                destination: LocationId(2),
            }),
            profile(DRIVEN, COMPLETE),
        ),
        (
            Continuation::ActionResolution(ActionResolutionFrame {
                investigator: InvestigatorId(1),
                resume: ActionResume::Resource,
            }),
            profile(DRIVEN, COMPLETE),
        ),
        (
            deal_damage(DealDamageStep::Announce),
            profile(DRIVEN, COMPLETE),
        ),
        (
            Continuation::Elimination(EliminationFrame {
                remaining: vec![InvestigatorId(1)],
                step: EliminationStep::ChooseTrauma {
                    to_ask: vec![InvestigatorId(1)],
                },
            }),
            profile(PROMPT, COMPLETE),
        ),
        (
            Continuation::Elimination(EliminationFrame {
                remaining: vec![InvestigatorId(1)],
                step: EliminationStep::FireWeaknessGameEnd,
            }),
            profile(DRIVEN, COMPLETE),
        ),
        (
            Continuation::Elimination(EliminationFrame {
                remaining: vec![InvestigatorId(1)],
                step: EliminationStep::RunSteps,
            }),
            profile(DRIVEN, COMPLETE),
        ),
        (
            Continuation::NativeTail(NativeTailFrame {
                source: TailSource::Native("test:native".to_owned()),
                ops: vec![
                    NativeOp::ResolveEncounterCard {
                        investigator: InvestigatorId(1),
                        code: CardCode::new("_synth_treachery"),
                    },
                    NativeOp::PlaceDoom {
                        on: AbilitySource::Agenda,
                        count: 1,
                    },
                ],
                next: 1,
            }),
            profile(DRIVEN, COMPLETE),
        ),
        (
            Continuation::NativeTail(NativeTailFrame {
                source: TailSource::Setup,
                ops: vec![NativeOp::Setup(SetupOp::ShuffleEncounterDeck)],
                next: 0,
            }),
            profile(DRIVEN, COMPLETE),
        ),
        (
            Continuation::EffectBase(EffectBaseFrame {
                parked: vec![EmitEventFrame {
                    event: TimingEvent::RoundEnded,
                    step: EmitStep::At,
                    prevented: false,
                }],
            }),
            profile(DRIVEN, COMPLETE),
        ),
        // Setup awaiting the lead, still to run, or to finish: what follows the
        // mulligans.
        (
            Continuation::ScenarioSetup(ScenarioSetupFrame {
                step: ScenarioSetupStep::AwaitConfirm,
            }),
            profile(PROMPT, CANCEL),
        ),
        (
            Continuation::ScenarioSetup(ScenarioSetupFrame {
                step: ScenarioSetupStep::Run,
            }),
            profile(DRIVEN, CANCEL),
        ),
        (
            Continuation::ScenarioSetup(ScenarioSetupFrame {
                step: ScenarioSetupStep::BeginRoundOne,
            }),
            profile(DRIVEN, CANCEL),
        ),
        (
            Continuation::ScenarioEnd(ScenarioEndFrame {
                step: ScenarioEndStep::EmitGameEnd,
            }),
            profile(DRIVEN, COMPLETE),
        ),
        (
            Continuation::ScenarioEnd(ScenarioEndFrame {
                step: ScenarioEndStep::Resolve,
            }),
            profile(DRIVEN, COMPLETE),
        ),
        (
            Continuation::ScenarioEnd(ScenarioEndFrame {
                step: ScenarioEndStep::CountExperience,
            }),
            profile(DRIVEN, COMPLETE),
        ),
        // Phase anchors: woken only when a child frame pops.
        (
            Continuation::MythosPhase(MythosPhaseFrame {
                resume: MythosResume::Entry,
            }),
            profile(INERT, CANCEL),
        ),
        (
            Continuation::InvestigationPhase(InvestigationPhaseFrame::at(
                InvestigationResume::TurnBegins,
            )),
            profile(INERT, CANCEL),
        ),
        (
            Continuation::EnemyPhase(EnemyPhaseFrame {
                resume: EnemyResume::HuntersAfter(EnemyId(1)),
            }),
            profile(INERT, CANCEL),
        ),
        (
            Continuation::UpkeepPhase(UpkeepPhaseFrame {
                resume: UpkeepResume::Begins,
            }),
            profile(INERT, CANCEL),
        ),
    ]
}

#[test]
fn every_frame_has_the_profile_its_role_requires() {
    for (frame, expected) in every_variant_rows() {
        assert_eq!(frame.profile(), expected, "{frame:?}");
    }
}

/// Apart from [`every_variant_rows`], whose frames are the wire fixture's.
#[test]
fn two_different_delayed_effects_are_a_prompt() {
    let delayed = |effect| DelayedEffect {
        effect,
        ctx: EvalContext::for_controller(InvestigatorId(1)),
    };
    let frame = Continuation::DelayedEffects(DelayedEffectsFrame {
        waiting: vec![delayed(Effect::DiscardSelf), delayed(Effect::Cancel)],
    });
    assert_eq!(frame.profile(), profile(PROMPT, CANCEL));
}
