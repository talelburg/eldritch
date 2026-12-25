//! [`Effect::AfterThisTest`]: an effect queued during a skill test waits until
//! the test is over, then resolves before whatever the test was part of goes on.
//!
//! Baseball Bat 01074 is the corpus consumer (*"If a \[skull\] or \[auto_fail\]
//! symbol is revealed during this attack, discard Baseball Bat after the
//! attack resolves."*, `data/arkhamdb-snapshot/pack/core/core.json`), tested
//! against the real registry in `crates/cards/tests/integration/baseball_bat.rs`.
//!
//! Synthetic cards only (ADR 0016). Most bodies gain a number of resources that
//! names them, so [`log`] reads as the order in which things happened.

use std::sync::LazyLock;

use card_dsl::card_data::{CardCode, CardKind, Class, SkillIcons, Slot};
use card_dsl::dsl::{
    self, Ability, ChaosSymbol, ConstantEffect, Effect, EventPattern, EventTiming, HarmKind,
    HarmTakenScope, IntExpr, InvestigatorTarget, Quantity, RevealClause, ScenarioSymbol,
    TestOutcome, TokenOutcome,
};
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx, OptionTarget, Registries, Responder};
use game_core::event::Event;
use game_core::scenario::{ScenarioId, ScenarioModule, ScenarioRegistry};
use game_core::state::{
    AbilitySource, ChaosBag, ChaosToken, DifficultyBasis, EnemyId, GameStateBuilder,
    InvestigatorId, LocationId, SkillKind, Status, Zone,
};
use game_core::test_support::{
    self, seat, BoardLookup as _, MockRegistry, TestSession, NO_OP_MODULE,
};
use game_core::{assert_event, assert_event_count, assert_event_sequence, assert_no_event};

const SCENARIO: &str = "_att_scenario";
const REFERENCE: CardCode = CardCode::from_static("_att_reference");

/// An asset with no ability, the source of the tests started here.
const SOURCE: &str = "_att_source";
/// An asset: *"Forced - After you take 1 or more horror: gain 7 resources."*
const LISTENER: &str = "_att_listener";
/// A skill card: *"If this test fails, after this test, gain 2 resources."*
const WAITER: CardCode = CardCode::from_static("_att_waiter");
/// A skill card: *"If this test fails, gain 6 resources."*
const PLAIN: CardCode = CardCode::from_static("_att_plain");

/// Weapon: *"\[action\]: Fight. If a \[skull\] is revealed during this attack,
/// discard this card after the attack resolves."*
const WEAPON: &str = "_att_weapon";
/// As [`WEAPON`], and the clause also discards this card at once.
const EAGER: &str = "_att_eager";
/// As [`WEAPON`], and the clause also discards the attacked enemy, so the test
/// is abandoned before ST.6. No Core card does that between ST.3 and ST.6.
const ABANDONING: &str = "_att_abandoning";
/// As [`WEAPON`], and it cannot leave play.
const PINNED: &str = "_att_pinned";

const DEFEAT_THE_PERFORMER: &str = "_att:defeat-the-performer";
const DISCARD_THE_TARGET: &str = "_att:discard-the-target";

const INV: InvestigatorId = InvestigatorId(1);
const OTHER: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const ENEMY: EnemyId = EnemyId(100);

fn gain(amount: u8) -> Effect {
    dsl::gain_resources(InvestigatorTarget::You, amount)
}

/// The mock reference card: on a failure, a `[skull]` gains 1 resource after
/// the test.
fn symbols() -> Vec<Ability> {
    dsl::abilities![dsl::scenario_symbol(
        ScenarioSymbol::Skull,
        TokenOutcome {
            on_fail: Some(dsl::after_this_test(gain(1))),
            ..TokenOutcome::default()
        },
    )]
}

static MODULE: ScenarioModule = ScenarioModule {
    reference_card: Some(&REFERENCE),
    ..NO_OP_MODULE
};

fn module_for(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    (id.as_str() == SCENARIO).then_some(&MODULE)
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
        // One icon each: the tests here fail by a margin no commit closes.
        skill_icons: SkillIcons {
            wild: 1,
            ..SkillIcons::default()
        },
        deck_limit: 1,
        commit_limit: None,
        commit_only_to_own_test: false,
    }
}

/// A costless `[action]` Fight whose `[skull]` clause does `clause`.
fn fight_with_skull_clause(clause: Effect) -> Vec<Ability> {
    dsl::abilities![dsl::activated_as(
        dsl::fight(0i8, 0u8).with_reveal_clause(RevealClause {
            symbols: vec![ChaosSymbol::Skull],
            effect: Box::new(clause),
        }),
        1,
        vec![],
        dsl::seq([]),
    )]
}

