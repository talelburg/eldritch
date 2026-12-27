//! A skill test that would start inside another waits for it.
//!
//! `glossary/Nested_Skill_Tests.md`: *"If during the resolution of a skill test
//! another skill test would initiate, instead the second skill test does not
//! initiate until the first skill test has finished resolving. If the first
//! skill test was part of an action, the second skill test does not initiate
//! until that action has finished resolving."*
//!
//! Synthetic cards only (ADR 0016). Arkham Woods 01150 is the corpus consumer,
//! tested against the real registry in
//! `crates/cards/tests/integration/arkham_woods_unhallowed_ground.rs`. Most
//! bodies gain a number of resources that names them, so [`log`] reads as the
//! order in which things happened.

use std::sync::LazyLock;

use card_dsl::card_data::{CardCode, CardKind, Class, SkillIcons, Slot};
use card_dsl::dsl::{
    self, Ability, ChaosSymbol, Effect, EventPattern, EventTiming, ForEachTargets, HarmKind,
    HarmTakenScope, IntExpr, InvestigatorTarget, InvestigatorTargetSet, RevealClause, TestOutcome,
};
use game_core::assert_event;
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx, OptionTarget, Registries, Responder};
use game_core::event::{Event, SkillTestWait};
use game_core::state::{
    AbilitySource, ChaosBag, ChaosToken, DifficultyBasis, EnemyId, GameStateBuilder,
    InvestigatorId, LocationId, PhaseStep, SkillKind, Status,
};
use game_core::test_support::{
    self, enemy, seat, BoardLookup as _, MockRegistry, Seat, TestSession,
};

/// An asset whose first ability is an `[action]`: [`first_test`]. Its second is
/// the same one step deeper: the test that waits starts another. Its third
/// fails to horror for its controller and a waiting test, and its fourth to
/// horror for everyone. Its fifth ends the scenario before starting a second
/// test.
const OPENER: &str = "_wt_opener";
/// An asset: *"Forced - After you take 1 or more horror: Test \[willpower\] (6).
/// If you fail, gain 7 resources."*
const LISTENER: &str = "_wt_listener";
/// An asset: *"\[action\]: Fight. If a \[skull\] is revealed during this attack,
/// discard the attacked enemy, then test \[willpower\] (6). If you fail, gain 5
/// resources."* No Core card abandons a test between ST.3 and ST.6.
const ABANDONING: &str = "_wt_abandoning";
/// An asset: *"\[fast\]: Gain 8 resources."*
const QUICK: &str = "_wt_quick";
/// A skill card: *"If this test fails, investigator 1 is defeated."*
const FATAL: CardCode = CardCode::from_static("_wt_fatal");

const DEFEAT_THE_PERFORMER: &str = "_wt:defeat-the-performer";
const DISCARD_THE_TARGET: &str = "_wt:discard-the-target";

const SIMPLE: u8 = 0;
const DEEPER: u8 = 1;
const OWN_HORROR: u8 = 2;
const EVERYONES_HORROR: u8 = 3;
const ENDING: u8 = 4;

const INV: InvestigatorId = InvestigatorId(1);
const OTHER: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const ENEMY: EnemyId = EnemyId(100);

fn gain(amount: u8) -> Effect {
    dsl::gain_resources(InvestigatorTarget::You, amount)
}

/// *"Test \[willpower\] (6). If you fail, `on_fail`."* Failed by 3 with nothing
/// committed.
fn test_failing_to(on_fail: Effect) -> Effect {
    dsl::skill_test(SkillKind::Willpower, 6, None, Some(on_fail))
}

/// The test that waits: it gains 5 when it fails.
fn second_test() -> Effect {
    test_failing_to(gain(5))
}

/// It fails to an effect that waits only for this test, and to a second test.
fn first_test() -> Effect {
    test_failing_to(dsl::seq([dsl::after_this_test(gain(2)), second_test()]))
}

fn horror(target: InvestigatorTarget) -> Effect {
    dsl::deal_direct_horror(target, IntExpr::Lit(1))
}

fn action(effect: Effect) -> Ability {
    dsl::activated(1, vec![], effect).into()
}

fn defeat_the_performer(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    cx.defeat_investigators([INV]);
    EngineOutcome::Done
}

