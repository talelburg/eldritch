//! What a recorded modifier is named after, for the two ways an effect starts
//! that no implemented card records a modifier from: an ordinary (non-fast)
//! play, and a triggered ability.
//!
//! The other ways are covered with real cards, in
//! `crates/cards/tests/integration/verdict_breakdowns.rs`. Its own
//! integration-test binary, so its `MockRegistry` gets a process to itself.

use std::sync::LazyLock;

use card_dsl::card_data::{CardKind, Class, SkillIcons};
use card_dsl::dsl::{
    self, EventPattern, EventTiming, ModifierScope, Stat, TestOutcome, TestedLocationScope,
};
use game_core::engine::enumerate::{PlaySource, TurnAction};
use game_core::engine::{verdict_as_it_stands, Contribution, ContributionSource, Registries};
use game_core::scenario::ScenarioRegistry;
use game_core::state::{
    CardCode, CardInstanceId, ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId,
    LocationId, ModifierOrigin, SkillKind,
};
use game_core::test_support::{
    self, enemy, location, seat, BoardLookup as _, MockRegistry, Seat, TestSession,
};

/// An event: `Fight. You get +1 [combat] for this attack.`
const ATTACK: &str = "_mo_attack";
/// A threat-area card: `Forced - When you would fail a skill test: You get +2
/// to your skill value for this test.`
const BOOST: &str = "_mo_boost";

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(test_support::test_card_metadata(
                ATTACK,
                "Mock Attack",
                CardKind::Event {
                    class: Class::Neutral,
                    cost: Some(0),
                    xp: None,
                    skill_icons: SkillIcons::default(),
                    is_fast: false,
                    deck_limit: 1,
                    play_only_during_turn: false,
                },
            ))
            .with_abilities(ATTACK, || {
                vec![dsl::on_play_as(dsl::fight(1i8, 0u8), dsl::seq([]))]
            })
            .with_abilities(BOOST, || {
                vec![dsl::forced_on_event(
                    EventPattern::SkillTestResolved {
                        outcome: TestOutcome::Failure,
                        kind: None,
                        by_controller: true,
                        tested_location: TestedLocationScope::Any,
                        margin: None,
                    },
                    EventTiming::When,
                    dsl::modify(Stat::TestedSkill, 2, ModifierScope::ThisSkillTest),
                )]
            })
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const ENEMY: EnemyId = EnemyId(100);

/// `investigator`'s open turn, engaged with an enemy.
fn session(investigator: Seat) -> TestSession {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(investigator.at(HERE))
        .with_location(location(HERE))
        .with_enemy(enemy(ENEMY).engaged_with(INV))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}

/// What `session`'s test total is made of besides the base.
fn contributions(session: &TestSession) -> Vec<Contribution> {
    verdict_as_it_stands(session.state(), registries().cards, &[])
        .expect("a test is in flight")
        .total_breakdown
        .contributions
}

/// The contribution `delta` of an effect of the card `code`.
fn effect_of(code: &str, instance: Option<CardInstanceId>, delta: i8) -> Contribution {
    Contribution {
        source: ContributionSource::Recorded {
            origin: Some(ModifierOrigin::Card {
                code: CardCode::new(code),
                instance,
            }),
        },
        delta,
    }
}

/// A played event is never in play, so it is named by its code alone.
#[test]
fn an_ordinary_play_names_the_event() {
    let session = session(seat(INV.0).hand([ATTACK])).take(&TurnAction::PlayCard {
        investigator: INV,
        source: PlaySource::Hand(0),
    });
    assert_eq!(contributions(&session), [effect_of(ATTACK, None, 1)]);
}

#[test]
fn a_forced_ability_names_the_card_it_is_on() {
    // Intellect 3 + 0 against 6 fails, and the +2 leaves it failing.
    let session = session(seat(INV.0).threat_area([BOOST]));
    let boost = session.state().in_play(INV, BOOST);
    let card = session.state().card(INV, BOOST);
    let session = session
        .test_skill(INV, SkillKind::Intellect, 6)
        .edit_state(|state| state.interactive_acknowledge = true)
        .commit(&[])
        .pick(card);
    assert_eq!(
        contributions(&session).last(),
        Some(&effect_of(BOOST, Some(boost), 2)),
        "{:?}",
        session.prompt()
    );
}
