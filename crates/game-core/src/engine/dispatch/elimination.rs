//! Investigator elimination: everyone a moment defeats, or one who resigns,
//! leaves the game here. The elimination steps, the trauma a defeat gives, and
//! no-remaining-players detection.

use card_dsl::card_data::CardCode;

use crate::card_registry::CardRegistry;
use crate::engine::abilities_in_effect::AbilityView;
use crate::engine::board::{self, NotLeft};
use crate::engine::dispatch::emit::TimingEvent;
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::dispatch::{act_agenda, cursor, defeat, emit, engagement, trigger_scan};
use crate::engine::native_tail::StackMark;
use crate::engine::outcome::EngineOutcome;
use crate::engine::Cx;
use crate::event::{Event, TraumaKind};
use crate::scenario::ScenarioEnding;
use crate::state::{
    CardInstanceId, Continuation, EliminationCause, EliminationFrame, EliminationStep, EmitStep,
    EnemyId, GameState, InvestigatorElimination, InvestigatorFate, InvestigatorId, Owner, Status,
};
#[cfg(test)]
use crate::state::{LocationId, Phase};

/// Eliminate everyone in `group` at one moment, each by their own cause:
/// a deal's or a card ability's defeats, one investigator's, or a resignation.
///
/// Everyone leaves the game before anyone's elimination steps run, so no step
/// hands anything to an investigator the same moment eliminates: the lead passes
/// once, to one who is left, and a freed enemy engages only those.
///
/// 1. Note who leads ([`note_lead`]).
/// 2. In player order, flip each one's status to the variant their cause
///    implies ([`Status::Resigned`] for a resignation, [`Status::Defeated`] for
///    every defeat), announce [`Event::InvestigatorEliminated`], give the trauma
///    of that defeat ([`trauma_of_defeat`]) unless it is theirs to choose, and
///    end their turn if it was theirs.
/// 3. In player order, ask each one defeated by damage and horror at once which
///    trauma they suffer ([`trauma_choice`]). Every choice comes before anyone's
///    steps: `glossary/Priority_of_Simultaneous_Resolution.md`, *"these choices
///    are made in player order. Once all necessary choices have been made, the
///    effect resolves simultaneously upon all affected entities."*
/// 4. In player order, run each one's elimination steps, and then step 6 once
///    for them all ([`check_all_eliminated`]). These ride a
///    [`Continuation::Elimination`] frame, because step 0's abilities have to
///    resolve before step 1 removes their cards.
///
/// One no longer `Active` is left alone: an investigator is eliminated once, and
/// only once.
///
/// **The steps run before this returns, unless something has to resolve first
/// or between them**: a choice of trauma, a step-0 ability (Cover Up 01007's),
/// or an engagement tie with another elimination still to run. Then the frame is
/// left asking, or beneath what it waits for, and the caller finds everyone's
/// status flipped but some of their cards still in play, and no
/// `AllInvestigatorsEliminated` or `ScenarioEnding` yet. So work after this call
/// reads [`Status`], never a zone having been drained;
/// [`resolve_defeats`](defeat::resolve_defeats), which discards the survivors'
/// assets next, is the one such caller.
///
/// [`trauma_choice`]: crate::engine::dispatch::trauma_choice
///
/// **The four defeat causes all land on [`Status::Defeated`]**. Killed
/// and driven insane are campaign states set from accumulated trauma totals
/// ([`suffer_trauma`]), not from how one scenario defeat happened —
/// `glossary/Campaign_Play.md`: *"If an investigator has physical trauma equal
/// to his or her printed health, the investigator is killed."* The cause is not
/// lost: it rides `cause` on the event.
///
/// **Elimination, not defeat.** `glossary/Elimination.md` opens *"A player is
/// eliminated from a scenario any time his or her investigator is defeated, **or
/// if he or she resigns**"* and then gives the steps once, so this one function
/// serves both — the five [`EliminationCause`]s differ in the status they land
/// on, in the trauma they give, and in nothing else.
/// [`EliminationCause::Resigned`] in particular is *not* a defeat
/// (`glossary/Resign.md`), which is why the umbrella term names the function and
/// the event; see [`resign_investigator`].
pub(super) fn eliminate(cx: &mut Cx, group: &[InvestigatorElimination]) {
    for leaving in group {
        cursor::expect_seated(&cx.state.investigators, leaving.investigator, "eliminate");
    }
    // Read before any status flips: the order lists Active investigators only.
    let leaving: Vec<InvestigatorElimination> = cursor::player_order(cx.state)
        .into_iter()
        .filter_map(|id| {
            group
                .iter()
                .find(|member| member.investigator == id)
                .copied()
        })
        .collect();
    if leaving.is_empty() {
        return;
    }
    note_lead(cx);
    for &elimination in &leaving {
        leave_the_game(cx, elimination);
    }
    let to_ask: Vec<InvestigatorId> = leaving
        .iter()
        .filter(|elimination| trauma_of_defeat(elimination.cause) == DefeatTrauma::Chosen)
        .map(|elimination| elimination.investigator)
        .collect();
    let asks = !to_ask.is_empty();
    cx.state.continuations.push(EliminationFrame {
        remaining: leaving
            .into_iter()
            .map(|elimination| elimination.investigator)
            .collect(),
        step: if asks {
            EliminationStep::ChooseTrauma { to_ask }
        } else {
            EliminationStep::FireWeaknessGameEnd
        },
    });
    if asks {
        // The frame is the prompt, which the `drive` loop surfaces once the
        // caller has finished.
        return;
    }
    let outcome = drive_elimination(cx);
    debug_assert!(
        matches!(outcome, EngineOutcome::Done),
        "eliminate: an elimination only ever queues: {outcome:?}"
    );
}

