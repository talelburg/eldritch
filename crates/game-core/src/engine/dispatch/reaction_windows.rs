//! Reaction-window and fast-window helpers.
//!
//! Contains the open/fire/close pipeline for reaction windows
//! ([`open_queued_reaction_window`], [`resume_reaction_window`],
//! [`fire_pending_trigger`], [`close_reaction_window`]) and the fast-window
//! machinery ([`any_fast_play_eligible`], [`enumerate_fast_plays`],
//! [`open_fast_window`]). Which reactions a window offers is the trigger
//! scan's, [`trigger_scan::collect_reactions`]; whether a card may be played or
//! an ability activated is [`legality`]'s, which the Fast-window enumeration
//! asks.

use card_dsl::dsl::{EventTiming, Trigger};

use crate::action::InputResponse;
use crate::card_registry::CardRegistry;
use crate::engine::abilities_in_effect::AbilityView;
use crate::engine::dispatch::emit::{ConditionResolution, TimingEvent};
use crate::engine::dispatch::initiation::{self, InitiationKind, Refusal};
use crate::engine::dispatch::legality::{self, check_activate_ability, check_play_card};
use crate::engine::dispatch::{
    act_agenda, cards, choice, coordinator, cursor, phases, prompt, skill_test, trigger_scan,
};
use crate::engine::enumerate::{self, PlaySource, TurnAction};
use crate::engine::evaluator::EvalContext;
use crate::engine::outcome::{ChoiceOption, EngineOutcome, InputRequest, OptionId, OptionTarget};
use crate::engine::{abilities_in_effect, ability_source, Cx};
use crate::event::{Event, LapseReason};
use crate::state::{
    CandidateSource, Continuation, EmitEventFrame, FastWindowFrame, FastWindowKind, GameState,
    InvestigatorId, InvestigatorTurnFrame, PhaseStep, PlayFromHandFrame, ResolutionCandidate,
    RoundPosition, TimingMode, TimingPointWindowFrame, Verdict,
};

/// Push a reaction window frame for `candidates` at `bucket`. The shared push
/// behind [`open_reaction_run`] (which queues and then opens) and the coordinator's
/// per-cell scan.
///
/// A reaction window is a player window, so it admits any investigator's Fast
/// plays and zero-action abilities — encoded by `mode: Reaction`.
/// `glossary/Triggered_Abilities.md`: *"The \[free\] icon indicates a free
/// triggered ability that does not cost an action and may be used during any
/// player window."* Multi-window nesting is structural.
fn push_reaction_window(
    cx: &mut Cx,
    event: &TimingEvent,
    bucket: EventTiming,
    candidates: Vec<ResolutionCandidate>,
) {
    cx.state.continuations.push(TimingPointWindowFrame {
        event: event.clone(),
        bucket,
        mode: TimingMode::Reaction,
        candidates,
        passed: Vec::new(),
    });
}

/// Push a reaction window for the coordinator's pre-scanned `candidates` and
/// open it (the round-end `when` act-advance window). `bucket` is the cell
/// the caller scanned, recorded on the frame so the fire-time re-validation can
/// re-scan the same cell. Returns the `AwaitingInput` from
/// [`open_queued_reaction_window`]. Caller guarantees `candidates` is non-empty
/// (it checked, to decide open-vs-finish).
///
/// This is also the one path where re-validation is provably a no-op — the caller
/// scanned this cell moments ago and nothing between then and here mutates what
/// the scan reads — so it carries the debug-only tripwire for the re-scan. A
/// withdrawal or an addition *here* means [`trigger_scan::collect_reactions`] disagrees with itself over
/// unchanged state, which is a bug in the scan, not in the re-check. The other
/// prompt site can't assert this: its window was queued an emit ago, and the
/// forced abilities that resolved in between are entitled to have changed the
/// list.
pub(super) fn open_reaction_run(
    cx: &mut Cx,
    event: &TimingEvent,
    bucket: EventTiming,
    candidates: Vec<ResolutionCandidate>,
) -> EngineOutcome {
    debug_assert!(
        !candidates.is_empty(),
        "open_reaction_run: caller must pass a non-empty candidate list"
    );
    push_reaction_window(cx, event, bucket, candidates);
    #[cfg(debug_assertions)]
    {
        let changes = revalidate_candidates(cx);
        assert_eq!(
            changes,
            Revalidation::default(),
            "open_reaction_run: re-validating the cell the caller just scanned changed its \
             candidates — the reaction scan is not idempotent over unchanged state",
        );
    }
    open_queued_reaction_window(cx)
}

/// Open the forced-resolution run: push a `TimingPointWindow { mode: Forced }`
/// holding the 2+ simultaneous forced `candidates`, and prompt for their order.
/// `glossary/Priority_of_Simultaneous_Resolution.md` gives that choice to *"the
/// lead investigator"*; the prompt names no investigator. The forced run is
/// mandatory (cannot be skipped) and admits no Fast plays. It carries no resume
/// continuation: on close it returns `Done` and the `drive` loop re-dispatches
/// the exposed parent frame. The caller returns the `AwaitingInput`.
///
/// `bucket` is the cell the caller collected at. The frame is the same variant a
/// reaction window uses, so every one records its cell, and both read it back
/// to re-validate before each prompt (see [`revalidate_candidates`]).
pub(super) fn open_forced_resolution(
    cx: &mut Cx,
    event: &TimingEvent,
    bucket: EventTiming,
    candidates: Vec<ResolutionCandidate>,
) -> EngineOutcome {
    cx.state.continuations.push(TimingPointWindowFrame {
        event: event.clone(),
        bucket,
        mode: TimingMode::Forced,
        candidates,
        passed: Vec::new(),
    });
    open_queued_reaction_window(cx)
}

/// The board anchor for a resolution candidate's source: a Fast hand event by
/// code — every copy; a Fast event on top of the discard pile on the
/// controller's pile (its label names the card whose permission it is played
/// under); everything else through the one
/// [`AbilitySource`] → [`OptionTarget`] map, which the turn menu
/// (`TurnAction::target`) shares.
///
/// The [`AbilitySource`] says which card it is (an attacking enemy's own forced
/// ability, Silver Twilight Acolyte 01102, included), so there is nothing to
/// derive and no fall-through: every candidate is anchored.
///
/// Shared by [`build_resolution_options`] and the forced-ack path.
pub(super) fn candidate_anchor(cand: &ResolutionCandidate) -> OptionTarget {
    match cand.source {
        CandidateSource::Hand => OptionTarget::HandCardByCode {
            investigator: cand.controller,
            code: cand.code.clone(),
        },
        CandidateSource::TopOfDiscardPile { .. } => OptionTarget::DiscardPile(cand.controller),
        CandidateSource::Ability(source) => source.into(),
    }
}

