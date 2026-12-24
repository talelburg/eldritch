//! The step-wise [`TestSession`] driver: settle a built state, then apply
//! one step at a time, each resting where the engine first stops.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{Effect, EventTiming};

use crate::action::{Action, InputResponse, PlayerAction};
use crate::engine::enumerate::{PlaySource, TurnAction};
use crate::engine::evaluator::{self, EvalContext};
use crate::engine::{
    self, ApplyResult, Cx, EngineOutcome, InputKind, InputRequest, OptionId, OptionTarget,
    PromptNature, Registries, Responder, TimingEvent,
};
use crate::event::Event;
use crate::state::{
    AbilityAddress, AbilitySource, CardInstanceId, Continuation, DamageSource, DealDamageFrame,
    DealDamageStep, EmitEventFrame, EmitStep, FastWindowFrame, FastWindowKind, GameState,
    GameStateBuilder, InvestigatorId, PhaseStep, SkillKind, TimingPointFrame,
    TimingPointWindowFrame,
};
use crate::test_support::deal::{self, Share};
use crate::test_support::options::{
    self, hand_options_of, is_turn_menu, options_at, resolve_commit_codes, sole_option_at,
    turn_action_option,
};

/// Step-wise test driver: drive the real engine one step at a time, reading the
/// prompt, state and events between steps.
///
/// One model, eager throughout:
///
/// - **Construction settles** the built state through the production `apply`
///   scaffolding, so the session starts where the engine would rest. An open
///   turn yields the turn menu; an open Fast window re-surfaces its prompt. A
///   phase anchor staged at its phase end
///   ([`ending_enemy_phase`](crate::state::GameStateBuilder::ending_enemy_phase),
///   [`ending_upkeep_phase`](crate::state::GameStateBuilder::ending_upkeep_phase))
///   runs that phase end, and play goes on from it. Any prompt frame staged on
///   top ([`with_frame`](crate::state::GameStateBuilder::with_frame), or a
///   staged mulligan, encounter draw or hand-size discard) shows its prompt,
///   built from the frame. A fixture that settles on a frame that is not a
///   prompt is a stack the engine never rests at, and construction panics.
/// - **Every step applies once and rests.** The steps are the methods whose
///   doc starts "Step:", and each says where it applies. The session rests
///   where the engine first stops: at the turn menu, at `Done` (the game is
///   over), at `Rejected`, or at the first prompt the step opens — which is
///   where the next step picks up. Nothing answers a prompt on the test's
///   behalf, so each prompt is its own named step.
/// - **Readers** — [`prompt`](Self::prompt),
///   [`expect_rejected`](Self::expect_rejected), [`rejection`](Self::rejection),
///   [`state`](Self::state), [`events`](Self::events),
///   [`doom_placed`](Self::doom_placed),
///   [`offered_at`](Self::offered_at), [`offered_to`](Self::offered_to),
///   [`offered_targets`](Self::offered_targets),
///   [`offered_labels`](Self::offered_labels),
///   [`timing_cell`](Self::timing_cell),
///   [`assert_at_turn_menu`](Self::assert_at_turn_menu),
///   [`assert_at_encounter_draw`](Self::assert_at_encounter_draw),
///   [`assert_at_drawn_card`](Self::assert_at_drawn_card),
///   [`assert_offers_the_ending_choice`](Self::assert_offers_the_ending_choice)
///   and [`assert_lead_asked_between`](Self::assert_lead_asked_between) — look
///   at the
///   session without moving it. [`assert_rejects`](Self::assert_rejects) runs
///   one step and asserts the engine refused it with nothing moved, and
///   [`finish`](Self::finish) hands back the last step's [`ApplyResult`].
///
/// Where the session stopped is read off the engine's outcome alone, never off
/// the continuation stack: the turn menu is the prompt anchored to
/// [`TurnControl`](OptionTarget::TurnControl), any other `AwaitingInput` is a
/// prompt, and `Done` is game over. An option is chosen by the board entity it
/// anchors to, or by printed position for a [`Decision`](PromptNature::Decision)
/// alone (ADR 0011, ADR 0015). One step matches on option labels:
/// [`pick_unanchored`](Self::pick_unanchored), and only among options with no
/// anchor, which have no other handle.
///
/// ```
/// # use game_core::engine::{enumerate::TurnAction, OptionTarget};
/// # use game_core::state::{GameStateBuilder, InvestigatorId};
/// # use game_core::test_support;
/// # let registries = test_support::TEST_REGISTRIES;
/// let me = InvestigatorId(1);
/// let session = GameStateBuilder::new()
///     .with_registries(registries)
///     .with_investigator(test_support::test_investigator(1))
///     .open_turn(me)
///     .session()
///     .take(&TurnAction::Resource { investigator: me });
/// assert_eq!(session.state().investigators[&me].resources, 6);
/// assert_eq!(session.prompt().target, Some(OptionTarget::TurnControl(me)));
/// ```
///
/// Construct via [`GameStateBuilder::session`](crate::state::GameStateBuilder::session),
/// or [`TestSession::new`].
#[derive(Debug)]
#[must_use = "a TestSession step returns the advanced session"]
pub struct TestSession {
    state: GameState,
    /// Where the session rests: the outcome of the last step (or of settling).
    /// A rejected step rests where it already rested.
    rest: EngineOutcome,
    /// The last step's own outcome and events, rejection included.
    last_outcome: EngineOutcome,
    last_events: Vec<Event>,
    /// Every event since construction, settling included.
    events: Vec<Event>,
    /// The registries every step's `apply` runs against, fixed at
    /// construction.
    registries: Registries,
}

impl GameStateBuilder {
    /// Build and settle into a [`TestSession`] driven with the registries named
    /// by [`with_registries`](GameStateBuilder::with_registries): equivalent to
    /// `TestSession::new(self.build(), regs)`. Lives here (test-only) rather
    /// than on the builder itself because [`TestSession`] is a test type: the
    /// production builder in [`crate::state`] holds only the optional
    /// registries slot this reads.
    ///
    /// # Panics
    ///
    /// Panics if the test never named its registries, and as
    /// [`TestSession::new`] does.
    pub fn session(self) -> TestSession {
        let registries = self.registries().unwrap_or_else(|| {
            panic!(
                "GameStateBuilder::session: name the registries first, with \
                 `.with_registries(..)` on the builder"
            )
        });
        TestSession::new(self.build(), registries)
    }
}

