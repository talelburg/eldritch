//! **The initiation gate**: whether a card may be played, or an ability
//! initiated, right now
//! (`docs/adr/0017-initiation-is-one-gate-timing-is-not-part-of-it.md`).
//!
//! Appendix I opens every play and every triggered ability on the same two
//! preliminary confirmations
//! (`data/rules-reference/rules/Appendix_I_Initiation_Sequence.md`):
//!
//! > - Check play restrictions: determine if the card can be played, or if the
//! >   ability can be initiated, at this time. (This includes verifying that the
//! >   resolution of the effect has the potential to change the game state.) If
//! >   the play restrictions are not met, abort this process.
//! > - Determine the cost (or costs, if multiple costs are required) to play the
//! >   card or initiate the ability. If it is established that the cost (taking
//! >   modifiers into account) can be paid, proceed with the remaining steps of
//! >   this sequence.
//!
//! [`check`] answers both, for every path that offers or fires something, and
//! [`record_initiation`] counts a use at step 3. [`initiate`] is the one path
//! that *fires* a triggered ability — forced or reaction, alone or in a run —
//! and [`push_bound_effect`] is the tail it shares with a Fast event played from
//! a reaction window. Each path keeps its own *when*
//! question — timing cells, the trigger scan's matcher and board walk, the
//! turn/Fast matrix, slots and the action economy — and asks this module only
//! *whether*. The checks each [`InitiationKind`] gets are one table,
//! [`applies`].

use std::borrow::Cow;

use card_dsl::card_data::{CardCode, CardMetadata, CardType};
use card_dsl::dsl::{
    Ability, ActionDesignator, Cost, Effect, InitiatedAbility, Trigger, UsageLimit,
};

use crate::card_registry::CardRegistry;
use crate::engine::dispatch::emit::TimingEvent;
use crate::engine::dispatch::{abilities, hand_discard_cost};
use crate::engine::evaluator::{self, EvalContext};
use crate::engine::{abilities_in_effect, ability_source, board, Cx};
use crate::state::{
    AbilitySource, CandidateSource, DamageSource, GameState, Investigator, InvestigatorId,
    ResolutionCandidate, Status, UsageClock,
};

/// Which path is asking. The kind decides which of the gate's checks apply
/// ([`applies`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InitiationKind {
    /// A forced ability at its timing point — `trigger_scan::collect_forced`.
    Forced,
    /// A `[reaction]` ability on an ability source —
    /// `trigger_scan::collect_reactions`.
    Reaction,
    /// An `[action]` or `[fast]` activated ability — the activation validator.
    Activated,
    /// Playing a card from hand — the play validator, and a Fast event offered
    /// in a reaction window, which is *played* (`glossary/Fast.md`: *"A fast
    /// card does not cost an action to be played and is not played using the
    /// "Play" action."*).
    Play,
}

/// Why the gate refused — one variant per check.
///
/// Local to the gate: engine-wide rejections stay strings, and a refusal
/// renders to one (`Cow<'static, str>: From<Refusal>`) where it meets a
/// handler's `EngineOutcome::Rejected`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Refusal {
    /// The controller is not [`Status::Active`]; `None` when they are not in
    /// the game state at all.
    NotActive {
        /// The would-be controller.
        investigator: InvestigatorId,
        /// Their status, if they are seated.
        status: Option<Status>,
    },
    /// Nothing resolves at the candidate's address on the side of its source
    /// that is in effect, or among the grants it holds now.
    SideNotInEffect,
    /// The ability's eligibility condition is false, or cannot be evaluated.
    NotEligible,
    /// The ability's effect has no potential to change the game state.
    NoStateChange,
    /// The ability has been initiated as many times as its printed limit allows
    /// this period.
    UsageLimitReached,
    /// A constant "cannot play" forbids the controller this card's type
    /// (Dissonant Voices 01165: *"You cannot play assets or events."*).
    PlayBanned {
        /// The would-be player.
        investigator: InvestigatorId,
        /// The forbidden card type.
        card_type: CardType,
    },
    /// The card is unique, and a card with its title is in play
    /// (`glossary/Unique.md`).
    CopyInPlay {
        /// The title they share.
        title: String,
    },
    /// The cost cannot be paid in full; carries the reason the cost check gave.
    CostUnpayable(Cow<'static, str>),
}

