//! A deal of damage and horror is assigned in one prompt: what the prompt
//! offers and says, what it settles before asking, which answers it refuses,
//! and the whole assignment landing at once. Driven through real attacks and
//! harm with the corpus registry.
//!
//! The rules are step 1 of `glossary/Dealing_Damage_Horror.md`: *"An asset
//! cannot be assigned damage beyond the amount of damage it would take to
//! defeat the card, and cannot be assigned horror beyond the amount of horror
//! it would take to defeat the card."* and *"All damage/horror that cannot be
//! assigned to an asset must be assigned to the investigator."*

use card_dsl::card_data::CardCode;
use cards::impls::{beat_cop, bulletproof_vest, guard_dog, holy_rosary, roland_banks};
use cards::{codes, TEST_REGISTRIES};
use game_core::action::InputResponse;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{HarmAmount, InputKind, OptionId, OptionTarget};
use game_core::state::{
    Assignment, ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId, LocationId,
};
use game_core::test_support::{
    self, enemy, location, seat, BoardLookup as _, CardSetup, SeatCard, Share, TestSession,
};

use crate::common;

// Roland Banks: 9 health, 5 sanity
// Beat Cop: 2 health, 2 sanity
// Guard Dog: 3 health, 1 sanity, retaliate reaction
// Holy Rosary: 2 sanity, no health
// Bulletproof Vest: 4 health, no sanity
// Ghoul Priest: attacks for 2 damage and 2 horror; Retaliate

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(101);
const PRIEST: EnemyId = EnemyId(7);

/// Roland's turn, controlling `in_play`, with the Ghoul Priest engaged with
/// him. Every skill test fails.
fn with_priest<C: Into<SeatCard>>(in_play: impl IntoIterator<Item = C>) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(
            seat(1)
                .as_card(roland_banks::CODE)
                .at(HERE)
                .in_play(in_play)
                // Cards to draw, so no empty-deck horror joins the attack's.
                .deck([guard_dog::CODE; 5]),
        )
        .with_enemy(enemy(PRIEST).as_card(codes::GHOUL_PRIEST).engaged_with(INV))
        .with_chaos_bag(ChaosBag::new([ChaosToken::AutoFail]))
        .open_turn(INV)
}

/// The Ghoul Priest's attack of opportunity on Roland, who controls `in_play`
/// and takes the draw action, up to the first prompt it asks.
fn attacked(in_play: &[CardCode]) -> TestSession {
    with_priest(in_play.iter().cloned())
        .session()
        .take(&TurnAction::Draw { investigator: INV })
}

/// Roland taking `damage` with `in_play`, up to the first prompt it asks.
fn dealt(in_play: &[CardCode], damage: u8) -> TestSession {
    with_priest(in_play.iter().cloned())
        .session()
        .take_damage(INV, damage)
}

/// The damage and horror on Roland's own card.
fn own_harm(session: &TestSession) -> (u8, u8) {
    let investigator = &session.state().investigators[&INV];
    (investigator.damage(), investigator.horror())
}

/// Assert that `session` rests at a prompt to assign `asked`, offering exactly
/// `offered`: each card's label, anchor and limit, in order.
#[track_caller]
fn assert_asks(
    session: &TestSession,
    asked: HarmAmount,
    offered: &[(&str, OptionTarget, HarmAmount)],
) {
    let prompt = session.prompt();
    assert_eq!(prompt.kind, InputKind::Assign(asked), "{prompt:?}");
    let options: Vec<_> = prompt
        .options
        .iter()
        .map(|option| {
            (
                option.label.as_str(),
                option.target.clone().expect("every option is a card"),
                option.limit.expect("every option says what it can take"),
            )
        })
        .collect();
    assert_eq!(options, offered);
}

/// One prompt carries the whole deal, and offers the assets and then the
/// investigator, each with what it can take.
#[test]
fn an_attack_asks_for_its_whole_deal_in_one_prompt() {
    let session = attacked(&[beat_cop::CODE]);
    let cop = session.state().card(INV, beat_cop::CODE);

    assert_eq!(
        session.prompt().prompt,
        "Ghoul Priest attacks: assign 2 damage and 2 horror"
    );
    assert_asks(
        &session,
        HarmAmount::new(2, 2),
        &[
            ("Beat Cop", cop, HarmAmount::new(2, 2)),
            (
                "Roland Banks",
                session.state().investigator_card(INV),
                HarmAmount::new(2, 2),
            ),
        ],
    );
}

/// An asset's limit is what would defeat it, less what is on it, however much
/// is dealt. The investigator can take all that is asked.
#[test]
fn an_assets_limit_is_what_would_still_defeat_it() {
    let damaged = (beat_cop::CODE, test_support::damage(1));
    let session = with_priest([damaged, (guard_dog::CODE, CardSetup::default())])
        .session()
        .take(&TurnAction::Draw { investigator: INV });
    let cop = session.state().card(INV, beat_cop::CODE);
    let dog = session.state().card(INV, guard_dog::CODE);

    assert_asks(
        &session,
        HarmAmount::new(2, 2),
        &[
            ("Beat Cop", cop, HarmAmount::new(1, 2)),
            ("Guard Dog", dog, HarmAmount::new(3, 1)),
            (
                "Roland Banks",
                session.state().investigator_card(INV),
                HarmAmount::new(2, 2),
            ),
        ],
    );
}

