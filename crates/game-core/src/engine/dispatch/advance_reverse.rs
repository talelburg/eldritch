//! The driver of the `AdvanceReverse` continuation frame, which advances an
//! act or agenda resumably (see the `Continuation::AdvanceReverse` doc).

use card_dsl::card_data::CardCode;

use crate::action::InputResponse;
use crate::engine::dispatch::emit::TimingEvent;
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::dispatch::{cursor, defeat, elimination, emit};
use crate::engine::outcome::{ChoiceOption, EngineOutcome, InputRequest, OptionId, OptionTarget};
use crate::engine::{board, Cx};
use crate::event::Event;
use crate::state::{AdvanceDeck, AdvanceReverseFrame, AdvanceStep, AdvanceTrigger};

fn advanced_event(deck: AdvanceDeck, from: usize) -> Event {
    match deck {
        AdvanceDeck::Act => Event::ActAdvanced { from },
        AdvanceDeck::Agenda => Event::AgendaAdvanced { from },
    }
}

fn reverse_timing(deck: AdvanceDeck, code: CardCode) -> TimingEvent {
    match deck {
        AdvanceDeck::Act => TimingEvent::ActAdvanced { code },
        AdvanceDeck::Agenda => TimingEvent::AgendaAdvanced { code },
    }
}

/// Human label for the acknowledge prompt (1-based, e.g. "Agenda 1 advanced").
fn ack_prompt(deck: AdvanceDeck, from: usize) -> String {
    let what = match deck {
        AdvanceDeck::Act => "Act",
        AdvanceDeck::Agenda => "Agenda",
    };
    format!("{what} {} advanced — acknowledge.", from + 1)
}

/// Drive the top `AdvanceReverse` frame one step. `Announce` pushes the
/// observable `…Advanced` event and, for a **forced** advance in interactive
/// mode, moves to `AwaitAck` and rests there on the flip pick ([`ack_request`]
/// — the cursor stays until `resume`); a **deliberate** advance skips the ack
/// and moves to `FireReverse`. A frame met at `AwaitAck` rests on its pick
/// without announcing again. `FireReverse` fires the leaving card's Forced
/// reverse via `queue_event` (queued; may suspend). `Finalize` bumps the deck
/// cursor and spends the frame.
pub(super) fn drive(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, drive_owned)
}

/// [`drive`] on the frame it was handed (ADR 0025).
fn drive_owned(cx: &mut Cx, mut frame: AdvanceReverseFrame) -> Step<AdvanceReverseFrame> {
    match frame.step {
        AdvanceStep::Announce => {
            cx.events.push(advanced_event(frame.deck, frame.from));
            // Fire-once, on-card: a FORCED advance surfaces the flip as a
            // one-option pick anchored to the act/agenda; a DELIBERATE advance was
            // already the player's choice (the `AdvanceAct` action / round-end
            // objective), so skip the ack and fall through to fire the reverse.
            if cx.state.interactive_acknowledge && matches!(frame.trigger, AdvanceTrigger::Forced) {
                frame.step = AdvanceStep::AwaitAck;
                return Step::Suspend(frame);
            }
            frame.step = AdvanceStep::FireReverse;
            Step::Keep(frame)
        }
        AdvanceStep::AwaitAck => Step::Suspend(frame),
        AdvanceStep::FireReverse => {
            // The frame is kept beneath the reverse's frames, so a suspending
            // reverse resumes at Finalize once they pop.
            frame.step = AdvanceStep::Finalize;
            emit::queue_event(cx, &reverse_timing(frame.deck, frame.leaving_code.clone()));
            Step::Keep(frame)
        }
        AdvanceStep::Finalize => {
            finalize(cx, frame.deck, frame.from);
            Step::Done(EngineOutcome::Done)
        }
    }
}

/// What an advance asks: at [`AwaitAck`](AdvanceStep::AwaitAck), the one-option
/// flip pick, anchored to the act or agenda; at every other step, nothing. One
/// of the [prompt table](crate::engine::dispatch::prompt::request)'s helpers.
pub(super) fn ack_request(frame: &AdvanceReverseFrame) -> Option<InputRequest> {
    if frame.step != AdvanceStep::AwaitAck {
        return None;
    }
    let anchor = match frame.deck {
        AdvanceDeck::Act => OptionTarget::Act,
        AdvanceDeck::Agenda => OptionTarget::Agenda,
    };
    Some(InputRequest::pick_single(
        ack_prompt(frame.deck, frame.from),
        vec![ChoiceOption::new(OptionId(0), "Advance").at(anchor)],
    ))
}