fn discard_the_target(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    let Some(DifficultyBasis::Fight(target)) =
        cx.state().current_skill_test().map(|t| t.difficulty_basis)
    else {
        panic!("the clause fires on a Fight's test");
    };
    cx.discard_from_play(target)
        .expect("the attacked enemy is in play");
    EngineOutcome::Done
}

fn asset() -> CardKind {
    CardKind::Asset {
        class: Class::Neutral,
        cost: Some(0),
        xp: None,
        slots: vec![Slot::Hand],
        health: None,
        sanity: None,
        skill_icons: SkillIcons::default(),
        is_fast: false,
        deck_limit: 1,
        uses: None,
        play_only_during_turn: false,
    }
}

fn skill() -> CardKind {
    CardKind::Skill {
        class: Class::Neutral,
        xp: None,
        // One icon: the tests here fail by a margin it doesn't close.
        skill_icons: SkillIcons {
            wild: 1,
            ..SkillIcons::default()
        },
        deck_limit: 1,
        commit_limit: None,
        commit_only_to_own_test: false,
    }
}

fn opener() -> Vec<Ability> {
    vec![
        action(first_test()),
        action(test_failing_to(test_failing_to(second_test()))),
        action(test_failing_to(dsl::seq([
            horror(InvestigatorTarget::You),
            second_test(),
        ]))),
        action(test_failing_to(dsl::for_each(
            ForEachTargets::Investigators(InvestigatorTargetSet::All),
            horror(InvestigatorTarget::Each),
        ))),
        action(test_failing_to(dsl::seq([
            Effect::ReachResolution(1),
            second_test(),
        ]))),
    ]
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| {
        let card =
            |code: &str, name: &str, kind| test_support::test_card_metadata(code, name, kind);
        Registries {
            cards: MockRegistry::new()
                .with_card(card(OPENER, "Mock Opener", asset()))
                .with_card(card(LISTENER, "Mock Listener", asset()))
                .with_card(card(ABANDONING, "Mock Abandoning Weapon", asset()))
                .with_card(card(QUICK, "Mock Quick", asset()))
                .with_card(card(FATAL.as_str(), "Mock Fatal", skill()))
                .with_abilities(OPENER, opener)
                .with_abilities(LISTENER, || {
                    dsl::abilities![dsl::forced_on_event(
                        EventPattern::HarmTaken {
                            kind: HarmKind::Horror,
                            scope: HarmTakenScope::You,
                        },
                        EventTiming::After,
                        test_failing_to(gain(7)),
                    )]
                })
                .with_abilities(ABANDONING, || {
                    dsl::abilities![dsl::activated_as(
                        dsl::fight(0i8, 0u8).with_reveal_clause(RevealClause {
                            symbols: vec![ChaosSymbol::Skull],
                            effect: Box::new(dsl::seq([
                                dsl::native(DISCARD_THE_TARGET),
                                second_test(),
                            ])),
                        }),
                        1,
                        vec![],
                        dsl::seq([]),
                    )]
                })
                .with_abilities(QUICK, || {
                    dsl::abilities![dsl::activated(0, vec![], gain(8))]
                })
                .with_abilities(FATAL, || {
                    dsl::abilities![dsl::adds_result(
                        TestOutcome::Failure,
                        dsl::native(DEFEAT_THE_PERFORMER),
                    )]
                })
                .with_native_effect(DEFEAT_THE_PERFORMER, defeat_the_performer)
                .with_native_effect(DISCARD_THE_TARGET, discard_the_target)
                .build(),
            ..test_support::TEST_REGISTRIES
        }
    });
    *REGISTRIES
}

/// `INV`'s open turn, both seats at one location. `OTHER` leads. Everyone has
/// willpower 3, and the bag holds only a 0.
fn board(inv: Seat, other: Seat) -> TestSession {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(inv.at(HERE))
        .with_seat(other.at(HERE))
        .with_lead(OTHER)
        .with_location(test_support::location(HERE))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}

/// [`board`] with [`OPENER`] and [`LISTENER`] in `INV`'s play area, and
/// [`FATAL`] in hand.
fn table() -> TestSession {
    board(seat(1).in_play([OPENER, LISTENER]).hand([FATAL]), seat(2))
}