fn discard_after_this_test() -> Effect {
    dsl::after_this_test(dsl::discard_self())
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| {
        let card =
            |code: CardCode, name: &str, kind| test_support::test_card_metadata(code, name, kind);
        Registries {
            cards: MockRegistry::new()
                .with_card(card(SOURCE.into(), "Mock Source", asset()))
                .with_card(card(LISTENER.into(), "Mock Listener", asset()))
                .with_card(card(WAITER, "Mock Waiter", skill()))
                .with_card(card(PLAIN, "Mock Plain", skill()))
                .with_card(card(WEAPON.into(), "Mock Weapon", asset()))
                .with_card(card(EAGER.into(), "Mock Eager Weapon", asset()))
                .with_card(card(ABANDONING.into(), "Mock Abandoning Weapon", asset()))
                .with_card(card(PINNED.into(), "Mock Pinned Weapon", asset()))
                .with_abilities(REFERENCE, symbols)
                .with_abilities(LISTENER, || {
                    dsl::abilities![dsl::forced_on_event(
                        EventPattern::HarmTaken {
                            kind: HarmKind::Horror,
                            scope: HarmTakenScope::You,
                        },
                        EventTiming::After,
                        gain(7),
                    )]
                })
                .with_abilities(WAITER, || {
                    dsl::abilities![dsl::adds_result(
                        TestOutcome::Failure,
                        dsl::after_this_test(gain(2)),
                    )]
                })
                .with_abilities(PLAIN, || {
                    dsl::abilities![dsl::adds_result(TestOutcome::Failure, gain(6))]
                })
                .with_abilities(
                    WEAPON,
                    || fight_with_skull_clause(discard_after_this_test()),
                )
                .with_abilities(EAGER, || {
                    fight_with_skull_clause(dsl::seq([
                        discard_after_this_test(),
                        dsl::discard_self(),
                    ]))
                })
                .with_abilities(ABANDONING, || {
                    fight_with_skull_clause(dsl::seq([
                        discard_after_this_test(),
                        dsl::native(DISCARD_THE_TARGET),
                    ]))
                })
                .with_abilities(PINNED, || {
                    let mut abilities = fight_with_skull_clause(discard_after_this_test());
                    abilities.push(Ability::from(dsl::constant(
                        ConstantEffect::CannotLeavePlay,
                    )));
                    abilities
                })
                .with_native_effect(DEFEAT_THE_PERFORMER, defeat_the_performer)
                .with_native_effect(DISCARD_THE_TARGET, discard_the_target)
                .build(),
            scenarios: &ScenarioRegistry { module_for },
        }
    });
    *REGISTRIES
}

/// `INV`'s open turn, with `OTHER`, who leads, at the same location. `INV` has
/// willpower 3 and [`SOURCE`] and [`LISTENER`] in play, `OTHER` holds `helps`,
/// and the bag holds only `token`.
fn table(token: ChaosToken, helps: &[CardCode]) -> TestSession {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(
            seat(1)
                .at(HERE)
                .skill(SkillKind::Willpower, 3)
                .in_play([SOURCE, LISTENER])
                .hand([WAITER, PLAIN]),
        )
        .with_seat(seat(2).at(HERE).hand(helps.iter().cloned()))
        .with_lead(OTHER)
        .with_location(test_support::location(HERE))
        .with_chaos_bag(ChaosBag::new([token]))
        .with_scenario_id(ScenarioId::new(SCENARIO))
        .open_turn(INV)
        .session()
}

/// *"Test \[willpower\] (6). If you fail, `on_fail`."* Failed by 3 with nothing
/// committed.
fn test_failing_to(on_fail: Effect) -> Effect {
    Effect::SkillTest {
        skill: SkillKind::Willpower,
        difficulty: 6,
        on_success: None,
        on_fail: Some(Box::new(on_fail)),
    }
}

/// `INV` resolves `effect` as [`SOURCE`]'s.
fn resolve(session: TestSession, effect: &Effect) -> TestSession {
    let source = AbilitySource::InPlay(session.state().in_play(INV, SOURCE));
    session.resolve_in(EvalContext::for_controller_with_source(INV, source), effect)
}

/// `INV` alone commits nothing to a test failing to `on_fail`, drawing `token`.
fn fail(token: ChaosToken, on_fail: Effect) -> TestSession {
    resolve(table(token, &[]), &test_failing_to(on_fail)).commit(&[])
}

