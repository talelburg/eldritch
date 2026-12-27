use card_dsl::card_data::{CardCode, SkillKind};
use game_core::engine::{ChoiceOption, OptionId};
use game_core::event::{FailureReason, SkillTestWait, SuccessReason};
use game_core::scenario::{ResolutionId, ScenarioEnding, ScenarioId};
use game_core::state::GameStateBuilder;
use game_core::test_support;
use protocol::campaign_so_far::HelloCampaign;
use protocol::lobby::{Lobby, Member};
use protocol::logged_answer::LoggedResponse;

use super::*;

mod answer;
mod campaign_introduction;
mod conn_status;
mod create_answer;
mod delete_answer;
mod introduction;
mod log_header;
mod log_line;
mod other;
mod receive;
mod reduce;
mod reduce_refusal;

/// An `Applied` frame answering the prompt at log position `answered`,
/// carrying `events` and nothing else of interest: seat 1 confirmed.
fn applied_at(answered: i64, events: Vec<Event>) -> ServerMessage {
    ServerMessage::Applied(Applied {
        answered: LogPosition(answered),
        by: InvestigatorId(1),
        response: LoggedResponse::Confirm,
        what: Answered::Confirm,
        prompt: LogPosition(answered + 1),
        state: Box::new(sample_state()),
        events,
        outcome: EngineOutcome::Done,
    })
}

/// An `Applied` for the prompt at log position 0, on the [`two_seats`]
/// board, answered by `by` and headed `what`, with no events. Its logged
/// response is a `Confirm` whatever `what` says: the log prints the
/// header the server decided, and never reads the response.
fn applied(by: u32, what: Answered) -> Applied {
    Applied {
        answered: LogPosition(0),
        by: InvestigatorId(by),
        response: LoggedResponse::Confirm,
        what,
        prompt: LogPosition(1),
        state: Box::new(two_seats()),
        events: Vec::new(),
        outcome: EngineOutcome::Done,
    }
}

/// Two stock seats, named "Test Investigator 1" and "Test Investigator 2".
fn two_seats() -> GameState {
    GameStateBuilder::new()
        .with_seat(test_support::seat(1))
        .with_seat(test_support::seat(2))
        .build()
}

/// The account holding seat 1.
const ACCOUNT_1: AccountId = AccountId(7);

/// The account holding seat 2.
const ACCOUNT_2: AccountId = AccountId(8);

/// The client's state with `outcome` as the prompt it holds.
fn holding(outcome: EngineOutcome) -> ClientState {
    ClientState {
        game: Some(two_seats()),
        outcome: Some(outcome),
        ..Default::default()
    }
}

/// The client's state on the [`two_seats`] board, holding no prompt and
/// no investigator.
fn watching() -> ClientState {
    ClientState {
        game: Some(two_seats()),
        ..Default::default()
    }
}

/// [`watching`], signed in as `you`, with seat 1 held by [`ACCOUNT_1`] and
/// seat 2 by [`ACCOUNT_2`].
fn signed_in(you: AccountId) -> ClientState {
    ClientState {
        you: Some(you),
        assigned: Assignment::from_iter([
            (InvestigatorId(1), ACCOUNT_1),
            (InvestigatorId(2), ACCOUNT_2),
        ]),
        ..watching()
    }
}

/// A batch an answer caused, carrying `events`: seat 1 confirmed.
fn answered_batch(events: Vec<Event>) -> LogBatch {
    LogBatch {
        header: BatchHeader::Answer {
            by: InvestigatorId(1),
            what: Answered::Confirm,
        },
        events,
    }
}

/// What every `Hello` here says of its campaign.
fn a_campaign() -> HelloCampaign {
    HelloCampaign::Unreadable {
        campaign: "night-of-the-zealot".to_owned(),
    }
}

/// A `Hello` naming the prompt at log position `prompt`, carrying the
/// event log `log`.
fn hello_at(prompt: i64, log: Vec<LogBatch>) -> ServerMessage {
    ServerMessage::Hello {
        build: protocol::build_id().to_string(),
        you: ACCOUNT_1,
        creator: ACCOUNT_1,
        members: Vec::new(),
        assigned: Assignment::all_to(ACCOUNT_1, [InvestigatorId(1)]),
        online: BTreeSet::from([ACCOUNT_1]),
        prompt: LogPosition(prompt),
        state: Box::new(sample_state()),
        outcome: EngineOutcome::Done,
        log,
        campaign: a_campaign(),
    }
}

fn started(difficulty: i8) -> Event {
    Event::SkillTestStarted {
        investigator: InvestigatorId(1),
        skill: SkillKind::Willpower,
        difficulty,
    }
}

fn sample_state() -> GameState {
    GameStateBuilder::new()
        .with_investigator(test_support::test_investigator(1))
        .build()
}
