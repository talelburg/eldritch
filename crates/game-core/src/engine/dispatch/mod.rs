//! The action entry points, the [`drive`] loop that steps the continuation
//! stack, and [`resolve_input`]'s routing of an answer to the prompt on top.
//!
//! An action mutates the state in place and pushes the resulting events onto
//! the events buffer, returning the [`EngineOutcome`]. [`apply_player_action`]
//! is the entry point for a logged action; the handlers themselves live in the
//! submodules.

use crate::action::{InputResponse, PlayerAction, RosterEntry};
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::enumerate::TurnAction;
use crate::engine::outcome::EngineOutcome;
use crate::engine::{enumerate, evaluator, native_tail, Cx, StartingBoard};
use crate::state::{
    ActionResolutionFrame, ActionResume, Continuation, EffectFrame, FastWindowFrame, GameState,
    InvestigatorId, Status,
};
pub(crate) use control::take_control;

mod abilities;
pub(crate) mod act_agenda;
pub(crate) mod actions;
// pub(super): the resumable act/agenda-advance sub-process; driven by the
// `drive` loop and resumed via `resolve_input`.
pub(super) mod advance_reverse;
pub(crate) mod campaign_log;
// pub(super): engine/mod.rs re-exports `resolve_grounded_choice` (pub) for
// the `cards` crate's native picks (Crypt Chill 01167, Dynamite Blast 01024).
pub(super) mod choice;
mod clue_allocation;
// pub(crate): the evaluator's clue effects reach it from engine/.
pub(crate) mod clues;
// pub(super): evaluator reaches grant_resources via the full path
// crate::engine::dispatch::cards::grant_resources (a sibling of dispatch).
pub(super) mod cards;
// pub(super): the one trigger-dispatch chokepoint; engine/mod.rs
// re-exports queue_event + TimingEvent via pub(crate) for the GameEnd site.
pub(super) mod emit;
// pub(crate): the evaluator's damage effects and `NativeCx::deal_damage_to_enemy`
// (Guard Dog 01021's retaliate native) reach it from engine/.
pub(crate) mod combat;
mod control;
pub(super) mod coordinator;
pub(super) mod cursor;
// pub(super): `NativeOp` defeats by card ability through it.
pub(super) mod defeat;
// pub(super): `NativeOp` reaches suffer_trauma via the full path
// crate::engine::dispatch::elimination (a sibling of dispatch).
pub(super) mod elimination;
pub(super) mod encounter;
mod ending_choice;
// pub(crate): the evaluator's `Effect::Disengage` and `NativeCx` reach the
// engagement exits from engine/.
pub(crate) mod engagement;
pub(super) mod experience;
pub(super) mod forced_triggers;
// The hand-discard cost's choice frame, which activated and triggered
// abilities both park their effect beneath.
mod hand_discard_cost;
// The subset pick from one investigator's hand that the commit window, the
// mulligan and the hand-size discard share.
mod hand_pick;
pub(crate) mod hunters;
// Play and activate legality: the validators the handlers, the turn menu and
// the Fast-window enumeration ask.
pub(crate) mod legality;
mod trigger_scan;
// The initiation gate (ADR 0017): every play and ability path asks it whether.
mod initiation;
pub(crate) mod movement;
pub(super) mod phases;
// pub(super): `NativeCx::place_investigator` forwards to it (Trapped 01108's
// reverse).
pub(super) mod placement;
// `NativeCx::put_set_aside_card_into_play` and
// `NativeCx::put_set_aside_location_into_play` forward to it (The Gathering's
// Act-2 and Act-1 reverses).
pub(crate) mod set_aside;
// The prompt table: what every prompt frame asks, and the one way the engine
// suspends.
pub(crate) mod prompt;
// `pub(crate)` so the evaluator can reach `open_queued_reaction_window`; other
// items stay `pub(super)`-to-dispatch.
pub(crate) mod reaction_windows;
pub(crate) mod reveal;
// What a scenario's setup and its resolution share: one run of a module's
// function as one effect.
mod scenario_effect;
// The scenario's ending, the `ScenarioEnd` frame's driver.
mod scenario_end;
// `SetupCx`'s setup-only exits forward to it.
pub(crate) mod scenario_setup;
// pub(super): engine::evaluator reaches start_skill_test for Effect::SkillTest.
pub(super) mod skill_test;
// pub(super): slot-capacity table + deficit math for asset slot enforcement.
pub(super) mod slots;
// The step function every owned driver goes through (ADR 0025).
pub(crate) mod step;
pub(crate) mod threat_area;
// pub(super): `NativeCx::move_horror` (The Necronomicon 01009's effect)
// forwards to it, and engine/mod.rs re-exports `MoveHorrorError`.
pub(super) mod tokens;
mod trauma_choice;
// pub(super): `NativeCx::spend_uses` and `NativeCx::move_uses_to_resource_pool`
// (Forbidden Knowledge 01058's effect) forward to it, and engine/mod.rs
// re-exports `SpendUsesError` and `MoveUsesError`.
pub(super) mod uses;

