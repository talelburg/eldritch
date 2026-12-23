//! A finished scenario stores its **scenario result**, in the transaction of
//! the answer that finished it, with the campaign record the game left merged
//! back into the campaign's, and the campaign goes back to its page with no
//! current game (ADR 0026, ADR 0027). Over real HTTP and WebSocket: Tal and Sam
//! play the [finishing campaign](common::finishing::FINISHING_CAMPAIGN), and
//! every investigator resigns.

use std::net::SocketAddr;

use card_dsl::card_data::CardCode;
use cards::impls::{
    agnes_baker, amnesia, daisy_walker, lita_chantler, paranoia, roland_banks,
    silver_twilight_acolyte, wendy_adams,
};
use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::{EngineOutcome, InputKind, InputRequest, Responder};
use game_core::scenario::{ScenarioEnding, ScenarioId};
use game_core::state::{
    AdjustmentSource, CampaignRecord, EarnedExperience, ExperienceLine, GameState,
    InvestigatorFate, InvestigatorRecord,
};
use protocol::campaign_page::{CampaignPageRefusal, CampaignPageView, Ended, NextScenario};
use protocol::campaign_so_far::{CampaignSoFar, HelloCampaign, InvestigatorSoFar};
use protocol::offer::OfferAnswer;
use protocol::scenario_result::{WhatHappened, WhatHappenedTo};
use protocol::{
    Applied, Assignment, CampaignEntryState, CampaignReading, ClientMessage, GameId, HowItEnded,
    LogPosition, ServerMessage, CLOSE_CAMPAIGN_DELETED,
};
use reqwest::StatusCode;
use scenarios::campaign::Campaign;
use serde_json::{json, Value};
use server::session::GameSession;
use sqlx::SqlitePool;

use crate::common::finishing::{
    self, EVERYONE_RESIGNED, FINISHING_CAMPAIGN, FINISHING_SCENARIO_ID, FOLLOWING_SCENARIO_ID,
    KILLING_CAMPAIGN, KILLING_SCENARIO_ID, LEADS_BONUS, SURVIVED_CAMPAIGN,
};
use crate::common::{self, Client, OTHER_ACCOUNT, TEST_ACCOUNT};
use crate::lobby::{self, TwoMembers};
use crate::your_games;

/// The label of the Parlor's Resign on the turn menu.
const RESIGN: &str = "Parlor: Resign";

/// Where a game being played stands, as Tal's socket was last sent it.
pub(crate) struct Board {
    assigned: Assignment,
    prompt: LogPosition,
    pub(crate) state: Box<GameState>,
    pub(crate) outcome: EngineOutcome,
    /// What the `Hello` said of its campaign.
    campaign: HelloCampaign,
}

impl Board {
    /// The prompt the game awaits.
    fn request(&self) -> &InputRequest {
        let EngineOutcome::AwaitingInput { request } = &self.outcome else {
            panic!("the game awaits no prompt: {:?}", self.outcome);
        };
        request
    }
}

/// Tal's Roland, picked first so he leads, and Sam's Daisy, in a lobby of the
/// finishing campaign that Tal has begun. Both sockets have read the page.
async fn begun() -> TwoMembers {
    begun_of(&FINISHING_CAMPAIGN).await
}

/// [`begun`], in a lobby of `campaign`, which plays the finishing scenario.
pub(crate) async fn begun_of(campaign: &Campaign) -> TwoMembers {
    let mut members = lobby::tal_and_sam_at(finishing::finishing_registries(), campaign).await;
    lobby::pick_seen_by_both(
        &mut members.tal_ws,
        &mut members.sam_ws,
        &roland_banks::CODE,
    )
    .await;
    lobby::pick_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        &daisy_walker::CODE,
    )
    .await;
    lobby::begin_seen_by_both(&mut members).await;
    members
}

/// Tal and Sam mark every investigator playing ready, Tal presses Start, and
/// both sockets are sent the board. Returns Tal's.
pub(crate) async fn start(members: &mut TwoMembers) -> Board {
    lobby::ready_everyone(members).await;
    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    let _ = recv_board(&mut members.sam_ws).await;
    recv_board(&mut members.tal_ws).await
}

/// The next frame on `ws`, which must be a `Hello`, as a [`Board`].
pub(crate) async fn recv_board(ws: &mut Client) -> Board {
    match common::recv_within(ws).await {
        ServerMessage::Hello {
            assigned,
            prompt,
            state,
            outcome,
            campaign,
            ..
        } => Board {
            assigned,
            prompt,
            state,
            outcome,
            campaign,
        },
        other => panic!("expected a Hello, got {other:?}"),
    }
}

/// The next frame on `ws`, which must be an `Applied`.
async fn recv_applied(ws: &mut Client) -> Applied {
    match common::recv_within(ws).await {
        ServerMessage::Applied(applied) => applied,
        other => panic!("expected an Applied, got {other:?}"),
    }
}

/// The answer to `board`'s prompt that heads for the end: the Parlor's Resign
/// where the turn menu offers it, a pass where the prompt may be passed, no
/// mulligan, and otherwise the first option, or a confirm. Given for the
/// investigator the prompt asks, or in a window several answer, for the first
/// holding an option.
fn heading_out(board: &Board) -> PlayerAction {
    let request = board.request();
    let investigator = match request.responder {
        Responder::Investigator(id) | Responder::Lead(id) => id,
        Responder::Several => *request
            .holders()
            .first()
            .unwrap_or_else(|| panic!("a window nobody holds an option in: {request:?}")),
    };
    let resign = request.options.iter().find(|option| option.label == RESIGN);
    let response = match (resign, request.kind) {
        (Some(resign), _) => InputResponse::PickSingle(resign.id),
        (None, _) if request.skippable => InputResponse::Skip,
        (None, InputKind::Confirm) => InputResponse::Confirm,
        (None, InputKind::PickMultiple(_)) => InputResponse::PickMultiple { selected: vec![] },
        (None, InputKind::PickSingle) => InputResponse::PickSingle(
            request
                .options
                .first()
                .unwrap_or_else(|| panic!("a pick with no option: {request:?}"))
                .id,
        ),
        (None, _) => panic!("an unexpected prompt: {request:?}"),
    };
    PlayerAction::ResolveInput {
        investigator,
        response,
    }
}

