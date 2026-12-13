//! What the skill-test panel's two numbers are made of, at the pauses of a real
//! test.
//!
//! **Native, not wasm**: it drives the engine and folds each step's state
//! through the real `store::reduce`, as `provisional_verdict.rs` does. Runs
//! against `cards::TEST_REGISTRIES`.
#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeSet;

use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::EngineOutcome;
use game_core::state::{
    AbilityAddress, AbilitySource, CardCode, ChaosBag, ChaosToken, EnemyId, GameState,
    GameStateBuilder, InvestigatorId, LocationId, SkillKind, UseKind,
};
use game_core::test_support::{
    enemy, location, seat, uses, AnyKind, BoardLookup as _, Seat, TestSession,
};
use protocol::event_log::{Answered, BatchHeader, LogBatch};
use protocol::{AccountId, Assignment, LogPosition, ServerMessage};
use web::composition::{Composition, Row};
use web::skill_test_numbers::{self, Explanation, Numbers};
use web::store::{self, ClientState};

use crate::native::client_of;

/// Printed intellect 3.
const ROLAND: &str = "01001";
/// *"You get +1 \[intellect\] while investigating."*
const MAGNIFYING_GLASS: &str = "01030";
/// One intellect icon.
const DEDUCTION: &str = "01039";
/// *"Fast. Play when you would fail a skill test."*
const LUCKY: &str = "01080";
/// *"\[action\] Spend 1 supply: **Investigate.** Your location gets -2
/// shroud for this investigation."*
const FLASHLIGHT: &str = "01087";
/// Two intellect icons.
const PERCEPTION: &str = "01090";
/// Printed fight 2, evade 2.
const GHOUL_MINION: &str = "01160";

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const GHOUL: EnemyId = EnemyId(100);

/// `roland`'s turn at a shroud-3 location, with a lone `token` in the bag
/// and a pause on each test's result.
fn board(roland: impl Into<Seat<AnyKind>>, token: ChaosToken) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(roland)
        .with_location(location(HERE).shroud(3).clues(2))
        .with_chaos_bag(ChaosBag::new([token]))
        .open_turn(INV)
        .session()
        .edit_state(|state| {
            state.interactive_acknowledge = true;
            state.token_modifiers.skull = -2;
        })
}

/// Roland with a Flashlight and a Magnifying Glass, investigating with the
/// Flashlight. He has Perception and Deduction in hand, and is at his
/// commit.
fn investigating() -> TestSession {
    let roland = seat(1)
        .as_card(ROLAND)
        .at(HERE)
        .hand([PERCEPTION, DEDUCTION])
        .in_play([(FLASHLIGHT, uses(UseKind::Supplies, 3))])
        .in_play([MAGNIFYING_GLASS]);
    let session = board(roland, ChaosToken::Skull);
    let source = AbilitySource::InPlay(session.state().in_play(INV, FLASHLIGHT));
    session.take(&TurnAction::ActivateAbility {
        investigator: INV,
        source,
        address: AbilityAddress::Printed(0),
    })
}

/// Every card `state`'s Roland controls leaves play.
fn empty_the_play_area(state: &mut GameState) {
    let roland = state.investigators.get_mut(&INV).expect("seated");
    roland.cards_in_play.clear();
}

/// A client that joined `session` just now, with its events as the log.
fn joining(session: &TestSession) -> ClientState {
    const YOU: AccountId = AccountId(1);
    let mut client = ClientState::default();
    store::reduce(
        &mut client,
        ServerMessage::Hello {
            build: protocol::build_id().to_string(),
            you: YOU,
            creator: YOU,
            members: Vec::new(),
            assigned: Assignment::all_to(YOU, [INV]),
            online: BTreeSet::from([YOU]),
            prompt: LogPosition(1),
            state: Box::new(session.state().clone()),
            outcome: EngineOutcome::Done,
            log: vec![LogBatch {
                header: BatchHeader::Answer {
                    by: INV,
                    what: Answered::Confirm,
                },
                events: session.events().to_vec(),
            }],
        },
    );
    client
}

/// What `client` explains with `previewed` selected.
fn explained(client: &ClientState, previewed: &[&str]) -> Explanation {
    let previewed: Vec<_> = previewed.iter().map(|&code| CardCode::new(code)).collect();
    skill_test_numbers::explanation(client, TEST_REGISTRIES.cards, &previewed)
        .expect("a test is in flight")
}

/// What a popover of `composition` reads, a line each: the heading, then
/// each row.
fn lines(composition: &Composition) -> Vec<String> {
    let rows = composition.rows.iter().map(Row::to_string);
    [composition.heading()].into_iter().chain(rows).collect()
}

#[test]
fn before_the_result_the_numbers_are_explained_as_they_stand() {
    let client = client_of(&investigating());
    let explanation = explained(&client, &[]);
    assert_eq!(
        lines(&explanation.total),
        ["Intellect 4", "Printed 3", "Magnifying Glass +1"]
    );
    assert_eq!(explanation.total.preview, None);
    assert_eq!(
        lines(&explanation.difficulty),
        ["Difficulty 1", "Printed shroud 3", "Flashlight -2"]
    );
}