/// Dispatch one enumerated open-turn action (the internal id→action map target).
/// The same handlers `apply_player_action`'s typed arms call; behaviour-identical.
/// Called from the `InvestigatorTurn { ending: false }` arm of `resolve_input`.
pub(crate) fn dispatch_turn_action(cx: &mut Cx, action: &TurnAction) -> EngineOutcome {
    match action {
        TurnAction::EndTurn => phases::end_turn(cx),
        TurnAction::Move {
            investigator,
            destination,
        } => actions::r#move::handle(cx, *investigator, *destination),
        TurnAction::Investigate { investigator } => actions::investigate::handle(cx, *investigator),
        TurnAction::Resource { investigator } => actions::resource::handle(cx, *investigator),
        TurnAction::Draw { investigator } => actions::draw::handle(cx, *investigator),
        TurnAction::Fight {
            investigator,
            enemy,
        } => actions::fight::handle(cx, *investigator, *enemy),
        TurnAction::Evade {
            investigator,
            enemy,
        } => actions::evade::handle(cx, *investigator, *enemy),
        TurnAction::Engage {
            investigator,
            enemy,
        } => actions::engage::handle(cx, *investigator, *enemy),
        TurnAction::PlayCard {
            investigator,
            source,
        } => cards::play_card(cx, *investigator, *source),
        TurnAction::ActivateAbility {
            investigator,
            source,
            address,
        } => abilities::activate_ability(cx, *investigator, *source, address),
        TurnAction::AdvanceAct { investigator } => {
            act_agenda::advance_act_action(cx, *investigator)
        }
    }
}

/// Apply a [`PlayerAction`] to the state, pushing events.
///
/// The wire surface is a single variant:
/// [`ResolveInput`](PlayerAction::ResolveInput) — the open-turn action menu and
/// every framework suspension (mulligan, encounter draw, skill-test commit,
/// reaction/Fast windows, choices, soak distribution) all round-trip through
/// this one channel. Creating a game is the non-logged `start_game` entry
/// point; it never crosses this function.
///
/// Pending-prompt protection is structural: `resolve_input` validates the
/// response against the live frame.
///
/// That structure also carries a rule rather than merely an action model: a
/// *player* acts only where the game offers a window, and with `ResolveInput`
/// the only wire variant, an interjection with no live frame to answer has no
/// representation at all. The official FAQ is consistent with the shape — asked
/// whether Lola Hayes's `[fast]` ability can be used *"in the middle of
/// resolving another ability"*, it answers *"As long as it is during a \[fast\]
/// player window, yes."*
/// (`data/official-faq/Frequently_Asked_Questions.md`), conditioning the
/// permission on a window rather than granting it by the moment. A **Forced**
/// ability is the exception the same FAQ states and the forced path implements:
/// it needs no window and nests where it fires.
pub(crate) fn apply_player_action(cx: &mut Cx, action: &PlayerAction) -> EngineOutcome {
    let outcome = match action {
        PlayerAction::ResolveInput {
            investigator,
            response,
        } => resolve_input(cx, *investigator, response),
    };

    // The mulligan loop drains through `ResolveInput`, and `resume_mulligan`
    // begins the Investigation phase itself once the last investigator has
    // mulliganed, so there is no outer-boundary kickoff here.

    // Reaction windows open at the step boundary inside the handler
    // that queued them (see `advance`), not at this outer
    // boundary — the Rules Reference clause "after… may be used
    // immediately after that triggering condition's impact upon the
    // game state has resolved" is mid-action, not post-action. Any
    // future action that queues a window outside the skill-test
    // driver must add its own boundary check; there's no fallback
    // here.

    // Run the main loop: advance any `*Phase` anchor a handler
    // left on top (a phase transition), carrying the cascade forward until it
    // blocks on a prompt (the open turn included) or reaches terminal.
    drive(cx, outcome)
}

/// The uniform main loop. Given the action's `outcome`,
/// advance the top continuation frame until the engine blocks or idles.
/// [`drive_frames`] is the loop proper; this wrapper owns the one rule that
/// applies to *every* suspension the engine can surface, wherever it came from.
///
/// A `Rejected` outcome, and any suspension, passes straight through — unless
/// it is the prompt of a frame the scenario's ending has cancelled, in
/// which case the prompt is dropped and driving resumes. That covers a
/// suspension a step raised by resting its frame and suspending on it rather
/// than returning to the loop head (Mythos step 1.3's doom crossing the
/// terminal agenda's threshold before step 1.4 parks on the encounter-draw
/// prompt). A frame a step pushes and returns from (a spawn-engagement tie)
/// reaches the loop head instead, where the same predicate pops it. Asking the
/// player to draw an encounter card, or to choose what a newly-spawned enemy
/// engages, for a scenario that has already ended is the defect either way.
///
/// Terminates: each re-entry discards at least the cancelled top frame, and the
/// [`ScenarioEnd`](crate::state::Continuation::ScenarioEnd) frame at the bottom
/// of the stack is never cancelled.
pub(crate) fn drive(cx: &mut Cx, mut outcome: EngineOutcome) -> EngineOutcome {
    loop {
        if matches!(outcome, EngineOutcome::Rejected { .. }) {
            return outcome;
        }
        if !matches!(outcome, EngineOutcome::Done) && !scenario_end_cancels_top(cx.state) {
            return outcome;
        }
        outcome = drive_frames(cx);
        if matches!(outcome, EngineOutcome::Done) {
            return outcome;
        }
    }
}

