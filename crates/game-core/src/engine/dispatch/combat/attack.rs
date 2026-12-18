//! The enemy attack loop: attacks of opportunity, retaliate, attacker readiness,
//! and the loop with its attack-order pick.

use card_dsl::dsl::Restriction;

use crate::action::InputResponse;
use crate::card_registry::{self, CardRegistry};
use crate::engine::dispatch::combat::harm::deal_harm;
use crate::engine::dispatch::emit::TimingEvent;
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::dispatch::{choice, emit, reaction_windows};
use crate::engine::outcome::{EngineOutcome, InputRequest, OptionId, OptionTarget};
use crate::engine::Cx;
use crate::event::Event;
use crate::state::{
    AttackLoopFrame, AttackLoopStage, DamageSource, Enemy, EnemyAttackSource, EnemyId, GameState,
    InvestigatorId, LastingEffect, LastingEffectKind, Lifetime, Status,
};

/// Fire attacks of opportunity from every ready enemy engaged with
/// `investigator`, driving them through the shared attack loop so each
/// `AoO` opens its before-attack cancel window (Dodge 01023) and per-soaked-asset
/// reaction window (Guard Dog 01021). Returns [`EngineOutcome::AwaitingInput`]
/// if a window suspends the loop, [`EngineOutcome::Done`] otherwise. With 2+
/// engaged ready enemies the loop suspends for the player's attack-order pick
/// (RR p.25 step 3.3); a single attacker resolves inline. `AoO` attackers
/// never exhaust (RR p.7) — honored by
/// [`EnemyAttackSource::AttackOfOpportunity`].
pub(in crate::engine::dispatch) fn drive_aoo(
    cx: &mut Cx,
    investigator: InvestigatorId,
) -> EngineOutcome {
    let attackers = ready_engaged_attackers(cx.state, cx.cards, investigator);
    drive_attack_loop(
        cx,
        investigator,
        attackers,
        EnemyAttackSource::AttackOfOpportunity,
    )
}

/// Fire a single Retaliate attack from `enemy` against `investigator`, driving it
/// through the shared attack loop so it opens the before-attack cancel
/// window (Dodge 01023) and the per-soaked-asset reaction window (Guard Dog 01021).
/// A retaliate is one enemy attacking once, so the attacker list is a singleton;
/// the two sequential suspension points are tracked by [`AttackLoopStage`]. Returns
/// [`AwaitingInput`] if a window suspends, [`Done`] otherwise. Non-exhausting
/// (RR p.18) — honored by [`EnemyAttackSource::Retaliate`] (exhaust is
/// `EnemyPhase`-gated). Caller (`fight::fire_retaliate_if_any`) has already confirmed the
/// enemy is ready + has the retaliate keyword.
///
/// [`AwaitingInput`]: crate::engine::EngineOutcome::AwaitingInput
/// [`Done`]: crate::engine::EngineOutcome::Done
pub(in crate::engine::dispatch) fn drive_retaliate(
    cx: &mut Cx,
    enemy: EnemyId,
    investigator: InvestigatorId,
) -> EngineOutcome {
    drive_attack_loop(cx, investigator, vec![enemy], EnemyAttackSource::Retaliate)
}

/// Resolve all of one investigator's engaged ready enemies' attacks
/// (Rules Reference p.25 step 3.3 inner body). Snapshot the attacker
/// list in [`EnemyId`] order (`BTreeMap` iteration is sorted), then
/// delegate to [`drive_attack_loop`] — which owns the per-attacker
/// steps (early-break-on-defeat,
/// [`place_assignment`](crate::engine::dispatch::combat::harm::place_assignment),
/// exhaust) and the soak-window suspend/resume contract.
///
/// **Attack order:** player-chosen. With 2+ ready engaged enemies
/// the loop suspends on a `PickSingle` ([`AttackLoopStage::PickOrder`]) so
/// the attacked investigator picks which strikes next (RR p.25 step 3.3:
/// "resolve their attacks in the order of the attacked investigator's
/// choosing"), one at a time between attacks; a single attacker resolves
/// inline. The attacker set is snapshotted here in [`EnemyId`] order (the
/// option order) and only ever shrinks: the pick reorders the stored list,
/// [`drive_attack_loop`] drops an attacker that can no longer attack, and an
/// enemy that engages the investigator partway through is never added.
pub(in crate::engine::dispatch) fn resolve_attacks_for_investigator(
    cx: &mut Cx,
    investigator: InvestigatorId,
) -> EngineOutcome {
    let attackers = ready_engaged_attackers(cx.state, cx.cards, investigator);
    drive_attack_loop(cx, investigator, attackers, EnemyAttackSource::EnemyPhase)
}

