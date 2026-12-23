//! Regression for #853: the skill-test panel's result survives a reaction
//! between the result and the acknowledge pause.
//!
//! **Native, not wasm** — every other file in this directory drives the DOM in a
//! headless browser; this one drives the *engine*. It runs the server's own
//! submit path: each answer is submitted to a `protocol::live::LiveGame` and
//! committed, and each commit is one `ServerMessage::Applied` frame, so folding
//! each one through the real `store::reduce` reproduces the batch boundaries the
//! client actually sees. The hazard lives in those boundaries and nowhere else —
//! a unit test over hand-built batches would miss it, because nobody hand-builds
//! the empty batch that carries the acknowledge pause.
//!
//! ## The card
//!
//! **Lita Chantler (01117)**, `text` verbatim
//! (`data/arkhamdb-snapshot/pack/core/core_encounter.json`):
//!
//! > While you control Lita Chantler, she gains:
//! > "Each investigator at your location gets +1 \[combat\].
//! > \[reaction\] When an investigator at your location successfully attacks a
//! > \[\[Monster\]\] enemy: That investigator deals +1 damage."
//!
//! She is the *occasion*, not the subject: her reaction sits in the `when` cell
//! of `SkillTestResolved`, which the engine walks before `AcknowledgeOutcome`.
//! The condition's resolve step logs the verdict, after the `when` cell, so her
//! pick's batch carries both the result and the acknowledge and she splits
//! nothing; her tests are the control for a `when` cell.
//!
//! The splitter now is an `after` reaction: **Dr. Milan Christopher (01033)**,
//! `text` verbatim (`data/arkhamdb-snapshot/pack/core/core.json`): *"You get +1
//! \[intellect\]. \[reaction\] After you successfully investigate: Gain 1
//! resource."* The result is logged, then his window suspends, and the
//! acknowledge arrives on a batch of its own. What is load-bearing is that the
//! ability **suspends for input** at all — a forced trigger that prompts for
//! nothing, like Obscuring Fog 01168's, leaves the result and the acknowledge
//! in one batch and never showed the bug.
//!
//! The same drive, stopped at the acknowledge pause, is the reconnect case:
//! a client that reduces only the `Hello` a fresh connection is sent
//! then must see the log and the panel a client that saw every `Applied` sees.
//!
//! It runs against `cards::TEST_REGISTRIES` — the real corpus with the
//! synthetic test investigator composed in — plus one probe enemy,
//! [`PROBE_MONSTER`].
#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeSet;
use std::sync::LazyLock;

use card_dsl::card_data::{CardKind, CardMetadata, HealthValue, Prey};
use game_core::action::{InputResponse, PlayerAction};
use game_core::card_registry::CardRegistry;
use game_core::engine::enumerate::{self, TurnAction};
use game_core::engine::{EngineOutcome, InputKind, OptionId, Registries};
use game_core::event::{Event, SuccessReason};
use game_core::scenario::ScenarioRegistry;
use game_core::state::{
    ChaosBag, ChaosToken, EnemyId, GameState, GameStateBuilder, InvestigatorId, LocationId,
    SkillKind,
};
use game_core::test_support::{self, enemy, location, seat, MockRegistry, TestSession};
use protocol::event_log::{Answered, LogBatch};
use protocol::live::LiveGame;
use protocol::logged_answer::LoggedResponse;
use protocol::membership::Membership;
use protocol::{AccountId, Applied, Assignment, LogPosition, ServerMessage};
use web::skill_test_panel;
use web::store::{self, ClientState};

use crate::native;

/// Lita Chantler.
const LITA: &str = "01117";

/// Lita's controller.
const KEEPER: InvestigatorId = InvestigatorId(1);
/// The attacker — *"an investigator"*, not *"you"*.
const OTHER: InvestigatorId = InvestigatorId(2);
const PARLOR: LocationId = LocationId(1);
const GHOUL: EnemyId = EnemyId(100);