impl TestSession {
    /// Settle `state` to where the engine would rest, through the production
    /// `apply` scaffolding, driving it — and every later step — with
    /// `registries`. The way in for a hand-built state; a board names its
    /// registries on the builder instead
    /// ([`with_registries`](GameStateBuilder::with_registries)).
    ///
    /// # Panics
    ///
    /// Panics if the state settles with a frame on top that is not a prompt —
    /// a stack the engine never rests at, such as a phase anchor with nothing
    /// to advance it.
    pub fn new(state: GameState, registries: Registries) -> Self {
        let settled = engine::apply_via(state, registries, |cx| {
            let outcome = engine::drive(cx, EngineOutcome::Done);
            if matches!(outcome, EngineOutcome::Done) {
                if let Some(top) = cx.state.continuations.top() {
                    panic!(
                        "TestSession::new: the fixture settled on a frame that is not a \
                         prompt ({top:?}). The engine never rests at this stack",
                    );
                }
            }
            outcome
        });
        if let EngineOutcome::Rejected { reason } = &settled.outcome {
            panic!("TestSession::new: settling the fixture was rejected: {reason}");
        }
        let ApplyResult {
            state,
            events,
            outcome,
        } = settled;
        Self {
            state,
            rest: outcome.clone(),
            last_outcome: outcome,
            last_events: events.clone(),
            events,
            registries,
        }
    }

    /// Step: apply a raw `action`, then rest. The escape hatch for engine
    /// records and hand-built responses; prefer the named steps.
    pub fn apply(self, action: Action) -> Self {
        let registries = self.registries;
        self.advance(|state| engine::apply(state, action, registries))
    }

    /// Step: fire the timing point `event` from where the session rests, the
    /// way the engine fires it in play, then rest.
    ///
    /// The event's coordinator is pushed on top of the resting stack and driven
    /// through the production `apply` scaffolding, so a rejection restores the
    /// state, and an ending latched along the way is carried out. The coordinator
    /// walks the condition's whole sequence, as `glossary/Nested_Sequences.md`
    /// puts it: *"1) execute “when...” effects that interrupt that triggering
    /// condition, (2) resolve the triggering condition, and then, (3) execute
    /// “after...” effects in response to that triggering condition."* — so
    /// firing [`EnemyAttacks`](TimingEvent::EnemyAttacks) deals the attack, and
    /// a caller-owned condition with a `when` ability declared on it rejects.
    /// Each cell resolves its forced abilities before it offers reactions
    /// (`glossary/Ability.md`: *"all forced abilities initiated in reference to
    /// that timing point must resolve before any \[reaction\] abilities …
    /// referencing the same timing point in the same manner may be
    /// initiated"*), and two or more simultaneous forced abilities become the
    /// lead's ordering prompt (`glossary/Priority_of_Simultaneous_Resolution.md`:
    /// *"the lead investigator determines the order in which the abilities
    /// resolve"*).
    ///
    /// When the sequence completes, the frame it was fired above is exposed
    /// again: at the turn menu the session comes back to the menu.
    ///
    /// [`DamageDealt`](TimingEvent::DamageDealt) is only ever announced by a
    /// deal in progress, and its resolve step re-reads the deal from that
    /// frame (ADR 0009). So firing it parks the frame beneath first, at
    /// `Finish` and holding the event's own deal, as the deal's `Announce`
    /// step leaves it. An assignment no distribution would make — to a
    /// threat-area card, say — places nothing on that card, since placement
    /// reaches only the dealt investigator's controlled assets.
    pub fn fire_at(self, event: TimingEvent) -> Self {
        self.framework_step(|cx| {
            if let TimingEvent::DamageDealt { deal } = &event {
                cx.state.continuations.push(DealDamageFrame {
                    deal: deal.clone(),
                    direct: false,
                    step: DealDamageStep::Finish,
                });
            }
            cx.state.continuations.push(EmitEventFrame {
                event,
                step: EmitStep::When,
                prevented: false,
            });
            engine::drive(cx, EngineOutcome::Done)
        })
    }

    /// Step: deal `amount` damage to `investigator` outside any attack, the
    /// way a card effect does, then rest. A soak-bearing asset is offered the
    /// soak, so the session may rest at the assign prompt. Lethal damage
    /// defeats them and runs `glossary/Elimination.md` to its end — including
    /// the scenario ending once no investigator is left.
    pub fn take_damage(self, investigator: InvestigatorId, amount: u8) -> Self {
        self.framework_step(|cx| {
            let outcome = engine::deal_harm(
                cx,
                investigator,
                amount,
                0,
                DamageSource::Effect { origin: None },
                false,
            );
            engine::drive(cx, outcome)
        })
    }

    /// Step: deal `amount` horror to `investigator` outside any attack — the
    /// horror twin of [`take_damage`](Self::take_damage), with the same soak
    /// offer, the same two conditions announced (so a reaction to the
    /// placement opens its window), and the same rest.
    pub fn take_horror(self, investigator: InvestigatorId, amount: u8) -> Self {
        self.framework_step(|cx| {
            let outcome = engine::deal_harm(
                cx,
                investigator,
                0,
                amount,
                DamageSource::Effect { origin: None },
                false,
            );
            engine::drive(cx, outcome)
        })
    }

    /// Step: resolve `effect` with `investigator` as its controller ("you")
    /// and nothing else bound, the way a card's effect resolves — through the
    /// real drive loop, on top of wherever the session rests. See
    /// [`resolve_in`](Self::resolve_in) for where it rests, and for an effect
    /// that needs a binding or a source.
    pub fn resolve(self, investigator: InvestigatorId, effect: &Effect) -> Self {
        self.resolve_in(EvalContext::for_controller(investigator), effect)
    }