/// Build the structured option list for a resolution frame: one
/// [`ChoiceOption`] per choice, in `candidates` order.
///
/// **Interchangeable candidates are offered once**, as the first of them
/// ([`ResolutionCandidate::interchangeable_with`]): two copies of Evidence!
/// 01022 in hand, or Roland Banks 01001's one reaction to each of two enemies a
/// blast defeated. They would be options with one label, anchor and
/// investigator, which no player could tell apart and no stored game could
/// replay (ADR 0022). Picking it spends that one, and the window asks again.
///
/// `OptionId(i)` is the index into `candidates`, so it stays the candidate's
/// index once interchangeable ones, or a passed investigator's
/// ([`without_passes`]), are left out.
/// The label distinguishes a hand Fast-event
/// play ([`CandidateSource::Hand`] in a reaction window) from an in-play
/// reaction, and from a `forced` run's ability on a card in hand, which fires
/// without being played (Dark Memory 01013). A play from the top of the
/// discard pile names the event and the permission's card, as the turn menu
/// does (`enumerate::play_under_permission_label`).
fn build_resolution_options(
    state: &GameState,
    cards: &CardRegistry,
    candidates: &[ResolutionCandidate],
    forced: bool,
) -> Vec<ChoiceOption> {
    candidates
        .iter()
        .enumerate()
        .filter(|(i, cand)| {
            !candidates[..*i]
                .iter()
                .any(|c| c.interchangeable_with(cand))
        })
        .map(|(i, cand)| {
            let id = OptionId(u32::try_from(i).expect("option count fits in u32"));
            // Label distinguishes a hand Fast-event play from an ability fired
            // in place; the anchor is the shared `candidate_anchor`.
            let name = || choice::card_name(cards, &cand.code);
            let label = match cand.source {
                CandidateSource::Hand if forced => format!("Resolve {} in hand", name()),
                CandidateSource::Hand => format!("Play {} from hand", name()),
                CandidateSource::TopOfDiscardPile { permission } => {
                    enumerate::play_under_permission_label(
                        state,
                        cards,
                        Some(&cand.code),
                        permission,
                    )
                }
                // Two abilities on one card answering the same window are told
                // apart by their distinguishers.
                CandidateSource::Ability(_) => enumerate::with_distinguisher(
                    format!("Resolve reaction: {}", name()),
                    abilities_in_effect::resolve(
                        state,
                        cards,
                        cand.source,
                        &cand.code,
                        &cand.address,
                    )
                    .as_ref(),
                ),
            };
            let option = ChoiceOption::new(id, label).at(candidate_anchor(cand));
            // A reaction is offered to its controller, and several may answer
            // the window; a forced run is the lead's to order (ADR 0019).
            if forced {
                option
            } else {
                option.offered_to(cand.controller)
            }
        })
        .collect()
}

/// What one [`revalidate_candidates`] changed, which only [`open_reaction_run`]
/// reads, as a debug-only tripwire.
#[derive(Debug, Default, PartialEq, Eq)]
struct Revalidation {
    withdrawn: usize,
    added: usize,
}

/// Re-run the scan behind the open reaction window or forced run on top of the
/// stack and bring its candidates up to date: withdraw every one the scan no
/// longer produces, emitting an [`Event::ReactionOptionLapsed`] for each, then
/// add every play it newly produces ([`admits_new_plays`]). Called at both
/// prompt sites, so the option list a player sees is never older than the board.
///
/// # Why an offered option can stop being legal
///
/// The candidate list is a snapshot of one scan, and resolving one of its
/// options changes the board. The Rules Reference makes **initiation**, not
/// scanning, the moment that binds:
///
/// > A triggered ability can only be initiated if its effect has the potential
/// > to change the game state, and its cost (if any) has the potential to be
/// > paid in full, taking active cost modifiers into account.
///
/// Two Core-Set cases, both live today. Roland Banks 01001 (*"After you defeat
/// an enemy: Discover 1 clue at your location. (Limit once per round.)"*) and
/// Evidence! 01022 (*"Fast. Play after you defeat an enemy. Discover 1 clue at
/// your location."*) are offered together after a defeat; both are FAQ'd *"You
/// can only 'discover' a clue if there is a clue on your location."*, so Roland
/// taking the location's last clue leaves Evidence! nothing to do. And two copies
/// of Evidence! (cost 1) on a 1-resource wallet are both offered — playing either
/// empties the wallet the other would have to pay from.
///
/// # Why a re-scan rather than a re-check
///
/// The scan that filled the frame — [`trigger_scan::collect_reactions`] for a
/// reaction window, [`trigger_scan::collect_forced`] for a forced run
/// ([`rescan`]) — *is* the definition of "may be offered here". Re-running it
/// cannot drift from the gates the first scan applied, and inherits any gate
/// added later for free. Matching the stored candidates against the fresh ones
///
/// - **keeps multiplicity** — two copies of a card in hand are two candidates,
///   and one leaving hand withdraws exactly one of them, as one drawn adds
///   exactly one;
/// - **adds plays** — a Fast event in hand, or on top of a discard pile its
///   owner may play from, joins the window once it can be played. Rabbit's Foot
///   01075's ruling (<https://arkhamdb.com/card/01075>): *"If you use this to
///   draw a card with the same triggering condition (e.g. "Look what I
///   found!"), you can play that card during the same reaction window."* Being
///   playable is the test, not having been drawn:
///   `Appendix_I_Initiation_Sequence.md` has the player *"determine if the card
///   can be played, or if the ability can be initiated, at this time."* So a
///   window with no candidate left is still scanned;
/// - **never adds an ability in play** — a card that entered play *during* the
///   window was not in play when the triggering condition occurred, so a fresh
///   scan naming it is not an invitation to offer it.
///
/// # A forced run is re-checked the same way
///
/// A 2+ forced run is a snapshot too, and resolving one of its
/// abilities can leave a later one with nothing to do. `glossary/Ability.md`:
///
/// > - If a forced ability does not have the potential to change the game
/// >   state, the ability does not initiate.
/// > - The initiation of a forced ability that has the potential to change the
/// >   game state is mandatory each time its specified timing point is met.
///
/// Mandatory, then, only while it can still change the game state — so the
/// run re-scans its cell with the forced collector before each prompt, as a
/// reaction window does, but only to withdraw.
///
/// **A lapsed forced ability is withdrawn and logged, not silently skipped.**
/// It was offered in an earlier prompt, so its disappearance is
/// observable; the [`Event::ReactionOptionLapsed`] says why, with the reason
/// the initiation gate gives when asked as [`InitiationKind::Forced`]. A run
/// emptied this way closes itself at both prompt sites, as a skipped reaction
/// window would — the run rejects `Skip`, so leaving it open with no options
/// would strand the game at a mandatory prompt nobody can answer.
///
/// A [`FastWindow`](Continuation::FastWindow) is skipped: it has no reaction
/// candidates by construction ([`open_fast_window`] pushes an empty list) and no
/// timing cell to re-scan, and it lists its plays fresh at each prompt.
fn revalidate_candidates(cx: &mut Cx) -> Revalidation {
    let Some((event, bucket, mode)) = open_window_cell(cx.state) else {
        return Revalidation::default();
    };
    let (event, bucket, mode) = (event.clone(), bucket, mode.clone());
    refresh_provisional_verdict(cx, &event, bucket);
    let stored = cx
        .state
        .continuations
        .top()
        .and_then(Continuation::pending_candidates)
        .cloned()
        .unwrap_or_default();
    let adds = admits_new_plays(cx, bucket, &mode);
    if stored.is_empty() && !adds {
        return Revalidation::default();
    }

    let mut fresh = rescan(cx.state, cx.cards, &event, bucket, &mode);
    let mut candidates: Vec<ResolutionCandidate> = Vec::with_capacity(stored.len());
    let mut lapsed: Vec<ResolutionCandidate> = Vec::new();
    for candidate in stored {
        // Consume the match rather than just testing membership, so N stored
        // copies survive only as long as N fresh ones do, and what is left of
        // `fresh` is what the window doesn't hold.
        if let Some(pos) = fresh.iter().position(|f| *f == candidate) {
            fresh.remove(pos);
            candidates.push(candidate);
        } else {
            lapsed.push(candidate);
        }
    }
    for candidate in &lapsed {
        cx.events.push(Event::ReactionOptionLapsed {
            investigator: candidate.controller,
            code: candidate.code.clone(),
            reason: lapse_reason(cx.state, cx.cards, candidate, &mode),
        });
    }
    let kept = candidates.len();
    if adds {
        candidates.extend(fresh.into_iter().filter(|c| c.source.is_play()));
    }
    let changes = Revalidation {
        withdrawn: lapsed.len(),
        added: candidates.len() - kept,
    };
    cx.state
        .continuations
        .top_mut::<TimingPointWindowFrame>()
        .candidates = candidates;
    changes
}