impl From<Refusal> for Cow<'static, str> {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::NotActive {
                investigator,
                status: Some(status),
            } => format!("{investigator:?} is not Active (status {status:?})").into(),
            Refusal::NotActive {
                investigator,
                status: None,
            } => format!("investigator {investigator:?} is not in state").into(),
            Refusal::SideNotInEffect => "the ability is not in effect on its source".into(),
            Refusal::NotEligible => "the ability's eligibility condition is not met".into(),
            Refusal::NoStateChange => {
                "the ability's effect has no potential to change the game state".into()
            }
            Refusal::UsageLimitReached => "the ability has reached its usage limit".into(),
            Refusal::PlayBanned {
                investigator,
                card_type,
            } => format!(
                "PlayCard: {investigator:?} cannot play a {card_type:?} \
                 (a constant restriction forbids it)"
            )
            .into(),
            Refusal::CopyInPlay { title } => {
                format!("PlayCard: {title} is unique, and a copy is already in play").into()
            }
            Refusal::CostUnpayable(reason) => reason,
        }
    }
}

/// One of the gate's optional checks. Resolving the address — side in effect —
/// is not among them: every kind needs the ability before it can ask anything
/// else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Check {
    Status,
    StateChange,
    Eligibility,
    UsageLimit,
    PlayBan,
    Unique,
    Cost,
}

/// **The check × kind table** — which preliminary confirmations each kind gets.
///
/// - **Status.** Reaction, Activated and Play — an eliminated investigator
///   initiates nothing (`glossary/Elimination.md`: *"The only manner in which
///   eliminated investigators interact with the game is when establishing "per
///   investigator" values"*). A forced ability's status filter is the trigger
///   scan's board walk (ADR 0018), which skips eliminated investigators except
///   the one the elimination game end names, whose weaknesses it deliberately
///   reaches.
/// - **Potential to change the game state, and eligibility.** Every kind
///   (`glossary/Ability.md`: *"If a forced ability does not have the potential
///   to change the game state, the ability does not initiate."*).
/// - **Usage limit.** Forced, Reaction and Activated — every ability that
///   initiates. `glossary/Limits_and_Maximums.md`: *"Each instance of an
///   ability with such a limit may be initiated X times during the designated
///   period."* It makes no exception for forced abilities, and
///   `glossary/Ability.md` says they initiate too: *"Forced abilities initiate
///   and interact with the game state automatically at a specified timing
///   point."* A played card has no ability whose limit the gate could count.
/// - **Play-ban.** Play only. A ban on playing a card type says nothing about
///   an in-play card's abilities.
/// - **Unique.** Play only. The rule limits bringing a card into play
///   (`glossary/Unique.md`), and an ability's source is already there.
/// - **Cost.** Every kind but Forced, which is not paid for. Where the check
///   applies, [`initiate`] pays: a cost that is checked is paid, and one that
///   is not is not.
const fn applies(check: Check, kind: InitiationKind) -> bool {
    use InitiationKind::{Activated, Forced, Play, Reaction};
    match check {
        Check::Status => matches!(kind, Reaction | Activated | Play),
        Check::StateChange | Check::Eligibility => true,
        Check::UsageLimit => matches!(kind, Forced | Reaction | Activated),
        Check::PlayBan | Check::Unique => matches!(kind, Play),
        Check::Cost => !matches!(kind, Forced),
    }
}

// Every kind the cost check applies to is one the status check applies to, so
// the cost check always reads a seated investigator ([`confirm`]). Asserted at
// compile time: a table edit that breaks it fails the build rather than
// reaching `confirm`'s `unreachable!`.
const _: () = {
    let kinds = [
        InitiationKind::Forced,
        InitiationKind::Reaction,
        InitiationKind::Activated,
        InitiationKind::Play,
    ];
    let mut i = 0;
    while i < kinds.len() {
        assert!(!applies(Check::Cost, kinds[i]) || applies(Check::Status, kinds[i]));
        i += 1;
    }
};