/// Answer `board`'s prompt with [`heading_out`], from the socket of the
/// account holding the investigator it answers for, and read the `Applied` on
/// both sockets. Returns the board Tal's socket was sent, and whether the
/// answer was a resignation.
async fn step(members: &mut TwoMembers, board: Board) -> (Board, bool) {
    let action = heading_out(&board);
    let PlayerAction::ResolveInput {
        investigator,
        ref response,
    } = action;
    let resigned = matches!(response, InputResponse::PickSingle(id)
        if board.request().options.iter().any(|o| o.id == *id && o.label == RESIGN));
    let ws = if board.assigned.holder(investigator) == Some(members.tal) {
        &mut members.tal_ws
    } else {
        &mut members.sam_ws
    };
    common::send(
        ws,
        &ClientMessage::Submit {
            prompt: board.prompt,
            action,
        },
    )
    .await;
    let _ = recv_applied(&mut members.sam_ws).await;
    let applied = recv_applied(&mut members.tal_ws).await;
    let board = Board {
        assigned: board.assigned,
        prompt: applied.prompt,
        state: applied.state,
        outcome: applied.outcome,
        campaign: board.campaign,
    };
    (board, resigned)
}

/// Play `board` until `resignations` investigators have resigned, and return
/// the board the last one left.
pub(crate) async fn resign(
    members: &mut TwoMembers,
    mut board: Board,
    resignations: usize,
) -> Board {
    let mut resigned = 0;
    while resigned < resignations {
        let (next, was_resignation) = step(members, board).await;
        board = next;
        resigned += usize::from(was_resignation);
    }
    board
}

/// Start, and have Roland and Daisy both resign: the scenario finishes with no
/// resolution reached, and both sockets are sent the campaign page after the
/// final board. Returns the final board Tal's socket was sent.
pub(crate) async fn finish(members: &mut TwoMembers) -> Board {
    finish_to_the_page(members).await.0
}

/// [`finish`], with the page Tal's socket was sent after the final board.
async fn finish_to_the_page(members: &mut TwoMembers) -> (Board, CampaignPageView) {
    let board = finish_to_the_board(members).await;
    let view = finish_page(members).await;
    (board, view)
}

/// The campaign page both sockets are sent after the final board.
pub(crate) async fn finish_page(members: &mut TwoMembers) -> CampaignPageView {
    let (_, view, _) = lobby::recv_page(&mut members.tal_ws).await;
    let (_, sams, _) = lobby::recv_page(&mut members.sam_ws).await;
    assert_eq!(sams, view, "both are sent one page");
    view
}

/// [`finish`], read no further than the final board.
async fn finish_to_the_board(members: &mut TwoMembers) -> Board {
    let board = start(members).await;
    let board = resign(members, board, 2).await;
    assert!(
        matches!(board.outcome, EngineOutcome::Done),
        "nothing is left to answer: {:?}",
        board.outcome
    );
    assert_eq!(board.state.ending, Some(ScenarioEnding::NoResolution));
    board
}

/// The games the campaign `campaign_id`'s stored results came from, in the
/// order they finished.
async fn results_of(pool: &SqlitePool, campaign_id: &str) -> Vec<String> {
    sqlx::query_as("SELECT game_id FROM scenario_results WHERE campaign_id = ? ORDER BY result_id")
        .bind(campaign_id)
        .fetch_all(pool)
        .await
        .expect("read the results")
        .into_iter()
        .map(|(game_id,): (String,)| game_id)
        .collect()
}

/// The id of the game the campaign `campaign_id` started last.
pub(crate) async fn last_game(pool: &SqlitePool, campaign_id: &str) -> String {
    let (game_id,): (String,) = sqlx::query_as(
        "SELECT game_id FROM games WHERE campaign_id = ? ORDER BY created_at DESC, rowid DESC",
    )
    .bind(campaign_id)
    .fetch_one(pool)
    .await
    .expect("a game was started");
    game_id
}

/// `record` with the investigator `code`'s entry changed by `change`.
pub(crate) fn with_entry(
    record: &CampaignRecord,
    code: &CardCode,
    change: impl FnOnce(&mut InvestigatorRecord),
) -> CampaignRecord {
    let mut entry = record.investigator_entry(code);
    change(&mut entry);
    record.clone().with_investigator(code.clone(), entry)
}

/// What the finishing scenario's "no resolution" leaves `record` as: the lead
/// suffers 1 mental trauma and earns the bonus, and the note is recorded. The
/// lead is Daisy, who led last: Roland leads, so takes the first turn and
/// resigns first, and the lead passes to Daisy (`ResolutionCx::lead`, *"who
/// leads, or who led last when nobody is left"*). Resigning leaves both alive.
fn after_no_resolution(record: &CampaignRecord) -> CampaignRecord {
    with_entry(record, &daisy_walker::CODE, |daisy| {
        daisy.mental_trauma += 1;
        daisy.experience_earned += u32::try_from(LEADS_BONUS).expect("a bonus");
    })
    .with_note(EVERYONE_RESIGNED)
}