/// `INV` resolves `effect` as [`OPENER`]'s, from the menu: part of no action.
fn resolve(session: TestSession, effect: &Effect) -> TestSession {
    let source = AbilitySource::InPlay(session.state().in_play(INV, OPENER));
    session.resolve_in(
        EvalContext::for_controller_with_source(INV, source).with_card_origin(OPENER.into()),
        effect,
    )
}

#[derive(Debug, PartialEq, Eq)]
enum Happened {
    Waits(InvestigatorId, SkillTestWait),
    Started(InvestigatorId),
    Ended(InvestigatorId),
    Gained(InvestigatorId, u8),
}
use Happened::{Ended, Gained, Started, Waits};

/// What happened, in order: tests waiting, starting and ending, and the
/// resources gained.
fn log(session: &TestSession) -> Vec<Happened> {
    session
        .events()
        .iter()
        .filter_map(|event| match event {
            Event::SkillTestWaiting {
                investigator,
                until,
                ..
            } => Some(Waits(*investigator, *until)),
            Event::SkillTestStarted { investigator, .. } => Some(Started(*investigator)),
            Event::SkillTestEnded { investigator } => Some(Ended(*investigator)),
            Event::ResourcesGained {
                investigator,
                amount,
            } => Some(Gained(*investigator, *amount)),
            _ => None,
        })
        .collect()
}

fn card(session: &TestSession, code: &str) -> OptionTarget {
    session.state().card(INV, code)
}

// ---- when it starts --------------------------------------------

/// What waits only for the first test comes before the test waiting for the
/// whole action.
#[test]
fn a_test_started_during_an_actions_test_waits_for_the_action() {
    let session = table()
        .activate(INV, OPENER, SIMPLE)
        .commit(&[])
        .commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_eq!(
        log(&session),
        [
            Started(INV),
            Waits(INV, SkillTestWait::Action),
            Ended(INV),
            Gained(INV, 2),
            Started(INV),
            Gained(INV, 5),
            Ended(INV),
        ]
    );
}

/// `OTHER`'s fast ability keeps every player window standing: three in each
/// test's way to its token, then the turn's own.
#[test]
fn the_turns_player_window_opens_only_after_the_waiting_test() {
    let session = board(seat(1).in_play([OPENER]), seat(2).in_play([QUICK]))
        .activate(INV, OPENER, SIMPLE)
        .skip()
        .commit(&[])
        .skip();
    // The first test is over, and the second has started: this is its window.
    assert_eq!(log(&session).last(), Some(&Started(INV)));
    let session = session.skip().commit(&[]).skip();
    assert_eq!(log(&session).last(), Some(&Ended(INV)));
    session.assert_at_player_window(PhaseStep::TurnPlayerWindow);
    session.skip().assert_at_turn_menu(INV);
}

#[test]
fn a_test_started_during_a_test_outside_an_action_waits_for_that_test() {
    let session = resolve(table(), &test_failing_to(second_test()))
        .commit(&[])
        .commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_eq!(
        log(&session),
        [
            Started(INV),
            Waits(INV, SkillTestWait::Test),
            Ended(INV),
            Started(INV),
            Gained(INV, 5),
            Ended(INV),
        ]
    );
}

/// The action is over by the time the second test runs, so the third waits for
/// the second alone.
#[test]
fn a_test_started_during_a_waiting_test_waits_for_that_one() {
    let session = table()
        .activate(INV, OPENER, DEEPER)
        .commit(&[])
        .commit(&[])
        .commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_eq!(
        log(&session),
        [
            Started(INV),
            Waits(INV, SkillTestWait::Action),
            Ended(INV),
            Started(INV),
            Waits(INV, SkillTestWait::Test),
            Ended(INV),
            Started(INV),
            Gained(INV, 5),
            Ended(INV),
        ]
    );
}

/// The next action's test is part of an action again.
#[test]
fn a_test_waits_for_the_next_action_as_it_did_for_the_first() {
    let session = table()
        .activate(INV, OPENER, SIMPLE)
        .commit(&[])
        .commit(&[])
        .activate(INV, OPENER, SIMPLE)
        .commit(&[]);
    assert_eq!(
        log(&session)[7..],
        [
            Started(INV),
            Waits(INV, SkillTestWait::Action),
            Ended(INV),
            Gained(INV, 2),
            Started(INV),
        ]
    );
}

