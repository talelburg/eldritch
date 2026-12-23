//! An unresumable game explains itself over the board, rather than vanishing:
//! the terminal `Unresumable` status shows its own overlay, with a way to move
//! on to a new game, outside the lockout wrapper.
//!
//! wasm32-only.
#![cfg(target_arch = "wasm32")]

use leptos::prelude::*;
use leptos::task;
use protocol::{CampaignEntryState, CampaignId, ReplayCause, UnresumableCause};
use wasm_bindgen_test::*;
use web::store::{ClientState, ConnStatus};

use crate::common::{self, BoardHandle};
use crate::your_games;

#[wasm_bindgen_test]
async fn the_overlay_is_absent_at_every_status_but_unresumable() {
    let handle = common::mount_board(ClientState::default(), cards::TEST_REGISTRIES).await;
    for status in common::every_status()
        .into_iter()
        .filter(|s| *s != ConnStatus::Unresumable)
    {
        handle.store.update(|s| s.status = status.clone());
        task::tick().await;

        for sel in [".unresumable", ".ur-backdrop"] {
            assert!(
                handle.root.query_selector(sel).expect("query").is_none(),
                "{status:?} must render no {sel}"
            );
        }
    }
}

#[wasm_bindgen_test]
async fn an_unresumable_game_says_why_and_offers_a_new_game_outside_the_lockout() {
    let handle = common::mount_board(ClientState::default(), cards::TEST_REGISTRIES).await;
    handle.store.update(|s| s.status = ConnStatus::Unresumable);
    task::tick().await;

    let card = handle
        .root
        .query_selector(".unresumable")
        .expect("query")
        .expect("an .unresumable card");
    let text = card.text_content().unwrap_or_default();
    assert!(
        text.contains("This game can't be resumed on this server version"),
        "the card says why the game won't load: {text}"
    );
    let button = card
        .query_selector(".ur-new-game")
        .expect("query")
        .expect("the card carries a New campaign button");
    assert_eq!(button.text_content().as_deref(), Some("New campaign"));
    assert!(
        handle
            .root
            .query_selector(".ur-backdrop")
            .expect("query")
            .is_some(),
        "the card sits on a scrim over the board"
    );

    assert!(
        handle.lock().has_attribute("inert"),
        "the board behind it is locked"
    );
    common::assert_live(&button, "the New campaign button");
    assert!(
        card.query_selector(".ur-kept").expect("query").is_none(),
        "with no listing entry for the game, the card adds nothing: {text}"
    );
}

/// The text of the `.unresumable` card under `handle`.
fn card_text(handle: &BoardHandle) -> String {
    handle
        .root
        .query_selector(".unresumable")
        .expect("query")
        .expect("an .unresumable card")
        .text_content()
        .unwrap_or_default()
}

#[wasm_bindgen_test]
async fn a_members_unresumable_game_adds_where_it_stopped_both_builds_and_that_it_is_kept() {
    let stale = your_games::stale(
        "g-stale",
        1_000,
        UnresumableCause::Replay {
            seq: 214,
            cause: ReplayCause::Rejected,
        },
    );
    let other = your_games::stale("g-other", 2_000, UnresumableCause::Fingerprint);
    let client = ClientState {
        status: ConnStatus::Unresumable,
        campaign_id: Some(CampaignId::new("g-stale")),
        campaigns: Some(vec![other, stale]),
        ..ClientState::default()
    };
    let handle = common::mount_board(client, cards::TEST_REGISTRIES).await;
    task::tick().await;

    let text = card_text(&handle);
    for shown in [
        "This game can't be resumed on this server version",
        "Stopped at action 215 of 340: the engine now refuses that answer",
        "older-build",
        "newer-build",
        "The game is kept as it was: if the server rolls back to its build, it opens again.",
    ] {
        assert!(text.contains(shown), "the card shows {shown}: {text}");
    }
    assert!(
        !text.contains("now comes out differently"),
        "only this game's reason: {text}"
    );
    assert!(
        handle
            .root
            .query_selector(".unresumable .ur-new-game")
            .expect("query")
            .is_some(),
        "the New campaign button stays"
    );
}

/// The card gives each reason in plain words, one campaign at a time.
#[wasm_bindgen_test]
async fn each_reason_a_game_cannot_resume_reads_in_plain_words() {
    let replay = |seq, cause| UnresumableCause::Replay { seq, cause };
    let option = |matches| ReplayCause::OptionNotFound {
        label: "Investigate: Hallway".to_string(),
        matches,
    };
    for (reason, words) in [
        (
            replay(214, option(0)),
            r#"Stopped at action 215 of 340: no option labelled "Investigate: Hallway""#,
        ),
        (
            replay(0, option(2)),
            r#"Stopped at action 1 of 340: more than one option labelled "Investigate: Hallway""#,
        ),
        (
            replay(1, ReplayCause::PromptChanged),
            "Stopped at action 2 of 340: the game now asks something else here",
        ),
        (
            replay(2, ReplayCause::Rejected),
            "Stopped at action 3 of 340: the engine now refuses that answer",
        ),
        (
            replay(4, ReplayCause::Panicked),
            "Stopped at action 5 of 340: this build crashes on that answer",
        ),
        (
            replay(3, ReplayCause::Draws),
            "Stopped at action 4 of 340: the shuffle now comes out differently",
        ),
        (
            UnresumableCause::Fingerprint,
            "The start or setup now comes out differently",
        ),
        (
            UnresumableCause::Start("unknown scenario: the-gathering".to_string()),
            "The game no longer starts: unknown scenario: the-gathering",
        ),
        (
            UnresumableCause::Version,
            "Stored by an older version of the server",
        ),
    ] {
        let client = ClientState {
            status: ConnStatus::Unresumable,
            campaign_id: Some(CampaignId::new("g-stale")),
            campaigns: Some(vec![your_games::stale("g-stale", 1_000, reason)]),
            ..ClientState::default()
        };
        let handle = common::mount_board(client, cards::TEST_REGISTRIES).await;
        task::tick().await;

        assert_eq!(common::texts_in(&handle.root, ".ur-reason"), [words]);
    }
}

/// A campaign this build can't read stores no build it was created on.
#[wasm_bindgen_test]
async fn an_unreadable_campaign_says_why_and_names_no_builds() {
    let mut stale = your_games::stale("g-stale", 1_000, UnresumableCause::Version);
    if let CampaignEntryState::Unresumable { summary, .. } = &mut stale.state {
        summary.created_build = None;
    }
    let client = ClientState {
        status: ConnStatus::Unresumable,
        campaign_id: Some(CampaignId::new("g-stale")),
        campaigns: Some(vec![stale]),
        ..ClientState::default()
    };
    let handle = common::mount_board(client, cards::TEST_REGISTRIES).await;
    task::tick().await;

    let text = card_text(&handle);
    assert!(
        text.contains("Stored by an older version of the server"),
        "the card says why: {text}"
    );
    assert!(
        !text.contains("It started on build"),
        "no build to name: {text}"
    );
}

#[wasm_bindgen_test]
async fn a_game_missing_from_the_listing_shows_the_sentence_alone() {
    let client = ClientState {
        status: ConnStatus::Unresumable,
        campaign_id: Some(CampaignId::new("g-not-mine")),
        campaigns: Some(vec![your_games::stale(
            "g-stale",
            1_000,
            UnresumableCause::Fingerprint,
        )]),
        ..ClientState::default()
    };
    let handle = common::mount_board(client, cards::TEST_REGISTRIES).await;
    task::tick().await;

    assert_eq!(
        card_text(&handle).trim(),
        "This game can't be resumed on this server versionNew campaign"
    );
}