#[test]
fn a_selection_has_the_arrow_the_number_has() {
    let client = client_of(&investigating());
    let selected = [PERCEPTION, DEDUCTION];
    let total = explained(&client, &selected).total;
    assert_eq!(
        lines(&total),
        ["Intellect 4 → 7", "Printed 3", "Magnifying Glass +1"]
    );
    let listed: Vec<_> = total
        .preview
        .expect("two cards are selected")
        .rows
        .iter()
        .map(|row| row.label.to_string())
        .collect();
    assert_eq!(listed, ["Perception", "Deduction"]);
    assert_eq!(
        skill_test_numbers::numbers(&client, TEST_REGISTRIES.cards, &selected.map(CardCode::new)),
        Some(Numbers {
            previewed: Some(7),
            ..Numbers::new(4, 1)
        })
    );
}

#[test]
fn the_difficultys_base_is_named_for_what_the_test_is_against() {
    let roland = || seat(1).as_card(ROLAND).at(HERE);
    let against_a_ghoul = || {
        GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_seat(roland())
            .with_location(location(HERE))
            .with_enemy(enemy(GHOUL).as_card(GHOUL_MINION).engaged_with(INV))
            .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
            .open_turn(INV)
            .session()
    };
    let plain = || board(roland(), ChaosToken::Numeric(0));
    for (test, base) in [
        (
            plain().take(&TurnAction::Investigate { investigator: INV }),
            "Printed shroud 3",
        ),
        (
            against_a_ghoul().take(&TurnAction::Fight {
                investigator: INV,
                enemy: GHOUL,
            }),
            "Printed fight 2",
        ),
        (
            against_a_ghoul().take(&TurnAction::Evade {
                investigator: INV,
                enemy: GHOUL,
            }),
            "Printed evade 2",
        ),
        (
            plain().test_skill(INV, SkillKind::Willpower, 4),
            "Printed 4",
        ),
    ] {
        let difficulty = explained(&client_of(&test), &[]).difficulty;
        assert_eq!(difficulty.rows[0].to_string(), base);
    }
}

/// The test is decided at 4 vs 1, and then the Magnifying Glass that was
/// part of the 4 leaves play.
#[test]
fn once_the_result_is_logged_the_verdict_it_was_decided_by_is_explained() {
    let decided = investigating()
        .commit(&[PERCEPTION])
        .edit_state(empty_the_play_area);
    for client in [client_of(&decided), joining(&decided)] {
        assert_eq!(
            skill_test_numbers::logged(&client),
            Some(Numbers::new(4, 1))
        );
        let explanation = explained(&client, &[]);
        assert_eq!(
            lines(&explanation.total),
            [
                "Intellect 4",
                "Printed 3",
                "Magnifying Glass +1",
                "[skull] -2",
                "Perception +2"
            ]
        );
        assert_eq!(
            lines(&explanation.difficulty),
            ["Difficulty 1", "Printed shroud 3", "Flashlight -2"]
        );
    }
}

/// The test frame holds a verdict already in Lucky!'s window, which Lucky!
/// can still change: the board as it stands is explained, as the numbers
/// are read from it.
#[test]
fn a_verdict_still_open_to_change_is_not_the_one_explained() {
    let roland = seat(1)
        .as_card(ROLAND)
        .at(HERE)
        .resources(5)
        .hand([LUCKY])
        .in_play([MAGNIFYING_GLASS]);
    let window = board(roland, ChaosToken::Skull)
        .take(&TurnAction::Investigate { investigator: INV })
        .commit(&[])
        .edit_state(empty_the_play_area);
    let test = window.state().current_skill_test().expect("in flight");
    assert!(test.resolved.is_some(), "{:?}", window.prompt());

    let client = client_of(&window);
    assert_eq!(
        lines(&explained(&client, &[]).total),
        ["Intellect 1", "Printed 3", "[skull] -2"]
    );
}

/// A board read after the result could contradict it, so a result whose
/// verdict the state doesn't hold has no explanation.
#[test]
fn a_result_with_no_stored_verdict_is_not_explained_by_the_board() {
    let mut client = client_of(&investigating().commit(&[]));
    client.game = Some(investigating().state().clone());
    assert!(skill_test_numbers::logged(&client).is_some());
    assert_eq!(
        skill_test_numbers::explanation(&client, TEST_REGISTRIES.cards, &[]),
        None
    );
}

#[test]
fn nothing_to_explain_without_a_test_in_flight() {
    let idle = client_of(&board(seat(1).as_card(ROLAND).at(HERE), ChaosToken::Skull));
    assert_eq!(
        skill_test_numbers::explanation(&idle, TEST_REGISTRIES.cards, &[]),
        None
    );
    assert_eq!(
        skill_test_numbers::numbers(&idle, TEST_REGISTRIES.cards, &[]),
        None
    );
}