/// A probe enemy (ADR 0016): a `[[Monster]]`, so Lita's reaction is offered
/// against it, printed fight 3 and health 9 — well clear of the attack, so the
/// Fight resolves without a defeat queueing windows of its own. It stands in
/// for no printed card.
const PROBE_MONSTER: &str = "_strab_monster";

fn probe_monster_metadata() -> CardMetadata {
    CardMetadata {
        code: PROBE_MONSTER.into(),
        name: "Probe Monster".to_owned(),
        traits: vec!["Monster".to_owned()],
        text: None,
        back_name: None,
        back_text: None,
        pack_code: "_mock".to_owned(),
        weakness: None,
        is_unique: false,
        kind: CardKind::Enemy {
            fight: 3,
            evade: 2,
            damage: 1,
            horror: 0,
            health: Some(HealthValue::Fixed(9)),
            victory: None,
            spawn: None,
            surge: false,
            peril: false,
            hunter: false,
            retaliate: false,
            prey: Prey::Default,
            quantity: 1,
        },
    }
}

/// `cards::TEST_REGISTRY` with [`PROBE_MONSTER`] layered over it.
static PROBE_REGISTRY: LazyLock<&'static CardRegistry> = LazyLock::new(|| {
    MockRegistry::new()
        .with_card(probe_monster_metadata())
        .over(&cards::TEST_REGISTRY)
});

/// The registries every board here runs against.
static PROBE_REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
    cards: *PROBE_REGISTRY,
    scenarios: &ScenarioRegistry::EMPTY,
});

/// The board, differing in one bit: whether Lita is in the keeper's play area,
/// and so whether her reaction window opens between the result and the
/// acknowledge. Everything else — the `+0` bag that makes the attack succeed,
/// the `[[Monster]]` probe, both investigators in the Parlor — is fixed.
fn board(lita_in_play: bool) -> GameState {
    let keeper = seat(1).at(PARLOR);
    let keeper = if lita_in_play {
        keeper.in_play([LITA])
    } else {
        keeper
    };

    GameStateBuilder::new()
        .with_registries(*PROBE_REGISTRIES)
        .with_seat(keeper)
        .with_seat(seat(2).at(PARLOR))
        .with_location(location(PARLOR).name("Parlor"))
        .with_enemy(enemy(GHOUL).as_card(PROBE_MONSTER).engaged_with(OTHER))
        .open_turn(OTHER)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        // The server's default, and the only setting under which the panel's
        // acknowledge state exists at all: without it the acknowledge pause
        // never surfaces.
        .with_interactive_acknowledge(true)
        .build()
}

/// What one pause looked like to the client.
struct Pause {
    prompt: InputKind,
    acknowledge_live: bool,
}

/// Take the Fight and answer every prompt through the end of the test, folding
/// each apply's result into a `ClientState` the way the transport does. Fires
/// any offered reaction (the only `PickSingle` in flight is Lita's window) and
/// commits no cards. Returns one entry per pause the client rendered.
fn fight_ghoul(lita_in_play: bool) -> Vec<Pause> {
    drive(
        board(lita_in_play),
        &TurnAction::Fight {
            investigator: OTHER,
            enemy: GHOUL,
        },
        Until::TestEnded,
    )
    .pauses
}

/// Dr. Milan Christopher.
const MILAN: &str = "01033";

/// The keeper alone in the Parlor (shroud 2, 3 clues) with Dr. Milan in play,
/// investigating against a `+0` bag: intellect 3 + 1 succeeds, and his `after`
/// reaction opens a window between the result and the acknowledge.
fn investigate_with_milan() -> Vec<Pause> {
    investigate_with_milan_until(Until::TestEnded).pauses
}

/// [`investigate_with_milan`]'s drive, stopped at `until`.
fn investigate_with_milan_until(until: Until) -> Driven {
    let state = GameStateBuilder::new()
        .with_registries(*PROBE_REGISTRIES)
        .with_seat(seat(1).at(PARLOR).in_play([MILAN]))
        .with_location(location(PARLOR).name("Parlor").shroud(2).clues(3))
        .open_turn(KEEPER)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .with_interactive_acknowledge(true)
        .build();
    drive(
        state,
        &TurnAction::Investigate {
            investigator: KEEPER,
        },
        until,
    )
}