#[test]
fn the_log_names_the_card_whose_test_waits() {
    let session = table().activate(INV, OPENER, SIMPLE).commit(&[]);
    assert_event!(
        session.events(),
        Event::SkillTestWaiting {
            investigator: INV,
            code: Some(code),
            until: SkillTestWait::Action,
        } if *code == CardCode::new(OPENER)
    );
}

// ---- the lead's order ------------------------------------------

/// Outside an action, [`OPENER`]'s "after this test" and [`LISTENER`]'s test
/// are due at the same moment.
#[test]
fn the_lead_orders_a_waiting_test_and_an_effect_due_after_the_same_test() {
    let both_due = || {
        resolve(
            table(),
            &test_failing_to(dsl::seq([
                dsl::after_this_test(gain(2)),
                horror(InvestigatorTarget::You),
            ])),
        )
        .commit(&[])
        // The listener's Forced ability is clicked when it triggers.
        .confirm()
    };

    let session = both_due();
    assert_eq!(session.prompt().responder, Responder::Lead(OTHER));
    assert_eq!(
        session.offered_targets(),
        [Some(card(&session, OPENER)), Some(card(&session, LISTENER))]
    );

    let opener = card(&session, OPENER);
    let effect_first = session.pick(opener).commit(&[]);
    effect_first.assert_at_turn_menu(INV);
    assert_eq!(
        log(&effect_first),
        [
            Started(INV),
            Waits(INV, SkillTestWait::Test),
            Ended(INV),
            Gained(INV, 2),
            Started(INV),
            Gained(INV, 7),
            Ended(INV),
        ]
    );

    let session = both_due();
    let listener = card(&session, LISTENER);
    let test_first = session.pick(listener).commit(&[]);
    test_first.assert_at_turn_menu(INV);
    assert_eq!(
        log(&test_first),
        [
            Started(INV),
            Waits(INV, SkillTestWait::Test),
            Ended(INV),
            Started(INV),
            Gained(INV, 7),
            Ended(INV),
            Gained(INV, 2),
        ]
    );
}

#[test]
fn the_lead_orders_two_tests_waiting_for_one_action() {
    let session = table()
        .activate(INV, OPENER, OWN_HORROR)
        .commit(&[])
        .confirm();
    assert_eq!(session.prompt().responder, Responder::Lead(OTHER));
    assert_eq!(
        session.offered_targets(),
        [Some(card(&session, OPENER)), Some(card(&session, LISTENER))]
    );
    let listener = card(&session, LISTENER);
    let session = session.pick(listener).commit(&[]).commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_eq!(
        log(&session),
        [
            Started(INV),
            Waits(INV, SkillTestWait::Action),
            Waits(INV, SkillTestWait::Action),
            Ended(INV),
            Started(INV),
            Gained(INV, 7),
            Ended(INV),
            Started(INV),
            Gained(INV, 5),
            Ended(INV),
        ]
    );
}

/// Two tests from one card's ability are the same test twice, so their order
/// decides nothing. A stored game could not tell their options apart either
/// (ADR 0022).
#[test]
fn identical_waiting_tests_are_one_option() {
    let twice = [
        horror(InvestigatorTarget::You),
        horror(InvestigatorTarget::You),
    ];
    let alone = resolve(table(), &test_failing_to(dsl::seq(twice.clone())))
        .commit(&[])
        .confirm()
        .confirm()
        // Neither is asked about.
        .commit(&[])
        .commit(&[]);
    alone.assert_at_turn_menu(INV);
    assert_eq!(
        log(&alone)[4..],
        [
            Started(INV),
            Gained(INV, 7),
            Ended(INV),
            Started(INV),
            Gained(INV, 7),
            Ended(INV),
        ][..]
    );

    let [first, second] = twice;
    let beside_another = resolve(
        table(),
        &test_failing_to(dsl::seq([first, second, dsl::after_this_test(gain(2))])),
    )
    .commit(&[])
    .confirm()
    .confirm();
    let (listener, opener) = (
        card(&beside_another, LISTENER),
        card(&beside_another, OPENER),
    );
    assert_eq!(
        beside_another.offered_targets(),
        [Some(opener.clone()), Some(listener)]
    );
    // The listener's two are left, and need no order.
    let session = beside_another.pick(opener).commit(&[]).commit(&[]);
    session.assert_at_turn_menu(INV);
}

