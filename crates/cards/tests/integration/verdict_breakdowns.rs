//! Integration: what the in-flight skill test's total and difficulty are made
//! of, read at the pauses of a real test through [`verdict_as_it_stands`].
//!
//! Every contribution has a name, also after the card that gave it is gone.
//! `glossary/Lasting_Effects.md`: *"The effect continues to affect the game
//! state for the specified duration regardless of whether the card that created
//! the lasting effect is or remains in play."*
//!
//! Runs against `cards::TEST_REGISTRIES`. `cards` has no scenario module, so a
//! `[skull]` is worth what the state's `token_modifiers` says.

use crate::common::attacker;
use card_dsl::dsl::Determination;
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{
    verdict_as_it_stands, Contribution, ContributionSource, ModifierBreakdown, OptionTarget,
    Substitution,
};
use game_core::state::{
    AbilityAddress, AbilitySource, CardCode, CardInstanceId, ChaosBag, ChaosToken, EnemyId,
    GameStateBuilder, InvestigatorId, LocationId, ModifierOrigin, ResolvedTest, SkillKind, UseKind,
};
use game_core::test_support::{
    enemy, horror, location, seat, uses, AnyKind, BoardLookup as _, Seat, TestSession,
};

const ROLAND: &str = "01001";
const DAISY: &str = "01002";
const WENDY: &str = "01005";
/// The Necronomicon 01009: *"Treat each \[elder_sign\] you reveal on a chaos
/// token as a \[auto_fail\]."*
const NECRONOMICON: &str = "01009";
const WENDYS_AMULET: &str = "01014";
const DODGE: &str = "01023";
/// Magnifying Glass 01030: *"You get +1 \[intellect\] while investigating."*
const MAGNIFYING_GLASS: &str = "01030";
/// Hyperawareness 01034: *"\[fast\] Spend 1 resource: You get +1 \[intellect\]
/// for this skill test."*
const HYPERAWARENESS: &str = "01034";
/// The printed order of Hyperawareness's intellect ability, the first of two.
const INTELLECT_ABILITY: usize = 0;
/// Deduction 01039: one intellect icon.
const DEDUCTION: &str = "01039";
/// Switchblade 01044: *"\[action\]: **Fight.** If you succeed by 2 or more,
/// this attack deals +1 damage."*
const SWITCHBLADE: &str = "01044";
/// Burglary 01045: *"\[action\] Exhaust Burglary: **Investigate.** If you
/// succeed, instead of discovering clues, gain 3 resources."*
const BURGLARY: &str = "01045";
/// Lucky! 01080: *"Fast. Play when you would fail a skill test. Get +2 to your
/// skill value for that test."*
const LUCKY: &str = "01080";
/// Knife 01086, whose second ability is *"\[action\] Discard Knife: **Fight.**
/// You get +2 \[combat\] for this attack. This attack deals +1 damage."*
const KNIFE: &str = "01086";
/// Flashlight 01087: *"\[action\] Spend 1 supply: **Investigate.** Your location
/// gets -2 shroud for this investigation."*
const FLASHLIGHT: &str = "01087";
/// Perception 01090: two intellect icons.
const PERCEPTION: &str = "01090";

/// The investigator performing the test.
const INV: InvestigatorId = InvestigatorId(1);
/// A helper at the same location.
const HELPER: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const ENEMY: EnemyId = EnemyId(100);

const INVESTIGATE: TurnAction = TurnAction::Investigate { investigator: INV };

/// `performer`'s open turn at a shroud-3 location, with a lone `token` in the
/// bag.
fn board(performer: impl Into<Seat<AnyKind>>, token: ChaosToken) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(performer)
        .with_location(location(HERE).shroud(3).clues(2))
        .with_chaos_bag(ChaosBag::new([token]))
        .open_turn(INV)
}

/// Use printed ability `index` of the card `code` in play.
fn use_ability(session: TestSession, code: &str, index: u8) -> TestSession {
    let source = AbilitySource::InPlay(session.state().in_play(INV, code));
    session.take(&TurnAction::ActivateAbility {
        investigator: INV,
        source,
        address: AbilityAddress::Printed(index),
    })
}

/// Commit `codes`, then stop at the pause between the result and its
/// consequences.
fn commit_to_the_pause(session: TestSession, codes: &[&str]) -> TestSession {
    let session = session
        .edit_state(|state| state.interactive_acknowledge = true)
        .commit(codes);
    let test = session.state().current_skill_test().expect("a paused test");
    assert!(test.resolved.is_some(), "{:?}", session.prompt());
    session
}