/// All of a kind is asked for when the assets can take only part of it, though
/// some of it can only be the investigator's.
#[test]
fn more_damage_than_the_assets_can_take_is_all_asked_for() {
    let session = dealt(&[beat_cop::CODE], 5);
    let cop = session.state().card(INV, beat_cop::CODE);

    assert_asks(
        &session,
        HarmAmount::new(5, 0),
        &[
            ("Beat Cop", cop.clone(), HarmAmount::new(2, 0)),
            (
                "Roland Banks",
                session.state().investigator_card(INV),
                HarmAmount::new(5, 0),
            ),
        ],
    );

    let me = session.state().investigator_card(INV);
    let session = session.assign([(cop, Share::damage(2)), (me, Share::damage(3))]);
    assert_eq!(own_harm(&session), (3, 0));
    session.assert_at_turn_menu(INV);
}

/// Horror no asset can take is the investigator's before the prompt goes up:
/// the prompt asks only about the damage, and its text still gives the whole
/// deal.
#[test]
fn horror_no_asset_can_take_is_assigned_before_the_prompt() {
    let session = attacked(&[bulletproof_vest::CODE]);
    let vest = session.state().card(INV, bulletproof_vest::CODE);

    assert_eq!(
        session.prompt().prompt,
        "Ghoul Priest attacks: assign 2 damage and 2 horror"
    );
    assert_asks(
        &session,
        HarmAmount::new(2, 0),
        &[
            ("Bulletproof Vest", vest, HarmAmount::new(4, 0)),
            (
                "Roland Banks",
                session.state().investigator_card(INV),
                HarmAmount::new(2, 0),
            ),
        ],
    );
    assert_eq!(
        common::assigned(&session),
        Assignment {
            investigator_horror: 2,
            ..Assignment::default()
        }
    );
    assert_eq!(own_harm(&session), (0, 0), "assigned, not placed");
}

/// Damage no asset can take is the investigator's before the prompt goes up, as
/// horror is, and lands together with the horror then assigned.
#[test]
fn damage_no_asset_can_take_is_assigned_before_the_prompt() {
    let session = attacked(&[holy_rosary::CODE]);
    let rosary = session.state().card(INV, holy_rosary::CODE);

    assert_asks(
        &session,
        HarmAmount::new(0, 2),
        &[
            ("Holy Rosary", rosary.clone(), HarmAmount::new(0, 2)),
            (
                "Roland Banks",
                session.state().investigator_card(INV),
                HarmAmount::new(0, 2),
            ),
        ],
    );
    assert_eq!(
        common::assigned(&session),
        Assignment {
            investigator_damage: 2,
            ..Assignment::default()
        }
    );

    let me = session.state().investigator_card(INV);
    let session = session.assign([(rosary, Share::horror(1)), (me, Share::horror(1))]);
    assert_eq!(own_harm(&session), (2, 1));
    session.assert_at_turn_menu(INV);
}

/// With nothing to decide there is no prompt: no asset can take any of it.
#[test]
fn a_deal_no_asset_can_take_is_not_asked_about() {
    let session = dealt(&[holy_rosary::CODE], 2);
    session.assert_at_turn_menu(INV);
    assert_eq!(own_harm(&session), (2, 0));
}

/// The enemy is named whichever way its attack came about: in the Enemy phase
/// and by Retaliate, as by an attack of opportunity.
#[test]
fn every_kind_of_attack_names_its_enemy() {
    let session = with_priest([bulletproof_vest::CODE])
        .session()
        .take(&TurnAction::EndTurn);
    assert_eq!(
        session.prompt().prompt,
        "Ghoul Priest attacks: assign 2 damage and 2 horror",
        "the Enemy phase"
    );

    let session = with_priest([bulletproof_vest::CODE])
        .session()
        .take(&TurnAction::Fight {
            investigator: INV,
            enemy: PRIEST,
        })
        .commit(&[]);
    assert_eq!(
        session.prompt().prompt,
        "Ghoul Priest attacks: assign 2 damage and 2 horror",
        "Retaliate"
    );
}

/// The session's own harm steps have no card behind them. A deal with no origin
/// says only what there is to assign, and leaves out the kind there is none of.
#[test]
fn a_deal_with_no_origin_gives_only_its_amount() {
    let damage = dealt(&[beat_cop::CODE], 2);
    assert_eq!(damage.prompt().prompt, "Assign 2 damage");

    let horror = with_priest([beat_cop::CODE]).session().take_horror(INV, 1);
    assert_eq!(horror.prompt().prompt, "Assign 1 horror");
}