/// The ready enemies engaged with `investigator` that may attack them, in
/// deterministic `EnemyId` order (`BTreeMap` iteration is already key-sorted).
/// The attacker snapshot of an attack of opportunity and of the Enemy phase's
/// step 3.3 alike.
fn ready_engaged_attackers(
    state: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
) -> Vec<EnemyId> {
    state
        .enemies_engaged_with(investigator)
        .filter(|(_, e)| can_attack(state, cards, e, investigator))
        .map(|(id, _)| id)
        .collect()
}

/// Whether the engaged `enemy` is one that attacks `investigator` now: ready
/// and not protected against by [`enemy_may_attack`]. `Appendix_II_Timing_and_Gameplay.md` 3.3:
/// *"Each ready, engaged enemy makes an attack against the investigator to
/// which it is engaged."*
fn can_attack(
    state: &GameState,
    cards: &CardRegistry,
    enemy: &Enemy,
    investigator: InvestigatorId,
) -> bool {
    !enemy.exhausted && enemy_may_attack(state, cards, enemy, investigator)
}

/// Whether `enemy_id`, snapshotted as an attacker when the loop began, still
/// attacks `investigator`. A reaction or forced ability that resolved during an
/// earlier attack of the loop can defeat, disengage or exhaust a waiting
/// attacker (Agnes Baker 01004 dealing her 1 damage to one), and it then makes
/// no attack.
///
/// An Enemy-phase attacker or an attack of opportunity must still be engaged
/// with them and [`can_attack`], the condition its snapshot was taken on. A
/// Retaliate attacker must only still be in play: `glossary/Retaliate.md`,
/// *"This attack occurs whether the enemy is engaged with the attacking
/// investigator or not."* Its readiness and protection were checked by the
/// Fight that fired it, and a Retaliate loop has no earlier attack to have
/// changed them.
fn still_attacks(
    state: &GameState,
    cards: &CardRegistry,
    enemy_id: EnemyId,
    investigator: InvestigatorId,
    source: EnemyAttackSource,
) -> bool {
    match source {
        EnemyAttackSource::Retaliate => state.enemies.contains_key(&enemy_id),
        EnemyAttackSource::EnemyPhase | EnemyAttackSource::AttackOfOpportunity => {
            state.is_engaged_with(enemy_id, investigator)
                && can_attack(state, cards, &state.enemies[&enemy_id], investigator)
        }
    }
}

/// Whether `enemy` may attack `investigator`: false while a lasting
/// [`Restriction::CannotAttack`] protects the investigator and the enemy's
/// printed card does not pass its exemption. On the Lam 01010 supplies its
/// own *"non-\[\[Elite\]\]"* as that exemption, checked by code through
/// [`card_registry::card_matches`], so a code `cards` doesn't know fails
/// closed and the enemy may not attack.
///
/// Read at all three places an enemy attacks — an attack of opportunity, the
/// Enemy phase's step 3.3 and a Retaliate — each of which leaves a covered
/// enemy out of the attack. Left out, it is never exhausted:
/// `Appendix_II_Timing_and_Gameplay.md` 3.3 exhausts an enemy only *"Upon
/// completion of dealing the attack"*.
///
/// Reads the lasting effects alone; a constant `CannotAttack` has no reader.
pub(in crate::engine::dispatch) fn enemy_may_attack(
    state: &GameState,
    cards: &CardRegistry,
    enemy: &Enemy,
    investigator: InvestigatorId,
) -> bool {
    !state.lasting_effects.iter().any(|e| match &e.kind {
        LastingEffectKind::Restriction {
            investigator: protected,
            restriction: Restriction::CannotAttack { exempt },
        } => {
            *protected == investigator
                && !exempt
                    .as_ref()
                    .is_some_and(|f| card_registry::card_matches(cards, &enemy.code, f))
        }
        _ => false,
    })
}

/// Register `restriction` protecting `investigator` for the rest of the round,
/// as a [`LastingEffect`] stamped [`Lifetime::Round`]. A card-local native
/// (On the Lam 01010) reaches it as
/// [`NativeCx::restrict_until_end_of_round`](crate::engine::NativeCx::restrict_until_end_of_round).
/// Round is the only lifetime in scope: On the Lam's protection lasts *"Until
/// the end of the round"*. No event announces it.
///
/// [`Restriction::CannotAttack`] is the one restriction with a lasting reader
/// ([`enemy_may_attack`]); registering any other would be a silent no-op.
pub(crate) fn restrict_until_end_of_round(
    cx: &mut Cx,
    investigator: InvestigatorId,
    restriction: Restriction,
) {
    debug_assert!(
        matches!(restriction, Restriction::CannotAttack { .. }),
        "restrict_until_end_of_round: {restriction:?} has no lasting reader",
    );
    cx.state.lasting_effects.push(LastingEffect {
        lifetime: Lifetime::Round,
        kind: LastingEffectKind::Restriction {
            investigator,
            restriction,
        },
    });
}