#[tokio::test]
async fn a_finished_scenario_stores_one_result_merges_its_record_and_leaves_no_current_game() {
    let mut members = begun().await;
    let begun_with = lobby::stored_record(&members.pool, &members.campaign_id).await;

    let _ = finish(&mut members).await;

    let game_id = last_game(&members.pool, &members.campaign_id).await;
    assert_eq!(
        results_of(&members.pool, &members.campaign_id).await,
        [game_id.as_str()],
        "one result, the finished game's"
    );
    let (games, actions) = common::stored_rows(&members.pool, &game_id).await;
    assert!(
        games == 1 && actions > 0,
        "the finished game's rows are kept"
    );
    assert_eq!(
        lobby::stored_record(&members.pool, &members.campaign_id).await,
        after_no_resolution(&begun_with)
    );
    assert_eq!(
        common::current_game(&members.pool, &members.campaign_id).await,
        None
    );
}

#[tokio::test]
async fn finishing_sends_every_connection_the_final_board_then_the_campaign_page() {
    let mut members = begun().await;

    let (_, view) = finish_to_the_page(&mut members).await;

    assert_eq!(undated(&view.so_far), [what_happened_with(1)]);
    assert_eq!(
        view.next(),
        Some(&following(true)),
        "the page names the scenario the sequence picks after the finished one"
    );
    assert_eq!(
        page_at(members.addr, &members.campaign_id).await,
        view,
        "a new connection is sent the same page"
    );
}

#[tokio::test]
async fn after_a_finish_the_home_page_names_the_next_scenario_between_scenarios() {
    let mut members = begun().await;

    let _ = finish(&mut members).await;

    let listing = your_games::listing_for(members.addr, OTHER_ACCOUNT).await;
    let [entry] = listing.as_slice() else {
        panic!("one campaign, got {listing:?}");
    };
    let CampaignEntryState::BetweenScenarios { next, .. } = &entry.state else {
        panic!("listed between scenarios, got {:?}", entry.state);
    };
    assert_eq!(next.as_str(), FOLLOWING_SCENARIO_ID);
}

#[tokio::test]
async fn reloading_a_finished_game_writes_no_second_result() {
    let mut members = begun().await;
    let _ = finish(&mut members).await;
    let game_id = last_game(&members.pool, &members.campaign_id).await;
    let finished_with = lobby::stored_record(&members.pool, &members.campaign_id).await;

    // The finished game replays every answer, the one that finished it
    // included.
    let reloaded = GameSession::load(
        members.pool.clone(),
        finishing::finishing_registries(),
        &GameId::new(game_id.clone()),
    )
    .await
    .expect("the finished game loads")
    .expect("it is stored");
    assert_eq!(
        reloaded.live().finished(),
        Some(ScenarioEnding::NoResolution)
    );
    // And a restart opens the campaign on its page.
    let restarted =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    let mut tal_ws = common::connect(restarted, &members.campaign_id).await;
    let _ = lobby::recv_page(&mut tal_ws).await;

    assert_eq!(
        results_of(&members.pool, &members.campaign_id).await,
        [game_id]
    );
    assert_eq!(
        lobby::stored_record(&members.pool, &members.campaign_id).await,
        finished_with
    );
}

#[tokio::test]
async fn an_unfinished_game_changes_nothing_in_the_record_after_answers_and_a_reload() {
    let mut members = begun().await;
    let begun_with = lobby::stored_record(&members.pool, &members.campaign_id).await;
    let board = start(&mut members).await;

    // Roland resigns; Daisy plays on.
    let board = resign(&mut members, board, 1).await;
    assert!(board.state.ending.is_none(), "the scenario goes on");
    assert_eq!(
        lobby::stored_record(&members.pool, &members.campaign_id).await,
        begun_with
    );
    let restarted =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    let mut tal_ws = common::connect(restarted, &members.campaign_id).await;
    let reloaded = recv_board(&mut tal_ws).await;

    assert_eq!(reloaded.prompt, board.prompt, "the reload replayed the log");
    assert_eq!(
        lobby::stored_record(&members.pool, &members.campaign_id).await,
        begun_with
    );
    assert!(results_of(&members.pool, &members.campaign_id)
        .await
        .is_empty());
}

/// Agnes Baker has a record in the campaign but no seat in it, as an
/// investigator sitting a scenario out will once one can sit out: one is
/// stored by hand, with a mental trauma and a basic weakness. Roland holds the
/// pool's other weakness, and Daisy Paranoia 01097, from outside the pool: a
/// weakness she holds, so her ready mark draws none.
fn with_agnes_sitting_out(record: &CampaignRecord) -> CampaignRecord {
    let agnes = InvestigatorRecord {
        mental_trauma: 1,
        basic_weaknesses: vec![amnesia::CODE],
        ..InvestigatorRecord::default()
    };
    let record = with_entry(record, &roland_banks::CODE, |roland| {
        roland.basic_weaknesses = vec![silver_twilight_acolyte::CODE];
    });
    with_entry(&record, &daisy_walker::CODE, |daisy| {
        daisy.basic_weaknesses = vec![paranoia::CODE];
    })
    .with_investigator(agnes_baker::CODE, agnes)
}

/// [`begun`]'s campaign, its record replaced by `edit` of the one Begin
/// campaign stored, on a fresh server over the same database, since the room
/// holds the record it began with. Both sockets have read the page. Returns
/// the record stored.
async fn begun_with_record(
    edit: impl FnOnce(&CampaignRecord) -> CampaignRecord,
) -> (TwoMembers, CampaignRecord) {
    let members = begun().await;
    let stored = edit(&lobby::stored_record(&members.pool, &members.campaign_id).await);
    lobby::store_record(&members.pool, &members.campaign_id, &stored).await;
    let restarted =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    let mut members = TwoMembers {
        tal_ws: common::connect(restarted, &members.campaign_id).await,
        sam_ws: common::connect_as(restarted, &members.campaign_id, OTHER_ACCOUNT).await,
        addr: restarted,
        ..members
    };
    let _ = lobby::recv_page(&mut members.tal_ws).await;
    let _ = lobby::recv_page(&mut members.sam_ws).await;
    (members, stored)
}

