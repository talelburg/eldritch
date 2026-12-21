//! Start: from the campaign page, the creator seats the investigators, and
//! every connected member moves to the board, each account answering only for
//! its own investigators.
//!
//! These campaigns are of Night of the Zealot, whose first scenario is The
//! Gathering, served the production registries, so
//! Start seats real investigators with their default decks.

use card_dsl::card_data::CardCode;
use cards::decks::WeaknessChoice;
use cards::impls::{
    agnes_baker, amnesia, daisy_walker, paranoia, roland_banks, silver_twilight_acolyte,
    wendy_adams,
};
use game_core::card_registry::{CardRegistry, MetadataSource};
use game_core::engine::Registries;
use game_core::state::investigator::InvestigatorId;
use protocol::campaign_page::{CampaignPageRefusal, CampaignPageView};
use protocol::lobby::{Direction, LobbyRefusal, Member};
use protocol::{AccountId, Assignment, ClientMessage, Refusal, ServerMessage};
use server::session::GameSession;

use super::{
    assert_still_open, begin_seen_by_both, daisy_roland_agnes, keep_opening_hand, move_in_seating,
    recv_hello, recv_lobby, recv_page, recv_page_refusal, recv_refusal, set_lead,
    started_by_tal_and_sam, take, take_seen_by_both, tal_and_sam_at_the_gathering, TwoMembers, JO,
};
use crate::common::{self, Client, OTHER_ACCOUNT, TEST_ACCOUNT};

/// The production card registry with an empty weakness pool, so no random
/// basic weakness can be drawn.
const NO_WEAKNESS_POOL: CardRegistry = cards::REGISTRY.with_weakness_pool(|| &[]);

/// The production registries, but with [`NO_WEAKNESS_POOL`].
fn no_random_weakness() -> Registries {
    Registries {
        cards: &NO_WEAKNESS_POOL,
        ..server::REGISTRIES
    }
}

/// The production registries, but with two cards in the weakness pool: the
/// fixed weakness of Roland's default deck, Silver Twilight Acolyte 01102, and
/// Amnesia 01096.
const TWO_WEAKNESSES: Registries = Registries {
    cards: &cards::REGISTRY.with_weakness_pool(|| {
        const POOL: &[CardCode] = &[silver_twilight_acolyte::CODE, amnesia::CODE];
        POOL
    }),
    ..server::REGISTRIES
};

/// The production registries, but reading a card's metadata panics, as seating
/// an investigator does.
const SEATING_PANICS: Registries = Registries {
    cards: &cards::REGISTRY
        .with_metadata(MetadataSource::Lazy(|| panic!("the probe's corpus panics"))),
    ..server::REGISTRIES
};

#[tokio::test]
async fn only_the_creator_may_start() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    take_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        &daisy_walker::CODE,
    )
    .await;
    begin_seen_by_both(&mut members).await;

    common::send(&mut members.sam_ws, &ClientMessage::Start).await;

    assert_eq!(
        recv_page_refusal(&mut members.sam_ws).await,
        CampaignPageRefusal::NotCreator
    );
}

/// Tal reorders the seating and moves the lead before Start, so the roster
/// order, the lead and the assignment are each ones a command rewrote.
#[tokio::test]
async fn start_moves_every_member_to_the_board_seated_as_the_campaign_page_was() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    daisy_roland_agnes(&mut members).await;
    begin_seen_by_both(&mut members).await;
    // Daisy, Roland, Agnes becomes Roland, Daisy, Agnes, with Agnes leading.
    move_in_seating(&mut members.tal_ws, &daisy_walker::CODE, Direction::Later).await;
    let _ = recv_page(&mut members.tal_ws).await;
    let _ = recv_page(&mut members.sam_ws).await;
    set_lead(&mut members.tal_ws, &agnes_baker::CODE).await;
    let _ = recv_page(&mut members.tal_ws).await;
    let _ = recv_page(&mut members.sam_ws).await;

    common::send(&mut members.tal_ws, &ClientMessage::Start).await;

    let seated = Assignment::from_iter([
        (InvestigatorId(1), members.tal),
        (InvestigatorId(2), members.sam),
        (InvestigatorId(3), members.tal),
    ]);
    assert_eq!(
        recv_hello(&mut members.tal_ws).await,
        (members.tal, seated.clone())
    );
    assert_eq!(
        recv_hello(&mut members.sam_ws).await,
        (members.sam, seated.clone())
    );

    // What was stored, read back as a restart would.
    let game_id = common::current_game(&members.pool, &members.campaign_id)
        .await
        .expect("Start made a current game");
    let stored = GameSession::load(members.pool.clone(), server::REGISTRIES, &game_id)
        .await
        .expect("the started game loads")
        .expect("Start stored the game under its own id");
    let state = stored.live().state();
    let names: Vec<&str> = state
        .seating
        .iter()
        .map(|id| state.investigators[id].name.as_str())
        .collect();
    assert_eq!(names, ["Roland Banks", "Daisy Walker", "Agnes Baker"]);
    assert_eq!(state.lead, Some(InvestigatorId(3)), "Agnes leads");
    assert_eq!(stored.live().assignment(), &seated);
    let inputs = common::stored_inputs(&members.pool, game_id.as_str()).await;
    let investigators: Vec<CardCode> = inputs
        .roster
        .iter()
        .map(|entry| entry.investigator.clone())
        .collect();
    assert_eq!(
        investigators,
        [roland_banks::CODE, daisy_walker::CODE, agnes_baker::CODE],
        "the stored roster"
    );
    assert_eq!(inputs.lead, 2, "the stored lead indexes Agnes");

    // The investigators are fixed.
    take(&mut members.sam_ws, &wendy_adams::CODE).await;
    assert_eq!(recv_refusal(&mut members.sam_ws).await, LobbyRefusal::Begun);
}

