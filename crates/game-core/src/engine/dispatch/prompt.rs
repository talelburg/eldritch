//! The prompt table: what a prompt frame asks and who answers it (ADR 0019),
//! read from the frame.
//!
//! Every [`InputRequest`] the engine surfaces is built here, from the frame on
//! top of the continuation stack, by [`request`] and the per-kind helpers it
//! calls. Nothing else assembles one: a native's own pick is stored on the
//! effect frame `NativeCx::suspend` re-pushes, and suspends through [`suspend`]
//! like any step. A step that suspends leaves its frame at
//! rest on top and returns [`suspend`], and a frame pushed by a step that then
//! returns `Done` is surfaced the same way when the `drive` loop meets it. So
//! every prompt can be shown again from the state alone: a state settled with
//! any prompt frame on top shows its prompt, and a native whose exit pushes a
//! framework prompt (a spawn's engagement tie) just returns, the prompt
//! surfacing after it.
//!
//! The table decides only *what* is asked. *Whether* a frame rests is its drive
//! arm's call, because some frames do work before they rest: a window sweeps
//! its lapsed candidates, a deal of damage assigns what no asset can take, a
//! hand-discard cost pays a lone candidate. Those arms do their writes, then
//! return [`suspend`].

use crate::card_registry::CardRegistry;
use crate::engine::dispatch::actions::take;
use crate::engine::dispatch::{
    advance_reverse, cards, choice, clue_allocation, combat, cursor, encounter, ending_choice,
    engagement, forced_triggers, hand_discard_cost, hunters, phases, reaction_windows,
    scenario_setup, skill_test, slots, trauma_choice,
};
use crate::engine::enumerate;
use crate::engine::outcome::{
    ChoiceOption, EngineOutcome, InputRequest, OptionId, OptionTarget, Responder,
};
use crate::state::{
    Answerer, AttackLoopFrame, AttackLoopStage, Continuation, DealDamageFrame, DealDamageStep,
    EffectFrame, EliminationFrame, EliminationStep, FastWindowFrame, GameState, InvestigatorId,
    ScenarioSetupFrame, ScenarioSetupStep, SkillTestStep, SpawnCandidates, TimingPointWindowFrame,
};

/// What `frame` asks when it rests on top of `state`, answered by whom ADR
/// 0019's responder table names, or `None` when it asks nothing: a Driven or
/// Inert frame, or a Prompt-profile frame at a step that is not a question (a
/// skill test between its commit window and its result pause, an effect node
/// not yet stepped).
///
/// This is where a request gets its [`Responder`]: the table pairs each
/// question with who answers it, and this attaches the one to the other.
///
/// Reads `state` as well as the frame where the question depends on the board:
/// the turn menu's legal actions, a window's resolution options, the skill-test
/// under a substitution prompt, who the lead is now.
///
/// A prompt asked of one investigator doesn't start with that investigator's
/// name: the client's prompt strip is headed with the responder's name, so the
/// text would repeat it. Debug builds check this. A group decision (the
/// lead's, or several answerers') isn't checked, since its text may name an
/// investigator other than whoever answers.
pub(crate) fn request(
    frame: &Continuation,
    state: &GameState,
    cards: &CardRegistry,
) -> Option<InputRequest> {
    table(frame, state, cards).map(|(request, responder)| {
        debug_assert!(
            !names_its_addressee(state, &request, responder),
            "a prompt asked of an investigator starts with their name, which the \
             prompt strip already shows: {:?}",
            request.prompt
        );
        request.answered_by(responder)
    })
}

/// Whether `request`'s text starts with the name of the one investigator
/// `responder` names. `false` for a group decision.
fn names_its_addressee(state: &GameState, request: &InputRequest, responder: Responder) -> bool {
    let Responder::Investigator(id) = responder else {
        return false;
    };
    state
        .investigators
        .get(&id)
        .is_some_and(|inv| request.prompt.starts_with(inv.name.as_str()))
}