/// Take one Active investigator out of the game by their cause: the status, its
/// event, the defeat's trauma and the turn's end, before any elimination step.
fn leave_the_game(cx: &mut Cx, elimination: InvestigatorElimination) {
    let InvestigatorElimination {
        investigator,
        cause,
    } = elimination;
    cx.state
        .investigators
        .get_mut(&investigator)
        .expect("eliminate: checked seated at entry")
        .status = match cause {
        EliminationCause::Resigned => Status::Resigned,
        EliminationCause::Damage
        | EliminationCause::Horror
        | EliminationCause::DamageAndHorror
        | EliminationCause::CardAbility => Status::Defeated,
    };
    cx.events.push(Event::InvestigatorEliminated {
        investigator,
        cause,
    });
    if let DefeatTrauma::Suffered(kind) = trauma_of_defeat(cause) {
        suffer_trauma(cx, investigator, kind, 1);
    }
    end_turn_on_elimination(cx, investigator);
}

/// Note who leads, for
/// [`the_lead_or_last`](crate::engine::the_lead_or_last) to read once nobody is
/// left. Called wherever the lead may be about to change: before an
/// investigator is eliminated, and before an effect begins.
///
/// Inside an effect it does nothing, so everyone that effect eliminates leaves
/// the lead noted when it began, the outermost effect's when they nest. With
/// nobody Active it does nothing either, and the note stands.
///
/// An enemy's attack is no part of the effect it interrupts, so an effect
/// beneath one doesn't count: the Ghoul Priest 01116's Retaliate is its own
/// attack, whether the failed Fight was a basic one or .45 Automatic 01016's.
pub(crate) fn note_lead(cx: &mut Cx) {
    let in_effect = cx
        .state
        .continuations
        .iter()
        .rev()
        .take_while(|frame| !matches!(frame, Continuation::AttackLoop(_)))
        .any(|frame| matches!(frame, Continuation::EffectBase(_)));
    if in_effect {
        return;
    }
    if let Some(lead) = cursor::the_lead(cx.state) {
        cx.state.led_last = Some(lead);
    }
}

/// What trauma an elimination gives of itself ([`trauma_of_defeat`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DefeatTrauma {
    /// None.
    None,
    /// 1 trauma of this kind, as the investigator is eliminated.
    Suffered(TraumaKind),
    /// 1 trauma of the kind the investigator chooses, once asked
    /// ([`trauma_choice`](crate::engine::dispatch::trauma_choice)).
    Chosen,
}