/// One pass of the main loop: advance the top continuation frame until the
/// engine blocks or idles. Always entered with the equivalent of `Done` —
/// [`drive`] owns the suspension rule.
///
/// One exhaustive arm per frame kind, with no wildcard, so a new
/// [`Continuation`] variant does not compile until it says what the loop does
/// with it. What an arm may do is bounded by the frame's
/// [profile](Continuation::profile):
///
/// - a **Driven** frame is always stepped: its driver advances or pops it, and
///   the loop continues on whatever is then on top;
/// - a **Prompt** frame is either surfaced as it stands, its request built by
///   the [prompt table](prompt::request) (the open turn's menu, a queue's
///   prompt, a push-time choice), or stepped by a driver that does its writes
///   first and then rests it there (a window's lapse sweep, a skill test's
///   steps up to its commit window, what of a deal no asset can take);
/// - an **Inert** frame is a phase anchor, woken via
///   [`phases::anchor_on_child_pop`] (which at a phase boundary pops itself and
///   pushes the next phase's anchor).
///
/// A driver works its frame by one of two conventions (ADR 0025). An **owned**
/// driver is handed the frame by value through [`step::step_owned`], which
/// pops it, and says what becomes of it with a [`step::Step`]: a kept frame
/// goes back beneath whatever the driver pushed, so the driver never orders
/// the stack by hand. An **old-convention** driver finds its frame on top and
/// mutates or pops it there, and with post-emit work it must advance its
/// cursor before emitting (ADR 0003). Each owned driver keeps an adapter with
/// the stack-side signature, so every arm below calls a driver the same way; the ADR
/// lists which drivers are owned and what keeps the rest on the stack.
///
/// The pass also returns `Done` at terminal (empty stack) and when an anchor's
/// advance makes no progress (a parked phase, e.g. Investigation with no Active
/// investigator).
fn drive_frames(cx: &mut Cx) -> EngineOutcome {
    loop {
        // A latched resolution cancels opportunities, not resolutions (ADR
        // 0004). Applied at the loop head rather than by sweeping the stack
        // once, so a frame queued *during* the wind-down — a reaction window
        // opened by the skill-test teardown that is still completing — is
        // classified when it reaches the top, like every other frame.
        while scenario_end_cancels_top(cx.state) {
            cx.state.continuations.pop();
        }
        // Terminal: nothing left to drive.
        let Some(top) = cx.state.continuations.top().cloned() else {
            return EngineOutcome::Done;
        };
        let outcome = match &top {
            // Inert phase anchors, woken because the child above them popped.
            Continuation::MythosPhase(_)
            | Continuation::InvestigationPhase(_)
            | Continuation::EnemyPhase(_)
            | Continuation::UpkeepPhase(_) => {
                let outcome = phases::anchor_on_child_pop(cx);
                // No-progress guard: a parked phase (e.g. Investigation with
                // no Active investigator) leaves the same anchor on top —
                // break rather than spin.
                if matches!(outcome, EngineOutcome::Done)
                    && cx.state.continuations.top() == Some(&top)
                {
                    return EngineOutcome::Done;
                }
                outcome
            }
            // A parked action resumed via [`resume_action_resolution`], which
            // runs the action's primary effect (or suppresses it if the actor
            // was defeated) and pops; the `InvestigatorTurn` beneath is then top.
            Continuation::ActionResolution(_) => resume_action_resolution(cx),
            // Prompts that rest as they stand, asking what the prompt table
            // reads off the frame: nothing to drive until `resolve_input`
            // answers. They are
            //
            // - an effect node resting at its pick, carrying the prompt it
            //   stored when it suspended;
            // - the one-option forced acknowledge, which pops on resume so the
            //   effect beneath resolves, and a drawn encounter card's, which
            //   pops so its draw condition does;
            // - the attack loop at its order pick, and the open turn, whose
            //   legal-action menu is re-enumerated at resolve rather than
            //   cached (see the open-turn arm of `resolve_input`);
            // - the queue prompts (mulligan, encounter draw, hand size);
            // - an elimination asking a defeated investigator which trauma to
            //   suffer;
            // - the choices a step pushes and then returns from (a
            //   substitution, a hunter's or an engagement tie, a spawn choice, a
            //   slot make-room pick, an additional-action choice).
            //
            // Each is a prompt only at its Prompt profile value, which the
            // guard checks: an attack loop past its pick, an ending turn, an
            // encounter draw being resolved, or an elimination at its steps falls
            // through to its driver below.
            Continuation::Effect(
                EffectFrame::Leaf {
                    prompt: Some(_), ..
                }
                | EffectFrame::Designated {
                    prompt: Some(_), ..
                },
            )
            | Continuation::AcknowledgeForced(_)
            | Continuation::AcknowledgeDraw(_)
            | Continuation::AttackLoop(_)
            | Continuation::InvestigatorTurn(_)
            | Continuation::Mulligan(_)
            | Continuation::EncounterDraw(_)
            | Continuation::HandSizeDiscard(_)
            | Continuation::Elimination(_)
            | Continuation::SubstitutionPrompt(_)
            | Continuation::HunterMove(_)
            | Continuation::EngagementTie(_)
            | Continuation::SpawnChoice(_)
            | Continuation::TurnChoice(_)
            | Continuation::SlotDiscard(_)
            | Continuation::AdditionalActionChoice(_)
                if top.awaits_input() =>
            {
                return prompt::suspend(cx.state, cx.cards)
            }
            // Any other effect-walk frame: step it via the shared effect driver
            // — push a child, pop, or suspend in place for a pick.
            Continuation::Effect(_) => evaluator::step_effect_frame(cx),
            // An event window or forced run: advance one resume step —
            // re-prompt the next candidate, or (empty) close and run its
            // continuation. A framework window holding candidates resolves
            // through the same driver. Operates on the top frame — the
            // invariant is that `last()` is what resolves next.
            Continuation::TimingPointWindow(_) => reaction_windows::advance_resolution(cx),
            Continuation::FastWindow(FastWindowFrame { candidates, .. })
                if !candidates.is_empty() =>
            {
                reaction_windows::advance_resolution(cx)
            }
            // A pure Fast-gate window: surface its eligible fast plays as a
            // skippable choice, or close it when none remain.
            // Re-examined after each fast play resolves — the re-open loop —
            // until the player Skips or runs out of plays.
            Continuation::FastWindow(_) => reaction_windows::drive_fast_window(cx),
            // An act/agenda advance sub-process: drive its step machine
            // (acknowledge → reverse → finalize). A reverse it fires lands
            // above this frame and the loop drives it first; the frame is
            // re-exposed at Finalize when the reverse pops.
            Continuation::AdvanceReverse(_) => advance_reverse::drive(cx),
            // A skill test re-exposed on top (a mid-test window/effect closed):
            // step its driver. By the invariant it is top.
            Continuation::SkillTest(_) => skill_test::advance(cx),
            // A drawn encounter card, re-exposed after its Revelation's
            // sub-resolution completed: dispose of the card (treachery discard
            // / enemy spawn). Re-exposed again once that has settled, a spawn
            // choice or an engagement tie included: draw another card if it
            // surges, and pop.
            Continuation::EncounterCard(_) => encounter::drive_encounter_card(cx),
            // A hand-play disposal re-exposed after its OnPlay effect resolved:
            // place the card it holds (event → discard; asset → enter play,
            // emit EnteredPlay) and pop.
            Continuation::PlayFromHand(_) => cards::dispose_play_from_hand(cx),
            // The entered-location half of a Move, re-exposed once the left
            // location's queued `LeftLocation` abilities resolved:
            // auto-engage at the destination and emit `EnteredLocation`.
            Continuation::MoveEnter(_) => actions::r#move::resume_move_enter(cx),
            // The Mythos encounter-draw loop past its head's draw: move on to
            // the next drawer / post-1.4 window.
            Continuation::EncounterDraw(_) => encounter::drive_encounter_draw(cx),
            // The `when → at → after` coordinator frames. `EmitEvent`
            // walks the buckets (pushing a `TimingPoint` per populated cell);
            // `TimingPoint` runs one bucket's forced-then-reaction, resting first
            // if it asks how the scenario ends. Every condition walks them, and a
            // coordinator-owned one also resolves its own impact mid-walk.
            Continuation::EmitEvent(_) => coordinator::dispatch_emit_event(cx),
            Continuation::TimingPoint(_) => coordinator::dispatch_timing_point(cx),
            // A deal of damage, mid-procedure: step its cursor —
            // distribute (asking for the assignment if an asset can take some),
            // announce it, place it, resume the caller.
            Continuation::DealDamage(_) => combat::drive_deal_damage(cx),
            // An attack loop past its order pick was re-exposed once the head attacker's
            // `EnemyAttacks` coordinator popped: take the head off,
            // exhaust it (enemy phase), and either begin the next attack, prompt
            // for the order, or run the loop's source-keyed tail.
            Continuation::AttackLoop(_) => combat::drive_parked_attack_loop(cx),
            // An open turn that is not a prompt has just had an action fully
            // resolved, or is ending: a suspending `EndOfTurn` forced stranded
            // `end_turn` before rotation and flagged this frame. Re-exposed
            // now, reopen the turn's player window (step 2.2.1) or drive the
            // rotation tail.
            Continuation::InvestigatorTurn(_) => phases::drive_open_turn(cx),
            // An investigator's elimination, mid-sequence. Step 0's
            // weakness-scoped game-end emit is in tail position (it only queues
            // — ADR 0003), so Cover Up 01007's trauma resolves above this frame;
            // the loop re-exposes it and steps 1–6 run.
            Continuation::Elimination(_) => elimination::drive_elimination(cx),
            // The rest of a native's effect, re-exposed once the work its
            // earlier exits pushed has resolved: run its deferred exits in
            // call order (ADR 0020).
            Continuation::NativeTail(_) => native_tail::drive_native_tail(cx),
            // The bottom of an effect, re-exposed once the whole effect above it
            // has resolved: close it, releasing the coordinators parked on it
            // (ADR 0021).
            Continuation::EffectBase(_) => evaluator::close_effect_base(cx),
            // What follows the mulligans of a game started from its inputs: ask
            // the lead to start the scenario's setup, run it, then, re-exposed
            // once all of it has resolved, begin round 1.
            Continuation::ScenarioSetup(_) => scenario_setup::drive(cx),
            // The ending, exposed once everything above it has completed or been
            // cancelled: emit `GameEnd`, then, re-exposed once what each step
            // pushed has resolved, run the scenario's resolution and leave the
            // stack. Cover Up 01007's trauma (plus its interactive acknowledge)
            // resolves above this frame, and so does a resolution's harm,
            // possibly across an `apply` boundary.
            Continuation::ScenarioEnd(_) => scenario_end::drive(cx),
            // A hand-discard cost being paid: prompt for the card, or
            // discard a lone candidate and pop, exposing the parked effect.
            Continuation::HandDiscardCost(_) => hand_discard_cost::drive(cx),
            // Weaknesses waiting to resolve: ask the drawer which is next, or
            // start the last one. Re-exposed once each has resolved in full.
            Continuation::WaitingWeaknesses(_) => cards::waiting_weaknesses::drive(cx),
            // Delayed effects and waiting tests that have come due: drop those
            // of anyone out of the game, then ask the lead which is next, or
            // start the last one. Re-exposed once each has resolved in full.
            Continuation::DelayedEffects(_) => skill_test::drive_delayed_effects(cx),
            // A group clue spend: settle the forced shares, ask the next
            // contributor with a choice, or spend and advance the act.
            Continuation::ClueAllocation(_) => clue_allocation::drive(cx),
            // Every one of these is always a prompt, so the resting arm above
            // takes it; named rather than wildcarded so a new kind must be
            // placed.
            Continuation::AcknowledgeForced(_)
            | Continuation::AcknowledgeDraw(_)
            | Continuation::Mulligan(_)
            | Continuation::HandSizeDiscard(_)
            | Continuation::SubstitutionPrompt(_)
            | Continuation::HunterMove(_)
            | Continuation::EngagementTie(_)
            | Continuation::SpawnChoice(_)
            | Continuation::TurnChoice(_)
            | Continuation::SlotDiscard(_)
            | Continuation::AdditionalActionChoice(_) => {
                unreachable!(
                    "drive_frames: a prompt-only frame reached past the resting arm: {top:?}"
                )
            }
        };
        // A stepped frame: `Done` means it advanced (child pushed, frame
        // popped, cursor moved) and the loop re-dispatches the new top; any
        // other outcome (a suspension, a rejection) ends the pass.
        if !matches!(outcome, EngineOutcome::Done) {
            return outcome;
        }
    }
}