/// Whether `candidate` may initiate as `kind` — Appendix I's two preliminary
/// confirmations, restricted to the checks [`applies`] gives `kind`.
///
/// **The gate resolves the ability from the candidate's address itself**,
/// through the side-in-effect / grant funnel
/// ([`abilities_in_effect::resolve`]), so a side that has turned over or a
/// grant that has lapsed is refused by the same code whether the option is
/// being offered or resolved.
///
/// Pure over `&GameState`, which is what lets a reaction window re-ask it once
/// a sibling option has resolved.
///
/// The **change-state** check is [`evaluator::effect_can_change_state`],
/// conservative by construction; the **eligibility** condition is a play
/// restriction the card supplies where the engine can't derive one, such as an
/// opaque `Effect::Native` it can't introspect (Cover Up 01007's *"if
/// there are any clues on Cover Up"*, act 01109). No condition → eligible. An
/// unregistered native tag panics in [`evaluator::eval_condition`].
///
/// The **cost** check asks whether each printed cost can be paid in full
/// against the controller and the source, and for a Play whether the card's
/// resource cost can. Cost *modifiers* are not modelled.
///
/// Refuses with [`Refusal::SideNotInEffect`] when the address resolves to
/// no ability in effect.
pub(super) fn check(
    state: &GameState,
    reg: &CardRegistry,
    candidate: &ResolutionCandidate,
    kind: InitiationKind,
) -> Result<(), Refusal> {
    confirm(
        state,
        reg,
        candidate.controller,
        &candidate.code,
        kind,
        || {
            let ability = abilities_in_effect::resolve(
                state,
                reg,
                candidate.source,
                &candidate.code,
                &candidate.address,
            )
            .ok_or(Refusal::SideNotInEffect)?;
            restrictions_met(
                state,
                reg,
                &ability,
                candidate.source,
                candidate.controller,
                kind,
            )?;
            if applies(Check::UsageLimit, kind)
                && usage_exhausted(state, candidate, ability.usage_limit)
            {
                return Err(Refusal::UsageLimitReached);
            }
            Ok(ability)
        },
        |inv, ability| {
            if kind == InitiationKind::Play {
                play_cost_payable(reg, inv, &candidate.code)
            } else {
                if kind == InitiationKind::Reaction {
                    triggered_harm_cost(&candidate.code, ability)?;
                }
                ability_cost_payable(state, reg, inv, ability, candidate.source)
            }
        },
    )
}

/// Whether `controller` may play `code` — from hand, or from wherever a
/// permission lets them (Wendy's Amulet 01014): [`check`] as
/// [`InitiationKind::Play`] for the play validator, which names a card rather
/// than one of its abilities.
///
/// A Fast event offered in a reaction window names the `[reaction]` ability
/// whose timing it plays at, so it asks [`check`] with that address. A card
/// played from the turn menu or a player window has no such ability: what it
/// initiates is the card itself, so there is no address to resolve. The
/// change-state and eligibility checks read the effect the play resolves
/// instead — an event's `OnPlay` abilities, of which at least one must pass
/// (Working a Hunch 01037 at a 0-clue location is unplayable). An asset
/// changes the game state by entering play, so it passes them unasked. Every
/// other Play check — status, play-ban, uniqueness, cost — is the same code
/// [`check`] runs.
///
/// Refuses with [`Refusal::SideNotInEffect`] when the registry does not know
/// `code`, as [`check`] does for an address it cannot resolve.
pub(super) fn check_play(
    state: &GameState,
    reg: &CardRegistry,
    controller: InvestigatorId,
    code: &CardCode,
) -> Result<(), Refusal> {
    let kind = InitiationKind::Play;
    confirm(
        state,
        reg,
        controller,
        code,
        kind,
        || {
            let card_type = reg
                .metadata_for(code)
                .map(CardMetadata::card_type)
                .ok_or(Refusal::SideNotInEffect)?;
            if card_type != CardType::Event {
                return Ok(());
            }
            // The first refusal when no `OnPlay` effect passes; `NoStateChange`
            // when the event has none at all, since nothing would resolve.
            let mut refusal = None;
            let playable = reg
                .abilities_for(code)
                .unwrap_or_default()
                .iter()
                .filter_map(Ability::as_initiated)
                .filter(|ability| matches!(ability.trigger, Trigger::OnPlay))
                .any(|ability| {
                    restrictions_met(state, reg, ability, CandidateSource::Hand, controller, kind)
                        .map_err(|r| refusal.get_or_insert(r))
                        .is_ok()
                });
            if playable {
                Ok(())
            } else {
                Err(refusal.unwrap_or(Refusal::NoStateChange))
            }
        },
        |inv, ()| play_cost_payable(reg, inv, code),
    )
}