#[tokio::test]
async fn a_sitting_out_investigators_record_survives_a_finish_and_stays_out_of_the_game() {
    let (mut members, stored) = begun_with_record(with_agnes_sitting_out).await;

    let _ = finish(&mut members).await;

    let game_id = last_game(&members.pool, &members.campaign_id).await;
    let inputs = common::stored_inputs(&members.pool, &game_id).await;
    let seated: Vec<&CardCode> = inputs.campaign_record.investigators().keys().collect();
    assert_eq!(seated, [&roland_banks::CODE, &daisy_walker::CODE]);
    assert!(
        inputs.remaining_weakness_pool.is_empty(),
        "Agnes's Amnesia stays out of the pool: {:?}",
        inputs.remaining_weakness_pool
    );
    let finished_with = lobby::stored_record(&members.pool, &members.campaign_id).await;
    assert_eq!(finished_with, after_no_resolution(&stored));
    assert_eq!(
        finished_with.investigators()[&agnes_baker::CODE],
        stored.investigators()[&agnes_baker::CODE],
        "Agnes's record is as stored"
    );
}

/// Roland and Daisy with one basic weakness each, as Begin campaign deals the
/// two in the pool, in a fixed order.
fn with_one_weakness_each(record: &CampaignRecord) -> CampaignRecord {
    let record = with_entry(record, &roland_banks::CODE, |roland| {
        roland.basic_weaknesses = vec![silver_twilight_acolyte::CODE];
    });
    with_entry(&record, &daisy_walker::CODE, |daisy| {
        daisy.basic_weaknesses = vec![amnesia::CODE];
    })
}

/// The stored result's columns are the engine's serde forms, each
/// investigator named by card code, under the campaign record's format
/// version. Changing this JSON changes what every stored row means: bump
/// `RECORD_FORMAT_VERSION` with it.
#[tokio::test]
async fn the_stored_result_is_pinned_json() {
    let (mut members, _) = begun_with_record(with_one_weakness_each).await;

    let _ = finish(&mut members).await;

    let (scenario, ending, record, result, format_version): (String, String, String, String, i64) =
        sqlx::query_as(
            "SELECT scenario, ending, record, result, format_version \
             FROM scenario_results WHERE campaign_id = ?",
        )
        .bind(&members.campaign_id)
        .fetch_one(&members.pool)
        .await
        .expect("one result is stored");
    let json = |column: &str| -> Value { serde_json::from_str(column).expect("a JSON column") };
    assert_eq!(scenario, FINISHING_SCENARIO_ID);
    assert_eq!(json(&ending), json!("NoResolution"));
    assert_eq!(format_version, 1);
    // Daisy, who led last, earned the bonus and is offered Lita Chantler
    // 01117.
    assert_eq!(
        json(&result),
        json!({
            "experience": {
                "01002": {
                    "lines": [{ "Adjustment": { "source": "Resolution", "amount": 2 } }],
                    "total": 2
                }
            },
            "offers": [{ "card": "01117", "investigator": "01002" }]
        })
    );
    // The record the game left: Night of the Zealot's Standard bag, Roland
    // and Daisy, and the note.
    let investigator = |mental_trauma: u8, experience_earned: u32, weakness: &str| {
        json!({
            "physical_trauma": 0,
            "mental_trauma": mental_trauma,
            "experience_earned": experience_earned,
            "earned_cards": [],
            "basic_weaknesses": [weakness],
            "fate": "Alive"
        })
    };
    assert_eq!(
        json(&record),
        json!({
            "difficulty": "Standard",
            "chaos_bag": {
                "tokens": [
                    { "Numeric": 1 }, { "Numeric": 0 }, { "Numeric": 0 },
                    { "Numeric": -1 }, { "Numeric": -1 }, { "Numeric": -1 },
                    { "Numeric": -2 }, { "Numeric": -2 }, { "Numeric": -3 },
                    { "Numeric": -4 }, "Skull", "Skull", "Cultist", "Tablet",
                    "AutoFail", "ElderSign"
                ]
            },
            "investigators": {
                "01001": investigator(0, 0, "01102"),
                "01002": investigator(1, 2, "01096")
            },
            "log": {
                "notes": [{ "note": "everyone resigned from the Parlor", "crossed_out": false }],
                "lists": []
            }
        })
    );
}

/// Thursday's game stops loading after a deploy, and the next Start still
/// carries over what it decided: the second scenario starts from the stored
/// record, never reading the finished game's rows.
#[tokio::test]
async fn the_next_start_plays_the_following_scenario_from_the_stored_record_when_the_finished_game_no_longer_loads(
) {
    let mut members = begun().await;
    let _ = finish(&mut members).await;
    lobby::decline_every_offer(&mut members).await;
    lobby::ready_everyone(&mut members).await;
    let finished_game = last_game(&members.pool, &members.campaign_id).await;
    common::set_format_version(&members.pool, &finished_game, 3).await;

    // A restart, so the page and the record are the stored ones.
    let restarted =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    let mut tal_ws = common::connect(restarted, &members.campaign_id).await;
    let (_, view, _) = lobby::recv_page(&mut tal_ws).await;
    assert_eq!(view.next(), Some(&following(true)));
    common::send(&mut tal_ws, &ClientMessage::Start).await;
    let board = recv_board(&mut tal_ws).await;

    let state = &board.state;
    assert_eq!(
        state.scenario_id.as_ref().map(ScenarioId::as_str),
        Some(FOLLOWING_SCENARIO_ID)
    );
    let horror: Vec<(&str, u8)> = state
        .seating
        .iter()
        .map(|id| {
            let investigator = &state.investigators[id];
            (investigator.name.as_str(), investigator.horror())
        })
        .collect();
    assert_eq!(
        horror,
        [("Roland Banks", 0), ("Daisy Walker", 1)],
        "Daisy starts with her mental trauma as horror"
    );
    assert!(state
        .campaign_record()
        .log()
        .is_recorded(&EVERYONE_RESIGNED));
    assert_eq!(
        state.chaos_bag.tokens, FINISHING_CAMPAIGN.standard_chaos_bag,
        "the campaign's bag, copied unchanged"
    );
    assert_ne!(
        last_game(&members.pool, &members.campaign_id).await,
        finished_game
    );
}