/// Whether a re-scan of the window on top may add plays to it. It may not in:
///
/// - **a forced run**, where a candidate in hand is a forced ability firing
///   from there (Dark Memory 01013), not a play;
/// - **a window whose condition was prevented**, whose options
///   [`withdraw_suppressed_candidates`] has just withdrawn and a fresh scan
///   would still find;
/// - **a skill test's `when` cell once the verdict is not the one announced**.
///   The re-scan asks about the verdict as it [now
///   stands](condition_as_it_now_stands), and the plays that answer it wait for
///   the sequence that announces it. The announced verdict is read from the
///   condition's own [`EmitEventFrame`], since a forced ability can have flipped
///   it before the window opened.
fn admits_new_plays(cx: &Cx, bucket: EventTiming, mode: &TimingMode) -> bool {
    if *mode == TimingMode::Forced || coordinator::condition_is_prevented(cx) {
        return false;
    }
    cx.state
        .continuations
        .topmost_of::<EmitEventFrame>()
        .is_some_and(|condition| {
            condition_as_it_now_stands(cx.state, cx.cards, &condition.event, bucket)
                == condition.event
        })
}

/// Keep a skill test's stored verdict live while its `when` cell is open: a
/// modifier played there (Lucky! 01080) changes the total before the resolve
/// step re-totals, and the client shows the player the stored verdict while
/// they decide whether to play another. Written before every re-offer,
/// so the window's own re-scan and the client read the same result.
///
/// It rewrites only a [`Provisional`](Verdict::Provisional) verdict, so a
/// [`Final`](Verdict::Final) one stays what was logged whatever cell runs
/// after the resolve step.
fn refresh_provisional_verdict(cx: &mut Cx, event: &TimingEvent, bucket: EventTiming) {
    if bucket != EventTiming::When || !matches!(event, TimingEvent::SkillTestResolved { .. }) {
        return;
    }
    let fresh = skill_test::verdict(cx.state, cx.cards);
    if let Some(Verdict::Provisional(stored)) = cx
        .state
        .current_skill_test_mut()
        .map(|test| &mut test.verdict)
    {
        **stored = fresh;
    }
}

/// Withdraw **every** remaining candidate from an open `when`-cell window whose
/// triggering condition has just been prevented from resolving.
///
/// Unlike [`revalidate_candidates`], this is not a re-scan: the withdrawn
/// options are still perfectly initiable, and would still be found by a fresh
/// scan. What has gone is the condition they reference. The rule and its
/// citations are on
/// [`EmitEventFrame::prevented`](crate::state::EmitEventFrame::prevented), the
/// window's own condition's flag, which
/// [`coordinator::condition_is_prevented`] reads; the half that matters here is
/// that Dodge 01023's ruling covers a `when`-cell ability, so the suppression
/// reaches the rest of the *current* cell and not only the cells after it.
///
/// Scoped twice over. To the `when` cell, because it is the only cell whose
/// abilities resolve before the condition does, so it is the only one a live
/// prevention signal can belong to. And to a **coordinator-owned** condition,
/// because a caller-owned one has already mutated the board and never walks its
/// `when` cell at all.
///
/// Both window modes are covered — a forced run empties the same way and closes
/// itself, rather than demanding a pick for a condition that is no longer
/// happening. The enemy attack has forced `when` abilities of its own — Dodge
/// 01023's ruling is stated about a **Forced** ability, and
/// `crates/cards/tests/integration/dodge.rs` proves it against Silver Twilight Acolyte
/// 01102. `0` for any other top frame, so the callers need no guard.
fn withdraw_suppressed_candidates(cx: &mut Cx) -> usize {
    if !coordinator::condition_is_prevented(cx) {
        return 0;
    }
    let suppressed = match cx.state.continuations.top() {
        Some(Continuation::TimingPointWindow(TimingPointWindowFrame {
            event,
            bucket: EventTiming::When,
            candidates,
            ..
        })) if matches!(
            event.condition_resolution(),
            ConditionResolution::Coordinator(_)
        ) =>
        {
            candidates.clone()
        }
        _ => return 0,
    };
    if suppressed.is_empty() {
        return 0;
    }
    for candidate in &suppressed {
        cx.events.push(Event::ReactionOptionLapsed {
            investigator: candidate.controller,
            code: candidate.code.clone(),
            reason: LapseReason::ConditionPrevented,
        });
    }
    cx.state
        .continuations
        .top_mut::<TimingPointWindowFrame>()
        .candidates
        .clear();
    suppressed.len()
}

/// The `(event, cell, mode)` an open reaction window or forced run on top of
/// the stack was scanned at — the question a re-scan has to re-ask, and the
/// single place the "which frames are re-validated" test lives.
///
/// `None` for a [`FastWindow`](Continuation::FastWindow) and for every
/// non-window frame; the two callers turn that into their own no-op.
fn open_window_cell(state: &GameState) -> Option<(&TimingEvent, EventTiming, &TimingMode)> {
    match state.continuations.top() {
        Some(Continuation::TimingPointWindow(TimingPointWindowFrame {
            event,
            bucket,
            mode,
            ..
        })) => Some((event, *bucket, mode)),
        _ => None,
    }
}

/// The scan that filled a window of `mode`, re-run at its recorded cell: the
/// reaction scan for a reaction window, the forced collector for a forced run.
/// The condition is re-asked as it [now stands](condition_as_it_now_stands).
fn rescan(
    state: &GameState,
    cards: &CardRegistry,
    event: &TimingEvent,
    bucket: EventTiming,
    mode: &TimingMode,
) -> Vec<ResolutionCandidate> {
    let event = condition_as_it_now_stands(state, cards, event, bucket);
    let view = AbilityView::new(state, cards);
    match mode {
        TimingMode::Reaction => trigger_scan::collect_reactions(&view, &event, bucket),
        TimingMode::Forced => trigger_scan::collect_forced(&view, &event, bucket),
    }
}

/// The condition a scan of `bucket` asks about. Every condition is the one that
/// was announced, except a skill test's verdict in its `when` cell: that
/// verdict is provisional until the resolve step re-totals, so the scan
/// re-totals too, and asks about the verdict the test would now resolve with.
///
/// Every scan of a cell asks through here — the coordinator's per-cell check,
/// the cell's forced and reaction scans, and an open window's re-scan — so
/// they agree on the question. A forced `when` ability that flips the verdict
/// mid-run leaves the cell's reaction scan asking about the new verdict, the
/// one the window's lapse check will re-ask; asked against the announced one,
/// it would offer a *"would fail"* reaction only for that check to withdraw it.
///
/// So once one Lucky! 01080 has turned a failure into a success, a second is
/// withdrawn: *"Play when you would fail a skill test"* no longer holds, and
/// `glossary/Triggering_Condition.md` lets only an **eligible** instance be used
/// — *"Each eligible ability that triggers in reference to a specified timing
/// point may be used once each time that timing point occurs."* While the test
/// still fails, both stay offered. An ability matching either verdict is
/// unaffected, and an open window never adds the other verdict's plays
/// ([`admits_new_plays`]): those wait for the fresh sequence.
pub(super) fn condition_as_it_now_stands(
    state: &GameState,
    cards: &CardRegistry,
    event: &TimingEvent,
    bucket: EventTiming,
) -> TimingEvent {
    match event {
        TimingEvent::SkillTestResolved {
            investigator, kind, ..
        } if bucket == EventTiming::When => TimingEvent::SkillTestResolved {
            investigator: *investigator,
            kind: *kind,
            outcome: skill_test::outcome_of(&skill_test::verdict(state, cards)),
        },
        _ => event.clone(),
    }
}

