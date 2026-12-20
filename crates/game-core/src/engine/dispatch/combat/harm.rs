//! Investigator harm: how damage and horror dealt to an investigator land.
//! Soak and asset defeat, placement, the distribution prompt and its resume, and
//! the `DealDamage` frame's driver.

use std::mem;

use card_dsl::card_data::CardKind;
use card_dsl::dsl::HarmKind;

use crate::action::{AssignedShare, InputResponse};
use crate::card_registry::CardRegistry;
use crate::engine::board;
use crate::engine::dispatch::emit::TimingEvent;
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::dispatch::{choice, combat, cursor, elimination, emit};
use crate::engine::outcome::{EngineOutcome, HarmAmount, InputRequest, OptionId, OptionTarget};
use crate::engine::Cx;
use crate::event::Event;
use crate::state::{
    Assignment, CardInPlay, CardInstanceId, DamageSource, DealDamageFrame, DealDamageStep,
    EliminationCause, EnemyId, GameState, HarmDeal, Investigator, InvestigatorId, Status,
};

// `Assignment` (the computed damage/horror distribution) lives in
// `crate::state` alongside the other `Continuation` payload types, since the
// live one is owned by the `Continuation::DealDamage` frame that walks the two
// steps of dealing it (ADR 0009). Imported above.

/// An asset a deal can be assigned to, and how much of it.
#[derive(Debug)]
struct Soaker {
    /// The asset instance that may soak.
    instance: CardInstanceId,
    /// What would defeat the asset, less what is on it: its printed health and
    /// sanity minus its accumulated damage and horror. Zero for a stat it
    /// doesn't have.
    limit: HarmAmount,
}

/// Mutable handle to the controlled in-play instance `inst`, or `None`
/// if the investigator doesn't control it.
fn find_controlled_mut(
    state: &mut GameState,
    investigator: InvestigatorId,
    inst: CardInstanceId,
) -> Option<&mut CardInPlay> {
    state
        .investigators
        .get_mut(&investigator)?
        .cards_in_play
        .iter_mut()
        .find(|c| c.instance_id == inst)
}

/// Discard every controlled **asset** whose accumulated damage/horror has
/// reached its printed health/sanity.
///
/// Reads printed health/sanity from the card registry; an asset whose
/// metadata can't be resolved (an unknown code, or a non-asset kind) is never defeated here. Each defeated asset leaves play through
/// [`board::discard_from_play`], which files it by its owner
/// (`glossary/Defeat.md`: *"A defeated asset is placed on its owner's discard
/// pile."*).
///
/// The **investigator card** is the other soaker subject to the same
/// `accumulated >= printed capacity` defeat rule, but it is
/// deliberately *not* swept here: it lives in `investigator_card`, not
/// `cards_in_play`, and its overflow consequence is *elimination*, not a
/// discard. That defeat is resolved one step earlier — in
/// [`place_deal`] step 3, *before* this asset sweep — and the order
/// is load-bearing: elimination (RR p.10 step 1) removes every controlled
/// card *from the game* (`removed_from_game`, no `CardDiscarded`), so an
/// asset that co-overflows with the investigator card is already gone
/// from `cards_in_play` by the time this sweep runs and never emits an
/// asset-defeat discard. Folding the investigator card into this sweep
/// would reverse that order and emit a spurious discard — do not.
fn defeat_overflowed_assets(cx: &mut Cx, investigator: InvestigatorId) {
    let reg = cx.cards;
    let Some(inv) = cx.state.investigators.get(&investigator) else {
        return;
    };
    // Collect the instances to defeat first (immutable scan), then mutate —
    // avoids holding a borrow across the discard mutation.
    let defeated: Vec<CardInstanceId> = inv
        .cards_in_play
        .iter()
        .filter(|card| asset_overflowed(reg, card))
        .map(|card| card.instance_id)
        .collect();

    for inst in defeated {
        defeat_asset(cx, inst);
    }
}