/// The prompt table: what `frame` asks and who answers it (ADR 0019), or
/// `None` when it asks nothing.
///
/// One exhaustive arm per [`Continuation`] kind with no wildcard, so a new
/// frame kind does not compile until it says what it asks and who answers. It
/// sits beside the frame's [profile](Continuation::profile), which says whether
/// the frame may rest at all; this says what it asks when it does.
#[expect(
    clippy::too_many_lines,
    reason = "one exhaustive match arm per `Continuation` kind"
)]
fn table(
    frame: &Continuation,
    state: &GameState,
    cards: &CardRegistry,
) -> Option<(InputRequest, Responder)> {
    match frame {
        Continuation::InvestigatorTurn(turn) => turn.awaits_menu().then(|| {
            (
                turn_menu(state, cards, turn.investigator),
                Responder::Investigator(turn.investigator),
            )
        }),
        // An empty event window or forced run is closed on sight, never shown.
        // A forced run's order is the lead's (`Priority_of_Simultaneous_Resolution.md`:
        // *"the lead investigator determines the order in which the abilities
        // resolve"*); a reaction window's options each belong to the
        // investigator they are offered to.
        Continuation::TimingPointWindow(TimingPointWindowFrame { candidates, .. }) => {
            (!candidates.is_empty()).then(|| {
                let responder = if frame.is_forced() {
                    lead(state)
                } else {
                    Responder::Several
                };
                (
                    reaction_windows::resolution_request(state, cards, frame, candidates),
                    responder,
                )
            })
        }
        // A framework Fast window holding reaction candidates resolves them like
        // any window; without, it offers the eligible fast plays. Either way
        // each option belongs to the investigator it is offered to.
        Continuation::FastWindow(FastWindowFrame { candidates, .. }) => Some((
            if candidates.is_empty() {
                reaction_windows::fast_window_request(state, cards, frame)
            } else {
                reaction_windows::resolution_request(state, cards, frame, candidates)
            },
            Responder::Several,
        )),
        Continuation::AdvanceReverse(advance) => {
            advance_reverse::ack_request(advance).map(|request| (request, lead(state)))
        }
        // Which ending a table that is out takes: a group decision.
        Continuation::TimingPoint(point) => {
            ending_choice::request(point).map(|request| (request, lead(state)))
        }
        Continuation::AcknowledgeForced(acknowledge) => Some((
            forced_triggers::acknowledge_request(cards, acknowledge),
            Responder::Investigator(acknowledge.candidate.controller),
        )),
        // A drawn encounter card is the drawer's to resolve.
        Continuation::AcknowledgeDraw(acknowledge) => Some((
            encounter::acknowledge_draw_request(state, cards),
            Responder::Investigator(acknowledge.investigator),
        )),
        // A helper's commit is the helper's; every other question a skill test
        // asks is the performer's.
        Continuation::SkillTest(test) => match test.continuation {
            SkillTestStep::AwaitingHelperCommit { helper } => {
                return Some((
                    skill_test::helper_commit_request(state, cards, helper),
                    Responder::Investigator(helper),
                ));
            }
            SkillTestStep::AwaitingCommit => Some(skill_test::commit_request(state, cards)),
            SkillTestStep::AcknowledgeOutcome if state.interactive_acknowledge => {
                Some(skill_test::acknowledge_request())
            }
            SkillTestStep::AwaitingResultOrder { .. } => {
                Some(skill_test::result_order_request(state, cards))
            }
            SkillTestStep::AcknowledgeOutcome
            | SkillTestStep::PreCommitWindow
            | SkillTestStep::NextHelper { .. }
            | SkillTestStep::PreTokenWindow
            | SkillTestStep::Resolving
            | SkillTestStep::DetermineOutcome
            | SkillTestStep::ApplyResultModifiers
            | SkillTestStep::ApplyFollowUp
            | SkillTestStep::CollectResults
            | SkillTestStep::ApplyResults { .. }
            | SkillTestStep::PostRetaliate
            | SkillTestStep::PostOnResolution => None,
        }
        .map(|request| (request, Responder::Investigator(test.investigator))),
        Continuation::SubstitutionPrompt(substitution) => Some((
            skill_test::substitution_request(state),
            Responder::Investigator(substitution.investigator),
        )),
        Continuation::HunterMove(choice) => {
            Some((hunters::choice_request(state, cards, choice), lead(state)))
        }
        // Whom an enemy engages among investigators its prey leaves tied is the
        // lead's (`glossary/Prey.md`).
        Continuation::EngagementTie(frame) => Some((
            engagement::engagement_tie_request(state, cards, frame),
            lead(state),
        )),
        // Which legal location a drawn enemy spawns at is its spawner's
        // (`glossary/Spawn.md`: *"the investigator spawning that enemy decides
        // among those locations"*). Which of its tied prey it spawns engaged
        // with is the lead's (`glossary/Prey.md`).
        Continuation::SpawnChoice(frame) => Some((
            encounter::spawn_choice_request(state, cards, frame),
            match &frame.candidates {
                SpawnCandidates::Locations { spawner, .. } => Responder::Investigator(*spawner),
                SpawnCandidates::Investigators(_) => lead(state),
            },
        )),
        // Who takes the next Investigation turn is a group decision, so the
        // lead's (`glossary/Lead_Investigator.md`).
        Continuation::TurnChoice(choice) => Some((
            phases::turn_choice_request(state, cards, choice),
            lead(state),
        )),
        // Starting setup is done for the whole table, so it is the lead's.
        Continuation::ScenarioSetup(ScenarioSetupFrame { step }) => match step {
            ScenarioSetupStep::AwaitConfirm => Some((scenario_setup::start_request(), lead(state))),
            ScenarioSetupStep::Run | ScenarioSetupStep::BeginRoundOne => None,
        },
        Continuation::HandSizeDiscard(queue) => queue.remaining.first().map(|&head| {
            (
                phases::hand_size_discard_request(state, cards, head),
                Responder::Investigator(head),
            )
        }),
        Continuation::Mulligan(queue) => queue.remaining.first().map(|&head| {
            (
                cards::mulligan_request(state, cards, head),
                Responder::Investigator(head),
            )
        }),
        Continuation::EncounterDraw(queue) => {
            head(&queue.remaining).map(|head| (encounter::encounter_draw_request(), head))
        }
        Continuation::SlotDiscard(slot) => Some((
            slots::slot_discard_request(state, cards, slot),
            Responder::Investigator(slot.investigator),
        )),
        Continuation::AdditionalActionChoice(pending) => Some((
            take::additional_action_request(state, cards, pending),
            Responder::Investigator(pending.investigator),
        )),
        Continuation::HandDiscardCost(cost) => Some((
            hand_discard_cost::request(state, cards, cost),
            Responder::Investigator(cost.investigator),
        )),
        // The order of weaknesses drawn together is the drawer's.
        Continuation::WaitingWeaknesses(weaknesses) => weaknesses.asks_the_order().then(|| {
            (
                cards::waiting_weaknesses::request(state, cards, weaknesses),
                Responder::Investigator(weaknesses.investigator),
            )
        }),
        // `Priority_of_Simultaneous_Resolution.md`: *"If two or more forced
        // abilities (including delayed effects) would resolve at the same time,
        // the lead investigator determines the order in which the abilities
        // resolve."*
        Continuation::DelayedEffects(delayed) => delayed.asks_the_order().then(|| {
            (
                skill_test::delayed_effects_request(state, cards, delayed),
                lead(state),
            )
        }),
        // A contributor's share of a group clue spend is theirs to settle.
        Continuation::ClueAllocation(allocation) => {
            clue_allocation::request(state, cards, allocation)
                .map(|(request, contributor)| (request, Responder::Investigator(contributor)))
        }
        Continuation::AttackLoop(AttackLoopFrame {
            investigator,
            remaining_attackers,
            stage,
            ..
        }) => match stage {
            AttackLoopStage::PickOrder => Some((
                combat::order_pick_request(state, cards, remaining_attackers),
                Responder::Investigator(*investigator),
            )),
            AttackLoopStage::Attacking => None,
        },
        Continuation::DealDamage(frame @ DealDamageFrame { step, .. }) => match step {
            DealDamageStep::Distribute { to_assign } => {
                to_assign.first().map(|&(investigator, asked)| {
                    (
                        combat::distribution_request(state, cards, frame, investigator, asked),
                        Responder::Investigator(investigator),
                    )
                })
            }
            DealDamageStep::Announce | DealDamageStep::Finish => None,
        },
        // Which trauma a defeat by damage and horror at once gives is the
        // defeated investigator's to choose, eliminated or not.
        Continuation::Elimination(EliminationFrame { step, .. }) => match step {
            EliminationStep::ChooseTrauma { to_ask } => to_ask.first().map(|&investigator| {
                (
                    trauma_choice::request(state, cards, investigator),
                    Responder::Investigator(investigator),
                )
            }),
            EliminationStep::FireWeaknessGameEnd | EliminationStep::RunSteps => None,
        },
        // An effect's choice is its controller's; a search's choice, the
        // investigator whose deck it searches; a tie the card leaves open, the
        // lead's. Its prompt records which.
        Continuation::Effect(
            EffectFrame::Leaf { prompt, ctx, .. } | EffectFrame::Designated { prompt, ctx, .. },
        ) => prompt.as_ref().map(|prompt| {
            (
                choice::effect_request(prompt),
                match prompt.answered_by {
                    Answerer::Controller => Responder::Investigator(ctx.controller),
                    Answerer::Lead => lead(state),
                    Answerer::Investigator(who) => Responder::Investigator(who),
                },
            )
        }),
        Continuation::Effect(EffectFrame::Seq { .. } | EffectFrame::ForEach { .. })
        | Continuation::EmitEvent(_)
        | Continuation::EncounterCard(_)
        | Continuation::PlayFromHand(_)
        | Continuation::MoveEnter(_)
        | Continuation::ActionResolution(_)
        | Continuation::NativeTail(_)
        | Continuation::EffectBase(_)
        | Continuation::ScenarioEnd(_)
        | Continuation::MythosPhase(_)
        | Continuation::InvestigationPhase(_)
        | Continuation::EnemyPhase(_)
        | Continuation::UpkeepPhase(_) => None,
    }
}

