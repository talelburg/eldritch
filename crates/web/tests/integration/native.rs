//! Shared helpers for the web crate's native tests.

use game_core::engine::EngineOutcome;
use game_core::state::InvestigatorId;
use game_core::test_support::TestSession;
use protocol::campaign_so_far::HelloCampaign;
use protocol::event_log::Answered;
use protocol::logged_answer::LoggedResponse;
use protocol::{Applied, LogPosition, ServerMessage};
use web::store::{self, ClientState};

/// What a `Hello` here says of its campaign, which no native test reads.
pub(crate) fn a_campaign() -> HelloCampaign {
    HelloCampaign::Unreadable {
        campaign: "night-of-the-zealot".to_owned(),
    }
}

/// A client that saw `session`'s events as they happened, and now holds its
/// state.
pub(crate) fn client_of(session: &TestSession) -> ClientState {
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