/// Whether `card` is an **asset** whose accumulated damage or horror has
/// reached its printed health or sanity. `false` for a card whose metadata
/// can't be resolved, a non-asset, and a stat the asset does not print.
pub(in crate::engine::dispatch) fn asset_overflowed(reg: &CardRegistry, card: &CardInPlay) -> bool {
    let Some(meta) = reg.metadata_for(&card.code) else {
        return false;
    };
    let CardKind::Asset { health, sanity, .. } = meta.kind else {
        return false;
    };
    let dmg_defeated = health.is_some_and(|h| card.accumulated_damage >= h);
    let hor_defeated = sanity.is_some_and(|s| card.accumulated_horror >= s);
    dmg_defeated || hor_defeated
}

/// Defeat the asset instance `inst`: it leaves play through
/// [`board::discard_from_play`] to its owner's discard pile.
pub(in crate::engine::dispatch) fn defeat_asset(cx: &mut Cx, inst: CardInstanceId) {
    // RR p.7: a defeated asset goes to its owner's discard pile.
    //
    // The rules do not settle a defeated asset that cannot leave play.
    // `glossary/Cannot.md` reads *"The word "cannot" is absolute, and cannot
    // be countermanded by other abilities."*, which keeps it in play.
    // `glossary/Partner.md` reads *"A partner asset cannot leave play unless
    // it is defeated"*, but only for its own keyword, so it is no general
    // rule that defeat overrides "cannot". The only corpus card that cannot
    // leave play, The Necronomicon 01009, has no health or sanity to be
    // defeated through, so nothing reaches this case yet. The first card
    // that does must decide it, and until then the assertion below fails
    // its test rather than leaving the card silently in play.
    let left = board::discard_from_play(cx, inst);
    debug_assert!(
        left.is_ok(),
        "asset defeat: the defeated asset {inst:?} did not leave play ({left:?}); \
         a refusal means an asset that cannot leave play was defeated, which no \
         rule settles yet",
    );
}

/// Place a whole [`HarmDeal`] simultaneously, on every investigator, asset and
/// enemy it hits, then defeat whoever is at their limit (RR p.7).
///
/// Steps, in order:
/// 1. Place every share, defeating nobody: each enemy's damage, then each
///    investigator's [assignment](place_assignment).
///    `glossary/Priority_of_Simultaneous_Resolution.md`: *"the effect resolves
///    simultaneously upon all affected entities."*
/// 2. Defeat each enemy at its health. This runs *before* any elimination, so an
///    enemy the deal killed is gone before its investigator's elimination could
///    free it to engage a survivor.
/// 3. For each investigator, in player order: eliminate them if either stat
///    crossed (`accumulated >= max_health()/max_sanity()` — the same
///    `accumulated >= printed capacity` rule as an asset, but the
///    consequence is *elimination*, not discard). Otherwise defeat their
///    overflowed assets (`accumulated >= printed stat` → discard). Elimination's
///    step 1 (RR p.10: *"The cards he or she controls in play
///    … are removed from the game."*) pre-empts a co-overflowing asset's
///    discard (see [`defeat_overflowed_assets`]), so an eliminated
///    investigator's assets are not swept.
///
/// Step 3's sweep is gated on [`Status`], not on `cards_in_play` having been
/// drained: an elimination with a step-0 weakness game-end ability
/// (Cover Up 01007) finishes on a continuation frame, so the zone is still
/// populated when it returns.
///
/// TODO(#1709): the defeats follow one after another here. They are one moment.
///
/// An enemy that is no longer in play is skipped: the deal named it before
/// anyone assigned, and the prompts and `when` cells since could have removed
/// it. No card does today.
///
/// Announces nothing and returns nothing: by the time this runs, both conditions
/// around it have been emitted — `DamageDealt` by the
/// [`DealDamage`](crate::state::Continuation::DealDamage) frame, and
/// `DamagePlaced` by `DamageDealt`'s resolve step — and this *is*
/// `DamagePlaced`'s resolve step. Which soakers survive it is therefore no
/// question of this function's — an asset assigned lethal damage had its say in
/// `DamageDealt`'s `when` cell, which is what its ruling requires
/// (`data/arkhamdb-faq/core/01021.md`: *"You can use Guard Dog's ability when you
/// assign lethal damage/horror to it."*). See ADR 0009.
pub(in crate::engine::dispatch) fn place_deal(cx: &mut Cx, deal: &HarmDeal) {
    // 1. Place everything.
    let mut enemies_at_limit = Vec::new();
    for &(enemy, amount) in &deal.enemies {
        if cx.state.enemies.contains_key(&enemy) && combat::place_damage_on_enemy(cx, enemy, amount)
        {
            enemies_at_limit.push(enemy);
        }
    }
    let defeats: Vec<(InvestigatorId, Option<EliminationCause>)> = deal
        .investigators
        .iter()
        .map(|(investigator, assignment)| {
            (
                *investigator,
                place_assignment(cx, *investigator, assignment),
            )
        })
        .collect();

    // 2. Defeat the enemies at their limit.
    for enemy in enemies_at_limit {
        combat::defeat_enemy(cx, enemy, deal.by);
    }

    // 3. Eliminate each investigator at theirs, or sweep their assets. A
    // recipient the harm found already out of the game is neither.
    for (investigator, cause) in defeats {
        if let Some(cause) = cause {
            elimination::apply_investigator_elimination(cx, investigator, cause);
        } else if cx.state.investigators[&investigator].status == Status::Active {
            defeat_overflowed_assets(cx, investigator);
        }
    }
}

