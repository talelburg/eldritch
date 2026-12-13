//! An investigator's skills, maximum health and maximum sanity as modified
//! values, for the dock to show.

use std::cmp::Ordering;

use card_dsl::card_data::SkillKind;
use game_core::card_registry::CardRegistry;
use game_core::engine::modified_value::{
    self, Contribution, ContributionSource, ModifiedQuantity, ModifierBreakdown, ReadContext,
};
use game_core::state::{CardCode, GameState, InvestigatorId, ModifierTarget};

use crate::{card, names};

/// An investigator's modified values as they stand outside any skill test,
/// each with its composition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModifiedStats {
    /// The four skills, in the order a card prints their icons.
    pub skills: [(SkillKind, ModifierBreakdown); 4],
    /// Maximum health.
    pub max_health: ModifierBreakdown,
    /// Maximum sanity.
    pub max_sanity: ModifierBreakdown,
}

/// `investigator`'s modified values in `game`, read outside any skill test.
///
/// The context is [`ReadContext::OutsideTest`] even while a test is in flight:
/// the skill-test panel shows the test's total, and a read in the test's own
/// context would fold in its chaos token, its test-only boosts and the cards
/// that apply only *"while investigating"* (Magnifying Glass 01030).
#[must_use]
pub fn modified_stats(
    game: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
) -> ModifiedStats {
    let read = |quantity| {
        modified_value::modified_value(
            game,
            cards,
            ModifierTarget::Investigator(investigator),
            quantity,
            ReadContext::OutsideTest,
        )
    };
    ModifiedStats {
        skills: card::SKILLS.map(|skill| (skill, read(ModifiedQuantity::Skill(skill)))),
        max_health: read(ModifiedQuantity::MaxHealth),
        max_sanity: read(ModifiedQuantity::MaxSanity),
    }
}

/// How `value`, called `name`, composes: *"Combat 5: printed 4, Beat Cop +1"*,
/// with one entry per contributing card. `None` when `value` equals its base,
/// which shows as a plain value.
#[must_use]
pub fn modifier_label(
    name: &str,
    value: &ModifierBreakdown,
    cards: &CardRegistry,
) -> Option<String> {
    let list = modifier_list(value, cards)?;
    Some(format!("{name} {}: {list}", value.total()))
}

/// What `value` is made of, in words: *"printed 4, Beat Cop +1"*, with one
/// entry per contributing card. `None` when `value` equals its base.
#[must_use]
pub fn modifier_list(value: &ModifierBreakdown, cards: &CardRegistry) -> Option<String> {
    if value.total() == value.base {
        return None;
    }
    let modifiers: String = value
        .contributions
        .iter()
        .map(|contribution| {
            let card = names::card_name(cards, contributing_card(contribution));
            [", ", &card, &format!(" {:+}", contribution.delta)].concat()
        })
        .collect();
    Some(format!("printed {}{modifiers}", value.base))
}

/// The card behind `contribution`, one read outside a skill test.
///
/// # Panics
///
/// On a recorded modifier, which a read outside a test doesn't fold.
pub(crate) fn contributing_card(contribution: &Contribution) -> &CardCode {
    // TODO(#572): name a recorded row's source once one outlives its test.
    let ContributionSource::Card { code, .. } = &contribution.source else {
        unreachable!("a read outside a test folds no recorded row: {contribution:?}");
    };
    code
}

/// The classes marking `value` as modified and which way it moved, empty when
/// it equals its base.
#[must_use]
pub fn modifier_class(value: &ModifierBreakdown) -> &'static str {
    match value.total().cmp(&value.base) {
        Ordering::Less => "modified modified--down",
        Ordering::Equal => "",
        Ordering::Greater => "modified modified--up",
    }
}

#[cfg(test)]
mod tests {
    use card_dsl::dsl::{IntExpr, SkillTestKind, Stat};
    use game_core::state::{
        Continuation, GameStateBuilder, Lifetime, LocationId, RecordedModifier, SkillTestId,
    };
    use game_core::test_support::{self, location, seat, Printed, Seat};

    use super::*;

    const INV: InvestigatorId = InvestigatorId(1);
    const HERE: LocationId = LocationId(10);
    const ELSEWHERE: LocationId = LocationId(11);
    /// Printed willpower 3, intellect 3, combat 4, agility 2, health 9,
    /// sanity 5.
    const ROLAND: &str = "01001";
    const BEAT_COP: &str = "01018";
    const MAGNIFYING_GLASS: &str = "01030";
    const HAUNTED: &str = "01098";
    const LITA: &str = "01117";

    /// The dock of Roland, seated alone as `roland` puts them.
    fn dock_of(roland: Seat<Printed>) -> ModifiedStats {
        let game = GameStateBuilder::new()
            .with_registries(cards::TEST_REGISTRIES)
            .with_location(location(HERE))
            .with_seat(roland)
            .open_turn(INV)
            .build();
        modified_stats(&game, &cards::TEST_REGISTRY, INV)
    }