/// Roland holds the pool's one Silver Twilight Acolyte 01102 as his fixed
/// weakness, so the random one Daisy asks for can only be Amnesia 01096.
#[tokio::test]
async fn a_drawn_weakness_is_stored_as_a_card_of_the_deck_and_a_reload_keeps_it() {
    let mut members = tal_and_sam_at_the_gathering(TWO_WEAKNESSES).await;
    for investigator in [roland_banks::CODE, daisy_walker::CODE] {
        take_seen_by_both(&mut members.tal_ws, &mut members.sam_ws, &investigator).await;
    }
    common::send(
        &mut members.tal_ws,
        &ClientMessage::SetWeakness {
            investigator: daisy_walker::CODE,
            choice: WeaknessChoice::Random,
        },
    )
    .await;
    let _ = recv_lobby(&mut members.tal_ws).await;
    let _ = recv_lobby(&mut members.sam_ws).await;
    begin_seen_by_both(&mut members).await;

    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    let _ = recv_hello(&mut members.tal_ws).await;

    let game_id = common::current_game(&members.pool, &members.campaign_id)
        .await
        .expect("Start made a current game");
    let roster = common::stored_inputs(&members.pool, game_id.as_str())
        .await
        .roster;
    let copies = |seat: usize, code: CardCode| {
        let deck = &roster[seat].deck;
        deck.iter().filter(|&card| *card == code).count()
    };
    assert_eq!(roster.len(), 2);
    assert_eq!(copies(0, silver_twilight_acolyte::CODE), 1, "Roland's own");
    assert_eq!(copies(0, amnesia::CODE), 0, "Roland draws none");
    assert_eq!(copies(1, amnesia::CODE), 1, "Daisy's draw");
    assert_eq!(copies(1, silver_twilight_acolyte::CODE), 0);
    assert_eq!(
        copies(1, paranoia::CODE),
        0,
        "Paranoia 01097, her default deck's fixed weakness, is left out"
    );
    assert_eq!(
        roster[1].deck.len(),
        33,
        "her 30 cards, two signatures and the drawn weakness"
    );

    // With the pool emptied, a reload that drew again would fail.
    let game_id = common::current_game(&members.pool, &members.campaign_id)
        .await
        .expect("Start made a current game");
    GameSession::load(members.pool.clone(), no_random_weakness(), &game_id)
        .await
        .expect("the started game loads")
        .expect("Start stored the game");
}

#[tokio::test]
async fn after_start_sam_answers_for_daisy_and_is_refused_for_roland() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    daisy_roland_agnes(&mut members).await;
    begin_seen_by_both(&mut members).await;
    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    let _ = recv_hello(&mut members.tal_ws).await;
    let _ = recv_hello(&mut members.sam_ws).await;

    // Roland is investigator 2, Tal's.
    common::send(&mut members.sam_ws, &keep_opening_hand(2)).await;
    match common::recv_within(&mut members.sam_ws).await {
        ServerMessage::Rejected(Refusal::NotYours) => {}
        other => panic!("expected a NotYours refusal, got {other:?}"),
    }

    // Daisy leads, so her mulligan is the one the game awaits.
    common::send(&mut members.sam_ws, &keep_opening_hand(1)).await;
    match common::recv_within(&mut members.tal_ws).await {
        ServerMessage::Applied(applied) => assert_eq!(applied.by, InvestigatorId(1)),
        other => panic!("expected Sam's answer applied, got {other:?}"),
    }
}