/// **The chain every check runs**, in Appendix I's order: status, then what is
/// being initiated — `subject`, which resolves it and runs its change-state,
/// eligibility and usage-limit checks — then the play-ban, then uniqueness,
/// then the cost. Each check runs only where [`applies`] gives it `kind`;
/// `subject` applies the table to its own checks.
///
/// `cost` is handed the seated controller and whatever `subject` resolved. It
/// is only called where the cost check applies, and every such kind gets the
/// status check too (asserted at compile time beside [`applies`]), so the
/// controller is always seated by then.
fn confirm<'s, T>(
    state: &'s GameState,
    reg: &CardRegistry,
    controller: InvestigatorId,
    code: &CardCode,
    kind: InitiationKind,
    subject: impl FnOnce() -> Result<T, Refusal>,
    cost: impl FnOnce(&'s Investigator, &T) -> Result<(), Cow<'static, str>>,
) -> Result<(), Refusal> {
    let seated = if applies(Check::Status, kind) {
        let inv = state.investigators.get(&controller);
        match inv.map(|inv| inv.status) {
            Some(Status::Active) => inv,
            status => {
                return Err(Refusal::NotActive {
                    investigator: controller,
                    status,
                })
            }
        }
    } else {
        None
    };
    let subject = subject()?;
    play_not_banned(state, reg, controller, code, kind)?;
    no_copy_in_play(state, reg, code, kind)?;
    if applies(Check::Cost, kind) {
        let inv = seated.unwrap_or_else(|| {
            unreachable!(
                "initiation: the cost check applies to {kind:?}, so the status check does too \
                 and has seated {controller:?}"
            )
        });
        cost(inv, &subject).map_err(Refusal::CostUnpayable)?;
    }
    Ok(())
}

/// The play-ban check: no constant "cannot play" forbids `controller` the
/// card type of `code`, when it applies to `kind`.
fn play_not_banned(
    state: &GameState,
    reg: &CardRegistry,
    controller: InvestigatorId,
    code: &CardCode,
    kind: InitiationKind,
) -> Result<(), Refusal> {
    if !applies(Check::PlayBan, kind) {
        return Ok(());
    }
    match reg.metadata_for(code).map(CardMetadata::card_type) {
        Some(card_type) if evaluator::play_is_prohibited(state, reg, controller, card_type) => {
            Err(Refusal::PlayBanned {
                investigator: controller,
                card_type,
            })
        }
        _ => Ok(()),
    }
}

/// The uniqueness check: if `code` is unique, no card with its title is in
/// play, when the check applies to `kind`. `glossary/Unique.md`: *"A player
/// cannot bring into play a unique card if a copy of that card (by title) is
/// already in play."*
///
/// In play is the whole [board walk](board::walk), whoever controls the card.
/// Only the card being played has to be unique: a copy is *"any other card that
/// shares the same title, regardless of cardtype, text, artwork, or any other
/// differing characteristics between the cards"* (`glossary/Copy.md`). The
/// asset the play would discard to make room still counts, because it leaves
/// play *"simultaneously with the new asset entering the slot"*
/// (`glossary/Slots.md`).
///
/// Only a play is checked. Not modelled: a unique card an effect puts into play
/// rather than plays, and the entry's other clause, *"If a unique encounter card
/// that shares a title with a unique player card would enter play, discard the
/// player card simultaneously as the encounter card enters play."*
fn no_copy_in_play(
    state: &GameState,
    reg: &CardRegistry,
    code: &CardCode,
    kind: InitiationKind,
) -> Result<(), Refusal> {
    if !applies(Check::Unique, kind) {
        return Ok(());
    }
    let Some(played) = reg.metadata_for(code).filter(|card| card.is_unique) else {
        return Ok(());
    };
    let copy_in_play = board::walk(state).iter().any(|card| {
        reg.metadata_for(card.code())
            .is_some_and(|in_play| in_play.name == played.name)
    });
    if copy_in_play {
        return Err(Refusal::CopyInPlay {
            title: played.name.clone(),
        });
    }
    Ok(())
}