/// Place one investigator's [`Assignment`]: the soaked damage/horror onto each
/// asset's `accumulated_*` fields, and the investigator card's share (the
/// mandatory remainder — RR: "all damage/horror that cannot be assigned to an
/// asset must be assigned to the investigator") via the numeric helpers, which
/// write `investigator_card.accumulated_*` and emit
/// [`Event::DamagePlacedOnInvestigator`] / [`Event::HorrorPlacedOnInvestigator`].
///
/// Defeats nobody. Returns what the investigator is now to be eliminated by, if
/// either stat crossed, for [`place_deal`] to do once the whole deal is placed.
fn place_assignment(
    cx: &mut Cx,
    investigator: InvestigatorId,
    assignment: &Assignment,
) -> Option<EliminationCause> {
    for (inst, dmg) in &assignment.asset_damage {
        if let Some(card) = find_controlled_mut(cx.state, investigator, *inst) {
            card.accumulated_damage = card.accumulated_damage.saturating_add(*dmg);
        }
    }
    for (inst, hor) in &assignment.asset_horror {
        if let Some(card) = find_controlled_mut(cx.state, investigator, *inst) {
            card.accumulated_horror = card.accumulated_horror.saturating_add(*hor);
        }
    }

    let dmg_lethal = place_damage(cx, investigator, assignment.investigator_damage);
    let hor_lethal = place_horror(cx, investigator, assignment.investigator_horror);
    // `glossary/Campaign_Play.md`: an investigator defeated by both at once
    // *"chooses which type of trauma to suffer"*. TODO(#1141): ask. Until
    // then it counts as damage.
    if dmg_lethal {
        Some(EliminationCause::Damage)
    } else if hor_lethal {
        Some(EliminationCause::Horror)
    } else {
        None
    }
}

/// Place `amount` damage on the investigator card (GLOSSARY "Assign / Place")
/// and emit [`Event::DamagePlacedOnInvestigator`]. Returns `true` iff the new total reaches
/// `max_health` (i.e. the investigator now qualifies for defeat under
/// [`EliminationCause::Damage`]).
///
/// Does NOT flip [`Status`] or emit [`Event::InvestigatorEliminated`] —
/// the caller composes the defeat step via [`apply_investigator_elimination`]
/// when the return is `true`. This split exists so [`place_deal`]
/// can place damage AND horror on everyone it hits before any of it
/// triggers defeat detection, matching the Rules Reference page 7
/// "Apply Damage/Horror" clause: *"Any assigned damage/horror that
/// has not been prevented is now placed on each card to which it has
/// been assigned, simultaneously."*
///
/// No-ops when `amount == 0` or the investigator is already defeated
/// (status `!= Active`): defeated investigators are out of play and
/// don't accumulate more damage.
///
/// [`Status`]: crate::state::Status
pub(super) fn place_damage(cx: &mut Cx, investigator: InvestigatorId, amount: u8) -> bool {
    if amount == 0 {
        return false;
    }
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .unwrap_or_else(|| {
            unreachable!(
                "place_damage: investigator {investigator:?} is not in the investigators map; \
             this is a state-corruption invariant violation"
            )
        });
    if inv.status != Status::Active {
        return false;
    }
    inv.investigator_card.accumulated_damage = inv
        .investigator_card
        .accumulated_damage
        .saturating_add(amount);
    let lethal = inv.damage() >= inv.max_health(cx.cards);
    cx.events.push(Event::DamagePlacedOnInvestigator {
        investigator,
        amount,
    });
    lethal
}