/// The trauma an elimination by `cause` gives of itself, always 1 of its kind.
///
/// `glossary/Defeat.md`: *"In campaign play, an investigator that is defeated by
/// taking damage equal to his or her health suffers 1 physical trauma. An
/// investigator that is defeated by taking horror equal to his or her sanity
/// suffers 1 mental trauma."*
///
/// - A defeat by **damage and horror at once** gives 1 too, of either kind:
///   `glossary/Campaign_Play.md`, *"he or she chooses which type of trauma to
///   suffer."*
/// - A **card ability**'s defeat gives none: `glossary/Campaign_Play.md`,
///   *"follow the instructions of the card ability to determine if there are any
///   long-term repercussions of the defeat."* The card's own effect gives what
///   it prints (They're Getting Out 01107).
/// - A **resignation** gives none: `glossary/Resign.md`, *"An investigator who
///   resigns is not considered to have been defeated."*
fn trauma_of_defeat(cause: EliminationCause) -> DefeatTrauma {
    match cause {
        EliminationCause::Damage => DefeatTrauma::Suffered(TraumaKind::Physical),
        EliminationCause::Horror => DefeatTrauma::Suffered(TraumaKind::Mental),
        EliminationCause::DamageAndHorror => DefeatTrauma::Chosen,
        EliminationCause::CardAbility | EliminationCause::Resigned => DefeatTrauma::None,
    }
}

/// End the active investigator's turn when elimination takes them out of
/// it: announce [`Event::TurnEnded`] and arm their
/// [`InvestigatorTurn`](Continuation::InvestigatorTurn) frame's `ending`
/// flag so the `drive` loop runs the rotation tail
/// ([`resume_end_turn`](super::phases::resume_end_turn)) once every frame above
/// it has unwound. The lookup
/// ([`turn_frame_mut`](super::cursor::turn_frame_mut)) is keyed by
/// investigator, so this is a no-op when it is not their turn: a defeat in the
/// Mythos or Enemy phase finds no turn frame at all, and one dealt to a bystander
/// by Dynamite Blast 01024 leaves the *active* investigator's frame alone rather
/// than ending someone else's turn.
///
/// # The rule
///
/// **Not** the Elimination entry, which says nothing about turns: the basis is
/// Rules Reference Appendix II step 2.2.1, *"If the investigator does not or
/// cannot take an action, proceed to 2.2.2."* An eliminated investigator cannot
/// take one — every action's validation gate rejects a non-`Active` actor — so
/// 2.2.2 is where the turn goes. Step 2.2.2 is then the rotation this arms:
/// *"If there is an investigator who has not yet taken a turn this round, return
/// to 2.2. If each investigator has taken a turn this round, proceed to 2.3."*
///
/// # Why the flag rather than [`super::phases::end_turn`]
///
/// `end_turn` emits the `EndOfTurn` timing point, and this function runs deep
/// inside the defeat sequence (an attack of opportunity's damage placement, a
/// treachery's revelation test) rather than in tail position — so emitting here
/// would queue ability frames beneath everything still unwinding, the ADR 0003
/// defect class. It would also be wrong on its own terms: Elimination step 1
/// removes the investigator's cards from the game, so there is nothing left for
/// an *"at the end of your turn"* ability to hang on.
///
/// Arming the flag is inert by comparison — the frame is already on the stack,
/// and the loop reaches it in its own time. That also makes this safe when
/// [`eliminate`] returns before steps 1–6 have run: the turn's frame waits
/// beneath the [`Elimination`](Continuation::Elimination) one.
///
/// # `actions_remaining` is deliberately not drained
///
/// [`super::phases::end_turn`] drains it; this does not. The count is the record
/// that the action which killed them was charged — a Move into a lethal attack
/// of opportunity spends its action and *then* has its relocation suppressed,
/// which `move_with_lethal_aoo_suppresses_relocation_but_keeps_spent_action`
/// pins. Zeroing here would erase that. The count is inert either way: an armed
/// frame never enumerates, and every action's validation gate rejects a
/// non-`Active` actor.
///
/// # Where [`Event::TurnEnded`] lands
///
/// Before the elimination steps' own events: the turn is over the moment the
/// status flips, so the log reads `InvestigatorEliminated` → `TurnEnded` → the
/// teardown that follows.
///
/// # All investigators eliminated
///
/// The armed frame is never resumed: the scenario has ended by the time the loop
/// reaches it ([`end_if_nobody_left`]), and an `InvestigatorTurn` is
/// [cancelled by a latched resolution](Continuation::cancelled_by_scenario_end),
/// so `drive` pops it rather than rotating (ADR 0004). A solo elimination —
/// defeat or resignation alike — therefore ends the scenario, and this arming is
/// what keeps a *surviving* table moving.
fn end_turn_on_elimination(cx: &mut Cx, investigator: InvestigatorId) {
    let Some(turn) = cursor::turn_frame_mut(cx.state, investigator) else {
        return;
    };
    // Already armed: the player submitted `EndTurn` and a suspending `EndOfTurn`
    // forced ability killed them (Frozen in Fear 01164's willpower test). The
    // turn is ending exactly once, and `end_turn` already announced it.
    if turn.ending {
        return;
    }
    turn.ending = true;
    cx.events.push(Event::TurnEnded { investigator });
}