    /// Step: resolve `effect` under `eval_ctx` — its controller plus any
    /// binding (a skill test, a discovery, a choice) or ability source the
    /// effect reads — on top of wherever the session rests.
    ///
    /// The effect runs through the real drive loop, so the engine's guarantees
    /// hold: a choice is asked before anything is written, the timing points
    /// its leaves fire run their coordinators, and a rejection rolls the
    /// state and events back. The session rests at the first prompt the
    /// effect opens; once the effect finishes, the frame it was resolved above
    /// is exposed again — the turn menu, a commit window, a Fast window — and
    /// the session rests there.
    pub fn resolve_in(self, eval_ctx: EvalContext, effect: &Effect) -> Self {
        self.framework_step(|cx| {
            evaluator::push_effect(cx, effect, eval_ctx);
            engine::drive(cx, EngineOutcome::Done)
        })
    }

    /// Change the resting state in place **without** settling, so the prompt
    /// the session rests at is not re-asked: it is now stale, like a prompt a
    /// client still holds after the board changed under it. The next step
    /// answers that prompt against the edited state.
    ///
    /// For a check the engine makes when an answer resolves rather than when
    /// the option was offered — a play-ban that arrives between a reaction
    /// window's offer and the pick. A change that play can make is made
    /// by playing; this is for the change no step can make while a prompt is
    /// open. To have the prompt re-asked against the edit instead, settle the
    /// edited state with [`new`](Self::new).
    pub fn edit_state(mut self, edit: impl FnOnce(&mut GameState)) -> Self {
        edit(&mut self.state);
        self
    }

    /// Step: `investigator` starts a plain skill test of `skill` against
    /// `difficulty` on top of wherever the session rests, through the
    /// production `apply` scaffolding, then rest. Like every step it stops at
    /// the first prompt it opens — here the test's commit window, which
    /// [`commit`](Self::commit) answers.
    ///
    /// When the test completes, the frame it was started above is exposed
    /// again: from the turn menu the session comes back to the menu.
    pub fn test_skill(
        self,
        investigator: InvestigatorId,
        skill: SkillKind,
        difficulty: i8,
    ) -> Self {
        self.framework_step(|cx| {
            let outcome = engine::start_plain_skill_test(cx, investigator, skill, difficulty);
            engine::drive(cx, outcome)
        })
    }

    /// Step: answer a skill test's commit window by committing the cards
    /// `codes` from the hand of the investigator it asks (a helper, or the
    /// performer), then rest. Each code is matched to the first hand card
    /// with that code not already claimed, left to right, so two copies are
    /// named by repeating the code. `commit(&[])` commits nothing.
    ///
    /// # Panics
    ///
    /// Panics at the turn menu, away from a skill test's commit window (a
    /// mulligan or hand-size discard is a `PickMultiple` too — answer it with
    /// [`choose_from_hand`](Self::choose_from_hand)), or if a code is not in
    /// the hand or the window does not offer it.
    pub fn commit(self, codes: &[CardCode]) -> Self {
        self.assert_off_turn_menu("commit");
        let request = self.prompt();
        assert!(
            matches!(request.kind, InputKind::PickMultiple(_))
                && self.state.current_skill_test().is_some(),
            "TestSession::commit: the session is not at a skill test's commit window; it \
             rests at {:?}",
            request.prompt,
        );
        let selected = resolve_commit_codes(codes, &self.state, request, "TestSession::commit");
        self.respond(InputResponse::PickMultiple { selected })
    }

    /// Step: answer a mulligan or a hand-size discard — the hand prompts that
    /// are not a skill test's commit window — by choosing the cards `codes`
    /// from the prompted investigator's hand, then rest. A mulligan redraws
    /// the chosen cards, a hand-size discard discards them, and
    /// `choose_from_hand(&[])` chooses none (keep the hand). Codes translate to
    /// hand cards as [`commit`](Self::commit)'s do: each matches the first hand
    /// card with that code not already claimed, left to right, so two copies
    /// are named by repeating the code.
    ///
    /// # Panics
    ///
    /// Panics at the turn menu, at a skill test's commit window (commit cards
    /// with [`commit`](Self::commit)), at any other prompt, or if a code is not
    /// in the hand or the prompt does not offer it.
    pub fn choose_from_hand(self, codes: &[CardCode]) -> Self {
        self.assert_off_turn_menu("choose_from_hand");
        assert!(
            self.state.current_skill_test().is_none(),
            "TestSession::choose_from_hand: the session is at a skill test's commit window; \
             commit cards with `commit(&[code])`",
        );
        let request = self.prompt();
        let (InputKind::PickMultiple(_), Responder::Investigator(prompted)) =
            (request.kind, request.responder)
        else {
            panic!(
                "TestSession::choose_from_hand: the session is not at a mulligan or a \
                 hand-size discard; it rests at {:?}",
                request.prompt,
            )
        };
        let selected = hand_options_of(
            codes,
            &self.state,
            prompted,
            request,
            "TestSession::choose_from_hand",
        );
        self.respond(InputResponse::PickMultiple { selected })
    }

    /// Apply one framework entry point `dispatch` through the production
    /// `apply` scaffolding, then rest.
    fn framework_step(self, dispatch: impl FnOnce(&mut Cx) -> EngineOutcome) -> Self {
        let registries = self.registries;
        self.advance(|state| engine::apply_via(state, registries, dispatch))
    }

    /// The one step body: apply `first` to the resting state once, and rest
    /// where it stops. A rejected step keeps the rest it had.
    fn advance(self, first: impl FnOnce(GameState) -> ApplyResult) -> Self {
        let Self {
            state,
            rest,
            last_outcome: _,
            last_events: _,
            mut events,
            registries,
        } = self;
        let ApplyResult {
            state,
            events: step_events,
            outcome,
        } = first(state);
        events.extend(step_events.iter().cloned());
        Self {
            state,
            rest: match outcome {
                EngineOutcome::Rejected { .. } => rest,
                _ => outcome.clone(),
            },
            last_outcome: outcome,
            last_events: step_events,
            events,
            registries,
        }
    }

    /// Step: take the open-turn action `action` from the turn menu, then rest.
    ///
    /// # Panics
    ///
    /// Panics if the session is not at the turn menu, or `action` is not on it.
    pub fn take(self, action: &TurnAction) -> Self {
        self.assert_at_turn_menu_for("take");
        self.take_from_menu(action, "TestSession::take")
    }

