//! [`EnemyTarget::Nearest`], end to end: a chaos symbol that places doom on the
//! nearest enemy with a trait, drawn by an investigator who isn't the lead.
//!
//! The Midnight Masks 01120 (*"\[cultist\]: -2. Place 1 doom on the nearest
//! \[\[Cultist\]\] enemy."*) is the motivating reader.
//!
//! Synthetic cards only (ADR 0016): probe enemies with and without the trait, a
//! probe reference card, and a probe asset with a reaction.

use std::sync::LazyLock;

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, Class, HealthValue, Prey, SkillIcons};
use card_dsl::dsl::{
    self, Ability, CardFilter, EnemyScope, EnemyTarget, EventPattern, EventTiming, LocationSet,
    ScenarioSymbol, TestOutcome, TestedLocationScope, TokenOutcome,
};
use game_core::assert_event;
use game_core::engine::{EvalContext, OptionTarget, Registries, Responder};
use game_core::event::Event;
use game_core::scenario::{ScenarioId, ScenarioModule, ScenarioRegistry};
use game_core::state::{
    AbilitySource, ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId, LocationId,
    SkillKind,
};
use game_core::test_support::{
    enemy, location, seat, BoardLookup as _, MockRegistry, TestSession, NO_OP_MODULE,
};

const TRAIT: &str = "Probe";
/// An enemy with the `Probe` trait.
const MATCHING: &str = "_ne_matching";
/// An enemy without it.
const OTHER: &str = "_ne_other";
/// An asset: after you succeed at a skill test, place 1 doom on the nearest
/// `Probe` enemy.
const REACTOR: &str = "_ne_reactor";

const REFERENCE: CardCode = CardCode::from_static("_ne_reference");
const SCENARIO: &str = "_ne_scenario";

const LEAD: InvestigatorId = InvestigatorId(1);
/// Takes the test, so the distance is measured from them.
const TESTER: InvestigatorId = InvestigatorId(2);

/// Where the tester is. It connects to [`NEXT`] and [`BESIDE`].
const HERE: LocationId = LocationId(10);
const NEXT: LocationId = LocationId(11);
const BESIDE: LocationId = LocationId(12);
/// Beyond [`NEXT`], where the lead is.
const FAR: LocationId = LocationId(13);
/// Connected to nothing.
const ISLAND: LocationId = LocationId(14);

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
        health: Some(HealthValue::Fixed(3)),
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

fn nearest_probe() -> EnemyTarget {
    EnemyTarget::Nearest(EnemyScope::at(LocationSet::Anywhere).only(CardFilter::with_trait(TRAIT)))
}

/// The mock reference card: `[cultist]` is +0 and places 1 doom on the nearest
/// `Probe` enemy.
fn symbols() -> Vec<Ability> {
    vec![dsl::scenario_symbol(
        ScenarioSymbol::Cultist,
        TokenOutcome {
            immediate: Some(dsl::place_doom_on_enemy(nearest_probe(), 1u8)),
            ..TokenOutcome::default()
        },
    )
    .into()]
}

fn doom_on_the_nearest_probe() -> Vec<Ability> {
    dsl::abilities![dsl::reaction_on_event(
        EventPattern::SkillTestResolved {
            outcome: TestOutcome::Success,
            kind: None,
            by_controller: true,
            tested_location: TestedLocationScope::Any,
            margin: None,
        },
        EventTiming::After,
        dsl::place_doom_on_enemy(nearest_probe(), 1u8),
    )]
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(enemy_card(MATCHING, &[TRAIT]))
            .with_card(enemy_card(OTHER, &["Humanoid"]))
            .with_card(asset_card(REACTOR))
            .with_abilities(REACTOR, doom_on_the_nearest_probe)
            .with_abilities(REFERENCE, symbols)
            .build(),
        scenarios: &ScenarioRegistry { module_for },
    });
    *REGISTRIES
}