#[derive(Debug, PartialEq, Eq)]
enum Happened {
    TestEnded,
    Gained(InvestigatorId, u8),
}

/// What happened, in order: the ends of tests and the resources gained.
fn log(session: &TestSession) -> Vec<Happened> {
    session
        .events()
        .iter()
        .filter_map(|event| match event {
            Event::SkillTestEnded { .. } => Some(Happened::TestEnded),
            Event::ResourcesGained {
                investigator,
                amount,
            } => Some(Happened::Gained(*investigator, *amount)),
            _ => None,
        })
        .collect()
}

fn source_card(session: &TestSession) -> OptionTarget {
    session.state().card(INV, SOURCE)
}

// ---- when it resolves ------------------------------------------

/// Alone, it starts unasked.
#[test]
fn a_skulls_waiting_effect_resolves_once_the_test_has_ended() {
    let session = fail(ChaosToken::Skull, dsl::seq([]));
    session.assert_at_turn_menu(INV);
    assert_eq!(
        log(&session),
        [Happened::TestEnded, Happened::Gained(INV, 1)]
    );
}

#[test]
fn a_waiting_effect_scales_with_the_margin_of_its_test() {
    let session = fail(
        ChaosToken::Numeric(0),
        dsl::after_this_test(dsl::deal_direct_horror(
            InvestigatorTarget::You,
            IntExpr::Count(Quantity::SkillTestFailedBy),
        )),
    );
    session.assert_at_turn_menu(INV);
    assert_event_sequence!(
        session.events(),
        Event::SkillTestEnded { .. },
        Event::HorrorPlacedOnInvestigator {
            investigator: INV,
            amount: 3,
        },
    );
}

#[test]
fn a_waiting_effect_can_ask_a_question() {
    let session = fail(
        ChaosToken::Numeric(0),
        dsl::after_this_test(dsl::choose_one([("Three", gain(3)), ("Four", gain(4))])),
    );
    assert_eq!(log(&session), [Happened::TestEnded]);
    let session = session.pick_nth(1);
    session.assert_at_turn_menu(INV);
    assert_eq!(
        log(&session),
        [Happened::TestEnded, Happened::Gained(INV, 4)]
    );
}

/// The first test is over, so a second can start.
#[test]
fn a_waiting_effect_can_start_a_skill_test() {
    let session = fail(
        ChaosToken::Numeric(0),
        dsl::after_this_test(test_failing_to(gain(3))),
    )
    .commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_eq!(
        log(&session),
        [
            Happened::TestEnded,
            Happened::Gained(INV, 3),
            Happened::TestEnded
        ]
    );
}

/// `glossary/Nested_Sequences.md`: a sequence a forced ability starts *"must
/// complete before returning to the sequence that spawned it."* The waiting
/// horror sets off the listener's Forced ability, which resolves before the
/// effect the test was part of goes on.
#[test]
fn what_a_waiting_effect_causes_resolves_before_the_effect_enclosing_the_test() {
    let effect = dsl::seq([
        test_failing_to(dsl::after_this_test(dsl::deal_direct_horror(
            InvestigatorTarget::You,
            IntExpr::Lit(1),
        ))),
        gain(9),
    ]);
    let session = resolve(table(ChaosToken::Numeric(0), &[]), &effect).commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_eq!(
        log(&session),
        [
            Happened::TestEnded,
            Happened::Gained(INV, 7),
            Happened::Gained(INV, 9)
        ]
    );
}

#[test]
fn with_no_skill_test_in_flight_there_is_nothing_to_wait_for() {
    let session = table(ChaosToken::Numeric(0), &[]).resolve(INV, &dsl::after_this_test(gain(3)));
    let reason = session.expect_rejected();
    assert!(
        reason.contains("no skill test in flight"),
        "unexpected reject reason: {reason:?}",
    );
}

// ---- the lead's order ------------------------------------------

/// The performer isn't the lead. A card on the board is clicked, and the token
/// is a button.
#[test]
fn the_lead_picks_which_of_two_waiting_effects_resolves_first() {
    let two = || fail(ChaosToken::Skull, dsl::after_this_test(gain(3)));

    let session = two();
    let prompt = session.prompt();
    assert_eq!(prompt.prompt, "Choose which effect resolves next.");
    assert_eq!(prompt.responder, Responder::Lead(OTHER));
    assert!(!prompt.skippable);
    assert_eq!(
        session.offered_targets(),
        [Some(source_card(&session)), None]
    );
    assert_eq!(session.offered_labels(), ["Mock Source", "Skull token"]);
    assert_eq!(log(&session), [Happened::TestEnded]);

    let card = source_card(&session);
    let card_first = session.pick(card);
    card_first.assert_at_turn_menu(INV);
    assert_eq!(
        log(&card_first),
        [
            Happened::TestEnded,
            Happened::Gained(INV, 3),
            Happened::Gained(INV, 1)
        ]
    );

    let token_first = two().pick_unanchored("Skull token");
    token_first.assert_at_turn_menu(INV);
    assert_eq!(
        log(&token_first),
        [
            Happened::TestEnded,
            Happened::Gained(INV, 1),
            Happened::Gained(INV, 3)
        ]
    );
}