    /// Step: `investigator` plays the first card in their hand with `code`,
    /// left to right, taking the play from the turn menu, then rest. Copies in
    /// hand are interchangeable, so two copies need no further naming. A play
    /// from the top of the discard pile is taken with [`take`](Self::take).
    ///
    /// # Panics
    ///
    /// Panics if the session is not at the turn menu (which is only ever the
    /// active investigator's), if `code` is not in `investigator`'s hand, or
    /// if the turn menu does not offer the play.
    pub fn play(self, investigator: InvestigatorId, code: impl Into<CardCode>) -> Self {
        let code = code.into();
        self.assert_at_turn_menu_for("play");
        let hand = &self
            .state
            .investigators
            .get(&investigator)
            .unwrap_or_else(|| panic!("TestSession::play: no investigator {investigator:?}"))
            .hand;
        let index = hand
            .iter()
            .position(|card| *card == code)
            .unwrap_or_else(|| {
                panic!(
                    "TestSession::play: {code} is not in {investigator:?}'s hand; the hand is \
                     {hand:?}"
                )
            });
        let action = TurnAction::PlayCard {
            investigator,
            source: PlaySource::Hand(u8::try_from(index).expect("hand index fits u8")),
        };
        self.take_from_menu(&action, "TestSession::play")
    }

    /// Step: `activator` activates printed ability `n` (0-based, as
    /// [`AbilityAddress::Printed`]) of the one card with `code` that any
    /// investigator controls — in play, in a threat area, or as the
    /// investigator card — taking the activation from the turn menu, then
    /// rest. The activator may differ from the card's controller: a friend at
    /// the same location activates a treachery in another investigator's
    /// threat area.
    ///
    /// A granted ability, and one on a location, an enemy, the current act or
    /// the current agenda, is taken with [`take`](Self::take).
    ///
    /// # Panics
    ///
    /// Panics if the session is not at the turn menu (which is only ever the
    /// active investigator's), if no investigator controls a card with `code`
    /// or several do (name the copy with [`activate_on`](Self::activate_on)),
    /// or if the turn menu does not offer the activation.
    pub fn activate(self, activator: InvestigatorId, code: impl Into<CardCode>, n: u8) -> Self {
        let code = code.into();
        self.assert_at_turn_menu_for("activate");
        let copies: Vec<CardInstanceId> = self
            .state
            .investigators
            .values()
            .flat_map(|investigator| {
                investigator
                    .cards_in_play
                    .iter()
                    .chain(&investigator.threat_area)
                    .chain([&investigator.investigator_card])
            })
            .filter(|card| card.code == code)
            .map(|card| card.instance_id)
            .collect();
        let instance = match copies[..] {
            [instance] => instance,
            [] => panic!(
                "TestSession::activate: no card {code} is in play, in a threat area or an \
                 investigator card"
            ),
            _ => panic!(
                "TestSession::activate: {} copies of {code} are on the table ({copies:?}); name \
                 the copy with `activate_on`",
                copies.len(),
            ),
        };
        self.activate_from_menu(activator, instance, n, "TestSession::activate")
    }

    /// Step: `activator` activates printed ability `n` (0-based) of the card
    /// `instance`, taking the activation from the turn menu, then rest — for a
    /// table with two copies of the card, where
    /// [`activate`](Self::activate) cannot tell them apart.
    ///
    /// # Panics
    ///
    /// Panics if the session is not at the turn menu, or the turn menu does
    /// not offer the activation.
    pub fn activate_on(self, activator: InvestigatorId, instance: CardInstanceId, n: u8) -> Self {
        self.assert_at_turn_menu_for("activate_on");
        self.activate_from_menu(activator, instance, n, "TestSession::activate_on")
    }

    fn activate_from_menu(
        self,
        activator: InvestigatorId,
        instance: CardInstanceId,
        n: u8,
        caller: &str,
    ) -> Self {
        let action = TurnAction::ActivateAbility {
            investigator: activator,
            source: AbilitySource::InPlay(instance),
            address: AbilityAddress::Printed(n),
        };
        self.take_from_menu(&action, caller)
    }

    /// Panic unless the session rests at the turn menu, naming `step`.
    fn assert_at_turn_menu_for(&self, step: &str) {
        assert!(
            self.at_turn_menu(),
            "TestSession::{step}: the session is not at the turn menu; it rests at {:?}",
            self.rest,
        );
    }

    /// Answer the turn menu with the option taking `action`, then rest.
    fn take_from_menu(self, action: &TurnAction, caller: &str) -> Self {
        let id = turn_action_option(&self.state, self.registries.cards, action, caller);
        self.respond(InputResponse::PickSingle(id))
    }

    /// Step: dispatch `action` straight to its handler, **bypassing the turn
    /// menu**, through the production `apply` scaffolding, then rest.
    ///
    /// [`take`](Self::take) picks the action off the menu and panics if the
    /// menu does not offer it, so it cannot reach a handler with an action the
    /// enumerator filters out. This step can, for two uses only:
    ///
    /// 1. A `#[should_panic(expected = "state-corruption invariant
    ///    violation")]` handler test that injects corrupt state (a dangling
    ///    `current_location`, an investigator missing from the map) and expects
    ///    the handler — not the enumerator — to panic.
    /// 2. Proving a handler *itself* rejects an action the enumerator already
    ///    filters out, which a client can send over the wire without consulting
    ///    the menu (an activation's initiation gate, say).
    ///
    /// Everything else takes the action from the menu with
    /// [`take`](Self::take).
    pub fn submit_off_menu(self, action: &TurnAction) -> Self {
        self.framework_step(|cx| {
            let outcome = engine::dispatch_turn_action(cx, action);
            engine::drive(cx, outcome)
        })
    }