/// A finished scenario takes back every investigator's mark, so the next
/// Start waits for each holder to mark theirs again.
#[tokio::test]
async fn a_finished_scenario_takes_every_ready_mark_back() {
    let mut members = begun().await;
    let _ = finish(&mut members).await;

    let mut tal_ws = common::connect(members.addr, &members.campaign_id).await;
    let (_, view, _) = lobby::recv_page(&mut tal_ws).await;
    assert!(
        view.investigators.iter().all(|seated| !seated.ready),
        "{:?}",
        view.investigators
    );
    common::send(&mut tal_ws, &ClientMessage::Start).await;
    assert_eq!(
        lobby::recv_page_refusal(&mut tal_ws).await,
        CampaignPageRefusal::NotReady {
            investigators: vec![roland_banks::CODE, daisy_walker::CODE]
        }
    );
}

/// The following scenario isn't built in the build the server restarts on,
/// so the page names it with Start waiting for it, everyone ready. A later
/// deploy that builds it lets the campaign go on.
#[tokio::test]
async fn a_next_scenario_not_built_yet_waits_for_a_deploy_that_builds_it() {
    let mut members = begun().await;
    let _ = finish(&mut members).await;
    lobby::decline_every_offer(&mut members).await;
    lobby::ready_everyone(&mut members).await;

    let unbuilt = common::spawn_server_on(
        members.pool.clone(),
        finishing::finishing_registries_first_only(),
    )
    .await;
    let mut tal_ws = common::connect(unbuilt, &members.campaign_id).await;
    let (_, view, _) = lobby::recv_page(&mut tal_ws).await;
    assert_eq!(view.next(), Some(&following(false)));
    common::send(&mut tal_ws, &ClientMessage::Start).await;
    assert_eq!(
        lobby::recv_page_refusal(&mut tal_ws).await,
        CampaignPageRefusal::NotBuilt
    );

    let built =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    let mut tal_ws = common::connect(built, &members.campaign_id).await;
    let (_, view, _) = lobby::recv_page(&mut tal_ws).await;
    assert_eq!(view.next(), Some(&following(true)));
    common::send(&mut tal_ws, &ClientMessage::Start).await;
    let board = recv_board(&mut tal_ws).await;
    assert_eq!(
        board.state.scenario_id.as_ref().map(ScenarioId::as_str),
        Some(FOLLOWING_SCENARIO_ID)
    );
}

/// "Your campaigns", served by a build that doesn't build the following
/// scenario, lists a campaign waiting for it on its campaign page: it waits
/// for a deploy, and isn't listed as ended.
#[tokio::test]
async fn a_campaign_whose_next_scenario_is_not_built_yet_is_not_listed_as_ended() {
    let mut members = begun().await;
    let _ = finish(&mut members).await;

    let unbuilt = common::spawn_server_on(
        members.pool.clone(),
        finishing::finishing_registries_first_only(),
    )
    .await;
    let listing = your_games::listing_for(unbuilt, OTHER_ACCOUNT).await;
    let [entry] = listing.as_slice() else {
        panic!("one campaign, got {listing:?}");
    };
    assert!(
        matches!(entry.state, CampaignEntryState::BetweenScenarios { .. }),
        "listed between scenarios, got {:?}",
        entry.state
    );
}

/// Finish [`begun`]'s scenario, then run `edit`, an `UPDATE` of its
/// result row or its campaign's row binding the campaign id once, and
/// restart the server over the same database. Returns the restarted server.
async fn finished_with_its_result_edited(edit: &'static str) -> (TwoMembers, SocketAddr) {
    let mut members = begun().await;
    let _ = finish(&mut members).await;
    let edited = sqlx::query(edit)
        .bind(&members.campaign_id)
        .execute(&members.pool)
        .await
        .expect("edit the stored result");
    assert_eq!(edited.rows_affected(), 1, "one result is edited");
    let restarted =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    (members, restarted)
}

#[tokio::test]
async fn a_result_stored_in_another_format_leaves_the_campaign_unresumable_listed_and_deletable() {
    let (members, restarted) = finished_with_its_result_edited(
        "UPDATE scenario_results SET format_version = 99 WHERE campaign_id = ?",
    )
    .await;

    lobby::assert_unresumable_and_deletable(restarted, &members.campaign_id).await;
}

#[tokio::test]
async fn a_result_that_doesnt_parse_leaves_the_campaign_unresumable_listed_and_deletable() {
    let (members, restarted) = finished_with_its_result_edited(
        "UPDATE scenario_results SET ending = '\"NoSuchEnding\"' WHERE campaign_id = ?",
    )
    .await;

    lobby::assert_unresumable_and_deletable(restarted, &members.campaign_id).await;
}

#[tokio::test]
async fn a_result_whose_record_doesnt_parse_leaves_the_campaign_unresumable_listed_and_deletable() {
    let (members, restarted) = finished_with_its_result_edited(
        "UPDATE scenario_results SET record = '{}' WHERE campaign_id = ?",
    )
    .await;

    lobby::assert_unresumable_and_deletable(restarted, &members.campaign_id).await;
}

