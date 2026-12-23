use std::sync::LazyLock;

use card_dsl::dsl::{
    self, Condition, ConstantEffect, ControlStatus, EnemyAudience, GrantTarget, IntExpr,
    InvestigatorAudience, ModifierScope, Quantity,
};

use super::*;
use crate::state::{
    CardInPlay, ChaosToken, Continuation, EnemyId, GameStateBuilder, InFlightSkillTest, Lifetime,
    LocationId, Owner, RecordedModifier, SkillTestId,
};
use crate::test_support::{
    self, enemy, location, seat, BoardLookup as _, MockRegistry, Seat, StagedLocation,
    TEST_REGISTRIES,
};

mod blank;
mod condition;
mod determination;
mod difficulty;
mod fold;
mod non_investigator_targets;
mod recorded_rows;
mod scope;
mod sweep;

/// The probe codes' abilities, a small hardcoded set keeping these tests
/// isolated from the cards crate — a query takes its registry by argument.
/// Named to match `tests/integration/modified_value.rs`'s mocks, which cover the same
/// sweep from the integration side. [`mock_registry`] layers them over the
/// unit-test registry, so a `TEST_INV` seat's printed capacity reads.
fn with_probe_abilities(registry: MockRegistry) -> MockRegistry {
    registry
        .with_abilities("willpower-plus-1", || {
            dsl::abilities![dsl::constant(dsl::controller_gets(Stat::Willpower, 1))]
        })
        .with_abilities("willpower-minus-1", || {
            dsl::abilities![dsl::constant(dsl::controller_gets(Stat::Willpower, -1))]
        })
        .with_abilities("intellect-plus-2", || {
            dsl::abilities![dsl::constant(dsl::controller_gets(Stat::Intellect, 2))]
        })
        .with_abilities("inv-willpower-plus-2", || {
            dsl::abilities![dsl::constant(dsl::controller_gets(Stat::Willpower, 2))]
        })
        .with_abilities("intellect-plus-1-while-investigating", || {
            dsl::abilities![dsl::constant(dsl::controller_gets(Stat::Intellect, 1))
                .with_condition(Condition::SkillTestKind(SkillTestKind::Investigate))]
        })
        .with_abilities("non-constant-willpower", || {
            dsl::abilities![dsl::on_play(dsl::modify(
                Stat::Willpower,
                5,
                ModifierScope::ThisSkillTest
            ))]
        })
        .with_abilities("max-health-plus-1", || {
            dsl::abilities![dsl::constant(dsl::controller_gets(Stat::MaxHealth, 1))]
        })
        // Obscuring Fog 01168's shape: "Attached location gets +2
        // shroud."
        .with_abilities("shroud-plus-2", || {
            dsl::abilities![dsl::constant(ConstantEffect::Location(
                LocationConstant::Modify {
                    stat: Stat::Shroud,
                    delta: 2
                }
            ))]
        })
        // Lita Chantler 01117's buff, printed: "Each investigator at your
        // location gets +1 [combat]."
        .with_abilities("combat-plus-1-here", || {
            dsl::abilities![dsl::constant(dsl::investigators(
                InvestigatorAudience::AtSourceLocation,
                InvestigatorConstant::Modify {
                    stat: Stat::Combat,
                    delta: 1
                }
            ))]
        })
}

