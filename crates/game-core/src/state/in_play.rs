//! What a card has only while it is in play, kept the same way for every kind
//! of card.

use std::collections::BTreeMap;

use card_dsl::dsl::{LimitScope, UsageLimit, UsagePeriod};
use serde::{Deserialize, Serialize};

use crate::state::{GameState, InvestigatorId, Phase, SkillTestId};

/// What a card has only while it is in play: the limits used on it and the doom
/// on it.
///
/// Every kind of card in play holds one:
/// [`CardInPlay`](crate::state::CardInPlay), [`Enemy`](crate::state::Enemy),
/// [`Location`](crate::state::Location), [`Act`](crate::state::Act) and
/// [`Agenda`](crate::state::Agenda). It is part of the card's own record, so it
/// leaves play with the card. The rules ask that of a card's tokens
/// (`glossary/Leaves_Play.md`: *"All tokens on the card are returned to the token
/// pool."*) and of a limit:
/// `glossary/Limits_and_Maximums.md`, *"If a card leaves play and re-enters play
/// during the same period, the card is considered to be bringing a new instance
/// of the ability to the game."* A new act or agenda is a different card, so it
/// starts with nothing used and no doom.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct InPlayState {
    /// How often each ability with a "Limit X per \[period\]" has been
    /// initiated. The key is the ability's printed index on the card; the value
    /// maps each investigator who has triggered it to their
    /// [`AbilityUsageRecord`].
    ///
    /// **Recorded per triggering investigator, whatever the limit's scope.** The
    /// [`LimitScope`] is applied on read
    /// ([`is_usage_exhausted`](Self::is_usage_exhausted)).
    ///
    /// A location's two sides share an index space, so a limit on its back would
    /// share its count with the front ability at the same index. No location in
    /// the snapshot prints a limit on its back.
    ///
    /// Reset is **lazy**: a record whose clock is outside the period containing
    /// the current [`UsageClock`] counts as 0, and is overwritten on the next
    /// use, so no period-end hook is needed.
    ///
    /// Empty for a card none of whose limits has been used. Required on the
    /// wire.
    pub ability_usage: BTreeMap<u8, BTreeMap<InvestigatorId, AbilityUsageRecord>>,
    /// The doom on the card. It counts toward the agenda's threshold, whichever
    /// kind of card it is on, through
    /// [`board::doom_in_play`](crate::engine::board::doom_in_play).
    /// `glossary/Doom.md`: *"Doom on cards other than the agenda (such as
    /// enemies, allies, locations, etc.) counts towards the amount of doom in
    /// play."*
    ///
    /// Required on the wire.
    pub doom: u8,
}

impl InPlayState {
    /// Whether `investigator` may no longer initiate the ability at
    /// `ability_index`, because `limit` is used up for the period containing
    /// the clock reading `now`. `None` for `limit` (the ability prints none) is
    /// never used up.
    ///
    /// `glossary/Limits_and_Maximums.md`: *"Unless stated otherwise, limits are
    /// player specific."*, so a [`Player`](LimitScope::Player) limit reads
    /// `investigator`'s own record. The Stranger's ruling
    /// (<https://arkhamdb.com/card/03047a>) applies that to a period limit:
    /// *"Limit once per round is player-specific, so another investigator will
    /// trigger the ability even if you have already triggered it this round."*
    /// A [`Group`](LimitScope::Group) limit *"applies to the entire group of
    /// investigators"*, so it adds up everyone's, an eliminated investigator's
    /// included.
    #[must_use]
    pub fn is_usage_exhausted(
        &self,
        ability_index: u8,
        investigator: InvestigatorId,
        limit: Option<UsageLimit>,
        now: UsageClock,
    ) -> bool {
        let Some(limit) = limit else {
            return false;
        };
        let used: u32 = self
            .ability_usage
            .get(&ability_index)
            .into_iter()
            .flatten()
            .filter(|(user, _)| match limit.scope {
                LimitScope::Player => **user == investigator,
                LimitScope::Group => true,
            })
            .filter(|(_, record)| record.clock.same_period(limit.period, now))
            .map(|(_, record)| u32::from(record.count))
            .sum();
        used >= u32::from(limit.count)
    }