#[test]
fn three_waiting_effects_are_asked_about_twice() {
    let session = resolve(
        table(ChaosToken::Skull, &[]),
        &test_failing_to(dsl::after_this_test(gain(3))),
    )
    .commit(&[WAITER]);
    assert_eq!(
        session.offered_labels(),
        ["Mock Source", "Skull token", "Mock Waiter"]
    );
    let session = session.pick_unanchored("Mock Waiter");
    assert_eq!(session.offered_labels(), ["Mock Source", "Skull token"]);
    let session = session.pick_unanchored("Skull token");
    session.assert_at_turn_menu(INV);
    assert_eq!(
        log(&session),
        [
            Happened::TestEnded,
            Happened::Gained(INV, 2),
            Happened::Gained(INV, 1),
            Happened::Gained(INV, 3)
        ]
    );
}

/// The first effect's consequences and questions come before the next pick.
#[test]
fn a_waiting_effect_finishes_with_all_it_causes_before_the_lead_is_asked_again() {
    let session = resolve(
        table(ChaosToken::Skull, &[]),
        &test_failing_to(dsl::after_this_test(dsl::deal_direct_horror(
            InvestigatorTarget::You,
            IntExpr::Lit(1),
        ))),
    )
    .commit(&[WAITER]);
    let card = source_card(&session);
    let session = session.pick(card);
    assert_eq!(session.offered_labels(), ["Skull token", "Mock Waiter"]);
    assert_eq!(
        log(&session),
        [Happened::TestEnded, Happened::Gained(INV, 7)]
    );
}

// ---- ST.7 ------------------------------------------------------

/// Nothing to order: the skull's part waits, so the card's is the only result.
#[test]
fn an_effect_that_only_waits_is_not_among_the_results_to_order() {
    let session = fail(ChaosToken::Skull, gain(3));
    session.assert_at_turn_menu(INV);
    assert_eq!(
        log(&session),
        [
            Happened::Gained(INV, 3),
            Happened::TestEnded,
            Happened::Gained(INV, 1)
        ]
    );
}

#[test]
fn a_result_with_a_part_that_waits_is_ordered_and_its_other_part_applied() {
    let session = resolve(
        table(ChaosToken::Numeric(0), &[]),
        &test_failing_to(dsl::seq([gain(3), dsl::after_this_test(gain(4))])),
    )
    .commit(&[PLAIN]);
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));
    let card = source_card(&session);
    let session = session.pick(card);
    session.assert_at_turn_menu(INV);
    assert_eq!(
        log(&session),
        [
            Happened::Gained(INV, 3),
            Happened::Gained(INV, 6),
            Happened::TestEnded,
            Happened::Gained(INV, 4)
        ]
    );
}

// ---- eliminations and endings ----------------------------------

/// The skull's effect was the performer's. The committed card's is the
/// helper's.
#[test]
fn a_performer_eliminated_during_the_test_loses_their_waiting_effect_only() {
    let session = resolve(
        table(ChaosToken::Skull, &[WAITER]),
        &test_failing_to(dsl::native(DEFEAT_THE_PERFORMER)),
    )
    .commit(&[WAITER])
    .commit(&[]);
    assert_eq!(session.state().investigators[&INV].status, Status::Defeated);
    assert_eq!(
        log(&session)[..2],
        [Happened::TestEnded, Happened::Gained(OTHER, 2)]
    );
    assert!(!log(&session).contains(&Happened::Gained(INV, 1)));
}

#[test]
fn an_investigator_eliminated_by_one_waiting_effect_loses_their_others() {
    let session = resolve(
        table(ChaosToken::Skull, &[WAITER]),
        &test_failing_to(dsl::after_this_test(dsl::native(DEFEAT_THE_PERFORMER))),
    )
    .commit(&[WAITER])
    .commit(&[]);
    let card = source_card(&session);
    let session = session.pick(card);
    assert_eq!(
        log(&session)[..2],
        [Happened::TestEnded, Happened::Gained(OTHER, 2)]
    );
    assert!(!log(&session).contains(&Happened::Gained(INV, 1)));
}