/// The grant, elder-sign and blank-text probes.
fn with_grant_probes(registry: MockRegistry) -> MockRegistry {
    registry
        // Grants a card it does not sit on — `grant-recipient` — a modifier
        // for that card's controller.
        .with_abilities("grants-combat-to-recipient", || {
            dsl::abilities![dsl::constant(dsl::grant(
                GrantTarget::Card("grant-recipient".into()),
                dsl::abilities![dsl::constant(dsl::controller_gets(Stat::Combat, 1))],
            ))]
        })
        .with_abilities("elder-sign-clues-here", || {
            dsl::abilities![dsl::elder_sign(IntExpr::Count(
                Quantity::CluesAtControllerLocation,
            ))]
        })
        // Stubborn Detective 01103's shape: "While Stubborn Detective is at
        // your location, treat your investigator as if his or her printed
        // text box were blank (except for [[Traits]])."
        .with_abilities("blanks-investigators-here", || {
            dsl::abilities![dsl::constant(dsl::investigators(
                InvestigatorAudience::AtSourceLocation,
                InvestigatorConstant::BlankText
            ))]
        })
        // "Treat your investigator as if their printed text box were blank."
        .with_abilities("blanks-controller", || {
            dsl::abilities![dsl::constant(dsl::controller(
                InvestigatorConstant::BlankText
            ))]
        })
        // Grants `elder-sign-clues-here` a second elder sign, `+5`, so a
        // granted elder sign can be told from the printed one.
        .with_abilities("grants-elder-sign", || {
            dsl::abilities![dsl::constant(dsl::grant(
                GrantTarget::Card("elder-sign-clues-here".into()),
                dsl::abilities![dsl::elder_sign(IntExpr::Lit(5))],
            ))]
        })
        // Lita Chantler 01117's exact shape: the card prints no
        // modifier of its own and **grants itself** one, gated on being
        // controlled by a player. The audience is location-scoped so the
        // same card can be asked from both placements — controlled, and
        // sitting at a location under nobody's control.
        .with_abilities("self-granting-combat", || {
            dsl::abilities![dsl::constant(dsl::grant(
                GrantTarget::SelfCard,
                dsl::abilities![dsl::constant(dsl::investigators(
                    InvestigatorAudience::AtSourceLocation,
                    InvestigatorConstant::Modify {
                        stat: Stat::Combat,
                        delta: 1
                    }
                ))],
            ))
            .with_condition(dsl::control_status(
                "self-granting-combat",
                ControlStatus::ByAPlayer,
            ))]
        })
}

fn mock_registry() -> &'static CardRegistry {
    static CARDS: LazyLock<&'static CardRegistry> = LazyLock::new(|| {
        condition::with_condition_probes(with_grant_probes(with_probe_abilities(
            MockRegistry::new(),
        )))
        .build()
    });
    *CARDS
}

/// Investigator 1 with `codes` in play, in order.
fn state_with_cards_in_play(codes: &[&str]) -> (GameState, InvestigatorId) {
    let id = InvestigatorId(1);
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(id.0).in_play(codes.iter().copied()))
        .build();
    (state, id)
}

/// Make `investigator`'s card one that prints an elder sign. Set after the
/// build: the seat builder reads a card's metadata from the registry, and the
/// mock code prints only abilities.
fn print_elder_sign(state: &mut GameState, investigator: InvestigatorId) {
    state
        .investigators
        .get_mut(&investigator)
        .expect("seated")
        .investigator_card
        .code = CardCode::new("elder-sign-clues-here");
}

/// `modified_value` for an investigator's skill, in a plain test.
fn skill(state: &GameState, id: InvestigatorId, skill: SkillKind) -> i32 {
    modified_value(
        state,
        mock_registry(),
        ModifierTarget::Investigator(id),
        ModifiedQuantity::Skill(skill),
        ReadContext::DuringTest(SkillTestKind::Plain),
    )
    .total()
}

/// The id of the test the recorded-row tests put in flight.
const IN_FLIGHT: SkillTestId = SkillTestId(7);

/// A row scoped to [`IN_FLIGHT`].
fn recorded(investigator: InvestigatorId, stat: Stat, delta: i8) -> RecordedModifier {
    recorded_for(investigator, stat, delta, IN_FLIGHT)
}

/// A row scoped to the named test.
fn recorded_for(
    investigator: InvestigatorId,
    stat: Stat,
    delta: i8,
    test: SkillTestId,
) -> RecordedModifier {
    RecordedModifier::new(
        investigator,
        stat,
        IntExpr::Lit(delta),
        Lifetime::SkillTest(test),
        None,
    )
}

/// A board carrying `test` in flight, one investigator, one location
/// (printed shroud 2) and one enemy (printed fight 2, evade 2).
fn state_with_test(basis: DifficultyBasis) -> GameState {
    state_with_test_at(basis, seat(1), location(3))
}

/// [`state_with_test`], with investigator 1 staged as `tester` and its one
/// location as `at`.
fn state_with_test_at(basis: DifficultyBasis, tester: Seat, at: StagedLocation) -> GameState {
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(tester)
        .with_location(at)
        .with_enemy(enemy(7))
        .build();
    state
        .continuations
        .push(Continuation::SkillTest(InFlightSkillTest {
            difficulty_basis: basis,
            ..test_support::test_skill_test(
                IN_FLIGHT,
                InvestigatorId(1),
                SkillKind::Intellect,
                SkillTestKind::Investigate,
                0,
            )
        }));
    state
}

fn difficulty_of(state: &GameState) -> i32 {
    modified_value(
        state,
        mock_registry(),
        ModifierTarget::Test,
        ModifiedQuantity::Difficulty,
        ReadContext::DuringTest(SkillTestKind::Investigate),
    )
    .total()
}