/// Where [`drive`] stops.
#[derive(Clone, Copy, PartialEq)]
enum Until {
    /// Once ST.8 has torn the test down.
    TestEnded,
    /// At the acknowledge pause, the first `Confirm`, before answering it.
    Acknowledge,
}

/// A game [`drive`] played: the live game where it stopped, the client that
/// reduced its first `Hello` and then every `Applied`, and each pause that
/// client rendered.
struct Driven {
    live: LiveGame,
    client: ClientState,
    pauses: Vec<Pause>,
}

/// The one account, holding every investigator, as the creator does.
const PLAYER: AccountId = AccountId(1);

/// Take `action` from the turn menu and answer every prompt up to `until`,
/// folding the game's first `Hello` and then each apply into a `ClientState`.
/// See [`fight_ghoul`].
fn drive(state: GameState, action: &TurnAction, until: Until) -> Driven {
    let idx = enumerate::legal_actions(&state, PROBE_REGISTRIES.cards)
        .iter()
        .position(|a| a == action)
        .expect("the action is legal on this board");
    let seeded = TestSession::new(state, *PROBE_REGISTRIES);
    let player = PLAYER;
    // A staged board emitted no events at Start; the server still sends Start's
    // batch.
    let start = vec![LogBatch::start(Vec::new())];
    let mut live = LiveGame::new(
        seeded.state().clone(),
        test_support::awaiting_request(seeded.prompt().clone()),
        start,
        LogPosition::default(),
        Assignment::all_to(player, seeded.state().investigators.keys().copied()),
        Membership::new(player, Vec::new()),
        *PROBE_REGISTRIES,
    );
    let mut response =
        InputResponse::PickSingle(OptionId(u32::try_from(idx).expect("action index fits u32")));

    let mut client = ClientState::default();
    let online = BTreeSet::from([player]);
    store::reduce(
        &mut client,
        live.hello_for(player, online, native::a_campaign()),
    );
    let mut pauses = Vec::new();
    // Generous bound: the longest path here is four applies. A runaway loop is a
    // failure, not a hang.
    for _ in 0..16 {
        let EngineOutcome::AwaitingInput { request, .. } = live.outcome() else {
            unreachable!("the loop submits only at a prompt");
        };
        let investigator = request
            .answerer(&response)
            .expect("the prompt names who answers it");
        let accepted = live
            .submit(
                player,
                live.prompt(),
                PlayerAction::ResolveInput {
                    investigator,
                    response,
                },
            )
            .unwrap_or_else(|refusal| panic!("the answer is refused: {refusal}"));
        let applied = live.commit(accepted).applied_for(player);
        let test_ended = applied
            .events
            .iter()
            .any(|e| matches!(e, Event::SkillTestEnded { .. }));
        store::reduce(&mut client, ServerMessage::Applied(applied));
        let EngineOutcome::AwaitingInput { request, .. } = live.outcome() else {
            break;
        };
        pauses.push(Pause {
            prompt: request.kind,
            acknowledge_live: skill_test_panel::acknowledge_is_live(&client),
        });
        if until == Until::Acknowledge && request.kind == InputKind::Confirm {
            break;
        }
        // The test is over once ST.8 has torn it down; past that is turn
        // plumbing, which drives into the next action menu.
        if test_ended {
            break;
        }
        response = match request.kind {
            InputKind::Confirm => InputResponse::Confirm,
            // The commit window: commit nothing.
            InputKind::PickMultiple(_) => InputResponse::PickMultiple { selected: vec![] },
            // Lita's reaction window: fire it.
            InputKind::PickSingle => InputResponse::PickSingle(OptionId(0)),
            other @ InputKind::Assign(_) => panic!("unexpected prompt kind {other:?}"),
        };
    }
    Driven {
        live,
        client,
        pauses,
    }
}