/// Symmetric to [`place_damage`] but against `horror` /
/// `max_sanity`. Returns `true` iff the new total reaches the
/// max-sanity threshold; defeat application is the caller's
/// responsibility (see [`elimination::apply_investigator_elimination`]).
pub(super) fn place_horror(cx: &mut Cx, investigator: InvestigatorId, amount: u8) -> bool {
    if amount == 0 {
        return false;
    }
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .unwrap_or_else(|| {
            unreachable!(
                "place_horror: investigator {investigator:?} is not in the investigators map; \
             this is a state-corruption invariant violation"
            )
        });
    if inv.status != Status::Active {
        return false;
    }
    inv.investigator_card.accumulated_horror = inv
        .investigator_card
        .accumulated_horror
        .saturating_add(amount);
    let lethal = sanity_reached(inv, cx.cards);
    cx.events.push(Event::HorrorPlacedOnInvestigator {
        investigator,
        amount,
    });
    lethal
}

/// Whether `inv`'s horror has reached their sanity, so they are defeated by
/// it (`glossary/Sanity_and_Horror.md`). `false` for an investigator no longer
/// [`Status::Active`]: one already out of the game is not defeated again.
/// Defeat application is the caller's, through
/// [`elimination::apply_investigator_elimination`].
pub(in crate::engine::dispatch) fn sanity_reached(
    inv: &Investigator,
    cards: &CardRegistry,
) -> bool {
    inv.status == Status::Active && inv.horror() >= inv.max_sanity(cards)
}

/// Deal `damage` + `horror` to `investigator` from `source`: the harm adapter
/// for a deal to one investigator, whatever kind of [`DamageSource`] deals it
/// ([`deal_harm_to_each`] is the one for a deal that hits several). It pushes the
/// [`Continuation::DealDamage`] frame at its first step and returns `Done`,
/// which hands the `drive` loop a frame it dispatches on sight.
///
/// The whole of the Rules Reference's two-step procedure runs on that frame —
/// distribution through the assign prompt, then the `DamageDealt`
/// condition with `DamagePlaced` nested in its resolve step, then the resume —
/// so **this is a tail-position call** (ADR 0003) exactly like an emit: nothing
/// is placed when this returns. A caller with work to do afterwards puts it on a
/// frame beneath, and the three that do already have one: the enemy attack's
/// coordinator, `Effect::Deal`'s parked effect walk, and a failed Fight's
/// redirected damage, whose skill test sits beneath with its cursor already
/// past the step that dealt it. See
/// `docs/adr/0009-damage-is-assigned-then-placed.md`.
///
/// A `direct` deal offers no asset the soak: every point lands on the
/// investigator card (`glossary/Direct_Damage_Direct_Horror.md`), with no
/// prompt, and both conditions are still announced.
///
/// A deal of 0 damage and 0 horror deals nothing and pushes no frame, on every
/// path, so no condition announces an empty assignment
/// (`glossary/Dealing_Damage_Horror.md`): *"If no damage/horror is applied in
/// this step, no damage/horror has been successfully dealt."*
#[must_use = "deal_harm only pushes the deal frame: return its outcome (ADR 0003)"]
pub(crate) fn deal_harm(
    cx: &mut Cx,
    investigator: InvestigatorId,
    damage: u8,
    horror: u8,
    source: DamageSource,
    direct: bool,
) -> EngineOutcome {
    let harm = HarmAmount::new(damage, horror);
    push_deal(cx, vec![(investigator, harm)], vec![], None, source, direct)
}