/// Whether `investigator` owns an in-play weakness carrying a *"when the game
/// ends"* Forced ability — i.e. whether Elimination step 0 has anything to fire.
///
/// Asks the step-0 scan itself rather than re-deriving the predicate, so
/// [`drive_elimination`] cannot drift from what the scan collects — including
/// its drop of an ability with no potential to change the game state
/// (`glossary/Ability.md`), which is conservative for a native effect: one that
/// passes and then resolves to nothing is the same observable outcome as never
/// firing.
///
/// **Every cell, not just `after`.** The scan is per-cell, and this predicate
/// asks a question about the whole sequence — so hardcoding one cell means a
/// card tagged in another is not merely mis-ordered but never fired at all:
/// step 0 is skipped and steps 1–6 remove the weakness before anything
/// looks at it again. That is the failure mode least able to be
/// reported, since a dropped ability leaves no reject behind. Cover Up 01007's
/// game-end trauma is a `when`-cell ability, which a hardcoded `After` here
/// would silently swallow.
/// [`EmitStep::cells`](crate::state::EmitStep::cells) derives the list from the
/// coordinator's own cursor, so a fourth cell cannot be forgotten here.
fn has_weakness_game_end_ability(
    state: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
) -> bool {
    let view = AbilityView::new(state, cards);
    EmitStep::cells().any(|cell| {
        !trigger_scan::collect_forced(
            &view,
            &TimingEvent::EliminationGameEnd { investigator },
            cell,
        )
        .is_empty()
    })
}

/// Drive a [`Continuation::Elimination`] frame: for each investigator left on
/// it, emit Elimination step 0's weakness-scoped game-end timing point, then,
/// once its abilities have drained above this frame, run steps 1–5. Step 6's
/// check runs once, after the last of them, and spends the frame.
///
/// The emit only queues (ADR 0003), and the frame is kept beneath whatever a
/// step pushed (ADR 0025), so the game-end abilities resolve before steps 1–5,
/// and the lead settles one investigator's engagement ties before the next
/// one's steps. With nothing pushed the walk goes straight on, so one call
/// finishes an elimination nothing interrupts. At
/// [`EliminationStep::ChooseTrauma`] the frame is a prompt, which the loop rests
/// on rather than driving.
pub(super) fn drive_elimination(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, drive_elimination_owned)
}

/// [`drive_elimination`] on the frame it was handed (ADR 0025).
fn drive_elimination_owned(cx: &mut Cx, mut frame: EliminationFrame) -> Step<EliminationFrame> {
    let mark = StackMark::of(cx.state);
    while let Some(&investigator) = frame.remaining.first() {
        match frame.step {
            EliminationStep::ChooseTrauma { .. } => {
                unreachable!("drive_elimination: a frame asking for a trauma is never driven")
            }
            EliminationStep::FireWeaknessGameEnd => {
                frame.step = EliminationStep::RunSteps;
                if has_weakness_game_end_ability(cx.state, cx.cards, investigator) {
                    emit::queue_event(cx, &TimingEvent::EliminationGameEnd { investigator });
                }
            }
            EliminationStep::RunSteps => {
                // Step 0's tail — "Then, remove those weaknesses from the game"
                // — is step 1's threat-area partition. We read "those
                // weaknesses" as the ones with a "when the game ends" ability;
                // no ruling settles it. Every other owned weakness falls to
                // step 1, and an enemy weakness, which no player controls, stays
                // in play.
                run_elimination_steps(cx, investigator);
                frame.remaining.remove(0);
                frame.step = EliminationStep::FireWeaknessGameEnd;
            }
        }
        let pushed = cx.state.continuations.len() > mark.slot(cx.state);
        if pushed && !frame.remaining.is_empty() {
            return Step::Keep(frame);
        }
    }
    check_all_eliminated(cx);
    Step::Done(EngineOutcome::Done)
}

/// Take every card of `investigator`'s that is in **no zone** off the frames
/// holding it, split by owner: `(theirs, the scenario's)`.
///
/// Split out of [`run_elimination_steps`] to keep it under the function-size
/// lint; the *why* — a card mid-play or in limbo is reachable by no zone drain —
/// is at the call site.
fn sweep_limbo_cards(cx: &mut Cx, investigator: InvestigatorId) -> (Vec<CardCode>, Vec<CardCode>) {
    let mut theirs = Vec::new();
    let mut scenarios = Vec::new();
    for frame in cx.state.continuations.frames_mut() {
        for (card, owner) in frame.take_limbo_cards(investigator) {
            if owner == Owner::Investigator(investigator) {
                theirs.push(card);
            } else {
                scenarios.push(card);
            }
        }
    }
    (theirs, scenarios)
}