/// Whether the panel's acknowledge state was live at the acknowledge
/// `Confirm`, the one pause it renders on.
fn panel_acknowledges(pauses: &[Pause]) -> bool {
    pauses
        .iter()
        .find(|p| p.prompt == InputKind::Confirm)
        .map(|p| p.acknowledge_live)
        .expect("the Fight paused to acknowledge its result")
}

/// The control: with no reaction in the way, the resolution and the acknowledge
/// arrive in one batch and the result renders. This is what made the bug look
/// like Lita's fault rather than the store's.
#[test]
fn a_plain_attack_shows_the_result() {
    assert!(panel_acknowledges(&fight_ghoul(false)));
}

/// A `when`-cell reaction between the verdict and the acknowledge: Lita's window
/// comes before the result is logged, so her pick's batch carries both.
#[test]
fn an_attack_through_litas_reaction_window_still_shows_the_result() {
    assert!(panel_acknowledges(&fight_ghoul(true)));
}

/// Regression for #853: with Dr. Milan in play the result lands in the batch that opens his
/// `after` window, and the acknowledge's batch is empty — so a result that reads
/// only the live batch never renders, and the player is asked to acknowledge a
/// result they were never shown.
#[test]
fn an_investigation_through_milans_reaction_window_still_shows_the_result() {
    assert!(panel_acknowledges(&investigate_with_milan()));
}

/// A client that connects at the acknowledge pause reduces only the
/// `Hello` it is sent, and sees the event log and the panel's result that a
/// client that reduced every `Applied` sees, though the result arrived in an
/// earlier batch than the pause.
#[test]
fn a_client_connecting_at_the_acknowledge_pause_sees_what_one_that_saw_every_batch_sees() {
    let Driven {
        live,
        client: stayed,
        pauses,
    } = investigate_with_milan_until(Until::Acknowledge);
    assert_eq!(
        pauses.last().map(|p| p.prompt),
        Some(InputKind::Confirm),
        "the drive stopped at the acknowledge pause",
    );
    let last = stayed.log.last().expect("the drive logged its answers");
    assert!(
        !last.events.iter().any(|e| matches!(
            e,
            Event::SkillTestSucceeded { .. } | Event::SkillTestFailed { .. }
        )),
        "the result arrived in an earlier batch than the pause: {:?}",
        stayed.log,
    );

    let mut fresh = ClientState::default();
    let online = BTreeSet::from([PLAYER]);
    store::reduce(
        &mut fresh,
        live.hello_for(PLAYER, online, native::a_campaign()),
    );

    assert_eq!(fresh.log, stayed.log, "the same event log, batch for batch");
    let summary = skill_test_panel::summarize(&stayed);
    assert!(
        summary.is_some(),
        "the panel shows the result being confirmed"
    );
    assert_eq!(skill_test_panel::summarize(&fresh), summary);
}

/// The result is not a leak: once the test is torn down the result is gone, so a
/// later un-anchored `Confirm` cannot resurrect the last test's result.
#[test]
fn the_result_does_not_survive_the_end_of_its_own_test() {
    let mut client = ClientState::default();
    store::reduce(
        &mut client,
        ServerMessage::Applied(Applied {
            answered: LogPosition(0),
            by: InvestigatorId(1),
            response: LoggedResponse::Confirm,
            what: Answered::Confirm,
            prompt: LogPosition(1),
            state: Box::new(board(false)),
            events: vec![
                Event::SkillTestSucceeded {
                    investigator: OTHER,
                    skill: SkillKind::Combat,
                    reason: SuccessReason::Total,
                    total: 3,
                    difficulty: 2,
                    margin: 1,
                },
                Event::SkillTestEnded {
                    investigator: OTHER,
                },
            ],
            outcome: EngineOutcome::Done,
        }),
    );
    assert!(
        skill_test_panel::summarize(&client).is_none(),
        "SkillTestEnded clears the retained result",
    );
}
