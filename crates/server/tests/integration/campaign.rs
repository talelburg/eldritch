//! A campaign has the link (ADR 0026): it opens the lobby, then the campaign
//! page, then the game Start creates under it, which has an id of its own.
//! Over real HTTP and WebSocket.

use cards::impls::{daisy_walker, roland_banks};
use game_core::engine::Registries;
use game_core::scenario::ScenarioId;
use protocol::{ClientMessage, ServerMessage};

use crate::common::{self, OTHER_ACCOUNT, TEST_ACCOUNT, TEST_CAMPAIGN, TEST_SCENARIO_ID};
use crate::lobby::{self, member_names, pick_seen_by_both, recv_lobby, recv_page, TwoMembers};

/// The mock scenario, seated with the real cards: Start seats the starter
/// decks the lobby imported, whose cards the mock card registry has none of,
/// and Begin campaign deals from the real weakness pool.
fn mock_scenario_with_real_cards() -> Registries {
    Registries {
        cards: server::REGISTRIES.cards,
        scenarios: common::REGISTRIES.scenarios,
    }
}

/// The next frame on `ws`, which must be a `Hello`: its members by name and
/// its scenario.
async fn recv_hello_members(ws: &mut common::Client) -> (Vec<String>, Option<ScenarioId>) {
    match common::recv_within(ws).await {
        ServerMessage::Hello { members, state, .. } => (
            members
                .into_iter()
                .map(|member| member.display_name)
                .collect(),
            state.scenario_id.clone(),
        ),
        other => panic!("expected a Hello, got {other:?}"),
    }
}

#[tokio::test]
async fn a_campaign_of_a_mock_scenario_is_created_and_started() {
    let mut members = lobby::tal_and_sam_at(mock_scenario_with_real_cards(), &TEST_CAMPAIGN).await;
    pick_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        &daisy_walker::CODE,
    )
    .await;
    lobby::ready_everyone(&mut members).await;
    let TwoMembers {
        mut tal_ws,
        mut sam_ws,
        ..
    } = members;
    common::send(&mut tal_ws, &ClientMessage::BeginCampaign).await;
    let _ = recv_page(&mut tal_ws).await;
    let _ = recv_page(&mut sam_ws).await;

    common::send(&mut tal_ws, &ClientMessage::Start).await;

    for ws in [&mut tal_ws, &mut sam_ws] {
        let (_, scenario) = recv_hello_members(ws).await;
        assert_eq!(scenario, Some(ScenarioId::new(TEST_SCENARIO_ID)));
    }
}

/// Tal creates two campaigns. Sam joins the first, which Tal starts; Jo joins
/// the second, still in its lobby.
#[tokio::test]
async fn two_campaigns_of_one_creator_keep_their_members_and_games_apart() {
    let mut first = lobby::tal_and_sam_at(mock_scenario_with_real_cards(), &TEST_CAMPAIGN).await;
    let second = lobby::create_lobby(first.addr, TEST_ACCOUNT).await;
    common::add_account(&first.pool, lobby::JO).await;
    let mut jo_ws = common::connect_as(first.addr, &second, lobby::JO).await;
    let (_, view, joined) = recv_lobby(&mut jo_ws).await;
    assert!(joined);
    assert_eq!(member_names(&view), [TEST_ACCOUNT, lobby::JO]);
    pick_seen_by_both(&mut first.tal_ws, &mut first.sam_ws, &roland_banks::CODE).await;
    lobby::begin_seen_by_both(&mut first).await;

    common::send(&mut first.tal_ws, &ClientMessage::Start).await;

    let (members, _) = recv_hello_members(&mut first.tal_ws).await;
    assert_eq!(
        members,
        [TEST_ACCOUNT, OTHER_ACCOUNT],
        "the first's members"
    );
    let _ = recv_hello_members(&mut first.sam_ws).await;
    // The second is still a lobby, with no pick from the first.
    let mut tal_second = common::connect(first.addr, &second).await;
    let (_, view, _) = recv_lobby(&mut tal_second).await;
    assert_eq!(member_names(&view), [TEST_ACCOUNT, lobby::JO]);
    assert!(view.picks.is_empty(), "{view:?}");
    // Each campaign's link still opens its own screen.
    let mut jo_first = common::connect_as(first.addr, &first.campaign_id, lobby::JO).await;
    let (members, _) = recv_hello_members(&mut jo_first).await;
    assert_eq!(members, [TEST_ACCOUNT, OTHER_ACCOUNT, lobby::JO]);
    let listing = crate::your_games::listing_for(first.addr, OTHER_ACCOUNT).await;
    let listed: Vec<&str> = listing
        .iter()
        .map(|entry| entry.campaign_id.as_str())
        .collect();
    assert_eq!(listed, [first.campaign_id.as_str()], "Sam's campaigns");
}