/// Whether the top frame is one the scenario's ending cancels — so
/// [`drive`] discards its prompt rather than surfacing it, and
/// [`drive_frames`] pops it rather than dispatching it. Only ever true once a
/// resolution has latched; the
/// [`ScenarioEnd`](crate::state::Continuation::ScenarioEnd) frame sits at the
/// bottom of the stack from that moment, so this cannot drain the stack.
fn scenario_end_cancels_top(state: &GameState) -> bool {
    state.ending.is_some()
        && state
            .continuations
            .top()
            .is_some_and(Continuation::cancelled_by_scenario_end)
}

/// Resume a parked [`ActionResolution`](crate::state::Continuation::ActionResolution)
/// frame: take it, run the re-validation gate, then perform the action
/// ([`actions::take::perform`]). The gate suppresses the primary (returns `Done`,
/// leaving the spent action + AoO/window effects in place) if the actor was
/// defeated mid-action; each primary effect additionally re-checks its own
/// target precondition. Called only by [`drive`] with such a frame on top.
fn resume_action_resolution(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, resume_action_resolution_owned)
}

/// [`resume_action_resolution`] on the frame it was handed (ADR 0025).
fn resume_action_resolution_owned(
    cx: &mut Cx,
    frame: ActionResolutionFrame,
) -> Step<ActionResolutionFrame> {
    let ActionResolutionFrame {
        investigator,
        resume,
    } = frame;
    // Re-validation: actor still Active? If not, suppress the primary.
    let active = cx
        .state
        .investigators
        .get(&investigator)
        .is_some_and(|inv| inv.status == Status::Active);
    if !active {
        // A defeated actor suppresses the primary effect — but a card riding
        // this frame mid-play must still be placed, or popping the frame would
        // drop it out of the game silently.
        // In practice the frame is already empty: the only thing that flips an
        // investigator off `Active` is `elimination::eliminate`, whose
        // elimination steps sweep the in-progress play off this very frame.
        // Those steps may run from a `Continuation::Elimination` frame rather
        // than inline, so what guarantees "already empty" here is frame
        // *ordering* rather than synchrony: the elimination frame is pushed
        // above this one and therefore drains first. This
        // arm is the same rule applied at the same moment for any future
        // suppression cause that isn't elimination — RR p.10 step 1, an
        // eliminated investigator's owned cards are removed from the game — so
        // the card lands in the one pile elimination does not drain, exactly
        // once. See `docs/adr/0002-in-progress-play-lives-on-its-frame.md`.
        if let ActionResume::PlayCard { card: Some(card) } = resume {
            if let Some(inv) = cx.state.investigators.get_mut(&investigator) {
                inv.removed_from_game.push(card);
            }
        }
        return Step::Done(EngineOutcome::Done);
    }
    Step::Done(actions::take::perform(cx, investigator, resume))
}