/// Deal harm to several investigators and enemies at one moment, from `source`:
/// each investigator the damage and horror they are listed with, each enemy the
/// damage. It is one deal, so the investigators assign in player order,
/// whatever order they are listed in, and nothing is placed on anyone until the
/// last has. `by` is who defeats any enemy it defeats.
///
/// `glossary/Priority_of_Simultaneous_Resolution.md`: *"If an effect affects
/// multiple players simultaneously, but the players must individually make
/// choices to resolve the effect, these choices are made in player order. Once
/// all necessary choices have been made, the effect resolves simultaneously upon
/// all affected entities."*
///
/// Otherwise as [`deal_harm`]: tail position, and a recipient dealt nothing is
/// no recipient.
#[must_use = "deal_harm_to_each only pushes the deal frame: return its outcome (ADR 0003)"]
pub(crate) fn deal_harm_to_each(
    cx: &mut Cx,
    mut investigators: Vec<(InvestigatorId, HarmAmount)>,
    enemies: Vec<(EnemyId, u8)>,
    by: Option<InvestigatorId>,
    source: DamageSource,
) -> EngineOutcome {
    let order = cursor::player_order(cx.state);
    investigators.sort_by_key(|(id, _)| {
        order
            .iter()
            .position(|seat| seat == id)
            .unwrap_or(order.len())
    });
    push_deal(cx, investigators, enemies, by, source, false)
}

/// Push the [`Continuation::DealDamage`] frame both adapters deal through, or
/// nothing if nobody is dealt anything. The investigators are asked in the order
/// given.
///
/// [`Continuation::DealDamage`]: crate::state::Continuation::DealDamage
fn push_deal(
    cx: &mut Cx,
    mut to_assign: Vec<(InvestigatorId, HarmAmount)>,
    mut enemies: Vec<(EnemyId, u8)>,
    by: Option<InvestigatorId>,
    source: DamageSource,
    direct: bool,
) -> EngineOutcome {
    to_assign.retain(|(_, harm)| !harm.is_zero());
    enemies.retain(|(_, amount)| *amount > 0);
    if to_assign.is_empty() && enemies.is_empty() {
        return EngineOutcome::Done;
    }
    let investigators = to_assign
        .iter()
        .map(|(investigator, _)| (*investigator, Assignment::default()))
        .collect();
    cx.state.continuations.push(DealDamageFrame {
        deal: HarmDeal {
            source,
            investigators,
            enemies,
            by,
        },
        direct,
        // Only enemies: nobody has anything to assign.
        step: if to_assign.is_empty() {
            DealDamageStep::Announce
        } else {
            DealDamageStep::Distribute { to_assign }
        },
    });
    EngineOutcome::Done
}