/// The five locations, `enemies`, the lead at [`FAR`], and the tester at
/// [`HERE`] with a [`REACTOR`] in play, with `token` the only one in the bag.
fn board(token: ChaosToken, enemies: &[(u32, &str, LocationId)]) -> GameStateBuilder {
    let board = GameStateBuilder::new()
        .with_registries(registries())
        .with_scenario_id(ScenarioId::new(SCENARIO))
        .with_location(location(HERE).connections([NEXT, BESIDE]))
        .with_location(location(NEXT).connections([HERE, FAR]))
        .with_location(location(BESIDE).connections([HERE]))
        .with_location(location(FAR).connections([NEXT]))
        .with_location(location(ISLAND))
        .with_seat(seat(LEAD.0).at(FAR))
        .with_seat(seat(TESTER.0).at(HERE).in_play([REACTOR]))
        .with_chaos_bag(ChaosBag::new([token]));
    enemies.iter().fold(board, |board, &(id, code, at)| {
        board.with_enemy(enemy(id).code(code).at(at))
    })
}

/// The tester takes a test that `token` can't fail, up to the first prompt
/// after the commit.
fn draw(token: ChaosToken, enemies: &[(u32, &str, LocationId)]) -> TestSession {
    take_test(board(token, enemies))
}

fn take_test(board: GameStateBuilder) -> TestSession {
    board
        .open_turn(TESTER)
        .session()
        .test_skill(TESTER, SkillKind::Willpower, 0)
        .commit(&[])
}

fn doom_on(id: u32) -> Vec<(AbilitySource, u8)> {
    vec![(AbilitySource::Enemy(EnemyId(id)), 1)]
}

/// A nearer and a farther `Probe` enemy, and one without the trait nearer than
/// both.
const NEARER_AND_FARTHER: [(u32, &str, LocationId); 3] =
    [(1, MATCHING, FAR), (2, MATCHING, NEXT), (3, OTHER, HERE)];

#[test]
fn the_nearer_of_two_matching_enemies_is_taken_without_a_prompt() {
    let session = draw(ChaosToken::Cultist, &NEARER_AND_FARTHER);
    assert_eq!(session.doom_placed(), doom_on(2));
}

/// The server runs every game with the flag on, where a lone candidate for a
/// choice is still asked for. The nearest enemy is no choice.
#[test]
fn a_lone_nearest_enemy_is_not_asked_for_in_interactive_play() {
    let board = board(ChaosToken::Cultist, &NEARER_AND_FARTHER).with_interactive_acknowledge(true);
    let session = take_test(board);
    assert_eq!(
        session.doom_placed(),
        doom_on(2),
        "placed before the first prompt after the commit"
    );
}

#[test]
fn the_lead_settles_a_tie_measured_from_the_tester() {
    let asked = draw(
        ChaosToken::Cultist,
        &[
            (1, MATCHING, FAR),
            (2, MATCHING, NEXT),
            (3, MATCHING, BESIDE),
        ],
    );
    assert_eq!(asked.prompt().responder, Responder::Lead(LEAD));
    assert_eq!(
        asked.prompt().prompt,
        format!(
            "Choose one of the enemies nearest to {}.",
            asked.state().name_of(TESTER)
        )
    );
    let tied = [2, 3].map(|id| Some(OptionTarget::Enemy(EnemyId(id))));
    assert_eq!(asked.offered_targets(), tied);

    let session = asked.pick(OptionTarget::Enemy(EnemyId(3)));
    assert_eq!(session.doom_placed(), doom_on(3));
}

#[test]
fn an_enemy_with_no_path_is_passed_over_for_a_farther_one_with_a_path() {
    let session = draw(
        ChaosToken::Cultist,
        &[(1, MATCHING, ISLAND), (2, MATCHING, FAR)],
    );
    assert_eq!(session.doom_placed(), doom_on(2));
}

#[test]
fn an_enemy_with_no_path_is_nearest_when_no_other_matches() {
    let session = draw(
        ChaosToken::Cultist,
        &[(1, MATCHING, ISLAND), (3, OTHER, HERE)],
    );
    assert_eq!(session.doom_placed(), doom_on(1));
}