/// Bump the deck cursor (RR order: after the reverse resolved). The frame is
/// spent by the caller.
///
/// **A terminal card does not bump the cursor.** Terminality is structural — the
/// advancing card is the last in its deck — rather than a flag the card carries
/// (ADR 0013), so there is no next card to become current and the cursor stays
/// where it is. What must have happened instead is that the reverse *ended the
/// scenario*: either by running
/// [`Effect::ReachResolution`](card_dsl::dsl::Effect::ReachResolution), or by
/// eliminating the last active investigator. An objective resolved by a table
/// already defeated may reach no resolution point, so with nobody left the
/// scenario ends at "no resolution" here
/// ([`end_if_nobody_left`](elimination::end_if_nobody_left)).
///
/// **The ending may still be to come**, when the card advanced inside an enemy's
/// defeat: a *"when … is defeated"* ability placed the last doom. Then "no
/// resolution" waits until that defeat's `at` cell has resolved, and an
/// investigator whose own defeat is pending is still `Active`. The defeat's
/// coordinator ends the scenario once they have all gone.
///
/// With anyone else left, the assertion fails at the card whose reverse forgot
/// to reach an ending rather than at a cursor that has run off the end of the
/// deck.
fn finalize(cx: &mut Cx, deck: AdvanceDeck, from: usize) {
    // Doom leaves the agenda whether or not a next one becomes current: RR step
    // 1 removes the tokens, and only step 3 has a next card to move to. The
    // same step clears the doom on every other card:
    // `glossary/Act_Deck_and_Agenda_Deck.md` step 1 — "If the agenda deck is
    // advancing, remove all doom from each card in play." Both clears run
    // here, after the reverse, though step 1 places them before it; no
    // in-scope reverse reads doom.
    if matches!(deck, AdvanceDeck::Agenda) {
        cx.state.agenda_doom = 0;
        board::clear_doom_on_cards(cx.state);
    }
    let (index, deck_len, label) = match deck {
        AdvanceDeck::Agenda => (
            &mut cx.state.agenda_index,
            cx.state.agenda_deck.len(),
            "agenda",
        ),
        AdvanceDeck::Act => (&mut cx.state.act_index, cx.state.act_deck.len(), "act"),
    };
    if from + 1 < deck_len {
        *index += 1;
        return;
    }
    elimination::end_if_nobody_left(cx.state);
    let someone_plays_on = cx.state.ending.is_none()
        && cursor::player_order(cx.state)
            .into_iter()
            .any(|id| !defeat::investigator_defeat_is_pending(cx.state, id));
    assert!(
        !someone_plays_on,
        "advance_reverse: terminal {label} {from} finished without an ending latched — its \
         reverse reached no resolution point and left someone playing; malformed scenario data",
    );
}

/// Resume the acknowledge pause: the single "Advance" pick at `AwaitAck`
/// advances the cursor to `FireReverse`; the `drive` loop then fires the reverse.
/// `resume` only runs when `drive` paused here — which happens only for a forced,
/// interactive advance — so `PickSingle(OptionId(0))` is the sole valid response.
/// Validate-first: any other response, or a frame past `AwaitAck`, rejects
/// untouched.
pub(super) fn resume(cx: &mut Cx, response: &InputResponse) -> EngineOutcome {
    step_owned(cx, |_, frame| resume_owned(frame, response))
}

/// [`resume`] on the frame it was handed (ADR 0025).
fn resume_owned(
    mut frame: AdvanceReverseFrame,
    response: &InputResponse,
) -> Step<AdvanceReverseFrame> {
    if !matches!(frame.step, AdvanceStep::AwaitAck) {
        let reason = format!(
            "advance acknowledge: not at the acknowledge step (step {:?})",
            frame.step
        );
        return Step::Reject(frame, reason.into());
    }
    if !matches!(response, InputResponse::PickSingle(OptionId(0))) {
        let reason =
            format!("advance acknowledge: expected the single advance pick, got {response:?}");
        return Step::Reject(frame, reason.into());
    }
    frame.step = AdvanceStep::FireReverse;
    Step::Keep(frame)
}

#[cfg(test)]
mod tests {
    use card_dsl::card_data::CardCode;

    use super::*;
    use crate::engine::{dispatch, InputKind};
    use crate::scenario::{ResolutionId, ScenarioEnding};
    use crate::state::{
        AdvanceDeck, AdvanceStep, AdvanceTrigger, Continuation, GameState, GameStateBuilder,
    };
    use crate::test_support::{
        self, act, agenda, objective_act, StagedAgenda, TestSession, TEST_REGISTRIES,
    };