/// Step 1's in-play half: remove from the game, through the leave-play exit,
/// every card in `investigator`'s play area and every card they own in their
/// threat area — each filed by its owner, with its one removal event.
///
/// Split out of [`run_elimination_steps`] to keep it under the function-size
/// lint; the *why* is at the call site.
fn remove_cards_in_play(cx: &mut Cx, investigator: InvestigatorId) {
    let leaving: Vec<CardInstanceId> = cx
        .state
        .investigators
        .get(&investigator)
        .map(|inv| {
            inv.cards_in_play
                .iter()
                .chain(
                    inv.threat_area
                        .iter()
                        .filter(|card| card.owner == Owner::Investigator(investigator)),
                )
                .map(|card| card.instance_id)
                .collect()
        })
        .unwrap_or_default();
    drain(cx, leaving, "step 1", |cx, id| {
        board::remove_from_game_on_elimination(cx, id)
    });
}

/// Take each of `leaving` out of play through `exit`, in order. The ids are
/// collected before the first card leaves, so the drain never reads a zone it
/// is emptying; `step` names the elimination step in the assertion that each
/// card was still there when its turn came.
///
/// Both drains take an elimination exit, which overrides a card's *"cannot
/// leave play"*: step 0, *"the game has ended for the eliminated investigator
/// … Then, remove those weaknesses from the game"*, so The Necronomicon 01009
/// leaves with its horror still on it.
fn drain(
    cx: &mut Cx,
    leaving: Vec<CardInstanceId>,
    step: &str,
    exit: fn(&mut Cx, CardInstanceId) -> Result<(), NotLeft>,
) {
    for instance_id in leaving {
        let left = exit(cx, instance_id);
        debug_assert!(
            left.is_ok(),
            "elimination {step}: instance {instance_id:?} vanished mid-drain",
        );
    }
}