/// The eligible soakers for a deal to `investigator`, in play order: one
/// [`Soaker`] per controlled asset that can take any damage or horror, read
/// from the registry's printed health and sanity and what is on the card.
fn build_soakers(
    state: &GameState,
    reg: &CardRegistry,
    investigator: InvestigatorId,
) -> Vec<Soaker> {
    let Some(inv) = state.investigators.get(&investigator) else {
        return Vec::new();
    };
    inv.cards_in_play
        .iter()
        .filter_map(|card| {
            let meta = reg.metadata_for(&card.code)?;
            let CardKind::Asset { health, sanity, .. } = meta.kind else {
                return None;
            };
            let limit = HarmAmount {
                damage: health.unwrap_or(0).saturating_sub(card.accumulated_damage),
                horror: sanity.unwrap_or(0).saturating_sub(card.accumulated_horror),
            };
            (!limit.is_zero()).then_some(Soaker {
                instance: card.instance_id,
                limit,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Distribution: each investigator a deal hits assigns all of their harm, across
// themselves and their assets, in one prompt (Rules Reference step 1 of
// `glossary/Dealing_Damage_Horror.md`), one investigator after another. Asked
// only if an asset of theirs can take some.
// ---------------------------------------------------------------------------

/// A card a deal can be assigned to: the investigator's own, or a controlled
/// asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DistributionTarget {
    Investigator,
    Asset(CardInstanceId),
}

/// Assign to the investigator all of each kind of `remaining` that no soaker
/// can take, and return what is left to ask about.
///
/// Only a whole kind is settled. `glossary/Dealing_Damage_Horror.md`: *"All
/// damage/horror that cannot be assigned to an asset must be assigned to the
/// investigator."* Where an asset can take part of a kind, which part goes to
/// the investigator is the player's to say.
fn settle_uncontested(
    soakers: &[Soaker],
    mut remaining: HarmAmount,
    assignment: &mut Assignment,
) -> HarmAmount {
    for kind in HarmKind::ALL {
        if soakers.iter().all(|soaker| soaker.limit.of(kind) == 0) {
            let settled = mem::take(remaining.of_mut(kind));
            credit(assignment, DistributionTarget::Investigator, kind, settled);
        }
    }
    remaining
}

/// The cards a prompt asking for `asked` offers, and the most each can take:
/// the assets in play order, then the investigator, who can take all of it. An
/// asset's limit is zero for a kind that isn't asked, and one that can take
/// nothing of what is asked is left out.
fn offered_targets(soakers: &[Soaker], asked: HarmAmount) -> Vec<(DistributionTarget, HarmAmount)> {
    let assets = soakers.iter().filter_map(|soaker| {
        let mut limit = soaker.limit;
        for kind in HarmKind::ALL {
            if asked.of(kind) == 0 {
                *limit.of_mut(kind) = 0;
            }
        }
        (!limit.is_zero()).then_some((DistributionTarget::Asset(soaker.instance), limit))
    });
    assets
        .chain([(DistributionTarget::Investigator, asked)])
        .collect()
}

/// Add `amount` of `kind` to `target`'s share. None adds no entry for an asset:
/// a card in `asset_damage` is one the deal damages.
fn credit(assignment: &mut Assignment, target: DistributionTarget, kind: HarmKind, amount: u8) {
    if amount == 0 {
        return;
    }
    let share = match (target, kind) {
        (DistributionTarget::Investigator, HarmKind::Damage) => &mut assignment.investigator_damage,
        (DistributionTarget::Investigator, HarmKind::Horror) => &mut assignment.investigator_horror,
        (DistributionTarget::Asset(id), HarmKind::Damage) => {
            assignment.asset_damage.entry(id).or_insert(0)
        }
        (DistributionTarget::Asset(id), HarmKind::Horror) => {
            assignment.asset_horror.entry(id).or_insert(0)
        }
    };
    *share = share.saturating_add(amount);
}

/// What a `DealDamage` frame at [`DealDamageStep::Distribute`] asks
/// `investigator`, the first with anything still to assign: to assign `asked`
/// among the [`offered_targets`], each anchored to its card. The text names what
/// is dealing the harm and gives all that they are dealt, what is already settled
/// included. An effect with no origin has nothing to name, so its text gives the
/// amount alone. One of the [prompt
/// table](crate::engine::dispatch::prompt::request)'s helpers.
pub(in crate::engine::dispatch) fn distribution_request(
    state: &GameState,
    cards: &CardRegistry,
    frame: &DealDamageFrame,
    investigator: InvestigatorId,
    asked: HarmAmount,
) -> InputRequest {
    let (targets, limits): (Vec<_>, Vec<_>) =
        offered_targets(&build_soakers(state, cards, investigator), asked)
            .into_iter()
            .unzip();
    let me = state.investigators[&investigator].card_anchor();
    let options = choice::candidate_options(state, cards, &targets, |target| match target {
        DistributionTarget::Asset(instance) => OptionTarget::CardInstance(*instance),
        DistributionTarget::Investigator => me.clone(),
    })
    .into_iter()
    .zip(limits)
    .map(|(option, limit)| option.limited_to(limit))
    .collect();

    let whole = |kind| {
        let settled = frame
            .deal
            .assignment(investigator)
            .map_or(0, |assignment| assignment.total(kind));
        u8::try_from(u32::from(asked.of(kind)) + settled)
            .expect("a deal's damage and horror each fit in the u8 it was dealt as")
    };
    let whole = HarmAmount::new(whole(HarmKind::Damage), whole(HarmKind::Horror));
    let dealt_by = match &frame.deal.source {
        DamageSource::EnemyAttack { enemy } => {
            Some(format!("{} attacks", state.enemies[enemy].name))
        }
        DamageSource::Effect { origin } => origin
            .as_ref()
            .and_then(|origin| choice::origin_name(cards, origin)),
        DamageSource::EmptyDeck => Some("Empty deck".to_owned()),
        DamageSource::FailedAttack { attacker } => Some(format!(
            "{}'s failed attack",
            choice::investigator_name(state, *attacker)
        )),
    };
    let text = match dealt_by {
        Some(dealt_by) => format!("{dealt_by}: assign {whole}"),
        None => format!("Assign {whole}"),
    };
    InputRequest::assign(text, options, asked)
}

/// Whose turn it is to assign at `frame`, and what they have left to.
///
/// # Panics
///
/// If `frame` is not at `Distribute`, or nobody is left to assign there, which
/// [`next_to_assign`] rules out.
fn now_assigning(frame: &DealDamageFrame) -> (InvestigatorId, HarmAmount) {
    let DealDamageStep::Distribute { to_assign } = &frame.step else {
        unreachable!("now_assigning: the DealDamage frame is not at Distribute: {frame:?}");
    };
    *to_assign
        .first()
        .unwrap_or_else(|| unreachable!("now_assigning: nobody is left to assign: {frame:?}"))
}

/// The investigator assigning at `frame` has assigned everything: it is the next
/// one's turn, or, after the last, time to announce the deal.
fn next_to_assign(frame: &mut DealDamageFrame) {
    if let DealDamageStep::Distribute { to_assign } = &mut frame.step {
        to_assign.remove(0);
        if to_assign.is_empty() {
            frame.step = DealDamageStep::Announce;
        }
    }
}

/// The live assignment of `investigator`, whom `frame` is asking to assign.
fn assigning_mut(frame: &mut DealDamageFrame, investigator: InvestigatorId) -> &mut Assignment {
    frame.deal.assignment_mut(investigator).unwrap_or_else(|| {
        unreachable!("assigning_mut: {investigator:?} assigns, so the deal hits them")
    })
}

/// Resume a distribution with the player's whole assignment: credit every share
/// and move on to the [next to assign](next_to_assign). An answer
/// [`check_shares`] refuses is rejected with nothing more assigned, and the
/// frame stays at its prompt.
///
/// Only Rules Reference step 1 happens here. The two conditions and the
/// placement are the frame's other steps, which the `drive` loop reaches when
/// this returns `Done` (ADR 0009).
pub(in crate::engine::dispatch) fn resume_damage_distribution(
    cx: &mut Cx,
    response: &InputResponse,
) -> EngineOutcome {
    step_owned(cx, |cx, frame| {
        resume_damage_distribution_owned(cx, frame, response)
    })
}

/// [`resume_damage_distribution`] on the frame it was handed (ADR 0025).
fn resume_damage_distribution_owned(
    cx: &mut Cx,
    mut frame: DealDamageFrame,
    response: &InputResponse,
) -> Step<DealDamageFrame> {
    let (investigator, asked) = now_assigning(&frame);
    let InputResponse::Assign { shares } = response else {
        let reason = format!("ResolveInput: assigning a deal expects Assign, got {response:?}");
        return Step::Reject(frame, reason.into());
    };
    let offered = offered_targets(&build_soakers(cx.state, cx.cards, investigator), asked);
    let targets = match check_shares(&offered, asked, shares) {
        Ok(targets) => targets,
        Err(reason) => return Step::Reject(frame, format!("ResolveInput: {reason}").into()),
    };
    // The frame owns the live assignment, and each emit only snapshots it.
    // This and `Distribute` are its only writers until the placement, which
    // empties it (`emit::resolve_damage_placed`; ADR 0009).
    let assignment = assigning_mut(&mut frame, investigator);
    for (target, share) in targets.into_iter().zip(shares) {
        for kind in HarmKind::ALL {
            credit(assignment, target, kind, share.amount.of(kind));
        }
    }
    next_to_assign(&mut frame);
    Step::Keep(frame)
}

/// The card each of `shares` goes to, or why they don't assign `asked` among
/// `offered`: a share naming no option, an option named twice, an empty share,
/// one past its option's limit, or a total that isn't exactly what was asked.
///
/// The shares come from the client, so they are summed in `u32`, where they
/// can't wrap around to the right total.
fn check_shares(
    offered: &[(DistributionTarget, HarmAmount)],
    asked: HarmAmount,
    shares: &[AssignedShare],
) -> Result<Vec<DistributionTarget>, String> {
    let mut targets = Vec::with_capacity(shares.len());
    for (i, share) in shares.iter().enumerate() {
        let OptionId(id) = share.option;
        let Some((target, limit)) = offered.get(id as usize).copied() else {
            return Err(format!(
                "option {id} is not offered any of the deal (0..{})",
                offered.len()
            ));
        };
        if shares[..i]
            .iter()
            .any(|earlier| earlier.option == share.option)
        {
            return Err(format!("option {id} is assigned a share twice"));
        }
        if share.amount.is_zero() {
            return Err(format!("option {id} is assigned an empty share"));
        }
        if share.amount.damage > limit.damage || share.amount.horror > limit.horror {
            return Err(format!(
                "option {id} can take at most {limit}, not {}",
                share.amount
            ));
        }
        targets.push(target);
    }
    let total = |kind| -> u32 { shares.iter().map(|s| u32::from(s.amount.of(kind))).sum() };
    let (damage, horror) = (total(HarmKind::Damage), total(HarmKind::Horror));
    if (damage, horror) != (u32::from(asked.damage), u32::from(asked.horror)) {
        return Err(format!(
            "the shares come to {damage} damage and {horror} horror, not {asked}"
        ));
    }
    Ok(targets)
}

/// Dispatch the top [`Continuation::DealDamage`] frame one step — the `drive`
/// loop's arm for it, which an answered [`resume_damage_distribution`] hands
/// back to. Everything comes off the frame, which is the only thing that knows
/// it.
///
/// The cursor is the Rules Reference's two steps plus the bookends that get it
/// there and hand back (`glossary/Dealing_Damage_Horror.md`; ADR 0009):
///
/// - `Distribute` — step 1's determination, one investigator at a time in
///   player order. A kind no asset of theirs can take goes to the investigator at
///   once, and if that settles all of theirs the next follows unasked.
///   Otherwise this frame *is* their one prompt for the rest. After the last,
///   the cursor moves on.
/// - `Announce` — emit `DamageDealt`, whose `when` cell is the window the rules
///   put *between* the two steps and whose resolve step emits `DamagePlaced`
///   (`emit::resolve_damage_dealt`). That nested condition's resolve step
///   places the whole deal simultaneously, re-read from this frame, so what
///   lands is whatever `DamageDealt`'s `when` cell made of it.
/// - `Finish` — the frame is spent.
///
/// `Announce` keeps the frame at `Finish` beneath the coordinator its emit
/// pushes (ADR 0025), so that coordinator runs its whole sequence — the
/// placement included — before the loop re-exposes this frame. A cancel in
/// `DamageDealt`'s `when` cell abandons that sequence at its resolve step, so
/// `Finish` is reached with nothing placed.
pub(crate) fn drive_deal_damage(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, drive_deal_damage_owned)
}

/// [`drive_deal_damage`] on the frame it was handed (ADR 0025).
fn drive_deal_damage_owned(cx: &mut Cx, mut frame: DealDamageFrame) -> Step<DealDamageFrame> {
    match &frame.step {
        DealDamageStep::Distribute { .. } => {
            let (investigator, remaining) = now_assigning(&frame);
            // Direct harm *"cannot be assigned or re-assigned elsewhere"*: with
            // no soaker, all of it goes to the investigator card and nothing is
            // asked.
            let soakers = if frame.direct {
                Vec::new()
            } else {
                build_soakers(cx.state, cx.cards, investigator)
            };
            let assignment = assigning_mut(&mut frame, investigator);
            let left = settle_uncontested(&soakers, remaining, assignment);
            if left.is_zero() {
                next_to_assign(&mut frame);
                return Step::Keep(frame);
            }
            if let DealDamageStep::Distribute { to_assign } = &mut frame.step {
                to_assign[0].1 = left;
            }
            Step::Suspend(frame)
        }
        DealDamageStep::Announce => {
            emit::queue_event(
                cx,
                &TimingEvent::DamageDealt {
                    deal: frame.deal.clone(),
                },
            );
            frame.step = DealDamageStep::Finish;
            Step::Keep(frame)
        }
        // Whatever dealt the damage continues on the frames beneath, so `Done`
        // cedes to `drive`. For an attack, that is its `at` and `after` cells
        // on the coordinator, then the parked `AttackLoop`'s exhaust and the
        // next attacker. For an effect, `drive`'s `Continuation::Effect` arm
        // resumes the parked effect walk, so subsequent effects run (and may
        // prompt again) with no point lost; a `deal_harm` caller's own work (a
        // native's enclosing frames, a drawn weakness's Revelation) is likewise
        // on the frames beneath.
        DealDamageStep::Finish => Step::Done(EngineOutcome::Done),
    }
}