    /// Step: choose the option of the current prompt anchored to `target`,
    /// whatever its position, then rest.
    ///
    /// # Panics
    ///
    /// Panics at the turn menu (take a turn action with [`take`](Self::take)),
    /// or unless exactly one option is anchored to `target`.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "by value so a call names its anchor inline, `pick(OptionTarget::Enemy(id))`, \
                  like every other step's argument"
    )]
    pub fn pick(self, target: OptionTarget) -> Self {
        let id = self.sole_option_at(&target, "pick");
        self.respond(InputResponse::PickSingle(id))
    }

    /// Step: choose the un-anchored option labelled `label`, then rest. For
    /// an option with no board entity to pick it by: the ST.7 result order
    /// prompt's scenario-token result (the Cultist's horror), or a card result
    /// whose card is in limbo (Rotting Remains 01163's Revelation). An anchored
    /// option is picked by its anchor, with [`pick`](Self::pick).
    ///
    /// # Panics
    ///
    /// Panics at the turn menu, or unless exactly one un-anchored option is
    /// labelled `label`.
    #[track_caller]
    pub fn pick_unanchored(self, label: &str) -> Self {
        self.assert_off_turn_menu("pick_unanchored");
        let request = self.prompt();
        let matching: Vec<OptionId> = request
            .options
            .iter()
            .filter(|option| option.target.is_none() && option.label == label)
            .map(|option| option.id)
            .collect();
        let [id] = matching[..] else {
            panic!(
                "TestSession::pick_unanchored: {} un-anchored option(s) are labelled {label:?}, \
                 not one. Prompt {:?} offers {:?}",
                matching.len(),
                request.prompt,
                request.options,
            );
        };
        self.respond(InputResponse::PickSingle(id))
    }

    /// Step: answer the lead's choice of who takes the next Investigation turn
    /// by naming `investigator`, then rest. Picks the option on their
    /// investigator card, so the lead answers, as [`pick`](Self::pick) does.
    ///
    /// # Panics
    ///
    /// Panics unless the session rests at a turn choice
    /// ([`TurnChoice`](crate::state::Continuation::TurnChoice) on top), or if
    /// `investigator` is not offered.
    #[track_caller]
    pub fn choose_turn(self, investigator: InvestigatorId) -> Self {
        assert!(
            matches!(
                self.state.continuations.top(),
                Some(Continuation::TurnChoice(_))
            ),
            "TestSession::choose_turn: the session rests at {:?}, not a turn choice",
            self.rest,
        );
        let anchor = self.state.investigators[&investigator].card_anchor();
        self.pick(anchor)
    }

    /// Step: assign the whole deal of damage and horror the session rests at,
    /// naming each card by its anchor and its [`Share`], then rest:
    /// `assign([(cop, Share::damage(1)), (me, Share::damage(1))])`. The order
    /// the cards are named in means nothing.
    ///
    /// Only what there is a choice about is named. Damage or horror that no
    /// asset can take goes to the investigator without being asked for, so it
    /// is left out. Every point of a kind some asset can take is named, the
    /// investigator's included, even one left over once the assets are full.
    ///
    /// # Panics
    ///
    /// Panics unless the session rests at a deal's assignment, or if a named
    /// card is not offered any of it, is named twice, is named with an empty
    /// share or with more than would defeat it, or if the shares don't add up
    /// to what the deal asks for.
    #[track_caller]
    pub fn assign(self, shares: impl IntoIterator<Item = (OptionTarget, Share)>) -> Self {
        let shares: Vec<(OptionTarget, Share)> = shares.into_iter().collect();
        let response = deal::assign_response(self.prompt(), &shares);
        self.respond(response)
    }

    /// The id of the one option of the current prompt whose anchor is
    /// `target`, or a panic naming why there isn't one.
    fn sole_option_at(&self, target: &OptionTarget, step: &str) -> OptionId {
        self.assert_off_turn_menu(step);
        sole_option_at(self.prompt(), target, &format!("TestSession::{step}"))
    }

    /// Panic if the session rests at the turn menu: a prompt-answering `step`
    /// there would be read as a turn action.
    fn assert_off_turn_menu(&self, step: &str) {
        assert!(
            !self.at_turn_menu(),
            "TestSession::{step}: the session is at the turn menu; take a turn action \
             with `take(&TurnAction)`",
        );
    }

    /// Step: choose the `n`th option (0-based) of the current prompt, then
    /// rest. Only for a [`Decision`](PromptNature::Decision), whose options are
    /// alternatives printed on one card, so printed order is the meaning
    /// (ADR 0015).
    ///
    /// # Panics
    ///
    /// Panics on a [`Selection`](PromptNature::Selection) — pick by target with
    /// [`pick`](Self::pick) — or if there is no `n`th option.
    pub fn pick_nth(self, n: usize) -> Self {
        let request = self.prompt();
        assert!(
            request.nature == PromptNature::Decision,
            "TestSession::pick_nth: prompt {:?} is a {:?}, not a Decision; pick by target \
             with `pick(OptionTarget)`",
            request.prompt,
            request.nature,
        );
        let id = request
            .options
            .get(n)
            .unwrap_or_else(|| {
                panic!(
                    "TestSession::pick_nth: no option {n}; prompt {:?} offers {:?}",
                    request.prompt, request.options,
                )
            })
            .id;
        self.respond(InputResponse::PickSingle(id))
    }

    /// Step: choose the `n`th (0-based) of the current prompt's options
    /// anchored to `target`, in the order the prompt offers them, then rest.
    ///
    /// For several options sharing one anchor, which [`pick`](Self::pick)
    /// cannot tell apart: several abilities printed on one card (two reactions,
    /// or two forced abilities), where `n` names the ability in the order the
    /// card prints them.
    ///
    /// One ability offered to several investigators is not that: each option
    /// names its investigator, so pick it with [`pick_for`](Self::pick_for). Nor
    /// are identical copies of one card in hand, which are one option.
    ///
    /// # Panics
    ///
    /// Panics at the turn menu, unless at least two options are anchored to
    /// `target` (pick a lone one with [`pick`](Self::pick)), or if there is no
    /// `n`th.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "by value so a call names its anchor inline, like `pick`"
    )]
    pub fn pick_nth_at(self, target: OptionTarget, n: usize) -> Self {
        self.assert_off_turn_menu("pick_nth_at");
        let request = self.prompt();
        let anchored: Vec<OptionId> = options_at(request, &target)
            .map(|option| option.id)
            .collect();
        assert!(
            anchored.len() >= 2,
            "TestSession::pick_nth_at: {} option(s) anchored to {target:?}, not several; pick \
             a lone one with `pick(OptionTarget)`. Prompt {:?} offers {:?}",
            anchored.len(),
            request.prompt,
            request.options,
        );
        let id = *anchored.get(n).unwrap_or_else(|| {
            panic!(
                "TestSession::pick_nth_at: no option {n} among the {} anchored to {target:?}",
                anchored.len(),
            )
        });
        self.respond(InputResponse::PickSingle(id))
    }

    /// Step: choose the option anchored to `target` that is offered to
    /// `investigator`, then rest. For a window several answer (a reaction
    /// window, a framework Fast window), where one ability can be offered to
    /// several investigators on one anchor and each option names whose it is
    /// ([`ChoiceOption::investigator`](crate::engine::ChoiceOption::investigator)).
    ///
    /// # Panics
    ///
    /// Panics at the turn menu, or unless exactly one option is anchored to
    /// `target` and offered to `investigator`.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "by value so a call names its anchor inline, like `pick`"
    )]
    pub fn pick_for(self, investigator: InvestigatorId, target: OptionTarget) -> Self {
        self.assert_off_turn_menu("pick_for");
        let request = self.prompt();
        let offered: Vec<OptionId> = options_at(request, &target)
            .filter(|option| option.investigator == Some(investigator))
            .map(|option| option.id)
            .collect();
        let [id] = offered[..] else {
            panic!(
                "TestSession::pick_for: {} option(s) anchored to {target:?} are offered to \
                 {investigator:?}, not one. Prompt {:?} offers {:?}",
                offered.len(),
                request.prompt,
                request.options,
            );
        };
        self.respond(InputResponse::PickSingle(id))
    }

    /// Step: answer the current prompt with [`InputResponse::Confirm`], then
    /// rest.
    ///
    /// # Panics
    ///
    /// Panics at the turn menu (take a turn action with [`take`](Self::take)).
    pub fn confirm(self) -> Self {
        self.assert_off_turn_menu("confirm");
        self.respond(InputResponse::Confirm)
    }

    /// Step: answer the current prompt with [`InputResponse::Skip`], then rest.
    ///
    /// In a window [several answer](Responder::Several), each investigator
    /// passes separately (ADR 0019), so this passes for every investigator
    /// holding an option, in turn, and the window closes. The passes are
    /// applied back to back as one step, and the session rests after the last:
    /// the window re-asks between them, and that re-ask is not a rest. To pass
    /// for one investigator, use [`skip_for`](Self::skip_for).
    ///
    /// # Panics
    ///
    /// Panics at the turn menu (take a turn action with [`take`](Self::take)).
    pub fn skip(self) -> Self {
        self.assert_off_turn_menu("skip");
        let request = self.prompt();
        if request.responder != Responder::Several {
            return self.respond(InputResponse::Skip);
        }
        let holders = request.holders();
        let registries = self.registries;
        self.advance(|mut state| {
            let mut events = Vec::new();
            let mut outcome = EngineOutcome::Done;
            for investigator in holders {
                let result = engine::apply(
                    state,
                    Action::Player(PlayerAction::ResolveInput {
                        investigator,
                        response: InputResponse::Skip,
                    }),
                    registries,
                );
                state = result.state;
                events.extend(result.events);
                outcome = result.outcome;
                if !matches!(outcome, EngineOutcome::AwaitingInput { .. }) {
                    break;
                }
            }
            ApplyResult {
                state,
                events,
                outcome,
            }
        })
    }

    /// Step: pass for `investigator` alone, then rest. In a window several
    /// answer, the others keep their options; elsewhere it is a pass named for
    /// `investigator`.
    ///
    /// # Panics
    ///
    /// Panics at the turn menu (take a turn action with [`take`](Self::take)).
    pub fn skip_for(self, investigator: InvestigatorId) -> Self {
        self.assert_off_turn_menu("skip_for");
        self.answer_as(investigator, InputResponse::Skip)
    }

    /// Step: answer the current prompt with `response`, naming `investigator`
    /// as the one answering, then rest. For a test of who may answer (ADR
    /// 0019); every other step names the investigator the prompt asks.
    pub fn answer_as(self, investigator: InvestigatorId, response: InputResponse) -> Self {
        self.apply(Action::Player(PlayerAction::ResolveInput {
            investigator,
            response,
        }))
    }

    /// The prompt the session rests at.
    ///
    /// # Panics
    ///
    /// Panics if the session rests at `Done` — the game is over.
    pub fn prompt(&self) -> &InputRequest {
        match &self.rest {
            EngineOutcome::AwaitingInput { request, .. } => request,
            other => panic!(
                "TestSession::prompt: no prompt is outstanding; the session rests at {other:?}"
            ),
        }
    }

    /// The reason the last step was rejected. A rejected step leaves the
    /// prompt as it was.
    ///
    /// # Panics
    ///
    /// Panics if the last step was not rejected.
    pub fn expect_rejected(&self) -> &str {
        match &self.last_outcome {
            EngineOutcome::Rejected { reason } => reason,
            other => panic!(
                "TestSession::expect_rejected: the last step was not rejected; it returned \
                 {other:?}"
            ),
        }
    }

    /// The reason the last step was rejected, or `None` if it was accepted —
    /// the non-panicking [`expect_rejected`](Self::expect_rejected), for a
    /// sweep that submits many actions and sorts them by whether the engine
    /// accepts each.
    pub fn rejection(&self) -> Option<&str> {
        match &self.last_outcome {
            EngineOutcome::Rejected { reason } => Some(reason),
            _ => None,
        }
    }

    /// The current state.
    pub fn state(&self) -> &GameState {
        &self.state
    }

    /// Every event since construction, in order, across all steps (settling
    /// included).
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// Each placement of doom among [`events`](Self::events), in order: on
    /// which card, and how much.
    pub fn doom_placed(&self) -> Vec<(AbilitySource, u8)> {
        let placed = self.events.iter().filter_map(|event| match event {
            Event::DoomPlaced { on, amount } => Some((*on, *amount)),
            _ => None,
        });
        placed.collect()
    }

    /// How many of the current prompt's options are anchored to `target`:
    /// `0` when it is not offered, `1` for a lone option [`pick`](Self::pick)
    /// can name, and more for several options sharing the anchor — several
    /// abilities printed on one card, which
    /// [`pick_nth_at`](Self::pick_nth_at) tells apart, or one ability offered to
    /// several investigators. Identical copies in hand are one option.
    ///
    /// # Panics
    ///
    /// Panics if no prompt is outstanding, as [`prompt`](Self::prompt) does.
    pub fn offered_at(&self, target: &OptionTarget) -> usize {
        options_at(self.prompt(), target).count()
    }

    /// The investigator each of the current prompt's options is offered to, in
    /// option order: who may still pick something in a window several answer.
    ///
    /// # Panics
    ///
    /// Panics if no prompt is outstanding, as [`prompt`](Self::prompt) does.
    pub fn offered_to(&self) -> Vec<Option<InvestigatorId>> {
        self.prompt()
            .options
            .iter()
            .map(|option| option.investigator)
            .collect()
    }

    /// The label of each of the current prompt's options, in option order:
    /// what a Decision's alternatives read, whose order is their meaning.
    ///
    /// # Panics
    ///
    /// Panics if no prompt is outstanding, as [`prompt`](Self::prompt) does.
    pub fn offered_labels(&self) -> Vec<&str> {
        self.prompt()
            .options
            .iter()
            .map(|option| option.label.as_str())
            .collect()
    }

    /// The anchor of each of the current prompt's options, in option order:
    /// where each one renders, `None` for an un-anchored option.
    ///
    /// # Panics
    ///
    /// Panics if no prompt is outstanding, as [`prompt`](Self::prompt) does.
    pub fn offered_targets(&self) -> Vec<Option<OptionTarget>> {
        self.prompt()
            .options
            .iter()
            .map(|option| option.target.clone())
            .collect()
    }

    /// The timing cell whose abilities the engine is resolving while the
    /// session rests here, the innermost one when sequences nest. It answers at
    /// a reaction window, at the lead's ordering of several forced abilities, at
    /// the acknowledge a lone forced ability raises under
    /// `interactive_acknowledge`, and at any prompt an ability resolving in the
    /// cell opens.
    ///
    /// `None` when no cell is open: at the turn menu, and while a condition
    /// itself resolves between its `when` and `at` cells, such as an attack's
    /// damage being assigned.
    ///
    /// It pins a card's printed trigger word where no board shows it, because
    /// nothing else happens between the two cells. Where the board differs,
    /// assert on the board.
    pub fn timing_cell(&self) -> Option<EventTiming> {
        let mut frames = self.state.continuations.iter().rev();
        frames.find_map(|frame| match frame {
            Continuation::TimingPointWindow(TimingPointWindowFrame { bucket, .. })
            | Continuation::TimingPoint(TimingPointFrame { bucket, .. }) => Some(*bucket),
            _ => None,
        })
    }

    /// Assert the session rests at `investigator`'s turn menu: the prompt
    /// anchored to their [`TurnControl`](OptionTarget::TurnControl). The state
    /// assertion for a step that returns to an open turn.
    ///
    /// # Panics
    ///
    /// Panics if the session rests anywhere else — another prompt, another
    /// investigator's menu, or `Done`.
    #[track_caller]
    pub fn assert_at_turn_menu(&self, investigator: InvestigatorId) {
        match &self.rest {
            EngineOutcome::AwaitingInput { request, .. }
                if request.target == Some(OptionTarget::TurnControl(investigator)) => {}
            other => panic!(
                "TestSession::assert_at_turn_menu: expected {investigator:?}'s turn menu; the \
                 session rests at {other:?}"
            ),
        }
    }

    /// Assert the session rests at the framework player window for `step`
    /// (Appendix II's *"player window"* after it): the phase's fast window on
    /// top, prompting every investigator holding an eligible fast play, any of
    /// whom may pass.
    ///
    /// # Panics
    ///
    /// Panics if the session rests anywhere else — another window, a prompt
    /// one investigator answers, or `Done`.
    #[track_caller]
    pub fn assert_at_player_window(&self, step: PhaseStep) {
        assert!(
            matches!(
                self.state.continuations.top(),
                Some(Continuation::FastWindow(FastWindowFrame { kind, .. }))
                    if *kind == FastWindowKind::Phase(step)
            ),
            "TestSession::assert_at_player_window: expected the {step:?} window; the session \
             rests at {:?}",
            self.rest,
        );
        let prompt = self.prompt();
        assert!(
            prompt.responder == Responder::Several && prompt.skippable,
            "TestSession::assert_at_player_window: expected a prompt several may pass; the \
             session rests at {prompt:?}",
        );
    }

    /// Assert the session rests at a `PickSingle` the lead `lead` answers,
    /// offering exactly one option per investigator in `tied`, each anchored to
    /// that investigator's card and nothing else: the shape of an engagement
    /// tie (`glossary/Prey.md`: *"if multiple investigators are tied in meeting
    /// these instructions, the lead investigator may decide among them"*).
    ///
    /// # Panics
    ///
    /// Panics if the session rests at no prompt, the prompt is not a
    /// `PickSingle`, someone other than `lead` answers it, or its options are
    /// not one per tied investigator's card.
    #[track_caller]
    pub fn assert_lead_asked_between(&self, lead: InvestigatorId, tied: &[InvestigatorId]) {
        let prompt = self.prompt();
        assert_eq!(
            prompt.kind,
            InputKind::PickSingle,
            "TestSession::assert_lead_asked_between: {prompt:?}"
        );
        assert_eq!(
            prompt.responder,
            Responder::Lead(lead),
            "TestSession::assert_lead_asked_between: {prompt:?}"
        );
        let offered: Vec<usize> = tied
            .iter()
            .map(|i| self.offered_at(&self.state().investigators[i].card_anchor()))
            .collect();
        assert_eq!(
            (offered, prompt.options.len()),
            (vec![1; tied.len()], tied.len()),
            "TestSession::assert_lead_asked_between: expected one option on each of {tied:?}'s \
             cards and no other: {prompt:?}",
        );
    }

    /// Assert that the session asks `lead` how the scenario ends: whether to
    /// resolve the objective printed on `card`, the act or the agenda, or take
    /// "no resolution" (ADR 0019).
    ///
    /// Answer with [`pick_nth`](Self::pick_nth): 0 resolves the objective.
    ///
    /// # Panics
    ///
    /// Panics, printing the prompt, if the session asks anything else, or if the
    /// scenario has already ended.
    #[track_caller]
    pub fn assert_offers_the_ending_choice(&self, card: &OptionTarget, lead: InvestigatorId) {
        let request = self.prompt();
        assert_eq!(
            self.offered_labels(),
            ["Resolve the objective", "No resolution"],
            "{request:?}"
        );
        assert_eq!(self.offered_at(card), 2, "{request:?}");
        assert_eq!(request.target.as_ref(), Some(card), "{request:?}");
        assert_eq!(request.nature, PromptNature::Decision, "{request:?}");
        assert_eq!(request.responder, Responder::Lead(lead), "{request:?}");
        assert_eq!(self.state().ending, None, "the scenario has ended");
    }

    /// Assert the session rests at a Mythos step-1.4 encounter-draw prompt:
    /// the prompt anchored to the [`EncounterDeck`](OptionTarget::EncounterDeck).
    /// Where a step that runs through a round end usually stops.
    ///
    /// # Panics
    ///
    /// Panics if the session rests anywhere else, or at `Done`.
    #[track_caller]
    pub fn assert_at_encounter_draw(&self) {
        match &self.rest {
            EngineOutcome::AwaitingInput { request, .. }
                if request.target == Some(OptionTarget::EncounterDeck) => {}
            other => panic!(
                "TestSession::assert_at_encounter_draw: expected the encounter-draw prompt; the \
                 session rests at {other:?}"
            ),
        }
    }

    /// Assert the session rests at the pause on the encounter card `code`,
    /// which `drawer` has just drawn: the one-option "Resolve" pick, anchored to
    /// the drawn card and answered by them.
    ///
    /// # Panics
    ///
    /// Panics if the session rests anywhere else, or the registry doesn't know
    /// `code`.
    #[track_caller]
    pub fn assert_at_drawn_card(&self, drawer: InvestigatorId, code: impl Into<CardCode>) {
        let code = code.into();
        let request = self.prompt();
        assert_eq!(
            self.state().resolving_encounter_card(),
            Some(&code),
            "{request:?}"
        );
        let card = self
            .registries
            .cards
            .metadata_for(&code)
            .unwrap_or_else(|| {
                panic!("TestSession::assert_at_drawn_card: no metadata for {code:?}")
            });
        assert_eq!(request.prompt, format!("Resolve {}.", card.name));
        assert_eq!(self.offered_labels(), ["Resolve"], "{request:?}");
        assert_eq!(
            self.offered_at(&OptionTarget::DrawnEncounterCard),
            1,
            "{request:?}"
        );
        assert_eq!(
            request.responder,
            Responder::Investigator(drawer),
            "{request:?}"
        );
    }

    /// Run `step` and assert the engine rejects it with nothing moved: the
    /// state is byte-identical to before and the session still rests at the
    /// prompt it rested at. Returns the reason.
    ///
    /// The reader for a handler's own rejection — usually
    /// `assert_rejects(|s| s.submit_off_menu(&action))`, for an action the
    /// menu does not offer, or a `take` the handler refuses after the menu
    /// offered it.
    ///
    /// # Panics
    ///
    /// Panics if `step` is not rejected, or if the rejection left the state or
    /// the resting prompt changed.
    #[track_caller]
    pub fn assert_rejects(self, step: impl FnOnce(Self) -> Self) -> String {
        let state_before = self.state.clone();
        let rest_before = self.rest.clone();
        let session = step(self);
        let reason = session.expect_rejected().to_owned();
        assert_eq!(
            session.state, state_before,
            "TestSession::assert_rejects: a rejected step must leave state byte-identical",
        );
        assert_eq!(
            session.rest, rest_before,
            "TestSession::assert_rejects: a rejected step must rest where it started",
        );
        reason
    }

    /// End the session, returning the last step's [`ApplyResult`]: the current
    /// state, the events of that step, and its outcome — the shape
    /// a one-shot test asserts on.
    ///
    /// # Panics
    ///
    /// Panics if the last step stopped at a prompt other than the turn menu.
    /// Answer it with the step named for its answer, or read the session with
    /// [`prompt`](Self::prompt) and [`state`](Self::state) instead.
    pub fn finish(self) -> ApplyResult {
        if let EngineOutcome::AwaitingInput { request, .. } = &self.last_outcome {
            assert!(
                is_turn_menu(request),
                "TestSession::finish: the last step stopped at an unanswered prompt {:?} \
                 (options {:?}); answer it with another step first",
                request.prompt,
                request.options,
            );
        }
        ApplyResult {
            state: self.state,
            events: self.last_events,
            outcome: self.last_outcome,
        }
    }

    fn at_turn_menu(&self) -> bool {
        matches!(&self.rest, EngineOutcome::AwaitingInput { request, .. } if is_turn_menu(request))
    }

    /// Answer the current prompt with `response`, named for the investigator
    /// the prompt says answers it (`options::answer`), then rest.
    fn respond(self, response: InputResponse) -> Self {
        let action = options::answer(self.prompt(), response);
        self.apply(action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{self, location, TEST_REGISTRIES};

    #[test]
    fn test_session_fluent_round_trip() {
        let id = InvestigatorId(1);
        // Two investigators so the first EndTurn is a mid-round rotation
        // (back to the next investigator's turn menu) rather than a
        // round-ending cascade.
        let result = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_investigator(test_support::test_investigator(1))
            .with_investigator(test_support::test_investigator(2))
            .with_location(location(10))
            .open_turn(id)
            .session()
            .take(&TurnAction::EndTurn)
            .finish();
        assert!(!matches!(result.outcome, EngineOutcome::Rejected { .. }));
    }
}