/// Seat a roster and drive to the first `AwaitingInput` (the setup mulligan),
/// without going through a logged `PlayerAction`.
/// [`crate::engine::seat_and_open`] wraps this in the shared `apply_via` scaffolding.
/// The action log that follows is `ResolveInput`-only.
pub(crate) fn seat_and_open(
    cx: &mut Cx,
    roster: &[RosterEntry],
    lead: usize,
    board: StartingBoard,
) -> EngineOutcome {
    let outcome = phases::start_scenario(cx, roster, lead, board);
    drive(cx, outcome)
}

/// Internal helper: where a played card lands after on-play effects
/// resolve. Mirrors the Arkham rule that assets stay in play while
/// events resolve and go to the discard.
#[derive(Debug)]
pub(super) enum PlayDestination {
    /// Card stays in play (asset).
    InPlay,
    /// Card moves to the discard after on-play effects resolve (event).
    Discard,
}

/// Resume the open window at the top of the stack: drive its reaction
/// triggers if any are pending, else play from or pass the pure-Fast window.
/// A `Skip` is `investigator`'s pass alone (ADR 0019).
fn resume_window(
    cx: &mut Cx,
    investigator: InvestigatorId,
    response: &InputResponse,
) -> EngineOutcome {
    // The top frame is the window the player is acting on (resolve_input routed
    // here for a `TimingPointWindow`/`FastWindow` on top). If it has pending
    // candidates, drive it; otherwise it is a pure-Fast gate (empty candidates)
    // that each investigator plays from or passes.
    let has_candidates = cx
        .state
        .continuations
        .top()
        .and_then(Continuation::pending_candidates)
        .is_some_and(|c| !c.is_empty());
    if has_candidates {
        return reaction_windows::resume_reaction_window(cx, investigator, response);
    }
    // A framework Fast window (no reaction candidates): the player either plays an
    // eligible fast card / ability (PickSingle into the re-enumerated list) or
    // passes (Skip). After a pick, dispatch the play and return — the `drive` loop
    // re-examines the still-top FastWindow and re-emits (play another) or closes.
    // A pass is the answering investigator's alone; the window closes once
    // nobody who has not passed holds a play.
    match response {
        InputResponse::Skip => reaction_windows::pass(cx, investigator),
        InputResponse::PickSingle(opt) => {
            let i = opt.0;
            let plays = reaction_windows::enumerate_fast_plays(cx.state, cx.cards);
            let Some(action) = plays.get(i as usize).cloned() else {
                return EngineOutcome::Rejected {
                    reason: format!(
                        "ResolveInput: fast-window PickSingle({i}) out of range (0..{})",
                        plays.len(),
                    )
                    .into(),
                };
            };
            if let Some(refusal) = action
                .investigator()
                .and_then(|holder| reaction_windows::refuses_passed(cx, holder, i))
            {
                return refusal;
            }
            // The play resolves in the window, so the passes made before it
            // lapse (`reaction_windows::pass`). A play the dispatch then
            // rejects is rolled back with them by `apply_via`.
            reaction_windows::clear_passes(cx);
            dispatch_turn_action(cx, &action)
        }
        other => EngineOutcome::Rejected {
            reason: format!(
                "ResolveInput: a Fast-play window is open; submit PickSingle(OptionId) to play, \
                 or Skip to pass, got {other:?}",
            )
            .into(),
        },
    }
}