/// Exhaust the attacker that has just completed its attack sequence — the enemy
/// phase's own step, run by the parked [`Continuation::AttackLoop`] once the
/// attack's `when → resolve → at → after` walk has popped.
///
/// Two rules put it here rather than inside the attack's resolve step.
/// `data/rules-reference/rules/Appendix_II_Timing_and_Gameplay.md` on step 3.3,
/// verbatim:
///
/// > Upon completion of dealing the attack (and all abilities triggered by the
/// > attack), exhaust the enemy.
///
/// — so it follows the `after` cell, not the damage. And `data/arkhamdb-faq/core/01023.md`
/// on Dodge, verbatim:
///
/// > If an attack was cancelled during the Enemy phase, the attacking enemy
/// > still exhausts.
///
/// — so it must survive a `when`-cell cancel, which abandons the rest of the
/// sequence and would take an exhaust inside it along.
///
/// `AoO` / `Retaliate` attackers never exhaust (RR p.7 / p.18), and an attacker
/// that is no longer on the board (defeated by Guard Dog 01021's retaliate
/// during its own attack) has nothing to exhaust.
fn exhaust_after_attack(cx: &mut Cx, enemy_id: EnemyId, source: EnemyAttackSource) {
    if source != EnemyAttackSource::EnemyPhase {
        return;
    }
    let Some(enemy) = cx.state.enemies.get_mut(&enemy_id) else {
        return;
    };
    enemy.exhausted = true;
    cx.events.push(Event::EnemyExhausted { enemy: enemy_id });
}

/// Deal one enemy attack: the resolve step of the `EnemyAttacks` triggering
/// condition, reached from [`emit`] once the `when` cell has run
/// without preventing it.
///
/// The attack's impact is the damage and horror it deals, so this is one call to
/// [`deal_harm`] with the attacker's printed values — and dealing them
/// is itself the two-step procedure of ADR 0009, walked on the
/// [`Continuation::DealDamage`] frame this pushes above the coordinator. So the
/// attack's `at` and `after` cells run after the whole deal, placement included, and
/// Guard Dog 01021's retaliate resolves in between, in `DamageDealt`'s `when`
/// cell — which is the nesting `glossary/Nested_Sequences.md` works its example
/// on.
///
/// A cancelled attack never reaches here at all: the coordinator abandons the
/// sequence at its resolve step, which is also why the exhaust is not
/// here (see [`exhaust_after_attack`]).
pub(in crate::engine::dispatch) fn deal_enemy_attack(
    cx: &mut Cx,
    investigator: InvestigatorId,
    enemy_id: EnemyId,
) -> EngineOutcome {
    let enemy = cx.state.enemies.get(&enemy_id).unwrap_or_else(|| {
        unreachable!(
            "deal_enemy_attack: attacking enemy {enemy_id:?} is gone from \
             state.enemies; state-corruption invariant violation"
        )
    });
    let (damage, horror) = (enemy.attack_damage, enemy.attack_horror);
    deal_harm(
        cx,
        investigator,
        damage,
        horror,
        DamageSource::EnemyAttack { enemy: enemy_id },
        false,
    )
}

/// Begin the head attacker's attack: park the loop on its
/// [`Continuation::AttackLoop`] frame — the head **left at the front** of
/// `attackers` — and emit the `EnemyAttacks` triggering condition in tail
/// position (ADR 0003).
///
/// The loop parks unconditionally, rather than reading the windows the emit
/// opened, and lets the coordinator above it walk the
/// attack's `when → resolve → at → after` sequence, suspending wherever that
/// sequence needs to. [`drive_parked_attack_loop`] picks the loop back up when
/// the coordinator pops.
fn begin_head_attack(
    cx: &mut Cx,
    investigator: InvestigatorId,
    attackers: Vec<EnemyId>,
    source: EnemyAttackSource,
) -> EngineOutcome {
    let enemy = *attackers
        .first()
        .expect("begin_head_attack called with an empty attacker list");
    cx.state.continuations.push(AttackLoopFrame {
        investigator,
        remaining_attackers: attackers,
        source,
        stage: AttackLoopStage::Attacking,
    });
    emit::queue_event(
        cx,
        &TimingEvent::EnemyAttacks {
            enemy,
            investigator,
        },
    );
    EngineOutcome::Done
}