/// An intellect test against 6 with `copies` of Lucky! in hand, stopped at its
/// window by a failing `token`.
fn at_luckys_window(copies: usize, token: ChaosToken) -> TestSession {
    board(
        seat(1).at(HERE).resources(5).hand(vec![LUCKY; copies]),
        token,
    )
    .session()
    .test_skill(INV, SkillKind::Intellect, 6)
    .commit(&[])
}

/// The verdict `session`'s test reads now, with `previewed` counted as
/// committed.
fn previewing(session: &TestSession, previewed: &[&str]) -> ResolvedTest {
    let previewed: Vec<CardCode> = previewed.iter().map(|&code| CardCode::new(code)).collect();
    verdict_as_it_stands(session.state(), TEST_REGISTRIES.cards, &previewed)
        .expect("a test is in flight")
}

/// What the total is made of now.
fn total(session: &TestSession) -> ModifierBreakdown {
    previewing(session, &[]).total_breakdown
}

/// What the difficulty is made of now.
fn difficulty(session: &TestSession) -> ModifierBreakdown {
    previewing(session, &[]).difficulty_breakdown
}

/// The contribution `delta` of an effect of the card `code`, used from
/// `instance` or, with `None`, played from hand.
fn effect_of(code: &str, instance: Option<CardInstanceId>, delta: i8) -> Contribution {
    recorded(card(code, instance), delta)
}

/// The contribution `delta` of the drawn `token`.
fn token(token: ChaosToken, delta: i8) -> Contribution {
    recorded(ModifierOrigin::ChaosToken(token), delta)
}

fn recorded(origin: ModifierOrigin, delta: i8) -> Contribution {
    Contribution {
        source: ContributionSource::Recorded {
            origin: Some(origin),
        },
        delta,
    }
}

fn card(code: &str, instance: Option<CardInstanceId>) -> ModifierOrigin {
    ModifierOrigin::Card {
        code: CardCode::new(code),
        instance,
    }
}

/// The contribution `delta` of the card `code` committed to the test.
fn committed(code: &str, delta: i8) -> Contribution {
    Contribution {
        source: ContributionSource::Committed {
            code: CardCode::new(code),
        },
        delta,
    }
}

/// The 0 an automatic result latched by the drawn `drawn` puts in place.
fn zeroed_by(determination: Determination, drawn: ChaosToken) -> Substitution {
    Substitution {
        value: 0,
        determination,
        origin: Some(ModifierOrigin::ChaosToken(drawn)),
    }
}

/// Intellect 3 with a -1 token fails 6, and so does the 4 the first Lucky!
/// makes it. By the second window it was played from hand and is gone.
#[test]
fn the_token_and_a_played_lucky_are_named() {
    let lucky = OptionTarget::HandCardByCode {
        investigator: INV,
        code: CardCode::new(LUCKY),
    };
    let window = at_luckys_window(2, ChaosToken::Numeric(-1)).pick_nth_at(lucky.clone(), 0);
    assert_eq!(window.offered_at(&lucky), 1, "{:?}", window.prompt());

    let total = total(&window);
    assert_eq!(total.base, 3);
    assert_eq!(
        total.contributions,
        [
            token(ChaosToken::Numeric(-1), -1),
            effect_of(LUCKY, None, 2)
        ]
    );
    assert_eq!(total.substitution, None);
}

#[test]
fn a_token_worth_nothing_is_listed() {
    let session = board(seat(1).at(HERE), ChaosToken::Numeric(0))
        .session()
        .test_skill(INV, SkillKind::Intellect, 3);
    assert_eq!(total(&session).contributions, [], "before the token");

    let session = commit_to_the_pause(session, &[]);
    assert_eq!(
        total(&session).contributions,
        [token(ChaosToken::Numeric(0), 0)]
    );
}

#[test]
fn a_skull_is_named_with_its_value() {
    let session = board(
        seat(1).at(HERE).resources(5).hand([LUCKY]),
        ChaosToken::Skull,
    )
    .session()
    .edit_state(|state| state.token_modifiers.skull = -2)
    .test_skill(INV, SkillKind::Intellect, 6)
    .commit(&[]);
    assert_eq!(
        total(&session).contributions,
        [token(ChaosToken::Skull, -2)]
    );
}

/// Roland Banks 01001: *"\[elder_sign\] effect: +1 for each clue on your
/// location."* The bonus is the token's, not a constant of Roland's card, and
/// it counts the 2 clues there.
#[test]
fn rolands_elder_sign_is_the_tokens() {
    let session = commit_to_the_pause(
        board(seat(1).as_card(ROLAND).at(HERE), ChaosToken::ElderSign)
            .session()
            .test_skill(INV, SkillKind::Willpower, 3),
        &[],
    );
    assert_eq!(
        total(&session).contributions,
        [token(ChaosToken::ElderSign, 2)]
    );
}