/// Resume a skill test parked at one of its three suspension points: a commit
/// prompt (each helper in turn, then the performer, submits a commit list via
/// [`InputResponse::PickMultiple`], each [`OptionId`](crate::engine::OptionId) one
/// of the hand cards the window offered), the acknowledgment pause (the player dismisses the result
/// with [`InputResponse::Confirm`]), or the ST.7 result-order pick (the performer
/// names the result to apply next with [`InputResponse::PickSingle`]). Each
/// resume validates the cursor it expects.
fn resume_skill_test(cx: &mut Cx, response: &InputResponse) -> EngineOutcome {
    match response {
        InputResponse::PickMultiple { selected } => {
            // The teardown tail (forced-run-sibling re-drive / end-of-turn
            // resume) lives in `advance`'s `PostOnResolution` arm, so it
            // fires from teardown regardless of which resume re-entered the
            // driver.
            skill_test::finish_skill_test(cx, selected)
        }
        // The cosmetic acknowledgment pause is the SkillTest frame's other
        // suspension point; a Confirm advances past it into the ST.7 consequences.
        InputResponse::Confirm => skill_test::acknowledge_outcome(cx),
        // RR ST.7: the performer orders the results.
        InputResponse::PickSingle(_) => skill_test::resume_result_order(cx, response),
        other => EngineOutcome::Rejected {
            reason: format!(
                "ResolveInput: the skill-test window expects InputResponse::PickMultiple \
                 (commit), InputResponse::Confirm (acknowledge) or InputResponse::PickSingle \
                 (result order), got {other:?}",
            )
            .into(),
        },
    }
}