#[tokio::test]
async fn a_result_whose_result_doesnt_parse_leaves_the_campaign_unresumable_listed_and_deletable() {
    let (members, restarted) = finished_with_its_result_edited(
        "UPDATE scenario_results SET result = '{}' WHERE campaign_id = ?",
    )
    .await;

    lobby::assert_unresumable_and_deletable(restarted, &members.campaign_id).await;
}

#[tokio::test]
async fn offer_answers_that_dont_parse_leave_the_campaign_unresumable_listed_and_deletable() {
    let (members, restarted) = finished_with_its_result_edited(
        "UPDATE campaigns SET offer_answers = '{}' WHERE campaign_id = ?",
    )
    .await;

    lobby::assert_unresumable_and_deletable(restarted, &members.campaign_id).await;
}

/// What Sam's "Your campaigns" at `addr` says of the one campaign there is.
pub(crate) async fn listed_state(addr: SocketAddr) -> CampaignEntryState {
    let listing = your_games::listing_for(addr, OTHER_ACCOUNT).await;
    let [entry] = listing.as_slice() else {
        panic!("one campaign, got {listing:?}");
    };
    entry.state.clone()
}

/// When each result stored in `pool` finished, in the order they did.
async fn finish_times(pool: &SqlitePool) -> Vec<i64> {
    sqlx::query_scalar("SELECT finished_at FROM scenario_results ORDER BY result_id")
        .fetch_all(pool)
        .await
        .expect("read the finishes")
}