/// Execute `glossary/Elimination.md` steps 1–5 for an
/// investigator whose `status` has just been flipped to a defeated
/// variant. Synchronous: a step-3 engagement tie is pushed as an
/// [`EngagementTie`](crate::state::Continuation::EngagementTie) frame for the
/// lead, and the steps after it run on without waiting for the answer.
fn run_elimination_steps(cx: &mut Cx, investigator: InvestigatorId) {
    // The location the investigator was at "when eliminated" — read once
    // before any mutations; step 2 deposits clues here.
    let last_location = cx
        .state
        .investigators
        .get(&investigator)
        .and_then(|inv| inv.current_location);

    // Step 1, part one: a card in **limbo** is in none of the zones the drains
    // below cover. Three kinds ride a continuation frame rather than a zone, and
    // this walk takes each off its frame:
    //
    // - a card **mid-play** — it left hand when it commenced being played and
    //   has not been placed yet (RR Appendix I step 3 → 4);
    // - a card **committed to an in-flight skill test** — RR glossary "Limbo":
    //   "A skill card enters limbo as it is committed to a skill test. … It is
    //   no longer considered to be in any investigator's hand, but it has not
    //   yet been placed in any discard pile."
    // - an **encounter-cardtype weakness of theirs resolving** as an encounter
    //   card — RR glossary "Limbo": "A treachery card enters limbo after it is
    //   drawn, while its revelation ability is being resolved." Only their own:
    //   a card from the encounter deck is the scenario's, and its frame's
    //   disposal still files it.
    //
    // Taking rather than copying is what makes the step order-independent: the
    // frame's own disposal, whenever it runs, finds nothing left to place
    // instead of pushing the card into a discard pile that step 1 has already
    // removed from the game.
    //
    // A card in limbo comes back with its **owner**, and is filed by it for the
    // same reason a card leaving play is: the eliminated investigator's
    // own pile is for their own deck's cards, and a card mid-take-control on a
    // `SlotDiscard` frame is the scenario's. A committed skill card is always
    // its own player's — it came from their hand.
    let (in_limbo, scenario_owned_limbo) = sweep_limbo_cards(cx, investigator);

    // Step 1, part two: remove every card this investigator controls in play and
    // owns in out-of-play areas (hand/deck/discard) from the game.
    //
    // *"The cards he or she **controls** in play … are removed from the game"* —
    // so every card in the play area leaves it, whoever owns it, through the
    // leave-play exit, which files each by its **owner**: this investigator's
    // own cards to their removed-from-game pile, and a card they merely control
    // — Lita Chantler 01117 after a Parley — to the scenario's
    // (`GameState::removed_from_game`). See **Removed from game** in
    // `GLOSSARY.md` for why the two piles differ.
    //
    // The threat area splits by the same **owner**: a card this investigator
    // owns there (a weakness such as Cover Up 01007, the bearer's) leaves with
    // them now. Step 4 would place it in "the appropriate discard pile", but
    // step 1 removes that very pile from the game one step earlier, so the
    // card is removed. Every other threat-area card is step 4's business.
    //
    // Each card leaving play emits its one removal event. The out-of-play
    // areas and limbo emit none: those cards were never in play.
    //
    // An enemy this investigator owns, such as the weakness Mob Enforcer
    // 01101, stays in play: step 1's exception, *"Any card that player owns
    // but does not control that is in play remains in play, but if that card
    // leaves play it is removed from the game"*, and `glossary/Weakness.md`,
    // *"Weaknesses with an encounter cardtype are, like other encounter cards,
    // not controlled by any player."* Step 3 disengages it. When it later
    // leaves play, the leave-play router removes it from the game into this
    // investigator's pile, since their status is no longer Active.
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .unwrap_or_else(|| {
            unreachable!(
                "run_elimination_steps: investigator {investigator:?} not in map; state corruption"
            )
        });
    inv.removed_from_game.extend(in_limbo);
    remove_cards_in_play(cx, investigator);
    cx.state.removed_from_game.extend(scenario_owned_limbo);
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .unwrap_or_else(|| {
            unreachable!(
                "run_elimination_steps: investigator {investigator:?} not in map; state corruption"
            )
        });
    inv.removed_from_game.append(&mut inv.hand);
    inv.removed_from_game.append(&mut inv.deck);
    inv.removed_from_game.append(&mut inv.discard);

    // Step 2: place possessed clues at the location; return resources to
    // the (unmodeled, infinite) token pool by zeroing them.
    let clues = inv.clues;
    inv.clues = 0;
    inv.resources = 0;
    if clues > 0 {
        if let Some(loc_id) = last_location {
            if let Some(loc) = cx.state.locations.get_mut(&loc_id) {
                loc.clues = loc.clues.saturating_add(clues);
                let new_count = loc.clues;
                cx.events.push(Event::LocationCluesChanged {
                    location: loc_id,
                    new_count,
                });
            }
        }
    }

    // Step 3: disengage every enemy engaged with the eliminated
    // investigator, leaving them "at the location the investigator was
    // at when he or she was eliminated, unengaged but otherwise
    // maintaining their current game state". Engaged enemies
    // already share the investigator's location by the engagement invariant
    // (Move drags them along), so no location update is needed — just clear
    // `engaged_with`. Disengage all first (simultaneous), then let the
    // ready ones re-engage a surviving co-located investigator per prey.
    let affected: Vec<EnemyId> = cx
        .state
        .enemies_engaged_with(investigator)
        .map(|(id, _)| id)
        .collect();
    for &eid in &affected {
        engagement::disengage(cx, eid);
    }
    // A tie among the survivors is the lead's (`glossary/Prey.md`: *"if
    // multiple investigators are tied in meeting these instructions, the lead
    // investigator may decide among them"*). Every tie goes on one frame, in
    // enemy-id order, and steps 4 and 5 run on beneath it, so the lead answers
    // once this investigator's steps have finished. Everyone eliminated at this
    // moment is already out, so the lead who answers is one who is left (step
    // 5), and none of the others is a candidate.
    engagement::engage_each_or_push_ties(cx, affected);

    // Step 4: "All other cards in the eliminated investigator's threat area are
    // placed in the appropriate discard pile" — each
    // card's owner's, through the leave-play exit: an encounter treachery
    // (Frozen in Fear 01164, Dissonant Voices 01165) to the encounter discard,
    // so an investigator's elimination does not remove the *encounter deck's*
    // cards from the game. Engaged enemies are step 3's business, not this drain:
    // they live in `enemies` keyed by `engaged_with`, not in `threat_area`.
    let remaining: Vec<CardInstanceId> = cx
        .state
        .investigators
        .get(&investigator)
        .map(|inv| inv.threat_area.iter().map(|c| c.instance_id).collect())
        .unwrap_or_default();
    drain(cx, remaining, "step 4", |cx, id| {
        board::discard_from_play_on_elimination(cx, id)
    });

    // Step 5: "If the lead investigator is eliminated, the remaining players
    // (if any) choose a new lead investigator." No write, by design: the stored
    // `GameState::lead` never changes, and `cursor::the_lead` derives who leads
    // now as the first Active investigator in player order, so the next seat
    // after this one takes over. That stands in for the remaining players'
    // choice (ADR 0019), and leaving the field alone keeps a player-order walk
    // in flight on the same rotation. With no remaining players nobody is
    // chosen, and whoever led last is in the note `note_lead` made.

    // Step 6 (no remaining players => scenario ends) is `check_all_eliminated`'s,
    // run once after everyone's steps: it emits AllInvestigatorsEliminated and
    // latches ScenarioEnding::NoResolution, and the frame that latch pushes
    // runs the scenario's resolution (`scenario_end::drive`).

    // The investigator has left play — clear their location last, after
    // step 2 deposited clues using `last_location` (step 3 reads
    // `enemy.current_location` directly, relying on the same value via
    // the engagement invariant).
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .unwrap_or_else(|| {
            unreachable!(
                "run_elimination_steps: investigator {investigator:?} not in map; state corruption"
            )
        });
    inv.current_location = None;
}