// ---- eliminations, abandoned tests and endings -----------------

/// The card's result comes first, then [`FATAL`]'s defeats its performer.
#[test]
fn an_eliminated_investigators_waiting_test_is_dropped() {
    let session = table().activate(INV, OPENER, SIMPLE).commit(&[FATAL]);
    let opener = card(&session, OPENER);
    let session = session.pick(opener);
    assert_eq!(session.state().investigators[&INV].status, Status::Defeated);
    session.assert_at_turn_menu(OTHER);
    assert_eq!(
        log(&session),
        [Started(INV), Waits(INV, SkillTestWait::Action), Ended(INV)]
    );
}

/// `OTHER`'s listener hears the horror, then the performer is defeated. The
/// turn is still theirs while `OTHER`'s test runs.
#[test]
fn anothers_waiting_test_runs_before_an_eliminated_performers_turn_passes_on() {
    let session = board(
        seat(1).in_play([OPENER]).hand([FATAL]),
        seat(2).in_play([LISTENER]),
    )
    .activate(INV, OPENER, EVERYONES_HORROR)
    .commit(&[FATAL]);
    let opener = card(&session, OPENER);
    let session = session.pick(opener).confirm();
    assert_eq!(session.state().investigators[&INV].status, Status::Defeated);
    assert_eq!(session.state().active_investigator, Some(INV));
    assert_eq!(log(&session).last(), Some(&Started(OTHER)));

    let session = session.commit(&[]);
    session.assert_at_turn_menu(OTHER);
    assert_eq!(
        log(&session),
        [
            Started(INV),
            Waits(OTHER, SkillTestWait::Action),
            Ended(INV),
            Started(OTHER),
            Gained(OTHER, 7),
            Ended(OTHER),
        ]
    );
}

/// The attack's test ends without a verdict once its target has left play.
#[test]
fn a_waiting_test_runs_when_the_first_test_is_abandoned() {
    let session = GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).at(HERE).in_play([ABANDONING]))
        .with_location(test_support::location(HERE))
        .with_enemy(enemy(ENEMY).engaged_with(INV))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Skull]))
        .open_turn(INV)
        .session()
        .activate(INV, ABANDONING, 0)
        .commit(&[])
        .commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_eq!(
        log(&session),
        [
            Started(INV),
            Waits(INV, SkillTestWait::Action),
            Ended(INV),
            Started(INV),
            Gained(INV, 5),
            Ended(INV),
        ]
    );
}

#[test]
fn a_waiting_test_never_starts_once_the_scenario_has_ended() {
    let in_an_action = table().activate(INV, OPENER, ENDING).commit(&[]);
    let outside_one = resolve(
        table(),
        &test_failing_to(dsl::seq([Effect::ReachResolution(1), second_test()])),
    )
    .commit(&[]);
    for (session, until) in [
        (in_an_action, SkillTestWait::Action),
        (outside_one, SkillTestWait::Test),
    ] {
        assert!(session.state().ending.is_some());
        assert_eq!(log(&session), [Started(INV), Waits(INV, until), Ended(INV)]);
    }
}

// ---- an ability with more to do after its test -----------------

/// What follows the test would have to wait with it, which isn't supported.
#[test]
fn an_ability_with_more_to_do_after_its_test_is_rejected_inside_another() {
    let twice = dsl::for_each(
        ForEachTargets::Investigators(InvestigatorTargetSet::All),
        second_test(),
    );
    for effect in [dsl::seq([second_test(), gain(9)]), twice] {
        let session = resolve(table(), &test_failing_to(effect)).commit(&[]);
        let reason = session.expect_rejected();
        assert!(
            reason.contains("more after it"),
            "unexpected reject reason: {reason:?}",
        );
    }
}

#[test]
fn an_ability_with_more_to_do_after_its_test_works_outside_another() {
    let session = resolve(table(), &dsl::seq([second_test(), gain(9)])).commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_eq!(
        log(&session),
        [Started(INV), Gained(INV, 5), Ended(INV), Gained(INV, 9)]
    );
}
