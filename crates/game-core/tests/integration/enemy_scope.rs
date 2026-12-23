//! An [`EnemyScope`] with a trait filter, end to end: a chaos symbol worth
//! minus a count of the enemies in it, and a reaction whose effect fans out
//! over them. The Gathering 01104 (*"\[skull\] -X. X is the number of
//! \[\[Ghoul\]\] enemies at your location."*) is the motivating reader of the
//! count.
//!
//! Synthetic cards only (ADR 0016): probe enemies with and without the trait, a
//! probe reference card, and a probe asset with the reaction.

use std::sync::LazyLock;

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, Class, HealthValue, Prey, SkillIcons};
use card_dsl::dsl::{
    self, Ability, CardFilter, EnemyScope, EnemyTarget, EventPattern, EventTiming, LocationSet,
    ScenarioSymbol, TestOutcome, TestedLocationScope, TokenOutcome,
};
use game_core::engine::{OptionTarget, Registries};
use game_core::event::Event;
use game_core::scenario::{ScenarioId, ScenarioModule, ScenarioRegistry};
use game_core::state::{
    ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{
    enemy, location, seat, BoardLookup as _, MockRegistry, TestSession, NO_OP_MODULE,
};
use game_core::{assert_event, assert_no_event};

const TRAIT: &str = "Probe";
/// An enemy with the `Probe` trait.
const MATCHING: &str = "_es_matching";
/// An enemy without it.
const OTHER: &str = "_es_other";
/// An asset: after you succeed at a skill test, evade each `Probe` enemy at
/// your location.
const REACTOR: &str = "_es_reactor";

const REFERENCE: CardCode = CardCode::from_static("_es_reference");
const SCENARIO: &str = "_es_scenario";

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const ELSEWHERE: LocationId = LocationId(11);

static MODULE: ScenarioModule = ScenarioModule {
    reference_card: Some(&REFERENCE),
    ..NO_OP_MODULE
};

fn module_for(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    (id.as_str() == SCENARIO).then_some(&MODULE)
}

fn card(code: &str, traits: &[&str], kind: CardKind) -> CardMetadata {
    CardMetadata {
        code: code.into(),
        name: code.to_owned(),
        traits: traits.iter().map(|t| (*t).to_owned()).collect(),
        text: None,
        back_name: None,
        back_text: None,
        pack_code: "_mock".to_owned(),
        weakness: None,
        is_unique: false,
        kind,
    }
}

fn enemy_card(code: &str, traits: &[&str]) -> CardMetadata {
    let kind = CardKind::Enemy {
        fight: 1,
        evade: 1,
        damage: 0,
        horror: 0,
        health: Some(HealthValue::Fixed(1)),
        victory: None,
        spawn: None,
        surge: false,
        peril: false,
        hunter: false,
        retaliate: false,
        prey: Prey::Default,
        quantity: 1,
    };
    card(code, traits, kind)
}

fn asset_card(code: &str) -> CardMetadata {
    let kind = CardKind::Asset {
        class: Class::Neutral,
        cost: Some(0),
        xp: None,
        slots: vec![],
        health: None,
        sanity: None,
        skill_icons: SkillIcons::default(),
        is_fast: false,
        deck_limit: 1,
        uses: None,
        play_only_during_turn: false,
    };
    card(code, &[], kind)
}

fn probes(at: LocationSet) -> EnemyScope {
    EnemyScope::at(at).only(CardFilter::with_trait(TRAIT))
}

/// The mock reference card: `[skull]` is minus the `Probe` enemies at your
/// location, `[tablet]` minus those in play.
fn symbols() -> Vec<Ability> {
    [
        (ScenarioSymbol::Skull, LocationSet::Here),
        (ScenarioSymbol::Tablet, LocationSet::Anywhere),
    ]
    .map(|(symbol, at)| {
        let minus_x = dsl::minus(dsl::enemy_count(probes(at)));
        dsl::scenario_symbol(symbol, TokenOutcome::modifier(minus_x)).into()
    })
    .into()
}

fn evade_each_probe_here() -> Vec<Ability> {
    dsl::abilities![dsl::reaction_on_event(
        EventPattern::SkillTestResolved {
            outcome: TestOutcome::Success,
            kind: None,
            by_controller: true,
            tested_location: TestedLocationScope::Any,
            margin: None,
        },
        EventTiming::After,
        dsl::for_each(
            probes(LocationSet::Here),
            dsl::auto_evade(EnemyTarget::Each),
        ),
    )]
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(enemy_card(MATCHING, &[TRAIT]))
            .with_card(enemy_card(OTHER, &["Humanoid"]))
            .with_card(asset_card(REACTOR))
            .with_abilities(REACTOR, evade_each_probe_here)
            .with_abilities(REFERENCE, symbols)
            .build(),
        scenarios: &ScenarioRegistry { module_for },
    });
    *REGISTRIES
}