/// Why a withdrawn candidate lapsed, for the client log ([`LapseReason`]).
/// The withdrawal has already been decided by the re-scan in
/// [`revalidate_candidates`]; this names the reason.
///
/// A source that is gone is [`LapseReason::SourceGone`]. Otherwise the
/// initiation gate is asked the question the scan asked of this candidate —
/// [`InitiationKind::Forced`] for an ability in a forced run,
/// [`InitiationKind::Play`] for a Fast event in hand, which is played, and
/// [`InitiationKind::Reaction`] for an ability source in a reaction window —
/// and its [`Refusal`] is the reason. A candidate the gate still passes dropped
/// out of the scan's own scoping instead, which the gate does not own:
/// [`LapseReason::OutOfScope`].
fn lapse_reason(
    state: &GameState,
    cards: &CardRegistry,
    candidate: &ResolutionCandidate,
    mode: &TimingMode,
) -> LapseReason {
    if !candidate_source_present(state, cards, candidate) {
        return LapseReason::SourceGone;
    }
    let kind = match mode {
        TimingMode::Forced => InitiationKind::Forced,
        TimingMode::Reaction if candidate.source.is_play() => InitiationKind::Play,
        TimingMode::Reaction => InitiationKind::Reaction,
    };
    match initiation::check(state, cards, candidate, kind) {
        Ok(()) => LapseReason::OutOfScope,
        Err(refusal) => lapse_reason_for(&refusal),
    }
}

/// The [`LapseReason`] a gate [`Refusal`] reports as. A side no longer in
/// effect is [`LapseReason::SourceGone`]: the card is still there, but the
/// ability the option named is not.
fn lapse_reason_for(refusal: &Refusal) -> LapseReason {
    match refusal {
        Refusal::NotActive { .. } => LapseReason::NotActive,
        Refusal::BarredByPeril { .. } => LapseReason::BarredByPeril,
        Refusal::SideNotInEffect => LapseReason::SourceGone,
        Refusal::NotEligible => LapseReason::NoLongerEligible,
        Refusal::NoStateChange => LapseReason::NoStateChange,
        Refusal::UsageLimitReached => LapseReason::UsageLimitReached,
        Refusal::PlayBanned { .. } => LapseReason::PlayBanned,
        Refusal::CopyInPlay { .. } => LapseReason::CopyInPlay,
        Refusal::CostUnpayable(_) => LapseReason::CostUnpayable,
    }
}

/// Whether a withdrawn candidate's card is still where the scan found it — the
/// [`LapseReason::SourceGone`] probe.
///
/// A hand candidate is present while its code is still in the controller's
/// hand. A discard-pile candidate is present while the same card is still
/// playable from the top of the pile under the same permission — the zone
/// check the play paths share, `legality::play_source_available`, so a card
/// discarded on top of it, or the permission leaving play, withdraws it. Every
/// other candidate names an [`AbilitySource`], and is present while
/// that source still names **the same card** the scan minted the candidate from
/// — `ability_source::source_card` walks the board, and the code comparison is
/// what makes an *advanced* act's queued ability lapse: `AbilitySource::Act`
/// names *the current* act, so the source has not vanished, it has become a
/// different card.
fn candidate_source_present(
    state: &GameState,
    cards: &CardRegistry,
    candidate: &ResolutionCandidate,
) -> bool {
    match candidate.source {
        CandidateSource::Hand => state
            .investigators
            .get(&candidate.controller)
            .is_some_and(|inv| inv.hand.contains(&candidate.code)),
        CandidateSource::TopOfDiscardPile { permission } => legality::play_source_available(
            state,
            cards,
            candidate.controller,
            PlaySource::TopOfDiscardPile { permission },
        )
        .is_some_and(|code| *code == candidate.code),
        CandidateSource::Ability(source) => ability_source::source_card(state, source)
            .is_some_and(|card| *card.code() == candidate.code),
    }
}

/// Whether `candidate` still survives a fresh scan of the open reaction window's
/// or forced run's own timing cell — the single-candidate form of
/// [`revalidate_candidates`], used as the fire-time gate in
/// [`fire_pending_trigger`].
///
/// Membership, not multiplicity: the question is "may *this* option still be
/// initiated", and one surviving match answers it. `true` for any other top
/// frame — a [`FastWindow`] carries no reaction candidates to re-scan.
///
/// [`FastWindow`]: Continuation::FastWindow
fn candidate_still_offerable(
    state: &GameState,
    cards: &CardRegistry,
    candidate: &ResolutionCandidate,
) -> bool {
    let Some((event, bucket, mode)) = open_window_cell(state) else {
        return true;
    };
    rescan(state, cards, event, bucket, mode).contains(candidate)
}

/// Return [`AwaitingInput`] for the reaction window / forced run
/// [`push_reaction_window`] (via [`open_reaction_run`] /
/// [`open_forced_resolution`]) has just pushed as the top frame.
pub(crate) fn open_queued_reaction_window(cx: &mut Cx) -> EngineOutcome {
    // The queue and this prompt are not the same instant: `queue_event` queues the
    // window and then the point's *forced* abilities above it, and the `drive`
    // loop resolves those before this window is reached (ADR 0003) — the combat
    // callers additionally park the attack loop beneath it. Anything those steps
    // changed can have withdrawn an option already in the list, or made a new
    // play legal.
    revalidate_candidates(cx);
    if cx
        .state
        .continuations
        .top()
        .and_then(Continuation::pending_candidates)
        .is_some_and(Vec::is_empty)
    {
        // Nothing survived to offer. Close exactly as a `Skip` would — prompting
        // with an empty option list would strand the client.
        return close_reaction_window(cx);
    }
    debug_assert!(
        cx.state
            .continuations
            .top()
            .is_some_and(|c| c.pending_candidates().is_some()),
        "open_queued_reaction_window: top frame is the just-queued window",
    );
    prompt::suspend(cx.state, cx.cards)
}

/// What a window holding resolution candidates asks — an event reaction
/// window, the forced run, or a framework Fast window with candidates: which
/// candidate to resolve next, skippable unless the window is forced. One of the
/// [prompt table](prompt::request)'s helpers.
pub(super) fn resolution_request(
    state: &GameState,
    cards: &CardRegistry,
    window: &Continuation,
    candidates: &[ResolutionCandidate],
) -> InputRequest {
    let text = if window.is_forced() {
        "Forced abilities: the lead investigator chooses which resolves next."
    } else {
        "Choose one to resolve, or pass."
    };
    let options = build_resolution_options(state, cards, candidates, window.is_forced());
    let request = InputRequest::pick_single(text, without_passes(options, window));
    if window.is_forced() {
        request
    } else {
        request.skippable()
    }
}

/// `options` less every option offered to an investigator who has passed
/// `window` (ADR 0019). The rest keep their ids, so an id still indexes the
/// window's candidates (or its fast plays) and a pass leaves gaps.
fn without_passes(mut options: Vec<ChoiceOption>, window: &Continuation) -> Vec<ChoiceOption> {
    let passed = window.window_passes().unwrap_or_default();
    options.retain(|option| option.investigator.is_none_or(|i| !passed.contains(&i)));
    options
}

/// `investigator` passes the window on top: their options leave the prompt,
/// and the window closes (running its continuation) once no investigator who
/// has not passed holds an option. Until then it re-asks the others.
///
/// The rules leave open what a pass means once the board moves on.
/// `glossary/Reaction_Opportunities.md` says only *"It is only after all
/// investigators have passed their reaction opportunity that the game moves
/// forward."* Here a pass means "done unless something changes": any option
/// resolved in the window clears every pass ([`clear_passes`]).
pub(super) fn pass(cx: &mut Cx, investigator: InvestigatorId) -> EngineOutcome {
    let passed = cx
        .state
        .continuations
        .top_frame_mut()
        .and_then(Continuation::window_passes_mut)
        .expect("pass: the top frame is an open window");
    if !passed.contains(&investigator) {
        passed.push(investigator);
    }
    let top = cx
        .state
        .continuations
        .top()
        .expect("pass: the top frame is an open window");
    let anyone_holds =
        prompt::request(top, cx.state, cx.cards).is_some_and(|request| !request.options.is_empty());
    if anyone_holds {
        prompt::suspend(cx.state, cx.cards)
    } else {
        close_reaction_window(cx)
    }
}