/// Dispatch a [`Continuation::AttackLoop`] at [`AttackLoopStage::Attacking`] the
/// `drive` loop has re-exposed: the head attacker's sequence has fully run (or
/// was cancelled in its `when` cell), so take the head off, exhaust it, and
/// continue with the rest.
///
/// The frame is spent either way: [`drive_attack_loop`], shared with the loop's
/// entry points, parks a fresh one if attackers remain.
pub(in crate::engine::dispatch) fn drive_parked_attack_loop(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, drive_parked_attack_loop_owned)
}

/// [`drive_parked_attack_loop`] on the frame it was handed (ADR 0025).
fn drive_parked_attack_loop_owned(cx: &mut Cx, frame: AttackLoopFrame) -> Step<AttackLoopFrame> {
    let AttackLoopFrame {
        investigator,
        mut remaining_attackers,
        source,
        stage,
    } = frame;
    assert_eq!(
        stage,
        AttackLoopStage::Attacking,
        "drive_parked_attack_loop: the `drive` loop routes here only at Attacking"
    );
    let attacked = remaining_attackers.remove(0);
    exhaust_after_attack(cx, attacked, source);
    Step::Done(drive_attack_loop(
        cx,
        investigator,
        remaining_attackers,
        source,
    ))
}

/// Park the loop on its order pick: push the `AttackLoop` frame as the **top**
/// frame (no window above — it *is* the prompt) at
/// [`AttackLoopStage::PickOrder`] and return `Done`, for the `drive` loop to
/// surface ([`order_pick_request`]). `resume_attack_order_pick` resolves the
/// `PickSingle` back. Called only with `attackers.len() >= 2`.
fn suspend_order_pick(
    cx: &mut Cx,
    investigator: InvestigatorId,
    attackers: Vec<EnemyId>,
    source: EnemyAttackSource,
) -> EngineOutcome {
    cx.state.continuations.push(AttackLoopFrame {
        investigator,
        remaining_attackers: attackers,
        source,
        stage: AttackLoopStage::PickOrder,
    });
    EngineOutcome::Done
}

/// What an `AttackLoop` frame at [`AttackLoopStage::PickOrder`] asks: which of
/// the remaining `attackers` attacks next (option `i` = `attackers[i]`,
/// `EnemyId` order). One of the [prompt table](crate::engine::dispatch::prompt::request)'s
/// helpers.
pub(in crate::engine::dispatch) fn order_pick_request(
    state: &GameState,
    cards: &CardRegistry,
    attackers: &[EnemyId],
) -> InputRequest {
    let prompt = format!(
        "You are engaged with {} enemies: choose which attacks next.",
        attackers.len()
    );
    let options = choice::candidate_options(state, cards, attackers, |e| OptionTarget::Enemy(*e));
    InputRequest::pick_single(prompt, options)
}

/// One step of the attack loop: pick what happens to the remaining `attackers`,
/// in the order they will resolve. Entered by the three drivers
/// ([`resolve_attacks_for_investigator`], [`drive_aoo`], [`drive_retaliate`])
/// and re-entered by [`drive_parked_attack_loop`] after each attack completes.
///
/// - **The attacked investigator is no longer [`Status::Active`]** (defeated by
///   an earlier attack in the same loop) — the remaining attackers do not attack
///   and do not exhaust, per Rules Reference p.10 Elimination step 3 (*"All
///   enemies engaged with that player are placed at the location … unengaged"*)
///   and p.25 (*"Each ready, engaged enemy makes an attack"* — a disengaged enemy
///   is not "engaged"). `apply_investigator_elimination` also clears
///   `engaged_with`, so this is the simpler local form of a condition that holds
///   anyway.
/// - **A waiting attacker can no longer attack** — a reaction or forced ability
///   that resolved during an earlier attack defeated, disengaged or exhausted
///   it ([`still_attacks`]). It is dropped before the count below, so it is
///   neither offered in the order pick nor attacks, and it does not exhaust:
///   `Appendix_II_Timing_and_Gameplay.md` 3.3 attacks with *"Each ready, engaged enemy"* and exhausts
///   one only *"Upon completion of dealing the attack"*.
/// - **None left** — run the source-keyed tail ([`finish_attack_loop`]).
/// - **One left** — begin its attack ([`begin_head_attack`]).
/// - **Two or more** — suspend on the attacked investigator's order pick (RR
///   p.25 step 3.3: *"resolve their attacks in the order of the attacked
///   investigator's choosing"*), one pick at a time between attacks.
///
/// This never resolves an attack inline: `begin_head_attack` parks
/// the loop and hands the attack to the timing coordinator, so a single call
/// makes exactly one decision and returns.
fn drive_attack_loop(
    cx: &mut Cx,
    investigator: InvestigatorId,
    mut attackers: Vec<EnemyId>,
    source: EnemyAttackSource,
) -> EngineOutcome {
    attackers.retain(|&enemy| still_attacks(cx.state, cx.cards, enemy, investigator, source));
    let active = cx
        .state
        .investigators
        .get(&investigator)
        .is_some_and(|inv| inv.status == Status::Active);
    if !active || attackers.is_empty() {
        return finish_attack_loop(cx, source, investigator);
    }
    if attackers.len() == 1 {
        return begin_head_attack(cx, investigator, attackers, source);
    }
    suspend_order_pick(cx, investigator, attackers, source)
}