/// `investigator` suffers `amount` trauma of `kind`, whether or not they are
/// still active: adds it to their entry in the
/// [campaign record](crate::state::GameState::campaign_record) and emits
/// [`Event::TraumaSuffered`]. Card-local natives (They're Getting Out 01107,
/// Cover Up 01007) reach it as
/// [`NativeCx::suffer_trauma`](crate::engine::NativeCx::suffer_trauma), and a
/// defeat by damage or horror gives its trauma through it too.
///
/// Trauma that reaches the **printed** health or sanity
/// (`glossary/Killed_Insane_Investigators.md`, *"equal to or higher than his or
/// her printed health"*) kills the investigator or drives them insane, through
/// [`set_fate`]. An ability that raises their health doesn't save them, so this
/// never reads a modified value.
pub(crate) fn suffer_trauma(
    cx: &mut Cx,
    investigator: InvestigatorId,
    kind: TraumaKind,
    amount: u8,
) {
    let sufferer = cursor::expect_seated(&cx.state.investigators, investigator, "suffer_trauma");
    let (printed, fate) = match kind {
        TraumaKind::Physical => (sufferer.max_health(cx.cards), InvestigatorFate::Killed),
        TraumaKind::Mental => (sufferer.max_sanity(cx.cards), InvestigatorFate::Insane),
    };
    let total = cx
        .state
        .campaign_record
        .add_trauma(&sufferer.investigator_card.code, kind, amount);
    cx.events.push(Event::TraumaSuffered {
        investigator,
        kind,
        amount,
    });
    if total >= printed {
        set_fate(cx, investigator, fate);
    }
}

/// Set `investigator`'s `fate`, killed or insane, in the
/// [campaign record](crate::state::GameState::campaign_record) and emit
/// [`Event::InvestigatorFateSet`]. Once killed or insane they stay as they are,
/// so for such an investigator this changes and announces nothing.
///
/// The fate is the campaign's: it eliminates nobody from the scenario in
/// progress. A scenario's resolution reaches it as
/// [`ResolutionCx::kill_investigator`](crate::engine::ResolutionCx::kill_investigator),
/// which adds no trauma.
pub(crate) fn set_fate(cx: &mut Cx, investigator: InvestigatorId, fate: InvestigatorFate) {
    if fate == InvestigatorFate::Alive {
        unreachable!("set_fate: a fate is only ever set to Killed or Insane");
    }
    let seated = cursor::expect_seated(&cx.state.investigators, investigator, "set_fate");
    let code = &seated.investigator_card.code;
    if cx.state.campaign_record.set_fate(code, fate) {
        cx.events
            .push(Event::InvestigatorFateSet { investigator, fate });
    }
}