/// A willpower-5 investigator at `HERE` with `in_play`, beside `enemies`, takes
/// a difficulty-0 willpower test drawing `token`.
fn draw(token: ChaosToken, in_play: &[&str], enemies: &[(u32, &str, LocationId)]) -> TestSession {
    let board = GameStateBuilder::new()
        .with_registries(registries())
        .with_scenario_id(ScenarioId::new(SCENARIO))
        .with_location(location(HERE))
        .with_location(location(ELSEWHERE))
        .with_seat(
            seat(INV.0)
                .at(HERE)
                .skill(SkillKind::Willpower, 5)
                .in_play(in_play.iter().copied()),
        )
        .with_chaos_bag(ChaosBag::new([token]));
    enemies
        .iter()
        .fold(board, |board, &(id, code, at)| {
            board.with_enemy(enemy(id).code(code).at(at))
        })
        .open_turn(INV)
        .session()
        .test_skill(INV, SkillKind::Willpower, 0)
        .commit(&[])
}

/// Two matching enemies and another here, and one matching elsewhere.
const MIXED: [(u32, &str, LocationId); 4] = [
    (1, MATCHING, HERE),
    (2, MATCHING, HERE),
    (3, OTHER, HERE),
    (4, MATCHING, ELSEWHERE),
];

/// 5 - 2: neither the enemy without the trait nor the one elsewhere counts.
#[test]
fn a_symbol_subtracts_the_matching_enemies_at_the_performers_location() {
    let session = draw(ChaosToken::Skull, &[], &MIXED);
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 3, .. }
    );
}

/// 5 - 3: the enemy elsewhere counts, the one without the trait still doesn't.
#[test]
fn a_symbol_subtracts_the_matching_enemies_in_play() {
    let session = draw(ChaosToken::Tablet, &[], &MIXED);
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 2, .. }
    );
}

#[test]
fn a_reaction_over_a_trait_is_offered_and_reaches_only_matching_enemies() {
    let session = draw(ChaosToken::Numeric(0), &[REACTOR], &MIXED);
    let reactor = OptionTarget::CardInstance(session.state().in_play(INV, REACTOR));
    let session = session.pick(reactor);
    session.assert_at_turn_menu(INV);
    let exhausted = |id| session.state().enemy(EnemyId(id)).exhausted;
    assert_eq!([1, 2, 3, 4].map(exhausted), [true, true, false, false]);
}

/// With no matching enemy here the fan-out is empty, so the reaction could
/// change nothing and no window opens.
#[test]
fn a_reaction_over_a_trait_is_not_offered_with_only_other_enemies_here() {
    let session = draw(
        ChaosToken::Numeric(0),
        &[REACTOR],
        &[(3, OTHER, HERE), (4, MATCHING, ELSEWHERE)],
    );
    session.assert_at_turn_menu(INV);
    assert_no_event!(session.events(), Event::EnemyEvaded { .. });
}