    /// Record one use of the ability at `ability_index` by `investigator` in
    /// the `period` containing the clock reading `now`, starting their count
    /// again if their record is from an earlier period.
    pub fn bump_ability_usage(
        &mut self,
        ability_index: u8,
        investigator: InvestigatorId,
        period: UsagePeriod,
        now: UsageClock,
    ) {
        let record = self
            .ability_usage
            .entry(ability_index)
            .or_default()
            .entry(investigator)
            .or_insert(AbilityUsageRecord::new(now, 0));
        if !record.clock.same_period(period, now) {
            record.count = 0;
        }
        record.clock = now;
        record.count = record.count.saturating_add(1);
    }
}

/// A reading of the clock a [`UsagePeriod`] is measured on.
///
/// It reads the [`GameState::round`](crate::state::GameState::round), the
/// [`GameState::phase`](crate::state::GameState::phase), and whose turn it is
/// ([`GameState::active_investigator`](crate::state::GameState::active_investigator)).
///
/// The turn is the active investigator rather than a turn counter: each
/// investigator takes one turn per Investigation phase, so round, phase and
/// investigator together name the turn. Outside the Investigation phase the
/// engine clears the active investigator, so `turn` is `None` there.
///
/// `skill_test` is the [`SkillTestId`] of the test in flight, `None` outside
/// one: ids are never reused, so a new test is a new period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct UsageClock {
    pub round: u32,
    pub phase: Phase,
    pub turn: Option<InvestigatorId>,
    pub skill_test: Option<SkillTestId>,
}

impl UsageClock {
    /// A clock reading outside any skill test. `#[non_exhaustive]`, so
    /// construct it through here; [`during_test`](Self::during_test) adds the
    /// test.
    #[must_use]
    pub fn new(round: u32, phase: Phase, turn: Option<InvestigatorId>) -> Self {
        Self {
            round,
            phase,
            turn,
            skill_test: None,
        }
    }

    /// This reading, taken while the skill test `test` is in flight.
    #[must_use]
    pub fn during_test(self, test: SkillTestId) -> Self {
        Self {
            skill_test: Some(test),
            ..self
        }
    }

    /// The clock as `state` reads now.
    #[must_use]
    pub fn of(state: &GameState) -> Self {
        Self {
            skill_test: state.current_skill_test().map(|test| test.id),
            ..Self::new(state.round, state.phase, state.active_investigator)
        }
    }

    /// Whether `self` and `now` fall in the same `period`. A `Round` period
    /// ignores the phase, so a round limit does not reset at a phase change; a
    /// `Phase` period needs both to match, since the same phase recurs every
    /// round; a `Turn` period also needs the same investigator's turn. A
    /// `SkillTest` period reads the test alone, and no other period reads it,
    /// so a new test resets no round, phase or turn limit. A `Game` period
    /// reads nothing: the whole game is one period.
    fn same_period(self, period: UsagePeriod, now: Self) -> bool {
        match period {
            UsagePeriod::Round => self.round == now.round,
            UsagePeriod::Phase => self.round == now.round && self.phase == now.phase,
            UsagePeriod::Turn => {
                self.round == now.round && self.phase == now.phase && self.turn == now.turn
            }
            UsagePeriod::SkillTest => self.skill_test == now.skill_test,
            UsagePeriod::Game => true,
        }
    }
}

/// One investigator's firing record of one ability, for "Limit X per
/// \[period\]" tracking.
///
/// Each triggering investigator has a record of their own, keyed by their id
/// in [`InPlayState::ability_usage`]. `clock` is the [`UsageClock`] reading at
/// last fire — the clock every [`UsagePeriod`] reads its part of. `count` is the number of
/// fires during the period that clock reading falls in (compared against the
/// ability's [`UsageLimit::count`](card_dsl::dsl::UsageLimit::count) to gate
/// further fires).
///
/// The two keys are separate. Whose record it is (the map key) answers *who
/// triggered it*;
/// the clock's `turn` answers *whose turn it was*, which is what tells one
/// [`UsagePeriod::Turn`] from the next. They differ when an investigator
/// triggers an ability during someone else's turn.
///
/// The record stores the whole clock whatever the ability's period, so its
/// shape does not vary by limit; the period is applied when the record is read
/// or bumped.
///
/// `#[non_exhaustive]`, so construct it through [`AbilityUsageRecord::new`]
/// from outside the crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AbilityUsageRecord {
    pub clock: UsageClock,
    pub count: u8,
}