/// The source-keyed step that runs once an attack loop drains to
/// [`EngineOutcome::Done`]: enemy phase advances its per-investigator cursor and
/// opens the next window; an `AoO` returns control to the parked
/// `ActionResolution` frame (`Done`, the `drive` loop resumes it); a retaliate
/// re-enters the Fight's skill-test follow-up. Run by [`drive_attack_loop`] the
/// moment the attacker list is empty (or the attacked investigator is no longer
/// active), whichever driver got it there.
fn finish_attack_loop(
    cx: &mut Cx,
    source: EnemyAttackSource,
    investigator: InvestigatorId,
) -> EngineOutcome {
    match source {
        EnemyAttackSource::EnemyPhase => {
            reaction_windows::after_enemy_phase_attacks(cx, investigator)
        }
        // AoO: nothing follows the drain. Retaliate: the Fight's `SkillTest`
        // frame is now top (cursor at `PostOnResolution`); returning `Done` lets the
        // `drive` loop dispatch it to finish teardown.
        EnemyAttackSource::AttackOfOpportunity | EnemyAttackSource::Retaliate => {
            EngineOutcome::Done
        }
    }
}

/// Resume a loop suspended on its order-pick `PickSingle`. The
/// `AttackLoop{stage: PickOrder}` frame is the top frame (no window above it),
/// so [`resolve_input`](crate::engine::dispatch::resolve_input) routes here directly (not via
/// window-close). Validate the `PickSingle` against the stored
/// `remaining_attackers`; on an invalid pick, reject with the frame put back
/// so the client can retry (mirrors `resume_hunter_choice`). On a valid pick,
/// move the chosen enemy to the head and begin its attack
/// ([`begin_head_attack`]) — the parked loop then drives the rest,
/// re-prompting if 2+ still remain.
pub(in crate::engine::dispatch) fn resume_attack_order_pick(
    cx: &mut Cx,
    response: &InputResponse,
) -> EngineOutcome {
    step_owned(cx, |cx, frame| {
        resume_attack_order_pick_owned(cx, frame, response)
    })
}

/// [`resume_attack_order_pick`] on the frame it was handed (ADR 0025).
fn resume_attack_order_pick_owned(
    cx: &mut Cx,
    frame: AttackLoopFrame,
    response: &InputResponse,
) -> Step<AttackLoopFrame> {
    assert_eq!(
        frame.stage,
        AttackLoopStage::PickOrder,
        "resume_attack_order_pick: resolve_input routes here only at PickOrder"
    );
    let InputResponse::PickSingle(OptionId(i)) = response else {
        let reason = format!(
            "ResolveInput: attack-order pick expects InputResponse::PickSingle, got {response:?}"
        );
        return Step::Reject(frame, reason.into());
    };
    let i = *i as usize;
    if i >= frame.remaining_attackers.len() {
        let reason = format!(
            "ResolveInput: attack-order option {i} out of range (0..{})",
            frame.remaining_attackers.len()
        );
        return Step::Reject(frame, reason.into());
    }

    // Valid pick: the frame is spent; move the chosen enemy to the head
    // (preserving the others' relative order for the next prompt).
    let AttackLoopFrame {
        investigator,
        remaining_attackers: mut attackers,
        source,
        ..
    } = frame;
    let chosen = attackers.remove(i);
    attackers.insert(0, chosen);

    // Begin the chosen head directly rather than re-entering `drive_attack_loop`
    // — with 2+ still in the list that would re-prompt the same pick forever.
    // The `AttackLoop` frame it parks carries the rest, so the next pick is
    // offered when this attack's sequence pops.
    Step::Done(begin_head_attack(cx, investigator, attackers, source))
}