/// The lead now, answering a group decision.
///
/// Some group decisions still run once every investigator is eliminated: how
/// the scenario ends, and an advance's acknowledge and a forced run, which are
/// part of the ending's resolution. Nobody is Active then, and
/// whoever led last answers ([`cursor::the_lead_or_last`]).
///
/// # Panics
///
/// If nobody is Active and the state stores no lead, which only a state with
/// no seats does. A group decision then has nobody to make it.
fn lead(state: &GameState) -> Responder {
    Responder::Lead(
        cursor::the_lead_or_last(state)
            .expect("a group decision is asked in a state with no seats"),
    )
}

/// A queue frame's head: the investigator it is asking now. `None` for an
/// empty queue, which asks nothing.
fn head(remaining: &[InvestigatorId]) -> Option<Responder> {
    remaining.first().copied().map(Responder::Investigator)
}

/// Suspend on the frame on top of `state`: the `AwaitingInput` carrying what
/// it asks ([`request`]). The one way the engine suspends — a step that rests
/// its frame on top returns this.
///
/// # Panics
///
/// If the stack is empty or its top frame asks nothing. Either is an engine
/// bug: the caller suspended on a frame that is not at rest as a prompt.
pub(crate) fn suspend(state: &GameState, cards: &CardRegistry) -> EngineOutcome {
    let top = state
        .continuations
        .top()
        .expect("prompt::suspend: the continuation stack is empty");
    let request = request(top, state, cards)
        .unwrap_or_else(|| panic!("prompt::suspend: the top frame asks nothing: {top:?}"));
    EngineOutcome::AwaitingInput { request }
}

/// The open-turn action menu: the legal-action enumeration as a `PickSingle`.
/// `OptionId(i)` indexes
/// [`legal_actions`](crate::engine::enumerate::legal_actions); the
/// `InvestigatorTurn` arm of `resolve_input` re-enumerates and dispatches.
///
/// The prompt itself is anchored to the acting investigator's turn control, so a
/// host can suppress its "Choose an action" text structurally rather than by
/// matching the string (ADR 0011).
fn turn_menu(
    state: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
) -> InputRequest {
    let options = enumerate::legal_actions(state, cards)
        .iter()
        .enumerate()
        .map(|(i, a)| {
            ChoiceOption::new(
                OptionId(u32::try_from(i).unwrap_or(u32::MAX)),
                a.label(state, cards),
            )
            .maybe_at(a.target(state))
        })
        .collect();
    InputRequest::pick_single("Choose an action", options)
        .at(OptionTarget::TurnControl(investigator))
}