/// Dispatch a [`PlayerAction::ResolveInput`].
///
/// Routes on the **top** continuation frame — the prompt awaiting input — and
/// returns through [`drive`]. The gate accepts exactly the
/// frames whose [profile](Continuation::profile) is a
/// [`Prompt`](FrameActivity::Prompt), so "this frame is a prompt" and "this
/// frame accepts input" are one fact; anything else on top, or an empty stack,
/// is rejected as no prompt outstanding.
///
/// A window on top resolves via [`resume_window`]; a mid-test reaction window
/// closes, returns `Done`, and the loop re-dispatches the now-top `SkillTest`.
/// A pure-Fast window (pushed by [`open_fast_window`], no candidates) on top is
/// a play *opportunity*: `InputResponse::Skip` is the answering investigator's
/// pass, and once nobody who has not passed holds a play it closes via
/// [`close_reaction_window`]. This covers the `MythosAfterDraws` window after all
/// Fast plays have been made and every player is done.
pub(crate) fn resolve_input(
    cx: &mut Cx,
    investigator: InvestigatorId,
    response: &InputResponse,
) -> EngineOutcome {
    // Top-frame dispatch: every suspension is a
    // `Continuation` frame, and the frame awaiting input is always the top of
    // the stack (each suspension pushes above whatever it suspended within — a
    // `SubstitutionPrompt` above its `SkillTest`, a reaction window above a
    // mid-test commit, etc.). So routing is "gate on the top frame's profile,
    // then dispatch on its kind".
    let Some(top) = cx.state.continuations.top() else {
        return EngineOutcome::Rejected {
            reason: "ResolveInput: no AwaitingInput prompt is currently outstanding".into(),
        };
    };
    if !top.awaits_input() {
        return EngineOutcome::Rejected {
            reason: format!(
                "ResolveInput: no input prompt is outstanding (the top frame is not a prompt: \
                 {top:?})"
            )
            .into(),
        };
    }
    // The responder check (ADR 0019): the prompt this frame asks names who
    // answers it, and an answer from anyone else is rejected before the
    // frame's resume runs.
    if let Some(reason) = prompt::request(top, cx.state, cx.cards)
        .and_then(|request| request.refuses(investigator, response))
    {
        return EngineOutcome::Rejected {
            reason: reason.into(),
        };
    }
    // Past the gate, a kind whose profile splits on its value is at its Prompt
    // value: an `AttackLoop` at `PickOrder`, a `DealDamage` at `Distribute`, an
    // `InvestigatorTurn` that is not ending, a `TimingPointWindow` with
    // candidates, a `TimingPoint` at `ChooseEnding`, an `Elimination` at
    // `ChooseTrauma`, a `WaitingWeaknesses` or `DelayedEffects` with two or
    // more. So each kind routes on its variant alone.
    match top {
        Continuation::SubstitutionPrompt(_) => skill_test::resume_substitution_choice(cx, response),
        // Event reaction windows + the forced run (`TimingPointWindow`) and the
        // framework player windows (`FastWindow`) resolve through the one
        // window driver — it reads candidates/mode through the frame-agnostic
        // accessors.
        Continuation::TimingPointWindow(_) | Continuation::FastWindow(_) => {
            resume_window(cx, investigator, response)
        }
        // An effect node suspended in place for a pick: the
        // top `Continuation::Effect(Leaf)` frame *is* the prompt. Route its
        // `PickSingle` to the effect-choice resume. A non-suspending effect
        // frame is never on top here (the drive steps it before yielding).
        Continuation::Effect(_) => choice::resume_effect_choice(cx, response),
        Continuation::HunterMove(_) => hunters::resume_hunter_choice(cx, response),
        Continuation::EngagementTie(_) => engagement::resume_engagement_tie(cx, response),
        // Where a drawn enemy spawns, or with whom.
        Continuation::SpawnChoice(_) => encounter::resume_spawn_choice(cx, response),
        Continuation::TurnChoice(_) => phases::resume_turn_choice(cx, response),
        Continuation::HandSizeDiscard(_) => phases::resume_hand_size_discard(cx, response),
        Continuation::HandDiscardCost(_) => hand_discard_cost::resume(cx, response),
        // The drawer's pick of which waiting weakness resolves next.
        Continuation::WaitingWeaknesses(_) => cards::waiting_weaknesses::resume(cx, response),
        // The lead's pick of which delayed effect or waiting test is next.
        Continuation::DelayedEffects(_) => skill_test::resume_delayed_effects(cx, response),
        Continuation::ClueAllocation(_) => clue_allocation::resume(cx, response),
        Continuation::Mulligan(_) => cards::resume_mulligan(cx, response),
        Continuation::EncounterDraw(_) => encounter::resume_encounter_draw(cx, response),
        Continuation::SkillTest(_) => resume_skill_test(cx, response),
        // The advance acknowledge pause: the single on-card advance
        // pick (`PickSingle(0)`) resumes the AdvanceReverse frame past its AwaitAck
        // step into firing the leaving card's reverse.
        Continuation::AdvanceReverse(_) => advance_reverse::resume(cx, response),
        // The choice between the objective and "no resolution", on the `at` cell
        // of an enemy's defeat.
        Continuation::TimingPoint(_) => ending_choice::resume(cx, response),
        // The one-option forced-effect acknowledge — its PickSingle pops the
        // frame so the `drive` loop resolves the effect beneath.
        Continuation::AcknowledgeForced(_) => {
            forced_triggers::resume_acknowledge_forced(cx, response)
        }
        // A drawn encounter card's acknowledge: its PickSingle pops the frame
        // so the `drive` loop walks the draw condition beneath.
        Continuation::AcknowledgeDraw(_) => encounter::resume_acknowledge_draw(cx, response),
        // The attack-order pick: the `AttackLoop` frame at `PickOrder`
        // *is* the prompt.
        Continuation::AttackLoop(_) => combat::resume_attack_order_pick(cx, response),
        // A defeated investigator's choice of trauma.
        Continuation::Elimination(_) => trauma_choice::resume(cx, response),
        // The assign prompt: a `DealDamage` frame at its `Distribute` step,
        // resumed by the `Assign` of the whole deal.
        Continuation::DealDamage(_) => combat::resume_damage_distribution(cx, response),
        // The interactive slot make-room choice.
        Continuation::SlotDiscard(_) => slots::resume_slot_discard(cx, response),
        // The FAQ 1.10 choice of which additional action pays.
        Continuation::AdditionalActionChoice(_) => {
            actions::take::resume_additional_action_choice(cx, response)
        }
        // The lead's go-ahead to run the scenario's setup.
        Continuation::ScenarioSetup(_) => scenario_setup::resume(cx, response),
        // Open-turn OptionId dispatch: `ResolveInput(PickSingle(OptionId))`
        // at the open turn re-enumerates `legal_actions`, indexes by the submitted
        // `OptionId`, and forwards to `dispatch_turn_action`.
        Continuation::InvestigatorTurn(_) => {
            let InputResponse::PickSingle(opt) = response else {
                return EngineOutcome::Rejected {
                    reason: "ResolveInput: the open turn expects PickSingle(OptionId)".into(),
                };
            };
            let actions = enumerate::legal_actions(cx.state, cx.cards);
            let Some(action) = actions.get(opt.0 as usize).cloned() else {
                return EngineOutcome::Rejected {
                    reason: format!(
                        "ResolveInput: open-turn OptionId({}) out of range (0..{})",
                        opt.0,
                        actions.len()
                    )
                    .into(),
                };
            };
            dispatch_turn_action(cx, &action)
        }
        // Never a prompt, so the gate has already rejected them. Named rather
        // than wildcarded so a new kind must be routed or listed here.
        Continuation::EncounterCard(_)
        | Continuation::PlayFromHand(_)
        | Continuation::MoveEnter(_)
        | Continuation::EmitEvent(_)
        | Continuation::ActionResolution(_)
        | Continuation::NativeTail(_)
        | Continuation::EffectBase(_)
        | Continuation::ScenarioEnd(_)
        | Continuation::MythosPhase(_)
        | Continuation::InvestigationPhase(_)
        | Continuation::EnemyPhase(_)
        | Continuation::UpkeepPhase(_) => {
            unreachable!("resolve_input: the gate admits only Prompt frames, got {top:?}")
        }
    }
}