    fn state_advancing_agenda(interactive: bool) -> GameState {
        state_advancing_agenda_from([agenda("_a1", 1), agenda("_a2", 3)], interactive)
    }

    /// [`state_advancing_agenda`] over the agenda deck `deck`, whose first
    /// card, `_a1`, is the one advancing.
    fn state_advancing_agenda_from(
        deck: impl IntoIterator<Item = StagedAgenda>,
        interactive: bool,
    ) -> GameState {
        // A seated lead, who acknowledges the advance.
        let mut state = GameStateBuilder::new()
            .with_seat(test_support::seat(1))
            .with_agenda_deck(deck)
            .with_interactive_acknowledge(interactive)
            .build();
        // An AdvanceReverse frame as advance_agenda would push it (leaving = a1).
        // Agenda advances are always Forced.
        state.continuations.push(AdvanceReverseFrame {
            deck: AdvanceDeck::Agenda,
            from: 0,
            leaving_code: CardCode::new("_a1"),
            step: AdvanceStep::Announce,
            trigger: AdvanceTrigger::Forced,
        });
        state
    }

    /// An act mid-advance with the given `trigger`, `interactive_acknowledge` per
    /// the arg. Mirrors `state_advancing_agenda` for the act deck.
    fn state_advancing_act(interactive: bool, trigger: AdvanceTrigger) -> GameState {
        // A seated lead, who acknowledges the advance.
        let mut state = GameStateBuilder::new()
            .with_seat(test_support::seat(1))
            .with_act_deck([act("_c1", 1), act("_c2", 2)])
            .with_interactive_acknowledge(interactive)
            .build();
        state.continuations.push(AdvanceReverseFrame {
            deck: AdvanceDeck::Act,
            from: 0,
            leaving_code: CardCode::new("_c1"),
            step: AdvanceStep::Announce,
            trigger,
        });
        state
    }

    /// Flag off: the frame drives straight through (no reverse served) and
    /// the agenda cursor bumps at Finalize, the frame popping itself.
    #[test]
    fn advance_reverse_drives_through_when_not_interactive() {
        let mut state = state_advancing_agenda(false);
        let mut events = Vec::new();
        let out = dispatch::drive(
            &mut Cx::for_test(&mut state, &mut events),
            EngineOutcome::Done,
        );
        assert_eq!(out, EngineOutcome::Done);
        assert_eq!(state.agenda_index, 1, "cursor bumped at Finalize");
        assert!(
            state
                .continuations
                .topmost_of::<AdvanceReverseFrame>()
                .is_none(),
            "frame popped"
        );
        assert!(events
            .iter()
            .any(|e| matches!(e, Event::AgendaAdvanced { from: 0 })));
    }

    /// Forced + interactive: the frame suspends with a one-option on-card
    /// `PickSingle` anchored to the agenda (the flip pick) before firing the
    /// reverse — the cursor has NOT bumped yet.
    #[test]
    fn forced_interactive_advance_prompts_on_card_pick_anchored_to_the_deck() {
        let mut state = state_advancing_agenda(true);
        let mut events = Vec::new();
        let out = dispatch::drive(
            &mut Cx::for_test(&mut state, &mut events),
            EngineOutcome::Done,
        );
        let EngineOutcome::AwaitingInput { request, .. } = &out else {
            panic!("expected the on-card advance pick, got {out:?}");
        };
        assert_eq!(request.kind, InputKind::PickSingle);
        assert_eq!(request.options.len(), 1, "a single 'Advance' option");
        assert_eq!(
            request.options[0].target,
            Some(OptionTarget::Agenda),
            "the flip pick anchors to the agenda card"
        );
        assert_eq!(
            state.agenda_index, 0,
            "cursor must NOT bump before the reverse resolves"
        );
    }

    /// Forced + interactive on the **act** deck (01110's Ghoul-Priest-defeat
    /// advance): the flip pick anchors to the act card, not the agenda.
    #[test]
    fn forced_interactive_act_advance_anchors_to_the_act() {
        let mut state = state_advancing_act(true, AdvanceTrigger::Forced);
        let mut events = Vec::new();
        let out = drive(&mut Cx::for_test(&mut state, &mut events));
        let EngineOutcome::AwaitingInput { request, .. } = &out else {
            panic!("expected the on-card advance pick, got {out:?}");
        };
        assert_eq!(request.kind, InputKind::PickSingle);
        assert_eq!(request.options.len(), 1, "a single 'Advance' option");
        assert_eq!(
            request.options[0].target,
            Some(OptionTarget::Act),
            "the flip pick anchors to the act card"
        );
        assert_eq!(state.act_index, 0, "cursor must NOT bump yet");
    }

