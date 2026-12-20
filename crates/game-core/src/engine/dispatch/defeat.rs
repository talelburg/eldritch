//! Defeat: the one place enemies, investigators and assets are defeated, whoever
//! else the same moment defeats.

use crate::engine::board::{self, Placement};
use crate::engine::dispatch::emit::{self, TimingEvent};
use crate::engine::dispatch::{combat, elimination};
use crate::engine::Cx;
use crate::state::{
    Continuation, Defeats, EffectBaseFrame, EliminationCause, EmitEventFrame, EmitStep, GameState,
    InvestigatorElimination, InvestigatorId, Status,
};

/// Defeat everyone in `defeats` together: the whole of one deal's defeats, of
/// one card ability's, or of a single enemy's, investigator's or asset's.
///
/// **An enemy's defeat is a triggering condition, and the whole moment is its
/// resolve step.** So with an enemy among them this only announces
/// [`TimingEvent::EnemyDefeated`], carrying everyone. *"When … is defeated"*
/// abilities resolve next, with everyone still there, and then
/// [`resolve_defeats`] takes them all out (ADR 0008). With no enemy among them
/// there is nothing to announce, and everyone is out before this returns, save
/// what an elimination leaves waiting ([`elimination::eliminate`]).
///
/// **Nobody is defeated twice.** Someone whose defeat has been announced and not
/// yet resolved is dropped here, whatever would defeat them now: who is
/// defeated, and by what, was fixed when the first harm landed. Anyone else this
/// moment defeats goes in it, before the one it interrupts resolves.
///
/// The emit only queues (ADR 0003), and an elimination may leave a frame, so
/// call this in tail position.
pub(super) fn defeat_together(cx: &mut Cx, mut defeats: Defeats) {
    drop_pending(cx.state, &mut defeats);
    if defeats.enemies.is_empty() {
        resolve_defeats(cx, &defeats);
        return;
    }
    emit::queue_event(cx, &TimingEvent::EnemyDefeated { defeats });
}

/// The defeats an [`EnemyDefeated`](TimingEvent::EnemyDefeated) on the stack has
/// announced and not yet resolved.
fn pending_defeats(state: &GameState) -> impl Iterator<Item = &Defeats> {
    state.continuations.iter().filter_map(|frame| match frame {
        Continuation::EmitEvent(EmitEventFrame {
            event: TimingEvent::EnemyDefeated { defeats },
            step: EmitStep::When | EmitStep::ResolveCondition,
            ..
        }) => Some(defeats),
        _ => None,
    })
}

/// Drop from `defeats` everyone whose defeat is [pending](pending_defeats).
fn drop_pending(state: &GameState, defeats: &mut Defeats) {
    for pending in pending_defeats(state) {
        defeats
            .enemies
            .retain(|dropped| !pending.enemies.iter().any(|p| p.enemy == dropped.enemy));
        defeats.investigators.retain(|dropped| {
            !pending
                .investigators
                .iter()
                .any(|p| p.investigator == dropped.investigator)
        });
        defeats.assets.retain(|id| !pending.assets.contains(id));
    }
}

/// Whether `investigator`'s own defeat is [pending](pending_defeats): they are
/// still `Active`, and are out of the game once the moment that announced it
/// resolves.
pub(super) fn investigator_defeat_is_pending(
    state: &GameState,
    investigator: InvestigatorId,
) -> bool {
    pending_defeats(state)
        .flat_map(|pending| &pending.investigators)
        .any(|pending| pending.investigator == investigator)
}

/// Whether an enemy's defeat has been announced and its `at` cell, where an
/// objective such as act 01110's fires, has not resolved: its coordinator is on
/// the stack, or parked on an effect until that effect has resolved (ADR 0021).
pub(super) fn enemy_defeat_is_pending(state: &GameState) -> bool {
    let pending =
        |frame: &EmitEventFrame| frame.event.is_enemy_defeat() && frame.step != EmitStep::After;
    state.continuations.iter().any(|frame| match frame {
        Continuation::EmitEvent(frame) => pending(frame),
        Continuation::EffectBase(EffectBaseFrame { parked }) => parked.iter().any(pending),
        _ => false,
    })
}

/// Take everyone in `defeats` out at one moment: the whole of a moment with no
/// enemy in it, and the resolve step of [`TimingEvent::EnemyDefeated`].
///
/// `glossary/Priority_of_Simultaneous_Resolution.md`: *"the effect resolves
/// simultaneously upon all affected entities."* What has to be written one
/// after another is ordered so that nothing can tell:
///
/// 1. **The enemies leave play**, so no investigator's elimination frees one
///    that is itself defeated to engage a survivor.
/// 2. **The investigators are eliminated**, every one of them out of the game
///    before the first one's steps run ([`elimination::eliminate`]).
/// 3. **The assets of those still in the game are discarded.** An eliminated
///    investigator's are elimination's to remove (`glossary/Elimination.md`:
///    *"The cards he or she controls in play … are removed from the game."*).
///    The test is the controller's [`Status`], not whether the asset has gone:
///    an elimination that something interrupts (Cover Up 01007's step-0 ability)
///    leaves the cards in play for now.
pub(super) fn resolve_defeats(cx: &mut Cx, defeats: &Defeats) {
    for defeated in &defeats.enemies {
        combat::remove_defeated_enemy(cx, defeated.enemy, defeats.by);
    }
    elimination::eliminate(cx, &defeats.investigators);
    for &asset in &defeats.assets {
        let defeated = match board::find_instance(cx.state, asset) {
            None => false,
            Some((_, Placement::PlayArea(controller))) => {
                cx.state.investigators[&controller].status == Status::Active
            }
            Some(_) => true,
        };
        if defeated {
            combat::defeat_asset(cx, asset);
        }
    }
}

/// Defeat `investigators` together by a card ability, with no damage or horror
/// threshold involved — `glossary/Defeat.md`: *"An investigator might also be
/// defeated by a card ability."* A card-local native reaches it as
/// [`NativeCx::defeat_investigators`](crate::engine::NativeCx::defeat_investigators).
///
/// The non-numeric counterpart of [`deal_harm`](combat::deal_harm): harm
/// is distributed because damage and horror can be absorbed, and a card-ability
/// defeat cannot be.
pub(in crate::engine) fn defeat_by_card_ability(
    cx: &mut Cx,
    investigators: impl IntoIterator<Item = InvestigatorId>,
) {
    defeat_together(
        cx,
        Defeats {
            investigators: investigators
                .into_iter()
                .map(|investigator| InvestigatorElimination {
                    investigator,
                    cause: EliminationCause::CardAbility,
                })
                .collect(),
            ..Defeats::default()
        },
    );
}