/// An option is resolving in the window on top: every pass recorded there is
/// cleared, since the board the passes were made on has changed (see
/// [`pass`]).
pub(super) fn clear_passes(cx: &mut Cx) {
    if let Some(passed) = cx
        .state
        .continuations
        .top_frame_mut()
        .and_then(Continuation::window_passes_mut)
    {
        passed.clear();
    }
}

/// Why `investigator`'s option `option_id` may not be picked from the window
/// on top: they have passed it, so the prompt no longer offers it. `None`
/// otherwise.
pub(super) fn refuses_passed(
    cx: &Cx,
    investigator: InvestigatorId,
    option_id: u32,
) -> Option<EngineOutcome> {
    let passed = cx
        .state
        .continuations
        .top()
        .and_then(Continuation::window_passes)?;
    passed
        .contains(&investigator)
        .then(|| EngineOutcome::Rejected {
            reason: format!(
                "ResolveInput: option {option_id} is {investigator:?}'s, who has passed this \
                 window"
            )
            .into(),
        })
}

/// Resume an open reaction window with the player's response.
///
/// - [`InputResponse::PickSingle(OptionId(i))`]: fires the i-th pending
///   trigger via the evaluator. After firing, removes the entry. If pending
///   triggers remain, re-emits [`AwaitingInput`]; else closes the
///   window.
/// - [`InputResponse::Skip`]: `investigator` passes; the window closes once
///   nobody who has not passed holds an option ([`pass`]). Rejects in the
///   forced run, which cannot be passed.
/// - Other variants reject; the window stays open.
///
/// Closing the window pops the top entry from
/// [`GameState::open_windows`] and returns [`Done`].
pub(super) fn resume_reaction_window(
    cx: &mut Cx,
    investigator: InvestigatorId,
    response: &InputResponse,
) -> EngineOutcome {
    match response {
        // `OptionId(i)` indexes the single `pending_triggers` list (see
        // `build_resolution_options`); `fire_pending_trigger` dispatches on
        // the candidate's source (in-play ability vs. hand play).
        InputResponse::PickSingle(OptionId(i)) => fire_pending_trigger(cx, *i),
        InputResponse::Skip => {
            // The window being skipped is the top frame (the prompt). Forced
            // abilities are mandatory — the forced run cannot be skipped
            // (RR p.2). One must be picked.
            if cx
                .state
                .continuations
                .top()
                .is_some_and(Continuation::is_forced)
            {
                return EngineOutcome::Rejected {
                    reason: "ResolveInput::Skip: forced abilities are mandatory; submit \
                             InputResponse::PickSingle(OptionId) to resolve one (the lead \
                             orders them)"
                        .into(),
                };
            }
            pass(cx, investigator)
        }
        other => EngineOutcome::Rejected {
            reason: format!(
                "ResolveInput: reaction window expects InputResponse::PickSingle(OptionId) \
                 or InputResponse::Skip, got {other:?}",
            )
            .into(),
        },
    }
}

/// Fire the pending trigger at index `i` in the open reaction window.
/// Rejects out-of-bounds; the window stays open so the client can
/// retry with a corrected index.
fn fire_pending_trigger(cx: &mut Cx, i: u32) -> EngineOutcome {
    // The window being driven is the top frame — the prompt the player is
    // responding to. Operate on it directly; the stack-is-resolution-order
    // invariant means the active window is always `last()`.
    // Snapshot the fields so no borrow of the frame outlives this block.
    let (trigger, pending_idx, event, forced) = {
        let window = cx
            .state
            .continuations
            .top()
            .expect("fire_pending_trigger: top frame is an open window/run");
        let candidates = window
            .pending_candidates()
            .expect("fire_pending_trigger: top frame is an open window/run");
        let idx = match usize::try_from(i) {
            Ok(idx) if idx < candidates.len() => idx,
            _ => {
                return EngineOutcome::Rejected {
                    reason: format!(
                        "ResolveInput: reaction-window PickSingle(OptionId({i})) out of bounds \
                         (pending size {})",
                        candidates.len(),
                    )
                    .into(),
                };
            }
        };
        // The timing point the window is open at, which the fired effect binds
        // from. Only a `TimingPointWindow` holds candidates — a framework
        // `FastWindow`'s list is always empty, so its picks were rejected as out
        // of bounds above.
        let event = window
            .window_timing_event()
            .unwrap_or_else(|| {
                unreachable!(
                    "fire_pending_trigger: a window holding candidates is a timing-point \
                     window, which records its timing event"
                )
            })
            .clone();
        (candidates[idx].clone(), idx, event, window.is_forced())
    };
    // A passed investigator's option is left out of the prompt, but keeps
    // its id; picking it by that id is refused, not fired.
    if !forced {
        if let Some(refusal) = refuses_passed(cx, trigger.controller, i) {
            return refusal;
        }
    }

    // The initiation gate, at initiation. Both prompt sites withdraw
    // lapsed options before offering the list, so a pick taken from the prompt
    // the engine last emitted always passes this; what it rejects is a *stale*
    // pick — an option id replayed from an earlier prompt, or one fired by a
    // future path that reaches here without re-prompting. Rejecting is what keeps
    // `play_fast_event`'s `pay_play_cost` from saturating a cost it cannot pay.
    if !candidate_still_offerable(cx.state, cx.cards, &trigger) {
        return EngineOutcome::Rejected {
            reason: format!(
                "ResolveInput: reaction-window PickSingle(OptionId({i})) names {code}, which can \
                 no longer be initiated (Rules Reference: a triggered ability can only be \
                 initiated if its effect has the potential to change the game state, and its cost \
                 can be paid in full). Re-read the current option list.",
                code = trigger.code,
            )
            .into(),
        };
    }

    // A hand candidate in a reaction window is a Fast event,
    // *played* rather than fired in place. Remove it from the run first (so a
    // suspending play resumes the remaining siblings, not this one again —
    // mirrors the in-play path below), then play it. A hand candidate in a
    // forced run is a forced ability working from hand (Dark Memory 01013):
    // it fires in place like any other forced hit, and the card stays
    // in hand.
    if trigger.source.is_play() && !forced {
        let candidates = cx
            .state
            .continuations
            .top_frame_mut()
            .and_then(Continuation::pending_candidates_mut)
            .expect("fire_pending_trigger: top frame is an open window/run");
        candidates.remove(pending_idx);
        spend_copy(candidates, &trigger);
        clear_passes(cx);
        return play_fast_event(cx, &trigger, &event);
    }

    // Look up the ability fresh from the registry. The card may have
    // changed state between scan and fire (exhausted, used, …) but
    // its ability list is static, so registry lookup is sufficient.
    //
    // "Static" means *static per side*: a location shows its back's
    // abilities while unrevealed and its front's while revealed, so a reveal
    // between scan and fire would swap the vector the `ability_index` indexes.
    // That is a **game-state** change, not registry corruption, so it rejects
    // rather than panicking — `unreachable!()` is for invariant violations, and
    // "no location was revealed mid-window" is a property of today's corpus
    // (no back side declares a *triggered* ability; the Parlor 01115's is a
    // constant, inspected rather than scanned), not an invariant the
    // engine enforces. `candidate_still_offerable` above has already rejected a
    // source that left play, so what survives to here is the side flip.
    //
    // Validate-first: this checks the ability still resolves before the window
    // is touched, so a rejected pick leaves the window as it was. `initiate`
    // resolves it again below, and nothing in between changes the answer.
    let code = trigger.code.clone();
    if abilities_in_effect::resolve(cx.state, cx.cards, trigger.source, &code, &trigger.address)
        .is_none()
    {
        return EngineOutcome::Rejected {
            reason: format!(
                "ResolveInput: reaction-window PickSingle(OptionId({i})) names {code}, which no \
                 longer has the ability at {address:?} — the card was scanned on one side and \
                 fired on another, or a grant lapsed between the two. Re-read the current option \
                 list.",
                address = trigger.address,
            )
            .into(),
        };
    }

    // Drop the fired entry *before* resolving its effect: if the effect
    // suspends (a forced ability that initiates a skill test — Frozen in
    // Fear 01164), the entry must already be consumed so the resume drives
    // the *remaining* siblings, not this one again. The window is still the
    // top frame here (`initiate` pushes the effect above it).
    cx.state
        .continuations
        .top_frame_mut()
        .and_then(Continuation::pending_candidates_mut)
        .expect("fire_pending_trigger: top frame is an open window/run")
        .remove(pending_idx);
    clear_passes(cx);

    // The one firing path a lone forced hit shares: resolve, bind from
    // the window's timing event, record the use, pay a reaction's costs, push.
    // The window frame beneath stays with its remaining candidates, and
    // `advance_resolution` re-dispatches it once the effect (and any nested
    // skill test) pops. The gate above has just confirmed the costs payable.
    let kind = if forced {
        InitiationKind::Forced
    } else {
        InitiationKind::Reaction
    };
    if let Err(refusal) = initiation::initiate(cx, &trigger, &event, kind) {
        unreachable!(
            "fire_pending_trigger: {code} resolved at {address:?} above and nothing has changed \
             since, yet initiate refused it ({refusal:?})",
            address = trigger.address,
        );
    }
    EngineOutcome::Done
}