#[test]
fn nothing_waiting_resolves_once_the_scenario_has_ended() {
    let session = fail(ChaosToken::Skull, Effect::ReachResolution(1));
    assert!(session.state().ending.is_some());
    assert_eq!(log(&session), [Happened::TestEnded]);
}

/// ADR 0004: the one already under way completes.
#[test]
fn a_waiting_effect_that_ends_the_scenario_completes_and_the_next_never_starts() {
    let session = fail(
        ChaosToken::Skull,
        dsl::after_this_test(dsl::seq([Effect::ReachResolution(1), gain(3)])),
    );
    let card = source_card(&session);
    let session = session.pick(card);
    assert!(session.state().ending.is_some());
    assert_eq!(
        log(&session),
        [Happened::TestEnded, Happened::Gained(INV, 3)]
    );
}

// ---- "discard this card" ---------------------------------------

/// `INV`, with combat 5, attacks a fight-3, health-3 enemy with `weapon`,
/// drawing `token` and committing nothing.
fn attack(weapon: &str, token: ChaosToken) -> TestSession {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(
            seat(1)
                .at(HERE)
                .skill(SkillKind::Combat, 5)
                .in_play([weapon]),
        )
        .with_location(test_support::location(HERE))
        .with_enemy(
            test_support::enemy(ENEMY)
                .fight(3)
                .health(3)
                .engaged_with(INV),
        )
        .open_turn(INV)
        .with_chaos_bag(ChaosBag::new([token]))
        .session()
        .activate(INV, weapon, 0)
        .commit(&[])
}

#[test]
fn a_card_discarded_after_the_test_goes_once_the_test_has_ended() {
    let session = attack(WEAPON, ChaosToken::Skull);
    session.assert_at_turn_menu(INV);
    assert_event_sequence!(
        session.events(),
        Event::SkillTestSucceeded { .. },
        Event::EnemyDamaged { .. },
        Event::SkillTestEnded { .. },
        Event::CardDiscarded { code, from: Zone::InPlay, .. } if *code == CardCode::new(WEAPON),
    );
    assert_eq!(
        session.state().investigators[&INV].discard,
        vec![CardCode::new(WEAPON)]
    );
}

#[test]
fn a_test_whose_clause_never_fired_discards_nothing() {
    let session = attack(WEAPON, ChaosToken::Numeric(0));
    session.assert_at_turn_menu(INV);
    assert_no_event!(session.events(), Event::CardDiscarded { .. });
    assert!(session.state().investigators[&INV].discard.is_empty());
}

/// Abandoned: no verdict, no damage, and what was waiting resolves all the
/// same.
#[test]
fn a_test_abandoned_because_its_target_left_play_still_releases_what_waited() {
    let session = attack(ABANDONING, ChaosToken::Skull);
    session.assert_at_turn_menu(INV);
    assert_no_event!(session.events(), Event::SkillTestSucceeded { .. });
    assert_no_event!(session.events(), Event::SkillTestFailed { .. });
    assert_event_sequence!(
        session.events(),
        Event::SkillTestEnded { .. },
        Event::CardDiscarded { code, from: Zone::InPlay, .. }
            if *code == CardCode::new(ABANDONING),
    );
    assert_eq!(
        session.state().investigators[&INV].discard,
        vec![CardCode::new(ABANDONING)]
    );
}

/// `glossary/Delayed_Effects.md`: *"A delayed effect affects all specified
/// entities that are in the specified game area and eligible at the time the
/// delayed effect resolves."*
#[test]
fn a_card_already_gone_from_play_is_not_discarded_again() {
    let session = attack(EAGER, ChaosToken::Skull);
    session.assert_at_turn_menu(INV);
    assert_event!(session.events(), Event::SkillTestEnded { .. });
    assert_event_count!(session.events(), 1, Event::CardDiscarded { .. });
    assert_eq!(
        session.state().investigators[&INV].discard,
        vec![CardCode::new(EAGER)]
    );
}

/// `glossary/Cannot.md`: *"The word "cannot" is absolute, and cannot be
/// countermanded by other abilities."* No corpus card does both, so it rejects
/// rather than dropping the discard unseen.
#[test]
fn a_card_that_cannot_leave_play_is_rejected() {
    let session = attack(PINNED, ChaosToken::Skull);
    let reason = session.expect_rejected();
    assert!(
        reason.contains("cannot leave play"),
        "unexpected reject reason: {reason:?}",
    );
}