/// The discard is a cost, so Knife has left play before the attack's test
/// starts.
#[test]
fn a_knife_discarded_to_attack_is_named() {
    let session = board(seat(1).at(HERE).in_play([KNIFE]), ChaosToken::Numeric(0))
        .with_enemy(enemy(ENEMY).engaged_with(INV))
        .session();
    let knife = session.state().in_play(INV, KNIFE);

    let session = use_ability(session, KNIFE, 1);
    assert!(session.state().investigators[&INV].cards_in_play.is_empty());
    assert_eq!(
        total(&session).contributions,
        [effect_of(KNIFE, Some(knife), 2)]
    );
}

/// An Investigate provokes an attack of opportunity, so the window Dodge
/// 01023's *"Play when an enemy attacks an investigator at your location."*
/// opens comes between using Flashlight and the test.
#[test]
fn a_flashlight_used_under_attack_is_named_in_the_difficulty() {
    let session = board(
        seat(1)
            .at(HERE)
            .resources(1)
            .hand([DODGE])
            .in_play([(FLASHLIGHT, uses(UseKind::Supplies, 3))]),
        ChaosToken::Numeric(0),
    )
    .with_enemy(attacker(ENEMY, 1, 0).engaged_with(INV))
    .session();
    let flashlight = session.state().in_play(INV, FLASHLIGHT);

    let session = use_ability(session, FLASHLIGHT, 0);
    assert!(
        session.state().current_skill_test().is_none(),
        "the attack comes first: {:?}",
        session.prompt()
    );

    let session = session.skip();
    let difficulty = difficulty(&session);
    assert_eq!(difficulty.base, 3, "the printed shroud");
    assert_eq!(
        difficulty.contributions,
        [effect_of(FLASHLIGHT, Some(flashlight), -2)]
    );
    assert_eq!(total(&session).contributions, []);
}

/// Neither Burglary nor Switchblade prints a modifier, so neither is listed.
#[test]
fn a_card_that_prints_no_modifier_is_not_listed() {
    let burglary = use_ability(
        board(seat(1).at(HERE).in_play([BURGLARY]), ChaosToken::Numeric(0)).session(),
        BURGLARY,
        0,
    );
    assert_eq!(difficulty(&burglary).contributions, []);

    let switchblade = use_ability(
        board(
            seat(1).at(HERE).in_play([SWITCHBLADE]),
            ChaosToken::Numeric(0),
        )
        .with_enemy(enemy(ENEMY).engaged_with(INV))
        .session(),
        SWITCHBLADE,
        0,
    );
    assert_eq!(total(&switchblade).contributions, []);
}

#[test]
fn each_payment_for_hyperawareness_is_named() {
    let session = board(
        seat(1).at(HERE).resources(2).in_play([HYPERAWARENESS]),
        ChaosToken::Numeric(0),
    )
    .session()
    .test_skill(INV, SkillKind::Intellect, 3);
    let card = session.state().card(INV, HYPERAWARENESS);
    let instance = session.state().in_play(INV, HYPERAWARENESS);

    let session = session
        .pick_nth_at(card.clone(), INTELLECT_ABILITY)
        .pick_nth_at(card, INTELLECT_ABILITY);
    assert_eq!(
        total(&session).contributions,
        [
            effect_of(HYPERAWARENESS, Some(instance), 1),
            effect_of(HYPERAWARENESS, Some(instance), 1),
        ]
    );
}

/// Three ways a card counts: in play, committed by a helper, and only
/// selected.
#[test]
fn cards_in_play_committed_and_previewed_are_told_apart() {
    let session = board(
        seat(1)
            .at(HERE)
            .hand([DEDUCTION])
            .in_play([MAGNIFYING_GLASS]),
        ChaosToken::Numeric(0),
    )
    .with_seat(seat(2).at(HERE).hand([PERCEPTION]))
    .with_seating([INV, HELPER])
    .session();
    let glass = session.state().in_play(INV, MAGNIFYING_GLASS);

    let session = session.take(&INVESTIGATE).commit(&[PERCEPTION]);
    let in_play = Contribution {
        source: ContributionSource::Card {
            code: CardCode::new(MAGNIFYING_GLASS),
            instance: Some(glass),
        },
        delta: 1,
    };
    assert_eq!(
        total(&session).contributions,
        [in_play.clone(), committed(PERCEPTION, 2)]
    );

    let previewed = Contribution {
        source: ContributionSource::Previewed {
            code: CardCode::new(DEDUCTION),
        },
        delta: 1,
    };
    assert_eq!(
        previewing(&session, &[DEDUCTION])
            .total_breakdown
            .contributions,
        [in_play, committed(PERCEPTION, 2), previewed]
    );
}

