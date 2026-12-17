//! Engagement's read API: the one place that answers "who is engaged with
//! whom".
//!
//! Four reads answer the four questions callers ask:
//! [`enemies_engaged_with`](GameState::enemies_engaged_with) (which enemies are
//! engaged with an investigator), [`engaged_investigator`](GameState::engaged_investigator)
//! (who an enemy is engaged with), [`is_engaged_with`](GameState::is_engaged_with)
//! (whether one enemy is engaged with one investigator) and
//! [`is_engaged`](GameState::is_engaged) (whether an enemy is engaged at all).
//! An enemy id that isn't in state answers "not engaged".
//!
//! The write half is [`crate::engine::dispatch::engagement`]: its exits are the
//! only production code that changes an engagement, and they log
//! `EnemyEngaged` / `EnemyDisengaged` beside each write. They write through
//! [`set_engaged_with`](GameState::set_engaged_with), the raw write here, which
//! logs nothing.
//!
//! Stored engagement is a threat-area placement, `glossary/Enemy_Engagement.md`:
//! *"it is either engaged with an investigator (and placed in that
//! investigator's threat area), or it is unengaged and at a location"*. Every
//! read answers from that stored engagement only.

use crate::state::{Enemy, EnemyId, GameState, InvestigatorId};

impl GameState {
    /// Enemies engaged with `investigator`, in ascending [`EnemyId`] order
    /// (`BTreeMap` iteration), so callers that compare or index replay
    /// deterministically.
    ///
    /// TODO(#652): **Massive** enemies are "considered" engaged with every
    /// investigator at their location, so they belong in this iterator — the
    /// keyword is unparsed corpus-wide today, so they are absent here and any
    /// caller inherits that gap.
    pub fn enemies_engaged_with(
        &self,
        investigator: InvestigatorId,
    ) -> impl Iterator<Item = (EnemyId, &Enemy)> {
        self.enemies
            .iter()
            .filter(move |(_, e)| e.engaged_with == Some(investigator))
            .map(|(id, e)| (*id, e))
    }

    /// The investigator `enemy` is engaged with, or `None` for an unengaged
    /// enemy or one not in state.
    #[must_use]
    pub fn engaged_investigator(&self, enemy: EnemyId) -> Option<InvestigatorId> {
        self.enemies.get(&enemy).and_then(|e| e.engaged_with)
    }

    /// Whether `enemy` is engaged with `investigator`. False for an enemy not
    /// in state.
    #[must_use]
    pub fn is_engaged_with(&self, enemy: EnemyId, investigator: InvestigatorId) -> bool {
        self.engaged_investigator(enemy) == Some(investigator)
    }

    /// Whether `enemy` is engaged with any investigator. False for an enemy
    /// not in state.
    #[must_use]
    pub fn is_engaged(&self, enemy: EnemyId) -> bool {
        self.engaged_investigator(enemy).is_some()
    }

    /// Store `investigator` as `enemy`'s engagement, returning the one it
    /// replaces. Logs nothing: the event-logging exits in
    /// [`crate::engine::dispatch::engagement`] are the production callers, and
    /// fixtures that seed engagement on a live state
    /// ([`seed_engagement`](crate::test_support::seed_engagement)) are the
    /// others.
    ///
    /// # Panics
    ///
    /// If `enemy` is not in state: a caller names an enemy it has just found
    /// there, so a missing one is a state-corruption invariant violation.
    pub(crate) fn set_engaged_with(
        &mut self,
        enemy: EnemyId,
        investigator: Option<InvestigatorId>,
    ) -> Option<InvestigatorId> {
        let stored = self.enemies.get_mut(&enemy).unwrap_or_else(|| {
            unreachable!(
                "set_engaged_with: enemy {enemy:?} is not in state.enemies; \
                 this is a state-corruption invariant violation"
            )
        });
        std::mem::replace(&mut stored.engaged_with, investigator)
    }
}

#[cfg(test)]
mod tests;