/// The change-state and eligibility checks on an already-resolved `ability`.
fn restrictions_met(
    state: &GameState,
    reg: &CardRegistry,
    ability: &InitiatedAbility,
    source: CandidateSource,
    controller: InvestigatorId,
    kind: InitiationKind,
) -> Result<(), Refusal> {
    let ctx = EvalContext::for_controller_with_optional_source(controller, source.ability());
    if applies(Check::StateChange, kind)
        && !performs_an_action(ability)
        && !evaluator::effect_can_change_state(state, reg, &ctx, &ability.effect)
    {
        return Err(Refusal::NoStateChange);
    }
    if applies(Check::Eligibility, kind) {
        if let Some(eligibility) = &ability.eligibility {
            if !evaluator::eval_condition(state, reg, &ctx, eligibility) {
                return Err(Refusal::NotEligible);
            }
        }
    }
    Ok(())
}

/// Whether `ability` prints a bold action designator that performs an action
/// — every designator but **Parley**, which performs nothing.
///
/// Such an ability's substance is the action, not the residual effect printed
/// beside the bold word (`glossary/Ability.md`: *"Activating such an
/// ability **performs the designated action**"*), and every implemented one's
/// residual is empty, which [`evaluator::effect_can_change_state`] proves inert.
/// So the change-state question is asked of the **action** instead, by
/// `designator::can_perform` — no co-located enemy, no Fight; no revealed
/// location, no Investigate. That is a designator-target check, which ADR 0017
/// leaves with the activation path: `check_activate_ability` asks it before it
/// asks this gate. A Parley ability falls through to the residual, which is all
/// it has to change the game state with, and so does an **`AutomaticEvade`**
/// (Cunning Distraction 01078), whose residual is the evasion itself: with no
/// enemy at your location it has nothing to evade, and is not playable.
///
/// The designator is the ability's, whichever trigger reached it (see
/// [`ActionDesignator`]), so an event's designated `OnPlay` ability skips the
/// residual check too. Its action check is then the play path's to ask, as the
/// activation path asks it: `check_play_card` asks `designator::can_perform`
/// before this gate, so Blinding Light 01066's **Evade** with no enemy engaged
/// is refused there.
fn performs_an_action(ability: &InitiatedAbility) -> bool {
    matches!(
        &ability.designator,
        Some(designator) if !matches!(
            designator,
            ActionDesignator::Parley | ActionDesignator::AutomaticEvade
        )
    )
}

/// Whether the ability `candidate` names has used up its printed limit this
/// period **for `candidate`'s controller** — the triggering investigator, since
/// limits are player specific (`CardInPlay::ability_usage` cites the rule and
/// The Stranger 03047a's ruling). Only a printed ability on an in-play card instance carries a
/// counter: a granted ability has no printed index to key one by, and a
/// location, enemy, act or agenda has no instance to hold one. Neither
/// is counted out here, and the activation validator refuses either one that
/// prints a limit (ADR 0010). TODO(#829): a counter key for a granted ability.
/// TODO(#699): a state-level counter for the instance-less sources.
fn usage_exhausted(
    state: &GameState,
    candidate: &ResolutionCandidate,
    limit: Option<UsageLimit>,
) -> bool {
    let (Some(index), Some(source)) = (
        candidate.address.printed_index(),
        candidate.source.ability(),
    ) else {
        return false;
    };
    ability_source::source_card(state, source)
        .and_then(|card| {
            card.instance().map(|instance| {
                instance.is_usage_exhausted(
                    index,
                    candidate.controller,
                    limit,
                    UsageClock::of(state),
                )
            })
        })
        .unwrap_or(false)
}

/// Whether `inv` can pay every printed cost of initiating `ability` from
/// `source` in full.
fn ability_cost_payable(
    state: &GameState,
    reg: &CardRegistry,
    inv: &Investigator,
    ability: &InitiatedAbility,
    source: CandidateSource,
) -> Result<(), Cow<'static, str>> {
    if ability.costs.is_empty() {
        return Ok(());
    }
    let source = source
        .ability()
        .and_then(|source| ability_source::source_card(state, source));
    let exhausted = source.is_some_and(|card| card.exhausted());
    let uses = source.map(|card| card.uses()).unwrap_or_default();
    for cost in &ability.costs {
        abilities::check_cost_payable(reg, cost, inv, exhausted, &uses)?;
    }
    Ok(())
}