    /// Roland's dock, with `in_play` the cards they control.
    fn roland_with(in_play: &[&'static str]) -> ModifiedStats {
        let roland = seat(1).as_card(ROLAND).at(HERE);
        dock_of(roland.in_play(in_play.iter().copied()))
    }

    /// The four skills' values: willpower, intellect, combat, agility.
    fn values(stats: &ModifiedStats) -> [i32; 4] {
        stats.skills.each_ref().map(|(_, value)| value.total())
    }

    /// The modified value of `skill` in `stats`.
    fn breakdown(stats: &ModifiedStats, skill: SkillKind) -> &ModifierBreakdown {
        let (_, value) = stats
            .skills
            .iter()
            .find(|(kind, _)| *kind == skill)
            .expect("all four skills");
        value
    }

    /// Each card contributing to `skill`, by code, with its modifier.
    fn contributions(stats: &ModifiedStats, skill: SkillKind) -> Vec<(String, i8)> {
        breakdown(stats, skill)
            .contributions
            .iter()
            .map(|c| match &c.source {
                ContributionSource::Card { code, .. } => (code.to_string(), c.delta),
                ContributionSource::Recorded { .. } => panic!("a recorded row in the dock"),
            })
            .collect()
    }

    #[test]
    fn beat_cop_adds_one_to_combat_alone() {
        let stats = roland_with(&[BEAT_COP]);
        assert_eq!(values(&stats), [3, 3, 5, 2]);
        assert_eq!(
            contributions(&stats, SkillKind::Combat),
            [(BEAT_COP.to_owned(), 1)]
        );
        for skill in [
            SkillKind::Willpower,
            SkillKind::Intellect,
            SkillKind::Agility,
        ] {
            assert_eq!(contributions(&stats, skill), [], "{skill:?}");
        }
    }

    /// Roland's dock with `copies` of Haunted in their threat area.
    fn haunted_roland(copies: usize) -> ModifiedStats {
        let roland = seat(1).as_card(ROLAND).at(HERE);
        dock_of(roland.threat_area(vec![HAUNTED; copies]))
    }

    #[test]
    fn haunted_lowers_every_skill_by_one() {
        assert_eq!(values(&haunted_roland(1)), [2, 2, 3, 1]);
    }

    #[test]
    fn magnifying_glass_adds_nothing_outside_an_investigation() {
        let stats = roland_with(&[MAGNIFYING_GLASS]);
        assert_eq!(values(&stats), [3, 3, 4, 2]);
        assert_eq!(contributions(&stats, SkillKind::Intellect), []);
    }

    /// Roland investigates with Magnifying Glass in play and a Hyperawareness
    /// 01034 boost bought for the test: neither reaches the dock.
    #[test]
    fn a_skill_test_in_flight_leaves_the_values_alone() {
        const TEST: SkillTestId = SkillTestId(0);
        let mut game = GameStateBuilder::new()
            .with_registries(cards::TEST_REGISTRIES)
            .with_location(location(HERE))
            .with_seat(seat(1).as_card(ROLAND).at(HERE).in_play([MAGNIFYING_GLASS]))
            .open_turn(INV)
            .build();
        let test = test_support::test_skill_test(
            TEST,
            INV,
            SkillKind::Intellect,
            SkillTestKind::Investigate,
            2,
        );
        game.continuations = test_support::from_frames_unchecked(
            game.continuations
                .iter()
                .cloned()
                .chain([Continuation::SkillTest(test)]),
        );
        game.recorded_modifiers.push(RecordedModifier::new(
            INV,
            Stat::Intellect,
            IntExpr::Lit(1),
            Lifetime::SkillTest(TEST),
            None,
        ));

        let stats = modified_stats(&game, &cards::TEST_REGISTRY, INV);
        assert_eq!(values(&stats), [3, 3, 4, 2]);
        assert_eq!(contributions(&stats, SkillKind::Intellect), []);
    }

    /// Lita Chantler 01117 reaches the investigators at her controller's
    /// location, so Roland's combat follows where Roland stands.
    #[test]
    fn a_teammates_lita_chantler_counts_at_their_location_only() {
        let combat_at = |rolands: LocationId| {
            let game = GameStateBuilder::new()
                .with_registries(cards::TEST_REGISTRIES)
                .with_location(location(HERE))
                .with_location(location(ELSEWHERE))
                .with_seat(seat(1).as_card(ROLAND).at(rolands))
                .with_seat(seat(2).at(HERE).in_play([LITA]))
                .open_turn(INV)
                .build();
            let stats = modified_stats(&game, &cards::TEST_REGISTRY, INV);
            values(&stats)[2]
        };
        assert_eq!(combat_at(HERE), 5);
        assert_eq!(combat_at(ELSEWHERE), 4);
    }

    #[test]
    fn maximum_health_and_sanity_start_from_the_printed_ones() {
        let stats = roland_with(&[]);
        assert_eq!((stats.max_health.base, stats.max_health.total()), (9, 9));
        assert_eq!((stats.max_sanity.base, stats.max_sanity.total()), (5, 5));
    }

    /// The label of one of the skills in `stats`.
    fn label(stats: &ModifiedStats, skill: SkillKind) -> Option<String> {
        modifier_label(
            names::skill_name(skill),
            breakdown(stats, skill),
            &cards::TEST_REGISTRY,
        )
    }

    #[test]
    fn the_label_gives_the_printed_value_then_the_card() {
        let stats = roland_with(&[BEAT_COP]);
        assert_eq!(
            label(&stats, SkillKind::Combat).as_deref(),
            Some("Combat 5: printed 4, Beat Cop +1")
        );
    }

    #[test]
    fn the_label_lists_every_contributing_card() {
        let stats = roland_with(&[BEAT_COP, LITA]);
        assert_eq!(
            label(&stats, SkillKind::Combat).as_deref(),
            Some("Combat 6: printed 4, Beat Cop +1, Lita Chantler +1")
        );
    }

    /// `glossary/Modifiers.md`: *"any resultant value below zero is treated as
    /// zero"*.
    #[test]
    fn a_skill_pushed_below_zero_reads_zero() {
        let stats = haunted_roland(3);
        assert_eq!(
            label(&stats, SkillKind::Agility).as_deref(),
            Some("Agility 0: printed 2, Haunted -1, Haunted -1, Haunted -1")
        );
    }

    #[test]
    fn an_unmodified_value_has_no_label() {
        let stats = roland_with(&[BEAT_COP]);
        assert_eq!(label(&stats, SkillKind::Intellect), None);
    }
}