    /// A **terminal** act on 01110's forced-advance path pauses on the flip
    /// acknowledge too, with the ending unlatched — the player reads the
    /// reverse that ends their game before the resolution opens over the
    /// board.
    /// Answering it fires that reverse, and the reverse is what latches (ADR
    /// 0013). The agenda-deck mirror is proven end-to-end in
    /// `scenarios/tests/integration/the_gathering_resolutions.rs`.
    #[test]
    fn a_terminal_act_pauses_on_the_flip_acknowledge_before_its_reverse_ends_the_scenario() {
        let mut state = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_seat(test_support::seat(1))
            // One act, and it is the one advancing — so it is the terminal
            // one. The frame is pushed as 01110's forced advance would push
            // it: the real trigger (the Ghoul Priest's defeat) is scenario
            // content this crate cannot reach.
            .with_act_deck([objective_act(test_support::terminal_code(1))])
            .with_interactive_acknowledge(true)
            .build();
        state.continuations.push(AdvanceReverseFrame {
            deck: AdvanceDeck::Act,
            from: 0,
            leaving_code: test_support::terminal_code(1),
            step: AdvanceStep::Announce,
            trigger: AdvanceTrigger::Forced,
        });

        let session = TestSession::new(state, TEST_REGISTRIES);
        assert_eq!(
            session.prompt().options.len(),
            1,
            "a single 'Advance' option"
        );
        assert_eq!(
            session.offered_at(&OptionTarget::Act),
            1,
            "the flip pick anchors to the act card"
        );
        assert!(
            session.state().ending.is_none(),
            "the ending waits for the reverse the player is being asked to read"
        );

        // Answering the flip fires the reverse. Its own forced
        // acknowledge (asserted end-to-end in
        // `scenarios/tests/integration/the_gathering_resolutions.rs`) is the next prompt;
        // what is under test here is that the ending lands *after* the flip.
        let session = session.pick(OptionTarget::Act);
        assert!(
            session.state().ending.is_none(),
            "the flip alone latches nothing"
        );
        let result = session.pick(OptionTarget::Act).finish();
        assert_eq!(
            result.state.ending,
            Some(ScenarioEnding::Resolution(ResolutionId::new(1))),
            "the reverse is what ended the scenario"
        );
        assert_eq!(
            result.state.act_index, 0,
            "terminal: the cursor never bumped"
        );
    }

    /// A terminal card whose reverse reaches no ending fails **loudly**, at the
    /// card rather than as a cursor running off the end of the deck (ADR 0013).
    /// `_a1` is the only agenda here and the test registry serves no reverse for
    /// it, so its reverse fires nothing — the shape a scenario author ships by forgetting the
    /// `reach_resolution` on the last card's reverse.
    #[test]
    #[should_panic(expected = "terminal agenda 0 finished without an ending latched")]
    fn a_terminal_card_whose_reverse_reaches_no_ending_panics() {
        let mut state = state_advancing_agenda_from([agenda("_a1", 1)], false);
        let mut events = Vec::new();
        let _ = dispatch::drive(
            &mut Cx::for_test(&mut state, &mut events),
            EngineOutcome::Done,
        );
    }

    /// Deliberate + interactive: the advance was already the player's choice, so
    /// the frame skips the ack and drives straight to `FireReverse` — no pause,
    /// cursor not yet bumped. Single-step `drive` so the frame doesn't run
    /// all the way to Finalize (no reverse served ⇒ the reverse is a no-op).
    #[test]
    fn deliberate_interactive_advance_skips_the_ack() {
        let mut state = state_advancing_act(true, AdvanceTrigger::Deliberate);
        let mut events = Vec::new();
        let out = drive(&mut Cx::for_test(&mut state, &mut events));
        assert_eq!(out, EngineOutcome::Done, "deliberate: no pause");
        assert!(
            matches!(
                state.continuations.top(),
                Some(Continuation::AdvanceReverse(AdvanceReverseFrame {
                    step: AdvanceStep::FireReverse,
                    ..
                }))
            ),
            "cursor moved straight past AwaitAck to FireReverse: {:?}",
            state.continuations.top()
        );
        assert_eq!(state.act_index, 0, "cursor not bumped until Finalize");
    }
}