/// One answer assigns the whole deal, and Guard Dog's reaction comes between the
/// assignment and the placement, where all of it lands *"simultaneously"*.
#[test]
fn a_split_assignment_lands_all_at_once() {
    let session = attacked(&[guard_dog::CODE]);
    let dog = session.state().card(INV, guard_dog::CODE);
    let me = session.state().investigator_card(INV);
    let dog_damage = |s: &TestSession| {
        s.state()
            .card_in_play(INV, guard_dog::CODE)
            .accumulated_damage
    };

    let session = session.assign([(dog.clone(), Share::damage(1)), (me, Share::both(1, 2))]);

    assert!(session.prompt().skippable, "Guard Dog's reaction window");
    assert_eq!(
        (dog_damage(&session), own_harm(&session)),
        (0, (0, 0)),
        "assigned, not placed"
    );

    let session = session.pick(dog);
    assert_eq!((dog_damage(&session), own_harm(&session)), (1, (1, 2)));
    assert_eq!(session.state().enemies[&PRIEST].damage, 1, "Guard Dog bit");
}

/// Guard Dog 01021's *"When an enemy attack deals damage to Guard Dog"* is not
/// met by a share of horror alone.
#[test]
fn a_share_of_horror_alone_damages_nothing() {
    let session = attacked(&[guard_dog::CODE]);
    let dog = session.state().card(INV, guard_dog::CODE);
    let me = session.state().investigator_card(INV);

    let session = session.assign([(dog, Share::horror(1)), (me, Share::both(2, 1))]);

    session.assert_at_turn_menu(INV);
    assert_eq!(own_harm(&session), (2, 1));
    assert_eq!(session.state().enemies[&PRIEST].damage, 0);
}

/// The investigator may take all of it, whatever their assets could.
#[test]
fn the_investigator_may_take_the_whole_deal() {
    let session = attacked(&[guard_dog::CODE]);
    let me = session.state().investigator_card(INV);

    let session = session.assign([(me, Share::both(2, 2))]);

    session.assert_at_turn_menu(INV);
    assert_eq!(own_harm(&session), (2, 2));
}

/// An answer is refused unless its shares add up to exactly what was asked,
/// within each card's limit, each card named once and none for nothing. The
/// deal then waits at its prompt with nothing more assigned: `assert_rejects`
/// checks that the whole state is as it was, the settled horror included.
#[test]
fn a_wrong_assignment_is_refused_and_the_deal_still_waits() {
    // The Vest is option 0 and Roland option 1: 5 damage, the Vest's limit 4.
    const VEST_OPTION: u32 = 0;
    const ROLAND_OPTION: u32 = 1;
    let wrong = [
        (
            "too little",
            test_support::assign_by_id(&[(VEST_OPTION, 1, 0), (ROLAND_OPTION, 3, 0)]),
            "come to 4 damage and 0 horror, not 5 damage",
        ),
        (
            "too much",
            test_support::assign_by_id(&[(VEST_OPTION, 1, 0), (ROLAND_OPTION, 5, 0)]),
            "come to 6 damage and 0 horror, not 5 damage",
        ),
        (
            "past an asset's limit",
            test_support::assign_by_id(&[(VEST_OPTION, 5, 0)]),
            "can take at most 4 damage, not 5 damage",
        ),
        (
            "a kind that isn't asked",
            test_support::assign_by_id(&[(VEST_OPTION, 1, 0), (ROLAND_OPTION, 4, 1)]),
            "can take at most 5 damage, not 4 damage and 1 horror",
        ),
        (
            "one option twice",
            test_support::assign_by_id(&[(ROLAND_OPTION, 2, 0), (ROLAND_OPTION, 3, 0)]),
            "twice",
        ),
        (
            "an empty share",
            test_support::assign_by_id(&[(VEST_OPTION, 0, 0), (ROLAND_OPTION, 5, 0)]),
            "empty share",
        ),
        (
            "an option that isn't offered",
            test_support::assign_by_id(&[(2, 5, 0)]),
            "not offered",
        ),
        (
            "nothing at all",
            test_support::assign_by_id(&[]),
            "come to 0 damage",
        ),
        (
            "a pick of one card",
            InputResponse::PickSingle(OptionId(ROLAND_OPTION)),
            "expects Assign",
        ),
    ];
    for (what, response, expected) in wrong {
        let session = dealt(&[bulletproof_vest::CODE], 5);
        assert_eq!(
            session.prompt().kind,
            InputKind::Assign(HarmAmount::new(5, 0))
        );
        let reason = session.assert_rejects(|s| s.answer_as(INV, response));
        assert!(reason.contains(expected), "{what}: {reason}");
    }
}

/// A refusal keeps what was settled before the prompt and can be answered
/// again.
#[test]
fn a_refused_assignment_can_be_corrected() {
    let session = attacked(&[bulletproof_vest::CODE]);
    let vest = session.state().card(INV, bulletproof_vest::CODE);

    let session = session.answer_as(INV, InputResponse::Assign { shares: vec![] });
    session.expect_rejected();
    assert_eq!(common::assigned(&session).investigator_horror, 2);

    let session = session.assign([(vest, Share::damage(2))]);
    assert_eq!(own_harm(&session), (0, 2));
    session.assert_at_turn_menu(INV);
}