/// Drop from `candidates` what the copy played as `played` could still have
/// answered: one candidate for each other enemy the moment defeated. A played
/// event leaves its zone, so one copy answers one defeat, and dropping the rest
/// here keeps them from being reported as options that lapsed. Another copy's
/// candidates stay, one for each defeat.
fn spend_copy(candidates: &mut Vec<ResolutionCandidate>, played: &ResolutionCandidate) {
    let mut spent = vec![played.defeated_enemy];
    candidates.retain(|candidate| {
        let drop =
            candidate.interchangeable_with(played) && !spent.contains(&candidate.defeated_enemy);
        if drop {
            spent.push(candidate.defeated_enemy);
        }
        !drop
    });
}

/// Play the hand Fast-event `candidate` from the open resolution run — the
/// [`CandidateSource::Hand`] resolution of [`fire_pending_trigger`]. Commences
/// the play via the shared [`super::cards::commence_play`] (emit
/// [`crate::event::Event::PlayCommenced`], leave hand — RR Appendix I step 3),
/// then pushes a [`Continuation::PlayFromHand`] frame **holding that card**
/// (above the live reaction window) and the `OnEvent` effect for the drive
/// loop. On the effect's completion, [`super::cards::dispose_play_from_hand`]
/// places the event in discard (RR Appendix I step 4) and the window beneath
/// resumes its candidate scan.
///
/// This is the nesting site: the window may itself belong to an attack of
/// opportunity provoked by a *non-fast* play that is still mid-resolution
/// underneath. The frame stack keeps the two plays apart — this frame sits above
/// the outer play's and pops first.
///
/// Pays the event's resource cost (RR p.22) via [`super::cards::pay_play_cost`]
/// before announcing the play, matching [`super::cards::play_card`] — a Fast
/// play skips the *action* cost, not the *resource* cost. Affordability
/// and hand-presence were established by [`fire_pending_trigger`]'s fire-time
/// gate immediately above, not merely at scan time, so the cost paid here
/// is a cost the wallet holds. The caller has already removed the candidate from
/// the run, so a suspending effect's resume drives the remaining siblings, not
/// this play again.
fn play_fast_event(
    cx: &mut Cx,
    candidate: &ResolutionCandidate,
    event: &TimingEvent,
) -> EngineOutcome {
    let controller = candidate.controller;
    // Find the event where the candidate says it is: in the controller's hand
    // by code (first match — copies are fungible; resolving by code avoids
    // stale indices after a prior play), or still on top of their discard pile
    // under the same permission. A miss is unreachable behind the fire-time
    // gate, but it rejects rather than panicking: nothing has been paid or
    // moved yet, so the reject is clean, and a panic here would take the whole
    // session down over one bad option id.
    let source = match candidate.source {
        CandidateSource::TopOfDiscardPile { permission } => {
            let source = PlaySource::TopOfDiscardPile { permission };
            legality::play_source_available(cx.state, cx.cards, controller, source)
                .filter(|code| **code == candidate.code)
                .map(|_| source)
        }
        _ => cx
            .state
            .investigators
            .get(&controller)
            .and_then(|inv| inv.hand.iter().position(|c| *c == candidate.code))
            .and_then(|index| u8::try_from(index).ok())
            .map(PlaySource::Hand),
    };
    let Some(source) = source else {
        return EngineOutcome::Rejected {
            reason: format!(
                "ResolveInput: {code} is no longer where {controller:?} could play it from and \
                 cannot be played from this window",
                code = candidate.code,
            )
            .into(),
        };
    };
    // Pay the resource cost before announcing the play (RR p.22): Fast plays
    // skip the action cost, not the resource cost. Affordability was re-checked
    // at fire time.
    cards::pay_play_cost(cx, controller, &candidate.code);
    let card = cards::commence_play(cx, controller, source);

    // Look up the matched OnEvent ability's effect from the registry.
    let abilities = cx.cards.abilities_for(&candidate.code).unwrap_or_else(|| {
        unreachable!(
            "play_fast_event: registry lost abilities for {:?} between scan and play",
            candidate.code,
        )
    });
    let index = candidate.address.printed_index().unwrap_or_else(|| {
        unreachable!(
            "play_fast_event: {:?} is a granted address on a hand candidate {:?}; nothing \
             grants to a card that is not in play",
            candidate.address, candidate.code,
        )
    });
    let effect = abilities
        .get(usize::from(index))
        .unwrap_or_else(|| {
            unreachable!(
                "play_fast_event: printed index {index} out of range for {:?}",
                candidate.code,
            )
        })
        .as_initiated()
        .unwrap_or_else(|| {
            unreachable!(
                "play_fast_event: printed ability {index} of {:?} must be an initiated one, \
                 since the scan offers no other kind",
                candidate.code,
            )
        })
        .effect
        .clone();
    let eval_ctx = EvalContext::for_controller(controller).with_card_origin(candidate.code.clone());

    // Push the event's disposal frame (above the window) holding the card, then
    // push its effect for the drive loop. On the effect's completion,
    // PlayFromHand disposal places the event in discard (RR Appendix I step 4)
    // and the window beneath resumes its candidate scan.
    cx.state.continuations.push(PlayFromHandFrame {
        investigator: controller,
        card: Some(card),
    });
    // The bind-and-push tail a triggered ability's `initiate` ends on, so an
    // event naming "that enemy" or "that many" is bound as a reaction is.
    initiation::push_bound_effect(cx, &effect, eval_ctx, event);
    EngineOutcome::Done
}