/// Refuse a triggered ability whose costs include
/// [`Cost::TakeHarm`](card_dsl::dsl::Cost::TakeHarm). [`initiate`] pays a
/// triggered ability's costs through the activation payer, whose `TakeHarm`
/// arm pays nothing: an activation deals the harm through the deal frame once
/// its other costs are paid, beneath which it parks a resolution that keeps no
/// trigger's event bindings. No Core or Dunwich triggered ability prints one,
/// so it is refused rather than built. TODO(#1081): build it. The park it needs
/// is the
/// hand-discard cost's — the bound effect pushed first, the cost on top
/// ([`initiate`], `hand_discard_cost::park`).
fn triggered_harm_cost(
    code: &CardCode,
    ability: &InitiatedAbility,
) -> Result<(), Cow<'static, str>> {
    if ability
        .costs
        .iter()
        .any(|cost| matches!(cost, Cost::TakeHarm { .. }))
    {
        // TODO(#1081): Cost::TakeHarm on a triggered ability needs its harm
        // dealt through the deal frame with the trigger's bindings kept.
        return Err(format!(
            "{code}'s Cost::TakeHarm on a triggered ability is not supported yet; it is \
             supported only on an activated ability"
        )
        .into());
    }
    Ok(())
}

/// Playing a card is paying its resource cost in full (RR p.22, Initiation
/// Sequence — the cost must be established as payable before initiation, and is
/// then paid before attacks of opportunity resolve). Returns the reject reason
/// when `inv` cannot pay `code`'s printed cost. A 0-cost card is always
/// affordable.
///
/// The two costs that are not a number reject for **different reasons**, and
/// [`CardMetadata::play_cost`](card_dsl::card_data::CardMetadata::play_cost) —
/// which owns the description of how each one is encoded — is what tells them
/// apart.
///
/// - **`None` — a `"–"` cost, which includes every permanent.** Rejected
///   **permanently**, not pending a model: per the official FAQ, *"Cards with
///   a cost of '–' have no cost that can be paid, and therefore cannot be
///   played. … (Cards that put it directly into play bypassing its cost would
///   be able to put it into play, however.)"*
///   (`data/official-faq/Frequently_Asked_Questions.md`.) This is live in the
///   corpus — The Necronomicon 01009 and every Dunwich permanent — and the
///   rejection is the final behaviour. Putting such a card into play without
///   playing it is a different path and does not come through here.
/// - **`Some(n)` with `n < 0` — an X cost.** Genuinely **not yet modeled**
///   (TODO(#577): model the X cost): X needs a player-chosen amount the play path
///   has no channel for. Rejected loudly, because the alternative is worse
///   than a reject — `u8::try_from(-2).unwrap_or(0)` would make the card
///   *free*, both here and at `pay_play_cost`. Jenny's Twin .45s 02010 is
///   in the compiled corpus, so this arm is reachable the moment an X-cost
///   card gets an implementation.
///
/// `Ok` for a card with no metadata — the unknown-code validation paths
/// the engine's own unit tests exercise.
fn play_cost_payable(
    reg: &CardRegistry,
    inv: &Investigator,
    code: &CardCode,
) -> Result<(), Cow<'static, str>> {
    let Some(meta) = reg.metadata_for(code) else {
        return Ok(());
    };
    let cost = payable_play_cost(meta.play_cost(), code)?;
    if inv.resources < cost {
        return Err(format!(
            "PlayCard: playing {code} costs {cost} resource(s); {investigator:?} has {resources}",
            investigator = inv.id,
            resources = inv.resources,
        )
        .into());
    }
    Ok(())
}

/// Classify a printed play cost into a payable number of resources, or the
/// reason it has none. The three shapes and why they differ are spelled out on
/// [`play_cost_payable`]; this is the arm split on its own so it can be tested
/// without a registry.
fn payable_play_cost(play_cost: Option<i8>, code: &CardCode) -> Result<u8, Cow<'static, str>> {
    match play_cost {
        // A negative cost is ArkhamDB's X sentinel, never a real price;
        // `u8::try_from` would silently make it free, so it rejects here.
        // TODO(#577): an X cost needs a player-chosen amount.
        Some(cost) => u8::try_from(cost).map_err(|_| {
            Cow::from(format!(
                "PlayCard: {code} has an X cost, which is not yet modeled: X needs a \
                 player-chosen amount."
            ))
        }),
        None => Err(format!(
            "PlayCard: {code} has a printed cost of \"–\", so it has no cost \
             that can be paid and cannot be played."
        )
        .into()),
    }
}