#[test]
fn the_lead_picks_among_matching_enemies_that_all_have_no_path() {
    let asked = draw(
        ChaosToken::Cultist,
        &[(1, MATCHING, ISLAND), (2, MATCHING, ISLAND)],
    );
    assert_eq!(asked.prompt().responder, Responder::Lead(LEAD));
    let session = asked.pick(OptionTarget::Enemy(EnemyId(2)));
    assert_eq!(session.doom_placed(), doom_on(2));
}

#[test]
fn with_no_matching_enemy_nothing_happens_and_the_test_finishes() {
    let session = draw(ChaosToken::Cultist, &[(3, OTHER, HERE)]);
    assert_eq!(session.doom_placed(), []);
    assert_event!(session.events(), Event::SkillTestEnded { .. });
    session.assert_at_turn_menu(TESTER);
}

/// A Fight binds its target on the context, and the nearest enemy is measured
/// afresh all the same.
#[test]
fn an_enemy_already_bound_is_not_reused() {
    let mut bound = EvalContext::for_controller(TESTER);
    bound.set_chosen_enemy(EnemyId(1));
    let session = board(ChaosToken::Numeric(0), &NEARER_AND_FARTHER)
        .open_turn(TESTER)
        .session()
        .resolve_in(bound, &dsl::place_doom_on_enemy(nearest_probe(), 1u8));
    assert_eq!(session.doom_placed(), doom_on(2));
}

#[test]
fn a_reaction_on_the_nearest_enemy_is_offered_with_a_matching_enemy_in_play() {
    let session = draw(ChaosToken::Numeric(0), &[(1, MATCHING, FAR)]);
    let reactor = OptionTarget::CardInstance(session.state().in_play(TESTER, REACTOR));
    let session = session.pick(reactor);
    assert_eq!(session.doom_placed(), doom_on(1));
    session.assert_at_turn_menu(TESTER);
}

#[test]
fn a_reaction_on_the_nearest_enemy_is_not_offered_with_only_others_in_play() {
    let session = draw(ChaosToken::Numeric(0), &[(3, OTHER, HERE)]);
    session.assert_at_turn_menu(TESTER);
}

/// The tester's turn, with a `Probe` enemy engaged with them and another
/// farther off.
fn engaged_turn() -> TestSession {
    board(ChaosToken::Numeric(0), &[(1, MATCHING, FAR)])
        .with_enemy(
            enemy(2)
                .code(MATCHING)
                .health(3)
                .at(HERE)
                .engaged_with(TESTER),
        )
        .open_turn(TESTER)
        .session()
}

#[test]
fn damage_disengaging_and_evading_reach_the_nearest_enemy_too() {
    let [near, far] = [EnemyId(2), EnemyId(1)];

    let damaged = engaged_turn().resolve(TESTER, &dsl::deal_damage_to_enemy(nearest_probe(), 1));
    assert_eq!(
        [near, far].map(|id| damaged.state().enemy(id).damage),
        [1, 0]
    );

    let disengaged = engaged_turn().resolve(TESTER, &dsl::disengage(nearest_probe()));
    assert!(!disengaged.state().is_engaged_with(near, TESTER));
    assert!(!disengaged.state().enemy(near).exhausted);

    let evaded = engaged_turn().resolve(TESTER, &dsl::auto_evade(nearest_probe()));
    assert_eq!(
        [near, far].map(|id| evaded.state().enemy(id).exhausted),
        [true, false]
    );
}

#[test]
fn a_tie_is_not_asked_about_for_no_damage_or_no_doom() {
    for effect in [
        dsl::deal_damage_to_enemy(nearest_probe(), 0),
        dsl::place_doom_on_enemy(nearest_probe(), 0u8),
    ] {
        board(
            ChaosToken::Numeric(0),
            &[(1, MATCHING, NEXT), (2, MATCHING, BESIDE)],
        )
        .open_turn(TESTER)
        .session()
        .resolve(TESTER, &effect)
        .assert_at_turn_menu(TESTER);
    }
}