/// Lucky!'s ruling (<https://arkhamdb.com/card/01080>): *"If you reveal an
/// \[auto_fail\] auto-fail token, your total skill value is considered to be 0,
/// overriding any modifiers."* What it overrides is still listed.
#[test]
fn an_auto_fail_token_is_the_cause_and_the_rest_stays_listed() {
    let session = commit_to_the_pause(
        board(seat(1).at(HERE).hand([PERCEPTION]), ChaosToken::AutoFail)
            .session()
            .test_skill(INV, SkillKind::Intellect, 3),
        &[PERCEPTION],
    );
    let verdict = previewing(&session, &[]);
    assert_eq!((verdict.total, verdict.difficulty), (0, 3));
    assert_eq!(
        verdict.total_breakdown,
        ModifierBreakdown {
            base: 3,
            contributions: vec![committed(PERCEPTION, 2)],
            substitution: Some(zeroed_by(
                Determination::AutomaticFailure,
                ChaosToken::AutoFail
            )),
        }
    );
    assert_eq!(verdict.difficulty_breakdown.substitution, None);
}

/// Wendy Adams 01005: *"\[elder_sign\] effect: +0. If Wendy's Amulet is in play,
/// you automatically succeed instead."* Her ruling
/// (<https://arkhamdb.com/card/01005>) puts it on the difficulty: *"If a skill
/// test automatically succeeds, the total difficulty of that test is considered
/// 0."*
#[test]
fn wendys_elder_sign_is_the_cause_on_the_difficulty() {
    let session = commit_to_the_pause(
        board(
            seat(1).as_card(WENDY).at(HERE).in_play([WENDYS_AMULET]),
            ChaosToken::ElderSign,
        )
        .session()
        .test_skill(INV, SkillKind::Willpower, 9),
        &[],
    );
    let verdict = previewing(&session, &[]);
    assert_eq!((verdict.total, verdict.difficulty), (4, 0));
    assert_eq!(
        verdict.difficulty_breakdown,
        ModifierBreakdown {
            base: 9,
            contributions: vec![],
            substitution: Some(zeroed_by(
                Determination::AutomaticSuccess,
                ChaosToken::ElderSign
            )),
        }
    );
    assert_eq!(verdict.total_breakdown.substitution, None);
}

/// The Necronomicon has Daisy's elder sign fail the test, and the cause is
/// still the token she drew.
#[test]
fn under_the_necronomicon_the_drawn_elder_sign_is_the_cause() {
    let session = commit_to_the_pause(
        board(
            seat(1)
                .as_card(DAISY)
                .at(HERE)
                .threat_area([(NECRONOMICON, horror(3))]),
            ChaosToken::ElderSign,
        )
        .session()
        .test_skill(INV, SkillKind::Willpower, 3),
        &[],
    );
    assert_eq!(
        total(&session).substitution,
        Some(zeroed_by(
            Determination::AutomaticFailure,
            ChaosToken::ElderSign
        ))
    );
}

/// The stored verdict is what a client explains the result with, so it keeps
/// the breakdowns the test was decided by when the board then changes.
#[test]
fn at_the_acknowledge_pause_the_stored_verdict_carries_its_breakdowns() {
    let session = board(
        seat(1)
            .at(HERE)
            .hand([PERCEPTION])
            .in_play([(FLASHLIGHT, uses(UseKind::Supplies, 3))])
            .in_play([MAGNIFYING_GLASS]),
        ChaosToken::Numeric(-1),
    )
    .session();
    let flashlight = session.state().in_play(INV, FLASHLIGHT);
    let glass = session.state().in_play(INV, MAGNIFYING_GLASS);

    let session = commit_to_the_pause(use_ability(session, FLASHLIGHT, 0), &[PERCEPTION])
        .edit_state(|state| {
            let performer = state.investigators.get_mut(&INV).expect("seated");
            performer.cards_in_play.clear();
        });
    let stored = session
        .state()
        .current_skill_test()
        .and_then(|test| test.resolved.as_deref())
        .expect("the result is stored");
    assert_eq!(
        stored.total_breakdown,
        ModifierBreakdown {
            base: 3,
            contributions: vec![
                Contribution {
                    source: ContributionSource::Card {
                        code: CardCode::new(MAGNIFYING_GLASS),
                        instance: Some(glass),
                    },
                    delta: 1,
                },
                token(ChaosToken::Numeric(-1), -1),
                committed(PERCEPTION, 2),
            ],
            substitution: None,
        }
    );
    assert_eq!(
        stored.difficulty_breakdown,
        ModifierBreakdown {
            base: 3,
            contributions: vec![effect_of(FLASHLIGHT, Some(flashlight), -2)],
            substitution: None,
        }
    );
    assert_eq!((stored.total, stored.difficulty), (5, 1));
    assert_ne!(
        total(&session),
        stored.total_breakdown,
        "a read of the board as it is now would contradict the result"
    );
}