/// Resign `investigator` from the scenario — what the
/// [`Resign`](card_dsl::dsl::ActionDesignator::Resign) action designator
/// performs, and the only producer of [`EliminationCause::Resigned`].
///
/// `glossary/Resign.md`: *"When an investigator resigns, the investigator is
/// eliminated by resignation (see 'Elimination' on page 10.) An investigator
/// who resigns is not considered to have been defeated."*
///
/// **One procedure, no branch.** `glossary/Elimination.md` opens *"A player is
/// eliminated from a scenario any time his or her investigator is defeated, **or
/// if he or she resigns**"* and then gives steps 0–6 once, so this runs the
/// identical path a defeat does ([`eliminate`]) and differs only in the cause it
/// carries. Two consequences worth naming, both from that shared path:
///
/// - Step 2 places the resigner's clues **at the location they resigned from**,
///   so walking out of the Parlor 01115 leaves those clues on the board for act
///   1 to keep counting.
/// - Step 6 — *"If there are no remaining players, the scenario ends"* — is
///   reached through [`check_all_eliminated`], so the last investigator resigning
///   ends the scenario at
///   [`ScenarioEnding::NoResolution`](crate::scenario::ScenarioEnding::NoResolution)
///   rather than at a resolution point. That ending is **not** a loss; see the
///   **No resolution reached** entry in `GLOSSARY.md`.
///
/// **No-ops on an investigator who is not `Active`**, as [`eliminate`] does.
pub(crate) fn resign_investigator(cx: &mut Cx, investigator: InvestigatorId) {
    eliminate(
        cx,
        &[InvestigatorElimination {
            investigator,
            cause: EliminationCause::Resigned,
        }],
    );
}

/// Emit [`Event::AllInvestigatorsEliminated`] when no `Active`
/// investigator remains — `glossary/Elimination.md` step 6,
/// *"If there are no remaining players, the scenario ends."*
///
/// The question is *remaining*, not *defeated*: an investigator who resigned is
/// gone from the scenario without ever having been defeated
/// (`glossary/Resign.md`), and the last one doing so ends it just as a defeat
/// would.
///
/// **Contract for callers:** *any* code path that flips a
/// `Status::Active` investigator to a non-`Active` status (Defeated,
/// Resigned) must call this helper afterwards. The only status-flipping path is
/// [`eliminate`], whose [driver](drive_elimination) calls it; a path that flips
/// status outside it needs a call too — otherwise the event silently fails to
/// fire when that path takes the last `Active` investigator out of the
/// scenario.
///
/// Called once per [`eliminate`], after everyone in it has finished, and an
/// `eliminate` that flips nobody never reaches it, so the event fires once per
/// scenario.
///
/// The event says nobody is left, not that the scenario has ended: that is
/// [`end_if_nobody_left`], which may have to wait.
fn check_all_eliminated(cx: &mut Cx) {
    if nobody_is_left(cx.state) {
        cx.events.push(Event::AllInvestigatorsEliminated);
        end_if_nobody_left(cx.state);
    }
}

/// Whether the scenario has investigators and none of them is `Active`. A state
/// with no seats is nonsense, and nobody was eliminated from it.
fn nobody_is_left(state: &GameState) -> bool {
    !state.investigators.is_empty() && cursor::the_lead(state).is_none()
}

/// End the scenario at [`ScenarioEnding::NoResolution`] if nobody is left, unless
/// an enemy's defeat is still pending.
///
/// `glossary/Elimination.md` step 6: *"If there are no remaining players, the
/// scenario ends. Refer to "no resolution was reached" entry for that scenario
/// in the campaign guide."* That is the third ending, not a loss. A resolution
/// point already reached stays authoritative: the latch is first-writer-wins.
///
/// **A pending defeat holds it back** ([`defeat::enemy_defeat_is_pending`]),
/// because its `at` cell is where a defeat objective fires, and a table that
/// accomplished one as it was defeated chooses between the two
/// ([`ending_choice`](crate::engine::dispatch::ending_choice)). It waits for any
/// enemy's defeat, not only for one whose moment eliminated the investigators: an enemy at its
/// limit whose own *"when defeated"* harm takes the last one out leaves play
/// next. No source covers that case, and the ruling's reason does: *"since you
/// both accomplished the objective and were defeated"*
/// (<https://arkhamdb.com/card/01024>). The coordinator asks again when the cell
/// has resolved.
///
/// The frame the latch pushes emits [`Event::ScenarioResolved`] and runs the
/// scenario's resolution once everything under way has resolved.
pub(super) fn end_if_nobody_left(state: &mut GameState) {
    if nobody_is_left(state) && !defeat::enemy_defeat_is_pending(state) {
        act_agenda::end_scenario(state, ScenarioEnding::NoResolution);
    }
}

#[cfg(test)]
mod tests;