/// Advance the resolution run on **top** of the stack after one of its
/// candidates resolved: bring the list up to date ([`revalidate_candidates`]),
/// withdrawing any sibling the just-resolved candidate made un-initiable and
/// adding any play it made legal, then close the run
/// (running its continuation) when none remain, else re-emit the pick prompt.
/// Called by the `drive` loop's window arm — the
/// window being driven is always the top frame (the stack-is-resolution-order
/// invariant), so there is no index to thread.
pub(super) fn advance_resolution(cx: &mut Cx) -> EngineOutcome {
    // The candidate that just resolved may have *prevented the condition itself*
    // — Cover Up 01007's replacement, Dodge 01023's cancel. Then no sibling of
    // this `when` cell may still be offered, however initiable it remains,
    // and the window closes into a sequence the coordinator abandons.
    withdraw_suppressed_candidates(cx);
    // Short of that, the candidate may have withdrawn its siblings — spent
    // the shared wallet, or consumed what they would have acted on — or made a
    // new play legal, by drawing it. Re-ask
    // before re-prompting, so the list below is the *current* set of legal
    // initiations rather than the scan's.
    revalidate_candidates(cx);
    let window = cx
        .state
        .continuations
        .top()
        .expect("advance_resolution: called with a window on top");
    let candidates = window
        .pending_candidates()
        .expect("advance_resolution: top frame is an open window/run");
    // Close when no candidate remains. Hand Fast-event plays ride
    // the candidate list alongside in-play triggers, so this single check
    // keeps a window with only a remaining hand play open.
    if candidates.is_empty() {
        return close_reaction_window(cx);
    }
    prompt::suspend(cx.state, cx.cards)
}

/// Close the reaction window / forced run on **top** of the stack: pop it and
/// run its kind-specific continuation, then return its outcome.
///
/// The window being closed is always the top frame — the player is acting on
/// the prompt it emitted (the stack-is-resolution-order invariant), so this
/// `pop()`s rather than threading an index. On a `Done`
/// continuation the loop dispatches whatever frame the close exposed (a
/// mid-resolution `SkillTest`, an `EncounterCard`, a forced run, …).
pub(super) fn close_reaction_window(cx: &mut Cx) -> EngineOutcome {
    // Reaction windows are all-optional, so they close once every
    // investigator holding an option has passed (`pass`). The "forced
    // abilities are mandatory" rule lives in the forced resolution run (its
    // frame has `mode: Forced`), not here.
    let removed = cx
        .state
        .continuations
        .pop()
        .expect("close_reaction_window: a window frame is on top");

    // A framework window runs its kind-specific continuation, keyed off its
    // `FastWindowKind` (e.g. MythosAfterDraws → mythos_phase_end), and that
    // continuation may itself suspend — so propagate the outcome.
    //
    // A **reaction** window runs nothing, because no triggering condition has a
    // continuation of its own: work after a condition is a resolve step or a
    // parked frame (`DealDamage`, `AttackLoop`, the coordinator's own
    // `TimingPoint`). It returns `Done` and the `drive` loop dispatches whatever
    // frame the pop exposed. The forced run has no continuation either, which is
    // why the two share an arm.
    let continuation = match &removed {
        Continuation::FastWindow(FastWindowFrame { kind, .. }) => run_fast_continuation(cx, *kind),
        _ => EngineOutcome::Done,
    };
    if matches!(continuation, EngineOutcome::AwaitingInput { .. }) {
        return continuation;
    }
    debug_assert!(
        matches!(continuation, EngineOutcome::Done),
        "close_reaction_window: window continuation returned unexpected {continuation:?} \
         (expected Done or AwaitingInput)",
    );

    // The window is closed and its continuation ran to `Done`. Return to the
    // `drive` loop, which dispatches whatever frame is now top — a `SkillTest`
    // mid-resolution (its driver picks up the remaining steps), an `EncounterCard`
    // to dispose, a forced run, or idle. No reach-down into `skill_test::advance`.
    EngineOutcome::Done
}

/// Continuation when a framework **fast** window ([`Continuation::FastWindow`])
/// closes, keyed on its [`FastWindowKind`]. Called from the auto-skip path in
/// [`open_fast_window`] and from [`close_reaction_window`].
///
/// A phase window routes to the `*Phase` anchor beneath it: the
/// anchor's `resume` — not the [`PhaseStep`] — selects the relocated body (the
/// Mythos/Investigation transitions, the Enemy attack-loop step, the Upkeep
/// 4.2–4.6 cascade). The one exception is the turn's player window reopened
/// after an action ([`phases::drive_open_turn`]): it sits above the open turn,
/// not the anchor, so it returns `Done` and the loop re-exposes the turn (its
/// menu, or its rotation if it is ending). A skill-test window re-enters the skill-test driver;
/// its cursor was pre-advanced before the window opened. Returns `Done` or
/// `AwaitingInput` when a body suspends.
pub(super) fn run_fast_continuation(cx: &mut Cx, kind: FastWindowKind) -> EngineOutcome {
    // This is the window's *own* continuation, run inline on close — including
    // the open-time auto-skip path in `open_fast_window`, which relies on it
    // advancing the phase / skill-test driver **synchronously** to reach the next
    // suspending step (the commit prompt, the next phase window). It is not a
    // driver-to-driver reach-down, so it stays imperative; `close_reaction_window`
    // calls nothing after it.
    match kind {
        FastWindowKind::Phase(PhaseStep::TurnPlayerWindow)
            if cx
                .state
                .continuations
                .top_of::<InvestigatorTurnFrame>()
                .is_some() =>
        {
            // Back to the open turn: 2.2.1 again.
            phases::enter_round_position(cx, RoundPosition::TakeAction);
            EngineOutcome::Done
        }
        FastWindowKind::Phase(_) => phases::anchor_on_child_pop(cx),
        FastWindowKind::SkillTest { .. } => skill_test::advance(cx),
    }
}

/// Advance the enemy-phase cursor past `investigator` and open the next
/// window.
///
/// There is one caller: `combat::attack::finish_attack_loop`, run when the
/// attack loop's list drains. The [`PhaseStep::BeforeInvestigatorAttacked`]
/// continuation does not call it: the loop only *queues* its attacks (see
/// `emit::queue_event`), so they are not finished when it returns. Finds the
/// next Active investigator AFTER `investigator` via
/// [`cursor::next_in_player_order`](super::cursor::next_in_player_order)
/// — the helper indexes off the whole seating (not the filtered-Active
/// list), so `investigator` itself can have been defeated mid-loop and
/// the right successor is still found. Then points the `EnemyPhase` anchor at
/// them and opens [`PhaseStep::BeforeInvestigatorAttacked`] again if there is
/// one, otherwise [`PhaseStep::AfterAllInvestigatorsAttacked`].
pub(super) fn after_enemy_phase_attacks(
    cx: &mut Cx,
    investigator: InvestigatorId,
) -> EngineOutcome {
    let next = cursor::next_in_player_order(cx.state, investigator);
    phases::open_attack_window(cx, next)
}