#[tokio::test]
async fn a_start_the_weakness_pool_is_too_small_for_is_refused_and_the_page_is_unchanged() {
    let mut members = tal_and_sam_at_the_gathering(no_random_weakness()).await;
    daisy_roland_agnes(&mut members).await;
    common::send(
        &mut members.tal_ws,
        &ClientMessage::SetWeakness {
            investigator: roland_banks::CODE,
            choice: WeaknessChoice::Random,
        },
    )
    .await;
    let _ = recv_lobby(&mut members.tal_ws).await;
    let _ = recv_lobby(&mut members.sam_ws).await;
    let before = begin_seen_by_both(&mut members).await;

    common::send(&mut members.tal_ws, &ClientMessage::Start).await;

    match recv_page_refusal(&mut members.tal_ws).await {
        CampaignPageRefusal::Seating(reason) => {
            assert!(reason.contains("weakness pool"), "{reason}");
        }
        other => panic!("expected a Seating refusal, got {other:?}"),
    }
    assert!(
        common::current_game(&members.pool, &members.campaign_id)
            .await
            .is_none(),
        "no game was stored"
    );

    assert_page_unchanged(&mut members, &before).await;
}

/// The campaign page is still there, as `before`: starring its lead again
/// sends it unchanged.
async fn assert_page_unchanged(members: &mut TwoMembers, before: &CampaignPageView) {
    set_lead(&mut members.tal_ws, &before.lead).await;
    let (_, after, _) = recv_page(&mut members.sam_ws).await;
    assert_eq!(&after, before);
}

/// The next frame on `ws`, which must be a `Hello`: the creator it names and
/// its members' display names, in the order they joined.
async fn recv_hello_members(ws: &mut Client) -> (AccountId, Vec<String>) {
    match common::recv_within(ws).await {
        ServerMessage::Hello {
            creator, members, ..
        } => (creator, display_names(&members)),
        other => panic!("expected a Hello, got {other:?}"),
    }
}

/// The display names of `members`, in their order.
fn display_names(members: &[Member]) -> Vec<String> {
    members
        .iter()
        .map(|member| member.display_name.clone())
        .collect()
}

#[tokio::test]
async fn hello_names_the_creator_and_every_member_and_still_does_after_a_restart() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    daisy_roland_agnes(&mut members).await;
    begin_seen_by_both(&mut members).await;

    common::send(&mut members.tal_ws, &ClientMessage::Start).await;

    let both = (
        members.tal,
        vec![TEST_ACCOUNT.to_string(), OTHER_ACCOUNT.to_string()],
    );
    assert_eq!(recv_hello_members(&mut members.tal_ws).await, both);
    assert_eq!(recv_hello_members(&mut members.sam_ws).await, both);

    // A second server on the same database loads the game from its rows.
    let restarted = common::spawn_server_on(members.pool.clone(), server::REGISTRIES).await;
    let mut sam_ws = common::connect_as(restarted, &members.campaign_id, OTHER_ACCOUNT).await;
    assert_eq!(recv_hello_members(&mut sam_ws).await, both);
}

#[tokio::test]
async fn opening_a_started_campaigns_link_sends_members_naming_the_newcomer_to_every_connection() {
    let mut members = started_by_tal_and_sam().await;
    common::add_account(&members.pool, JO).await;

    let mut jo_ws = common::connect_as(members.addr, &members.campaign_id, JO).await;

    let all_three = vec![
        TEST_ACCOUNT.to_string(),
        OTHER_ACCOUNT.to_string(),
        JO.to_string(),
    ];
    assert_eq!(
        recv_hello_members(&mut jo_ws).await,
        (members.tal, all_three.clone())
    );
    for ws in [&mut members.tal_ws, &mut members.sam_ws] {
        match common::recv_within(ws).await {
            ServerMessage::Members(sent) => assert_eq!(display_names(&sent), all_three),
            other => panic!("expected Members, got {other:?}"),
        }
    }
}

#[tokio::test]
async fn opening_a_started_campaigns_link_again_as_a_member_sends_no_members() {
    let mut members = started_by_tal_and_sam().await;

    let mut sam_again = common::connect_as(members.addr, &members.campaign_id, OTHER_ACCOUNT).await;
    let _ = recv_hello(&mut sam_again).await;
    // Daisy leads, so her mulligan is the one the game awaits. Its Applied is
    // broadcast after anything the second socket's attach broadcast.
    common::send(&mut members.sam_ws, &keep_opening_hand(1)).await;

    match common::recv_within(&mut members.tal_ws).await {
        ServerMessage::Applied(applied) => assert_eq!(applied.by, InvestigatorId(1)),
        other => panic!("expected Sam's answer applied and no Members, got {other:?}"),
    }
}

#[tokio::test]
async fn a_start_that_panics_is_refused_and_the_page_is_unchanged() {
    let mut members = tal_and_sam_at_the_gathering(SEATING_PANICS).await;
    daisy_roland_agnes(&mut members).await;
    let before = begin_seen_by_both(&mut members).await;

    common::send(&mut members.tal_ws, &ClientMessage::Start).await;

    assert_eq!(
        recv_page_refusal(&mut members.tal_ws).await,
        CampaignPageRefusal::Failed
    );
    // Tal's socket survived the panic.
    assert_still_open(&mut members.tal_ws).await;
    assert!(
        common::current_game(&members.pool, &members.campaign_id)
            .await
            .is_none(),
        "no game was stored"
    );

    assert_page_unchanged(&mut members, &before).await;
}