impl AbilityUsageRecord {
    /// Construct a usage record. The fields are `pub`, but the struct
    /// is `#[non_exhaustive]` so downstream code (tests, future
    /// scenario modules) must go through this constructor.
    #[must_use]
    pub fn new(clock: UsageClock, count: u8) -> Self {
        Self { clock, count }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support;

    /// The investigator triggering the ability in these tests.
    const ME: InvestigatorId = InvestigatorId(1);

    /// The clock at `round` and `phase`, outside any investigator's turn.
    fn at(round: u32, phase: Phase) -> UsageClock {
        UsageClock::new(round, phase, None)
    }

    /// Both fields are required on the wire: a payload missing one fails loudly
    /// rather than silently defaulting.
    #[test]
    fn omitting_any_required_field_is_rejected() {
        let full = serde_json::to_value(InPlayState::default()).expect("serialize");
        serde_json::from_value::<InPlayState>(full.clone()).expect("full object deserializes");
        for field in ["ability_usage", "doom"] {
            let mut v = full.clone();
            v.as_object_mut()
                .expect("the record serializes to a JSON object")
                .remove(field)
                .unwrap_or_else(|| panic!("`{field}` should be present in the serialized form"));
            assert!(
                serde_json::from_value::<InPlayState>(v).is_err(),
                "omitting `{field}` must be rejected, not defaulted"
            );
        }
    }

    #[test]
    fn new_investigator_card_has_empty_ability_usage() {
        let inv = test_support::test_investigator(1);
        assert!(inv.investigator_card.in_play.ability_usage.is_empty());
    }

    #[test]
    fn usage_exhausts_after_limit_within_a_round_and_resets_across_rounds() {
        let mut card = InPlayState::default();
        let limit = Some(UsageLimit {
            count: 1,
            period: UsagePeriod::Round,
            scope: LimitScope::Player,
        });
        // Ability 0, round 5: not yet fired → not exhausted.
        assert!(!card.is_usage_exhausted(0, ME, limit, at(5, Phase::Investigation)));
        // Fire once in round 5 → now exhausted in round 5.
        card.bump_ability_usage(0, ME, UsagePeriod::Round, at(5, Phase::Investigation));
        assert!(card.is_usage_exhausted(0, ME, limit, at(5, Phase::Investigation)));
        assert_eq!(
            card.ability_usage.get(&0),
            Some(&BTreeMap::from([(
                ME,
                AbilityUsageRecord::new(at(5, Phase::Investigation), 1)
            )]))
        );
        // A later phase of the same round is the same round: still exhausted.
        assert!(card.is_usage_exhausted(0, ME, limit, at(5, Phase::Enemy)));
        // Round 6: lazy reset → not exhausted (stored record is stale).
        assert!(!card.is_usage_exhausted(0, ME, limit, at(6, Phase::Investigation)));
        // No limit (None) is never exhausted.
        assert!(!card.is_usage_exhausted(0, ME, None, at(5, Phase::Investigation)));
    }

    /// A round limit with a count above 1 keeps counting across a phase change
    /// within the round: bumping in a later phase must not reset it.
    #[test]
    fn a_round_limit_does_not_reset_at_a_phase_change() {
        let mut card = InPlayState::default();
        let limit = Some(UsageLimit {
            count: 2,
            period: UsagePeriod::Round,
            scope: LimitScope::Player,
        });
        card.bump_ability_usage(0, ME, UsagePeriod::Round, at(3, Phase::Investigation));
        card.bump_ability_usage(0, ME, UsagePeriod::Round, at(3, Phase::Enemy));
        assert!(card.is_usage_exhausted(0, ME, limit, at(3, Phase::Upkeep)));
        assert_eq!(card.ability_usage[&0][&ME].count, 2);
    }

    #[test]
    fn a_phase_limit_resets_at_a_phase_change_and_at_a_round_change() {
        let mut card = InPlayState::default();
        let limit = Some(UsageLimit {
            count: 1,
            period: UsagePeriod::Phase,
            scope: LimitScope::Player,
        });
        card.bump_ability_usage(0, ME, UsagePeriod::Phase, at(3, Phase::Investigation));
        assert!(card.is_usage_exhausted(0, ME, limit, at(3, Phase::Investigation)));
        // A later phase of the same round is a new period.
        assert!(!card.is_usage_exhausted(0, ME, limit, at(3, Phase::Enemy)));
        // So is the same phase of the next round.
        assert!(!card.is_usage_exhausted(0, ME, limit, at(4, Phase::Investigation)));
        // Firing in the new phase restarts the count there.
        card.bump_ability_usage(0, ME, UsagePeriod::Phase, at(3, Phase::Enemy));
        assert_eq!(
            card.ability_usage.get(&0),
            Some(&BTreeMap::from([(
                ME,
                AbilityUsageRecord::new(at(3, Phase::Enemy), 1)
            )]))
        );
    }

    /// A turn limit resets when another investigator's turn begins, within the
    /// same Investigation phase.
    #[test]
    fn a_turn_limit_resets_at_the_next_investigators_turn() {
        let mut card = InPlayState::default();
        let limit = Some(UsageLimit {
            count: 1,
            period: UsagePeriod::Turn,
            scope: LimitScope::Player,
        });
        let turn = |id| UsageClock::new(3, Phase::Investigation, Some(InvestigatorId(id)));
        card.bump_ability_usage(0, ME, UsagePeriod::Turn, turn(1));
        assert!(card.is_usage_exhausted(0, ME, limit, turn(1)));
        assert!(!card.is_usage_exhausted(0, ME, limit, turn(2)));
    }

    /// The clock reads the skill test in flight, and only a test limit is
    /// measured on it: a turn limit used during one test stays used in the
    /// next, while a test limit resets.
    #[test]
    fn a_new_skill_test_resets_a_test_limit_and_no_turn_limit() {
        let mut card = InPlayState::default();
        let limit = |period| {
            Some(UsageLimit {
                count: 1,
                period,
                scope: LimitScope::Player,
            })
        };
        let during = |test| {
            UsageClock::new(3, Phase::Investigation, Some(ME)).during_test(SkillTestId(test))
        };
        card.bump_ability_usage(0, ME, UsagePeriod::Turn, during(0));
        card.bump_ability_usage(1, ME, UsagePeriod::SkillTest, during(0));
        assert!(card.is_usage_exhausted(0, ME, limit(UsagePeriod::Turn), during(1)));
        assert!(card.is_usage_exhausted(1, ME, limit(UsagePeriod::SkillTest), during(0)));
        assert!(!card.is_usage_exhausted(1, ME, limit(UsagePeriod::SkillTest), during(1)));
    }

    /// A game limit resets at no boundary the clock can cross.
    #[test]
    fn a_game_limit_never_resets() {
        let mut card = InPlayState::default();
        let limit = Some(UsageLimit {
            count: 1,
            period: UsagePeriod::Game,
            scope: LimitScope::Player,
        });
        card.bump_ability_usage(0, ME, UsagePeriod::Game, at(1, Phase::Investigation));
        assert!(card.is_usage_exhausted(0, ME, limit, at(9, Phase::Mythos)));
    }

    /// A player limit reads one investigator's record; a group limit adds up
    /// everyone's, leaving out those from an earlier period.
    #[test]
    fn a_group_limit_sums_every_investigators_uses_this_period() {
        let other = InvestigatorId(2);
        let limit = |scope| {
            Some(UsageLimit {
                count: 2,
                period: UsagePeriod::Round,
                scope,
            })
        };
        let now = at(4, Phase::Investigation);
        let mut card = InPlayState::default();
        // Mine is from last round, so only the other investigator's counts.
        card.bump_ability_usage(0, ME, UsagePeriod::Round, at(3, Phase::Investigation));
        card.bump_ability_usage(0, other, UsagePeriod::Round, now);
        assert!(!card.is_usage_exhausted(0, ME, limit(LimitScope::Group), now));
        // One use each this round.
        card.bump_ability_usage(0, ME, UsagePeriod::Round, now);
        assert!(card.is_usage_exhausted(0, ME, limit(LimitScope::Group), now));
        assert!(card.is_usage_exhausted(0, other, limit(LimitScope::Group), now));
        assert!(!card.is_usage_exhausted(0, ME, limit(LimitScope::Player), now));
        assert!(!card.is_usage_exhausted(0, other, limit(LimitScope::Player), now));
    }
}
