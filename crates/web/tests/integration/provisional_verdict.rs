//! A prompt inside a skill test, once its token is revealed, shows how the test
//! stands.
//!
//! Lucky! 01080, `text` verbatim (`data/arkhamdb-snapshot/pack/core/core.json`):
//!
//! > Fast. Play when you would fail a skill test.
//! > Get +2 to your skill value for that test.
//!
//! It is offered in `SkillTestResolved`'s `when` cell, and the
//! `SkillTestFailed` line is logged only after that cell, so the panel has no
//! result to render yet. The skill-test panel reads the provisional verdict off
//! the live test frame instead, and the engine keeps that frame current between
//! two Lucky!s.
//!
//! Lita Chantler 01117's reaction, *"When an investigator at your location
//! successfully attacks a \[\[Monster\]\] enemy: That investigator deals +1
//! damage."*, is offered in the same cell on a success.
//!
//! Wendy Adams 01005's reaction comes before either: *"When you reveal a chaos
//! token, choose and discard 1 card from your hand: Cancel that chaos token and
//! return it to the bag. Reveal a new chaos token."* Her window shows the drawn
//! token beside a total it is not in yet.
//!
//! **Native, not wasm**: it drives the engine and folds each step's state
//! through the real `store::reduce`, as `skill_test_result_across_batches.rs`
//! does. Runs against `cards::TEST_REGISTRIES`.
#![cfg(not(target_arch = "wasm32"))]

use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{EngineOutcome, OptionTarget};
use game_core::state::{
    CardCode, ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId, LocationId,
    SkillKind,
};
use game_core::test_support::{enemy, location, seat, BoardLookup as _, TestSession};
use protocol::event_log::Answered;
use protocol::logged_answer::LoggedResponse;
use protocol::{Applied, LogPosition, ServerMessage};
use web::skill_test_numbers::Numbers;
use web::skill_test_panel::{self, DrawnToken, TestLine, TokenLine};
use web::store::{self, ClientState};

const LUCKY: &str = "01080";
const LITA: &str = "01117";
const WENDY: &str = "01005";
const WENDYS_AMULET: &str = "01014";
const GHOUL_MINION: &str = "01160";
const INV: InvestigatorId = InvestigatorId(1);

/// The panel's header over `client`, with nothing selected.
fn header(client: &ClientState) -> TestLine {
    skill_test_panel::header(client, TEST_REGISTRIES.cards, &[]).expect("a test is in flight")
}

/// The client after `session`'s last step: its state and its events.
fn client(session: &TestSession) -> ClientState {
    let mut client = ClientState::default();
    store::reduce(
        &mut client,
        ServerMessage::Applied(Applied {
            answered: LogPosition(0),
            by: InvestigatorId(1),
            response: LoggedResponse::Confirm,
            what: Answered::Confirm,
            prompt: LogPosition(1),
            state: Box::new(session.state().clone()),
            events: session.events().to_vec(),
            outcome: EngineOutcome::Done,
        }),
    );
    client
}

fn lucky() -> OptionTarget {
    OptionTarget::HandCardByCode {
        investigator: INV,
        code: CardCode::new(LUCKY),
    }
}

#[test]
fn lucky_s_window_shows_the_provisional_verdict_and_keeps_it_current() {
    // Intellect 3 + 0 against 6: failing by 3, with two Lucky!s in hand.
    let window = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).resources(5).hand([LUCKY, LUCKY]))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
        .test_skill(INV, SkillKind::Intellect, 6)
        .commit(&[]);
    assert_eq!(window.offered_at(&lucky()), 2, "{:?}", window.prompt());
    let shown = client(&window);
    assert_eq!(
        (header(&shown).skill, header(&shown).numbers),
        (SkillKind::Intellect, Numbers::new(3, 6))
    );
    assert!(
        skill_test_panel::summarize(&shown).is_none(),
        "nothing logged yet"
    );
    assert_eq!(
        skill_test_panel::provisional_verdict(&shown).as_deref(),
        Some("Failing by 3")
    );

    // One Lucky! later the test is failing by 1, and the window says so.
    let window = window.pick_nth_at(lucky(), 0);
    assert_eq!(window.offered_at(&lucky()), 1, "{:?}", window.prompt());
    let shown = client(&window);
    assert_eq!(
        (header(&shown).skill, header(&shown).numbers),
        (SkillKind::Intellect, Numbers::new(5, 6))
    );
    assert_eq!(
        skill_test_panel::provisional_verdict(&shown).as_deref(),
        Some("Failing by 1")
    );
}

/// With Wendy's Amulet in play her elder sign succeeds automatically, so combat
/// 1, +1 from Lita, is compared against 0 rather than the Ghoul Minion's 2.
#[test]
fn litas_window_marks_an_automatic_success() {
    const HERE: LocationId = LocationId(1);
    const GHOUL: EnemyId = EnemyId(100);
    let window = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .as_card(WENDY)
                .at(HERE)
                .in_play([WENDYS_AMULET, LITA]),
        )
        .with_location(location(HERE))
        .with_enemy(enemy(GHOUL).as_card(GHOUL_MINION).engaged_with(INV))
        .with_chaos_bag(ChaosBag::new([ChaosToken::ElderSign]))
        .open_turn(INV)
        .session()
        .take(&TurnAction::Fight {
            investigator: INV,
            enemy: GHOUL,
        })
        .commit(&[]);
    let lita = window.state().card(INV, LITA);
    assert_eq!(window.offered_at(&lita), 1, "{:?}", window.prompt());
    assert_eq!(
        skill_test_panel::provisional_verdict(&client(&window)).as_deref(),
        Some("Succeeding by 2 (auto-success)")
    );
}

/// Wendy tests willpower 4 against 3 and draws the -2. While she can still
/// cancel it, the token is on its line and the total is still 4.
#[test]
fn wendys_window_shows_the_token_beside_a_total_it_is_not_in() {
    const EMERGENCY_CACHE: &str = "01088";
    let window = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).as_card(WENDY).hand([EMERGENCY_CACHE]))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(-2)]))
        .open_turn(INV)
        .session()
        .test_skill(INV, SkillKind::Willpower, 3)
        .commit(&[]);
    let wendy = window.state().investigator_card(INV);
    assert_eq!(window.offered_at(&wendy), 1, "{:?}", window.prompt());

    let shown = client(&window);
    assert_eq!(
        skill_test_panel::token_line(&shown),
        Some(TokenLine::Drawn(DrawnToken::Numeric(-2)))
    );
    assert_eq!(
        header(&shown),
        TestLine::new(
            "Wendy Adams — ",
            SkillKind::Willpower,
            Numbers::new(4, 3),
            ""
        )
    );
}
