//! Defeat: the one place enemies and investigators are defeated, whoever else
//! the same moment defeats.

use crate::engine::dispatch::emit::{self, TimingEvent};
use crate::engine::dispatch::{combat, elimination};
use crate::engine::Cx;
use crate::state::{EliminationCause, EnemyId, InvestigatorId};

/// Everyone one moment defeats.
///
/// The [`Default`] is nobody, so a caller names only what its moment defeats.
#[derive(Debug, Default)]
pub(super) struct Defeats {
    /// The enemies, in the order they are to leave play. Each is in play.
    pub(super) enemies: Vec<EnemyId>,
    /// Who is credited with defeating the enemies, if anyone: the *"you"* of
    /// *"after you defeat an enemy"*.
    pub(super) by: Option<InvestigatorId>,
    /// The investigators, each with what defeats them. One who is no longer
    /// `Active` is not defeated again.
    pub(super) investigators: Vec<(InvestigatorId, EliminationCause)>,
}

/// Defeat everyone in `defeats` together: the whole of one deal's defeats, of
/// one card ability's, or of a single enemy's or investigator's.
///
/// `glossary/Priority_of_Simultaneous_Resolution.md`: *"the effect resolves
/// simultaneously upon all affected entities."* What has to be written one
/// after another is ordered so that nothing can tell:
///
/// 1. **The enemies leave play**, so no investigator's elimination frees one
///    that is itself defeated to engage a survivor.
/// 2. **Their defeat is queued once, for all of them.** The sequence waits
///    beneath everything the eliminations push, so its *"after"* cell finds the
///    whole moment over: one reaction window, which offers nothing to an
///    investigator the same moment defeated.
/// 3. **The investigators are eliminated**, every one of them out of the game
///    before the first one's steps run ([`elimination::eliminate`]).
///
/// The emit only queues (ADR 0003), and the eliminations may leave a frame
/// above it. Nothing here waits for either, so call this in tail position, or
/// follow it only with work that is part of the same moment, as a deal's sweep
/// of its overflowed assets is.
pub(super) fn defeat_together(cx: &mut Cx, defeats: Defeats) {
    let Defeats {
        enemies,
        by,
        investigators,
    } = defeats;
    let defeated: Vec<_> = enemies
        .into_iter()
        .map(|enemy| (enemy, combat::remove_defeated_enemy(cx, enemy, by)))
        .collect();
    if !defeated.is_empty() {
        emit::queue_event(
            cx,
            &TimingEvent::EnemyDefeated {
                enemies: defeated,
                by,
            },
        );
    }
    elimination::eliminate(cx, &investigators);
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
                .map(|id| (id, EliminationCause::CardAbility))
                .collect(),
            ..Defeats::default()
        },
    );
}
