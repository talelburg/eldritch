//! When the campaign introduction's overlay opens, stays and closes.
//!
//! Each frame is Sam's, a member of the campaign Tal created.

use protocol::scenario_result::WhatHappened;

use super::*;
use crate::store::tests::receive;

/// Sam's lobby.
fn lobby() -> String {
    receive::lobby_frame(protocol::build_id(), false)
}

/// The campaign page, before any scenario has finished.
fn page() -> String {
    receive::page_frame(protocol::build_id(), false)
}

/// The campaign page once The Gathering has finished.
fn page_after_the_gathering() -> String {
    let mut message: ServerMessage = serde_json::from_str(&page()).expect("the frame parses");
    let ServerMessage::CampaignPage { view, .. } = &mut message else {
        panic!("a CampaignPage");
    };
    view.so_far.finished = vec![WhatHappened {
        scenario: ScenarioId::new("the-gathering"),
        ending: ScenarioEnding::NoResolution,
        finished_at: 0,
        notes: Vec::new(),
        crossed_out: Vec::new(),
        lists: Vec::new(),
        investigators: Vec::new(),
    }];
    serde_json::to_string(&message).expect("a CampaignPage serializes")
}

/// A started game's board.
fn hello() -> String {
    receive::hello_frame(protocol::build_id(), Vec::new())
}

/// A client that `frames` have reached, in order.
fn after(frames: &[String]) -> ClientState {
    let mut s = ClientState::default();
    for frame in frames {
        receive::arrives(&mut s, frame);
    }
    s
}

/// The connection of `s` drops.
fn drops(s: &mut ClientState) {
    s.status = s.status.retrying_after(SocketEnding::Disconnected);
}

#[test]
fn it_opens_when_the_lobby_turns_into_the_page() {
    let mut s = after(&[lobby()]);
    assert!(!s.campaign_introduction_open);

    receive::arrives(&mut s, &page());

    assert!(s.campaign_introduction_open);
}

#[test]
fn it_opens_on_reconnecting_from_the_lobby_to_a_campaign_that_has_begun() {
    let mut s = after(&[lobby()]);
    drops(&mut s);

    receive::arrives(&mut s, &page());

    assert!(s.campaign_introduction_open);
}

#[test]
fn it_stays_closed_from_the_lobby_once_a_scenario_has_finished() {
    let s = after(&[lobby(), page_after_the_gathering()]);
    assert!(!s.campaign_introduction_open);
}

#[test]
fn opening_the_link_onto_the_page_and_a_later_page_leave_it_closed() {
    let s = after(&[page(), page()]);
    assert!(!s.campaign_introduction_open);
}

#[test]
fn an_abandoned_games_page_leaves_it_closed() {
    let s = after(&[lobby(), page(), hello(), page()]);
    assert!(!s.campaign_introduction_open);
}

#[test]
fn a_dropped_connection_and_the_page_changing_leave_an_open_copy_open() {
    let mut s = after(&[lobby(), page()]);

    receive::arrives(&mut s, &page());
    assert!(s.campaign_introduction_open, "another member's change");
    drops(&mut s);
    assert!(s.campaign_introduction_open, "disconnected");
    receive::arrives(&mut s, &page());
    assert!(s.campaign_introduction_open, "reconnected");
}

#[test]
fn a_dropped_connection_and_the_page_changing_leave_a_closed_copy_closed() {
    let mut s = after(&[lobby(), page()]);
    s.campaign_introduction_open = false;

    receive::arrives(&mut s, &page());
    drops(&mut s);
    receive::arrives(&mut s, &page());

    assert!(!s.campaign_introduction_open);
}

#[test]
fn a_game_starting_closes_it() {
    let s = after(&[lobby(), page(), hello()]);
    assert!(!s.campaign_introduction_open);
}

#[test]
fn a_game_that_started_and_finished_while_away_closes_it() {
    let mut s = after(&[lobby(), page()]);
    drops(&mut s);

    receive::arrives(&mut s, &page_after_the_gathering());

    assert!(!s.campaign_introduction_open);
}
