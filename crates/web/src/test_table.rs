//! The table the native tests of what a client shows sit at: four
//! investigators, the accounts holding them, and a viewer.
//!
//! Tal holds Roland Banks, the lead, and Agnes Baker. Sam holds Daisy Walker,
//! Jo holds Wendy Adams, and Alex is a viewer. The ids differ from the seating
//! order, so a test can tell the two apart.

use std::collections::BTreeSet;

use game_core::engine::InputRequest;
use game_core::state::investigator::InvestigatorId;
use game_core::state::{GameState, GameStateBuilder};
use game_core::test_support::{self, seat, TestSession};
use protocol::lobby::Member;
use protocol::{AccountId, Assignment};

use crate::store::ClientState;

pub(crate) const ROLAND: InvestigatorId = InvestigatorId(1);
pub(crate) const WENDY: InvestigatorId = InvestigatorId(2);
pub(crate) const DAISY: InvestigatorId = InvestigatorId(3);
pub(crate) const AGNES: InvestigatorId = InvestigatorId(4);

pub(crate) const TAL: AccountId = AccountId(1);
pub(crate) const SAM: AccountId = AccountId(2);
pub(crate) const ALEX: AccountId = AccountId(3);
pub(crate) const JO: AccountId = AccountId(4);

/// The four investigators, seated Roland, Daisy, Agnes, Wendy, still to be
/// built.
pub(crate) fn seated() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(ROLAND.0).as_card("01001"))
        .with_seat(seat(DAISY.0).as_card("01002"))
        .with_seat(seat(AGNES.0).as_card("01004"))
        .with_seat(seat(WENDY.0).as_card("01005"))
}

/// [`seated`], built.
fn table() -> GameState {
    seated().build()
}

/// Tal, Sam, Alex and Jo, in the order they joined.
fn members() -> Vec<Member> {
    [(TAL, "Tal"), (SAM, "Sam"), (ALEX, "Alex"), (JO, "Jo")]
        .into_iter()
        .map(|(account, name)| Member {
            account,
            display_name: name.to_owned(),
        })
        .collect()
}

/// Who holds whom at the table.
fn assigned() -> Assignment {
    Assignment::from_iter([(ROLAND, TAL), (AGNES, TAL), (DAISY, SAM), (WENDY, JO)])
}

/// The client of `you` at the table, Tal's game, with `request` live and
/// every member online.
pub(crate) fn seen_by(you: AccountId, request: InputRequest) -> ClientState {
    ClientState {
        game: Some(table()),
        outcome: Some(test_support::awaiting_request(request)),
        you: Some(you),
        creator: Some(TAL),
        assigned: assigned(),
        members: members(),
        online: BTreeSet::from([TAL, SAM, ALEX, JO]),
        ..ClientState::default()
    }
}

/// The client of `you` at the prompt `session` rests at.
pub(crate) fn watching(you: AccountId, session: &TestSession) -> ClientState {
    ClientState {
        game: Some(session.state().clone()),
        ..seen_by(you, session.prompt().clone())
    }
}