/// Open a printed Fast-play window of the given kind. Then either:
///
/// - Pushes the [`FastWindow`](crate::state::Continuation::FastWindow) onto the
///   continuation stack if any pending reaction triggers or Fast-eligible plays
///   are detected. The
///   apply loop's existing "pending reactions → `AwaitingInput`" path
///   then surfaces the wait at the dispatch tail.
/// - Or closes the window immediately, pops the transiently
///   pushed window, and runs [`run_fast_continuation`] inline. This
///   **auto-skip** path saves a UI round-trip when nobody can act.
///
/// # Push-then-scan ordering
///
/// The window is pushed onto [`GameState::open_windows`] **before**
/// [`any_fast_play_eligible`] is called. This is load-bearing:
/// [`check_play_card`]'s timing gate reads
/// `state.open_windows.last()` to decide whether a Fast card is
/// eligible (`permissive_window`). If the window weren't on the stack
/// yet, any Fast event held during the Mythos phase would be evaluated
/// as ineligible (`active_during_investigation = false`,
/// `permissive_window = false`) and the window would auto-skip even
/// though Fast plays are available.
///
/// On the auto-skip path the window is popped before returning, so it never
/// lands persistently on the stack.
///
/// Returns the continuation's outcome on the auto-skip path
/// ([`EngineOutcome::Done`], or [`EngineOutcome::AwaitingInput`] when the body
/// suspends, as Upkeep step 4.5's hand-size discard can); returns
/// [`EngineOutcome::Done`] immediately on the wait path (window left on the
/// stack).
pub(super) fn open_fast_window(cx: &mut Cx, kind: FastWindowKind) -> EngineOutcome {
    // Push first so any_fast_play_eligible's check_play_card call sees
    // this window in state.open_windows when evaluating permissive_window.
    // Framework windows are `FastWindow`; the `FastWindowKind`
    // discriminant reproduces `kind` and routes the
    // close continuation. Fast windows carry no reaction candidates — they are
    // pure Fast-gates (no `TimingEvent` reaction matches a framework window), so
    // the candidate list is always empty; the Fast-play opportunity is gated by
    // `any_fast_play_eligible` below.
    if let FastWindowKind::Phase(step) = kind {
        phases::enter_round_position(cx, RoundPosition::Window(step));
    }
    let candidates = Vec::new();
    cx.state.continuations.push(FastWindowFrame {
        candidates,
        kind,
        passed: Vec::new(),
    });

    let has_pending = !cx
        .state
        .top_window()
        .expect("just pushed; cannot be empty")
        .pending_candidates()
        .expect("top_window is an open window/run")
        .is_empty();
    let has_fast_eligible = any_fast_play_eligible(cx.state, cx.cards);

    if !has_pending && !has_fast_eligible {
        // Auto-skip: nothing to do. Pop the window we just pushed and run the
        // continuation inline, so the window leaves the continuation stack as
        // it found it.
        let _ = cx.state.continuations.pop();
        return run_fast_continuation(cx, kind);
    }
    // Otherwise the window stays on the stack. The guard at the top of
    // apply() and resume_reaction_window / resolve_input handle the
    // wait + close path.
    EngineOutcome::Done
}

/// Returns `true` if any investigator has at least one playable Fast option in
/// the current state — a Fast card in hand, a non-exhausted 0-action Activated
/// ability on a card in play, or, in the turn's player window, an affordable
/// act advance. Used by [`open_fast_window`] to short-circuit windows where
/// nobody can act.
///
/// Eligibility uses the extracted [`check_play_card`] /
/// [`check_activate_ability`] / [`act_agenda::check_advance_act`] validators so
/// the gate is exactly the existing `PlayCard` / `ActivateAbility` /
/// `AdvanceAct` gate — no parallel implementation, no drift.
pub(super) fn any_fast_play_eligible(state: &GameState, cards: &CardRegistry) -> bool {
    !enumerate_fast_plays(state, cards).is_empty()
}

/// Drive a framework Fast window that is on top of the stack: surface the
/// currently-eligible fast plays as a **skippable** `PickSingle`, or close the
/// window (running its continuation) when none remain. Called by the `drive`
/// loop's `FastWindow` arm — both when the window first parks and each time it is
/// re-exposed after a fast play resolves (the re-open loop). The window stays on
/// top across the prompt; `resume_window` dispatches the pick, or closes on Skip.
pub(super) fn drive_fast_window(cx: &mut Cx) -> EngineOutcome {
    if enumerate_fast_plays(cx.state, cx.cards).is_empty() {
        // Nothing (more) to play: close + run the window's continuation.
        return close_reaction_window(cx);
    }
    prompt::suspend(cx.state, cx.cards)
}

/// What a framework Fast window without reaction candidates asks: which of the
/// currently eligible fast plays to make, or pass. One of the
/// [prompt table](prompt::request)'s helpers.
pub(super) fn fast_window_request(
    state: &GameState,
    cards: &CardRegistry,
    window: &Continuation,
) -> InputRequest {
    let options = enumerate_fast_plays(state, cards)
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let mut option = ChoiceOption::new(
                OptionId(u32::try_from(i).unwrap_or(u32::MAX)),
                a.label(state, cards),
            )
            .maybe_at(a.target(state));
            // Each play is its investigator's, and several may answer the
            // window (ADR 0019).
            option.investigator = a.investigator();
            option
        })
        .collect::<Vec<_>>();
    InputRequest::pick_single(
        "Fast window — play a card or pass",
        without_passes(options, window),
    )
    .skippable()
}

/// Collect every fast play currently eligible across all investigators: Fast
/// cards in hand ([`check_play_card`] `Ok` + `is_fast`) and 0-action
/// [`Trigger::Activated`] abilities on cards in play ([`check_activate_ability`]
/// `Ok`), then, in the turn's player window, the act advance for each Active
/// investigator ([`push_turn_window_advances`]). MUST be called with the
/// `FastWindow` on top of the stack so `check_play_card`'s `permits_fast` gate
/// applies to the right window.
///
/// Returns the plays as [`TurnAction`]s in deterministic (investigator,
/// hand-index / ability-index) order, the advances after them — the same shape
/// the open-turn menu dispatches via `dispatch_turn_action`, so the fast-window
/// prompt reuses that dispatch path verbatim.
pub(super) fn enumerate_fast_plays(state: &GameState, cards: &CardRegistry) -> Vec<TurnAction> {
    let mut out = Vec::new();
    // One view for every source the listing asks about. The per-ability
    // legality check below builds its own, as the handler does.
    let view = AbilityView::new(state, cards);
    for &inv_id in state.investigators.keys() {
        // Fast events / Fast assets in hand, and a Fast event on top of the
        // discard pile under a permission (Wendy's Amulet 01014).
        for source in legality::play_sources(state, cards, inv_id) {
            if let Ok(result) = check_play_card(state, cards, inv_id, source) {
                if result.is_fast {
                    out.push(TurnAction::PlayCard {
                        investigator: inv_id,
                        source,
                    });
                }
            }
        }
        // 0-action Activated abilities on every source this investigator can
        // reach. The rules bullets are written once for `[free]`, `[reaction]`
        // and `[action]` together, so the fast window consults the same
        // reachability predicate the turn menu does.
        for (source, code) in ability_source::reachable_source_codes(state, cards, inv_id) {
            let Some(abilities) = view.for_source(source, &code) else {
                continue;
            };
            for (address, ability) in abilities {
                let Some(Trigger::Activated { action_cost: 0 }) =
                    ability.as_initiated().map(|ability| &ability.trigger)
                else {
                    continue;
                };
                if check_activate_ability(state, cards, inv_id, source, &address).is_ok() {
                    out.push(TurnAction::ActivateAbility {
                        investigator: inv_id,
                        source,
                        address,
                    });
                }
            }
        }
    }
    push_turn_window_advances(state, cards, &mut out);
    out
}

/// Append one [`TurnAction::AdvanceAct`] per Active investigator, in player
/// order, when the open window is the turn's player window and the group
/// affords the current act through the menu's own check
/// ([`act_agenda::check_advance_act`]).
///
/// `glossary/Clues.md`: *"during any investigator's turn the investigators may,
/// as a group, spend the requisite number of clues […] to advance the act deck.
/// This is normally done as a [free] player ability."* `glossary/Ability.md`:
/// *"A [free] triggered ability may be triggered as a player ability during any
/// player window."* The 2.1 window comes before any turn, so it is left out by
/// the rule. The skill-test windows are left out by decision: an advance there
/// could remove the location a test is running at.
///
/// Whoever picks the option is the initiator of the group's spend, the one
/// asked last, so every Active investigator is offered it, whatever their
/// clues.
fn push_turn_window_advances(state: &GameState, cards: &CardRegistry, out: &mut Vec<TurnAction>) {
    let in_turn_window = matches!(
        state.top_window(),
        Some(Continuation::FastWindow(FastWindowFrame {
            kind: FastWindowKind::Phase(PhaseStep::TurnPlayerWindow),
            ..
        }))
    );
    if in_turn_window && act_agenda::check_advance_act(state, cards).is_ok() {
        out.extend(
            cursor::player_order(state)
                .into_iter()
                .map(|investigator| TurnAction::AdvanceAct { investigator }),
        );
    }
}

#[cfg(test)]
mod tests;