/// Record one initiation of the ability `candidate` names against its
/// `usage_limit` — Appendix I step 3, *"The card commences being played, or the
/// effects of the ability attempt to initiate."* Called before the effect is
/// pushed, so a use whose effects are then cancelled still counts: *"If the
/// effects of a card or ability with a limit or maximum are canceled, it is
/// still counted against the limit/maximum, because the ability has been
/// initiated."* (`data/rules-reference/rules/glossary/Limits_and_Maximums.md`).
///
/// `None` for `usage_limit` (no printed *"Limit X per \[period\]"*) records
/// nothing.
///
/// The counter is `CardInPlay::ability_usage`, per instance, keyed by printed
/// index and recorded against `candidate.controller` (limits are player
/// specific), so this resolves the instance **wherever it sits on the
/// board** — the same lookup `usage_exhausted` reads through
/// (`ability_source::source_card`, over [`board::find_instance`]). That covers
/// the controller's investigator card (Roland Banks 01001's seated `[reaction]`), cards in play and threat
/// area, and the sources an activation reaches without controlling them: a
/// co-located threat area, a location's attachments. A granted ability
/// has no printed index, so nothing is recorded for one (TODO(#829): a counter
/// key for it).
///
/// **A limit on a source with no card instance is refused before it can reach
/// here.** A location, enemy, act or agenda has nowhere to record a use, so
/// `reject_untrackable_usage_limit` rejects the activation-side case at
/// validation, no corpus card prints such a forced or reaction ability, and one
/// reaching here is an invariant violation. TODO(#699): the state-level counter
/// the Dunwich locations need, which lifts both.
pub(super) fn record_initiation(
    state: &mut GameState,
    candidate: &ResolutionCandidate,
    usage_limit: Option<UsageLimit>,
) {
    let Some(usage_limit) = usage_limit else {
        return;
    };
    let now = UsageClock::of(state);
    match candidate.source.ability() {
        Some(AbilitySource::InPlay(instance_id)) => {
            let (card, _) = board::find_instance_mut(state, instance_id).unwrap_or_else(|| {
                unreachable!(
                    "record_initiation: instance {instance_id:?} vanished from play while \
                     its ability was initiating; state-corruption invariant violation \
                     (candidate {candidate:?})"
                )
            });
            if let Some(index) = candidate.address.printed_index() {
                card.bump_ability_usage(index, candidate.controller, usage_limit.period, now);
            }
        }
        // Listed kind by kind rather than wildcarded: a sixth `AbilitySource`
        // kind *that carries an instance* must break this build rather than
        // reach a panic at runtime.
        Some(
            AbilitySource::Location(_)
            | AbilitySource::Enemy(_)
            | AbilitySource::Act
            | AbilitySource::Agenda,
        )
        | None => {
            unreachable!(
                "record_initiation: a usage-limited candidate must be an in-play instance \
                 (a played card, and an ability source with no card instance behind it — a \
                 location, an enemy, the act, the agenda — have nowhere to record uses); \
                 candidate {candidate:?}"
            )
        }
    }
}