#[cfg(test)]
mod turn_menu_tests {
    use crate::engine::outcome::OptionTarget;
    use crate::engine::{dispatch, enumerate};
    use crate::state::{ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, LocationId};
    use crate::test_support::{self, enemy, location, TEST_REGISTRIES};

    #[test]
    fn turn_menu_carries_action_targets() {
        // An open-turn state with a co-located, engaged enemy so the menu holds
        // at least one Enemy-anchored option (Fight/Evade), proving turn_menu
        // propagates each action's target — not just Global.
        const HERE: LocationId = LocationId(10);
        let state = GameStateBuilder::default()
            .with_registries(TEST_REGISTRIES)
            .with_location(location(HERE))
            .with_seat(test_support::seat(1).at(HERE))
            .with_enemy(enemy(7).engaged_with(InvestigatorId(1)))
            .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
            .open_turn(InvestigatorId(1))
            .build();

        let actions = enumerate::legal_actions(&state, &test_support::TEST_REGISTRY);
        let menu = dispatch::prompt::request(
            state.continuations.top().expect("the open turn is on top"),
            &state,
            &test_support::TEST_REGISTRY,
        )
        .expect("the open turn asks for an action");
        assert_eq!(menu.options.len(), actions.len());
        for (i, action) in actions.iter().enumerate() {
            assert_eq!(menu.options[i].target, action.target(&state));
        }
        assert!(
            menu.options
                .iter()
                .any(|o| matches!(o.target, Some(OptionTarget::Enemy(_)))),
            "expected at least one Enemy-anchored option, got {:?}",
            menu.options
                .iter()
                .map(|o| o.target.clone())
                .collect::<Vec<_>>()
        );
        // The prompt itself is anchored, so the banner can suppress its
        // "Choose an action" text structurally rather than by matching the
        // string (ADR 0011).
        assert_eq!(
            menu.target,
            Some(OptionTarget::TurnControl(InvestigatorId(1))),
            "the open-turn menu anchors to the acting investigator's turn control"
        );
    }
}