/// Once its last scenario finishes, the campaign has ended, and reads as its
/// sequence says: both members are sent the ended page after the final board,
/// and "Your campaigns" lists it as ended, its whole sequence played, before
/// and after a restart. Its creator can still delete it.
#[tokio::test]
async fn a_campaign_whose_sequence_is_over_has_ended_with_its_reading_and_is_deletable() {
    let mut members = begun().await;
    let _ = finish(&mut members).await;
    lobby::decline_every_offer(&mut members).await;

    let (_, view) = finish_to_the_page(&mut members).await;

    let finished_at = finish_times(&members.pool).await;
    let how = HowItEnded::SequenceOver {
        reading: CampaignReading::Won,
        scenarios: 2,
    };
    assert_eq!(
        view.ended(),
        Some(&Ended {
            how,
            at: finished_at[1]
        })
    );
    let told: Vec<(&str, i64)> = view
        .so_far
        .finished
        .iter()
        .map(|happened| (happened.scenario.as_str(), happened.finished_at))
        .collect();
    assert_eq!(
        told,
        [
            (FINISHING_SCENARIO_ID, finished_at[0]),
            (FOLLOWING_SCENARIO_ID, finished_at[1])
        ]
    );
    let restarted =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    for addr in [members.addr, restarted] {
        assert_eq!(page_at(addr, &members.campaign_id).await, view);
        assert_eq!(
            listed_state(addr).await,
            CampaignEntryState::Ended {
                after: Some(ScenarioId::new(FOLLOWING_SCENARIO_ID)),
                how,
            }
        );
    }
    let status = lobby::delete_as(members.addr, &members.campaign_id, Some(TEST_ACCOUNT)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_campaign_whose_last_ending_reads_as_survived_has_ended_so() {
    let mut members = begun_of(&SURVIVED_CAMPAIGN).await;

    let (_, view) = finish_to_the_page(&mut members).await;

    let how = HowItEnded::SequenceOver {
        reading: CampaignReading::Survived,
        scenarios: 1,
    };
    assert_eq!(view.ended().map(|ended| ended.how), Some(how));
    assert_eq!(
        listed_state(members.addr).await,
        CampaignEntryState::Ended {
            after: Some(ScenarioId::new(FINISHING_SCENARIO_ID)),
            how,
        }
    );
}

/// The page is built from the stored results alone, so no finished game needs
/// to load.
#[tokio::test]
async fn an_ended_page_reads_the_same_with_no_game_that_loads() {
    let mut members = begun().await;
    let _ = finish(&mut members).await;
    lobby::decline_every_offer(&mut members).await;
    let (_, view) = finish_to_the_page(&mut members).await;

    let games = results_of(&members.pool, &members.campaign_id).await;
    assert_eq!(games.len(), 2);
    for game_id in &games {
        common::set_format_version(&members.pool, game_id, 99).await;
    }
    let restarted =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;

    assert_eq!(page_at(restarted, &members.campaign_id).await, view);
}

/// A finished game's result goes with its campaign: deleting it deletes every
/// row stored under it.
#[tokio::test]
async fn the_creator_deletes_a_campaign_that_finished_a_scenario() {
    let mut members = begun().await;
    let _ = finish(&mut members).await;

    let status = lobby::delete_as(members.addr, &members.campaign_id, Some(TEST_ACCOUNT)).await;

    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(results_of(&members.pool, &members.campaign_id)
        .await
        .is_empty());
    common::assert_closed_with(&mut members.tal_ws, CLOSE_CAMPAIGN_DELETED).await;
}

/// The following scenario as a page's next, `built` or not.
fn following(built: bool) -> NextScenario {
    NextScenario {
        scenario: ScenarioId::new(FOLLOWING_SCENARIO_ID),
        built,
    }
}

/// What happened in each scenario `so_far` tells of, without when it finished.
fn undated(so_far: &CampaignSoFar) -> Vec<WhatHappened> {
    let finished = so_far.finished.iter().cloned();
    finished
        .map(|happened| WhatHappened {
            finished_at: 0,
            ..happened
        })
        .collect()
}

/// What happened in the finishing scenario, which every investigator resigned
/// from with no resolution reached: the note, and Daisy, who led last, taking
/// `daisys_trauma` mental trauma and earning the bonus.
fn what_happened_with(daisys_trauma: u8) -> WhatHappened {
    WhatHappened {
        scenario: ScenarioId::new(FINISHING_SCENARIO_ID),
        ending: ScenarioEnding::NoResolution,
        finished_at: 0,
        notes: vec![EVERYONE_RESIGNED],
        crossed_out: Vec::new(),
        lists: Vec::new(),
        investigators: vec![
            WhatHappenedTo {
                investigator: roland_banks::CODE,
                physical_trauma: 0,
                mental_trauma: 0,
                experience: None,
                fate: InvestigatorFate::Alive,
            },
            WhatHappenedTo {
                investigator: daisy_walker::CODE,
                physical_trauma: 0,
                mental_trauma: daisys_trauma,
                experience: Some(EarnedExperience {
                    lines: vec![ExperienceLine::Adjustment {
                        source: AdjustmentSource::Resolution,
                        amount: LEADS_BONUS,
                    }],
                    total: 2,
                }),
                fate: InvestigatorFate::Alive,
            },
        ],
    }
}

/// The page a new connection of Tal's to `addr` is sent.
async fn page_at(addr: SocketAddr, campaign_id: &str) -> CampaignPageView {
    let mut tal_ws = common::connect(addr, campaign_id).await;
    let (_, view, _) = lobby::recv_page(&mut tal_ws).await;
    view
}

#[tokio::test]
async fn before_the_first_start_the_page_has_no_what_happened() {
    let mut members =
        lobby::tal_and_sam_at(finishing::finishing_registries(), &FINISHING_CAMPAIGN).await;
    lobby::pick_seen_by_both(
        &mut members.tal_ws,
        &mut members.sam_ws,
        &roland_banks::CODE,
    )
    .await;

    let view = lobby::begin_seen_by_both(&mut members).await;

    assert_eq!(view.so_far.finished, []);
}

/// The page names its campaign as Begin campaign makes it, and as a restarted
/// server reads it from the database.
#[tokio::test]
async fn the_page_names_its_campaign_after_begin_campaign_and_after_a_restart() {
    let mut members =
        lobby::tal_and_sam_at(finishing::finishing_registries(), &FINISHING_CAMPAIGN).await;
    lobby::pick_seen_by_both(
        &mut members.tal_ws,
        &mut members.sam_ws,
        &roland_banks::CODE,
    )
    .await;

    let begun = lobby::begin_seen_by_both(&mut members).await;
    let restarted =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    let read = page_at(restarted, &members.campaign_id).await;

    assert_eq!(
        [begun.so_far.campaign, read.so_far.campaign],
        [FINISHING_CAMPAIGN.id, FINISHING_CAMPAIGN.id]
    );
}

#[tokio::test]
async fn after_the_first_scenario_the_page_shows_what_happened_and_each_investigators_trauma() {
    let mut members = begun().await;

    let _ = finish(&mut members).await;

    let view = page_at(members.addr, &members.campaign_id).await;
    assert_eq!(undated(&view.so_far), [what_happened_with(1)]);
    let trauma: Vec<(&CardCode, u8, InvestigatorFate)> = view
        .so_far
        .investigators
        .iter()
        .map(|one| (&one.investigator, one.record.mental_trauma, one.record.fate))
        .collect();
    assert_eq!(
        trauma,
        [
            (&roland_banks::CODE, 0, InvestigatorFate::Alive),
            (&daisy_walker::CODE, 1, InvestigatorFate::Alive)
        ]
    );
}

#[tokio::test]
async fn what_happened_still_reads_when_the_finished_game_no_longer_loads() {
    let mut members = begun().await;
    let _ = finish(&mut members).await;
    let finished_game = last_game(&members.pool, &members.campaign_id).await;
    common::set_format_version(&members.pool, &finished_game, 3).await;

    let restarted =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;

    let view = page_at(restarted, &members.campaign_id).await;
    assert_eq!(undated(&view.so_far), [what_happened_with(1)]);
}

#[tokio::test]
async fn trauma_taken_before_the_start_is_not_what_happened() {
    let (mut members, _) = begun_with_record(|record| {
        with_entry(record, &daisy_walker::CODE, |daisy| daisy.mental_trauma = 1)
    })
    .await;

    let _ = finish(&mut members).await;

    let view = page_at(members.addr, &members.campaign_id).await;
    assert_eq!(undated(&view.so_far), [what_happened_with(1)]);
    assert_eq!(
        view.so_far
            .record_of(&daisy_walker::CODE)
            .map(|daisy| daisy.mental_trauma),
        Some(2)
    );
}

/// A result stored before the record at Start was kept is compared with an
/// empty record.
#[tokio::test]
async fn a_result_with_no_record_at_start_shows_what_its_record_holds() {
    let (members, restarted) = finished_with_its_result_edited(
        "UPDATE scenario_results SET record_at_start = NULL WHERE campaign_id = ?",
    )
    .await;

    let view = page_at(restarted, &members.campaign_id).await;
    assert_eq!(undated(&view.so_far), [what_happened_with(1)]);
}

#[tokio::test]
async fn a_result_whose_record_at_start_doesnt_parse_leaves_the_campaign_unresumable_listed_and_deletable(
) {
    let (members, restarted) = finished_with_its_result_edited(
        "UPDATE scenario_results SET record_at_start = '{}' WHERE campaign_id = ?",
    )
    .await;

    lobby::assert_unresumable_and_deletable(restarted, &members.campaign_id).await;
}

/// Every investigator of `board`'s campaign, as its `Hello` said.
fn investigators_so_far(board: &Board) -> &[InvestigatorSoFar] {
    let so_far = board.campaign.so_far().expect("the campaign reads");
    &so_far.investigators
}

/// An investigator first seated for the finishing scenario, with `record`.
fn seated_first(investigator: CardCode, record: InvestigatorRecord) -> InvestigatorSoFar {
    InvestigatorSoFar {
        investigator,
        record,
        first_seated_for: Some(ScenarioId::new(FINISHING_SCENARIO_ID)),
    }
}

/// Before the first finish nothing is finished, and whoever Start seats is
/// first seated for its scenario. Each investigator's entry is the one in the
/// record Start stored.
#[tokio::test]
async fn the_first_games_hello_has_nothing_finished_and_who_it_seated() {
    let mut members = begun().await;

    let board = start(&mut members).await;

    let stored = lobby::stored_record(&members.pool, &members.campaign_id).await;
    let so_far = board.campaign.so_far().expect("the campaign reads");
    assert_eq!(so_far.campaign, FINISHING_CAMPAIGN.id);
    assert_eq!(so_far.finished, []);
    assert_eq!(
        investigators_so_far(&board),
        [roland_banks::CODE, daisy_walker::CODE].map(|code| {
            let entry = stored.investigator_entry(&code);
            seated_first(code, entry)
        })
    );
}

/// Finish [`begun`]'s scenario, sit Daisy out with Lita accepted for her, and
/// start the next with Roland alone. Returns the board Tal's socket was sent.
async fn second_game_without_daisy(members: &mut TwoMembers) -> Board {
    let _ = finish(members).await;
    let accepted = OfferAnswer::Accepted {
        investigator: daisy_walker::CODE,
    };
    let _ = lobby::answered_by(members, false, accepted).await;
    lobby::page_seen_by_both(members, false, async |ws| {
        lobby::sit_out(ws, &daisy_walker::CODE).await;
    })
    .await;
    start(members).await
}

/// Daisy sits the second game out, so its own record has nothing of her: the
/// `Hello` has her trauma, and Lita, accepted for her between the scenarios.
/// A server that can no longer replay the first game sends the same.
#[tokio::test]
async fn the_second_games_hello_has_the_finished_scenario_and_the_one_sitting_out() {
    let mut members = begun().await;

    let board = second_game_without_daisy(&mut members).await;

    let so_far = board.campaign.so_far().expect("the campaign reads");
    assert_eq!(undated(so_far), [what_happened_with(1)]);
    let [roland, daisy] = investigators_so_far(&board) else {
        panic!("two investigators: {so_far:?}");
    };
    assert_eq!(
        [&roland.investigator, &daisy.investigator],
        [&roland_banks::CODE, &daisy_walker::CODE]
    );
    assert_eq!(daisy.record.mental_trauma, 1);
    assert_eq!(daisy.record.earned_cards, [lita_chantler::CODE]);
    let played = board.state.campaign_record().investigators();
    assert!(!played.contains_key(&daisy_walker::CODE), "she sits it out");

    let finished = results_of(&members.pool, &members.campaign_id).await;
    common::set_format_version(&members.pool, &finished[0], 3).await;
    let restarted =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    let mut tal_ws = common::connect(restarted, &members.campaign_id).await;
    assert_eq!(recv_board(&mut tal_ws).await.campaign, board.campaign);
}

/// Wendy joins after the scenario that kills everyone, whose weaknesses go
/// back to the pool, so there is one to deal her: the second game is the first
/// to seat her.
#[tokio::test]
async fn a_late_joiner_is_first_seated_for_the_scenario_their_first_start_plays() {
    let mut members = begun_of(&KILLING_CAMPAIGN).await;
    let _ = finish(&mut members).await;
    lobby::decline_every_offer(&mut members).await;
    let _ = lobby::sam_adds_wendy(&mut members).await;
    lobby::page_seen_by_both(&mut members, false, async |ws| {
        lobby::set_ready(ws, &wendy_adams::CODE, true).await;
    })
    .await;

    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    let board = recv_board(&mut members.tal_ws).await;

    let seated: Vec<_> = investigators_so_far(&board)
        .iter()
        .map(|one| one.first_seated_for.as_ref().map(ScenarioId::as_str))
        .collect();
    assert_eq!(
        seated,
        [
            Some(KILLING_SCENARIO_ID),
            Some(KILLING_SCENARIO_ID),
            Some(FOLLOWING_SCENARIO_ID)
        ]
    );
}

#[tokio::test]
async fn the_page_carries_the_campaign_log() {
    let mut members = begun().await;

    let (_, view) = finish_to_the_page(&mut members).await;

    assert!(view.log.is_recorded(&EVERYONE_RESIGNED));
}

/// An earlier result this build can't read stops its campaign's page, not its
/// current game: the `Hello` says so, and the game takes an answer.
#[tokio::test]
async fn a_game_whose_campaign_has_an_unreadable_earlier_result_plays_on_and_says_so() {
    let mut members = begun().await;
    let _ = second_game_without_daisy(&mut members).await;
    sqlx::query("UPDATE scenario_results SET format_version = 99 WHERE campaign_id = ?")
        .bind(&members.campaign_id)
        .execute(&members.pool)
        .await
        .expect("edit the stored result");
    let restarted =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    members.tal_ws = common::connect(restarted, &members.campaign_id).await;
    let board = recv_board(&mut members.tal_ws).await;
    assert_eq!(
        board.campaign,
        HelloCampaign::Unreadable {
            campaign: FINISHING_CAMPAIGN.id.to_owned()
        }
    );
    members.sam_ws = common::connect_as(restarted, &members.campaign_id, OTHER_ACCOUNT).await;
    let _ = recv_board(&mut members.sam_ws).await;
    let _presence = common::recv_within(&mut members.tal_ws).await;

    let (after, _) = step(&mut members, board).await;

    assert_eq!(after.prompt, LogPosition(1));
}