/// **Fire** the triggered ability `candidate` names, at the timing point
/// `event` — the one firing path for every forced and reaction ability: a lone
/// forced hit, an ability picked from an ordered forced run, and a
/// reaction a player picks from a window. Four steps:
///
/// 1. resolve the ability at its address through the side-in-effect / grant
///    funnel ([`abilities_in_effect::resolve`]);
/// 2. record the initiation ([`record_initiation`], Appendix I step 3 — before
///    the effect is pushed, so a use whose effects are cancelled still counts);
/// 3. pay its costs, where `kind` is one [`applies`] the cost check to —
///    every kind but Forced, which is neither checked nor paid. Appendix I
///    step 2: *"Pay the cost(s)."* Paid through the payer activations use
///    (`abilities::pay_activation_costs`), so Pickpocketing 01046's *"exhaust
///    Pickpocketing"* is the same exhaust as Burglary 01045's. Paid after the
///    use is recorded rather than before, as an activation pays them: a cost
///    that takes the source out of play takes its use counter with it, and
///    within one `apply` nothing reads the counter in between;
/// 4. bind what `event` supplies and push the effect for the `drive` loop
///    ([`push_bound_effect`]).
///
/// A [`Cost::DiscardCardFromHand`](card_dsl::dsl::Cost::DiscardCardFromHand)
/// needs a choice, so step 3 cannot pay it inline: once step 4 has pushed the
/// bound effect, its choice frame is parked on top (`hand_discard_cost::park`).
/// The stack is LIFO, so the cost is still paid before the effect
/// resolves, and the effect resolves with the bindings it was pushed with.
///
/// A [`Cost::TakeHarm`](card_dsl::dsl::Cost::TakeHarm) is never paid here:
/// the gate refuses a triggered ability carrying one (`triggered_harm_cost`).
///
/// Step 2 applies to forced abilities exactly as to reactions.
/// `glossary/Limits_and_Maximums.md`: *"Each instance of an ability with such
/// a limit may be initiated X times during the designated period."* — with no
/// exception for forced abilities, which `glossary/Ability.md` says *"initiate
/// and interact with the game state automatically at a specified timing
/// point."*
///
/// Returns the pushed effect, so the lone forced path can decide whether it
/// warrants a forced acknowledge. Refuses with [`Refusal::SideNotInEffect`],
/// having changed nothing, when no ability resolves at the address, and with
/// [`Refusal::CostUnpayable`] when a cost cannot be paid after all — which the
/// gate the caller asked first rules out, so the apply's rollback is
/// what undoes the use recorded before it.
///
/// **Not the activation path.** An activated ability runs the effect it
/// snapshotted before paying its costs (a cost may discard the source), has no
/// timing event to bind from, and records its own use. A Fast event from hand
/// is not fired here either: it is *played*, and shares only the bind-and-push
/// tail.
pub(super) fn initiate(
    cx: &mut Cx,
    candidate: &ResolutionCandidate,
    event: &TimingEvent,
    kind: InitiationKind,
) -> Result<Effect, Refusal> {
    let ability = abilities_in_effect::resolve(
        cx.state,
        cx.cards,
        candidate.source,
        &candidate.code,
        &candidate.address,
    )
    .ok_or(Refusal::SideNotInEffect)?;
    // The source rides along as an `AbilitySource`, so an effect that refers to
    // itself (`DiscardSelf`) finds the firing card, and an effect-internal
    // `ChooseOne` anchors its options to it — including the act's and agenda's
    // reverses, which have no card instance.
    let ctx = EvalContext::for_controller_with_optional_source(
        candidate.controller,
        candidate.source.ability(),
    )
    .with_ability_origin(candidate.code.clone(), &candidate.address);
    record_initiation(cx.state, candidate, ability.usage_limit);
    if applies(Check::Cost, kind) && !ability.costs.is_empty() {
        let source = candidate.source.ability().unwrap_or_else(|| {
            unreachable!(
                "initiate: {kind:?} pays costs, and only a hand candidate has no ability \
                 source — which is played, or fired as a forced ability (candidate {candidate:?})"
            )
        });
        abilities::pay_activation_costs(
            cx,
            candidate.controller,
            source,
            &candidate.code,
            &ability.costs,
        )
        .map_err(Refusal::CostUnpayable)?;
    }
    push_bound_effect(cx, &ability.effect, ctx, event);
    if applies(Check::Cost, kind) {
        hand_discard_cost::park(cx, candidate.controller, &candidate.code, &ability.costs);
    }
    Ok(ability.effect)
}

/// Bind what `event` supplies into `ctx`, then push `effect` for the `drive`
/// loop — the tail [`initiate`] shares with a Fast event played from a
/// reaction window, so an effect naming *"that enemy"* or *"that many"* gets the
/// same binding however it was reached.
///
/// - An enemy attack's damage assignment binds the **attacking enemy** — Guard
///   Dog 01021's retaliate names it.
/// - A clue discovery binds the **capped** count. `discover_clue` caps at the
///   location's clues before emitting, so *"that many"* (Cover Up 01007)
///   is what would actually have been discovered, not what was requested.
pub(super) fn push_bound_effect(
    cx: &mut Cx,
    effect: &Effect,
    mut ctx: EvalContext,
    event: &TimingEvent,
) {
    match event {
        TimingEvent::DamageDealt { deal } => {
            if let DamageSource::EnemyAttack { enemy } = deal.source {
                ctx.set_attacking_enemy(enemy);
            }
        }
        TimingEvent::DiscoverClues { count, .. } => ctx.set_clue_discovery_count(*count),
        _ => {}
    }
    evaluator::push_effect(cx, effect, ctx);
}

#[cfg(test)]
mod tests;
