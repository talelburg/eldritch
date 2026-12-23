//! The campaign introduction: opened over the page by Begin campaign, for every
//! member who was in the lobby, and read again from the page's box until a
//! scenario has finished.
//!
//! The campaign is Tal's Night of the Zealot, whose text is quoted from
//! `data/campaign-guides/night-of-the-zealot/campaign_setup.md`.

use game_core::engine::{EngineOutcome, InputRequest};
use game_core::state::GameStateBuilder;
use game_core::test_support::{self, seat};
use protocol::campaign_page::CampaignPageView;
use protocol::{AccountId, ServerMessage};
use wasm_bindgen_test::*;
use web::store::ConnStatus;
use web_sys::Element;

use super::{mount_page, page_arrives, tals_page_with, PICKS};
use crate::common::{self, BoardHandle, Style, YOU};
use crate::double_click::click_counted;
use crate::lobby::connection::{connection_becomes, locked};
use crate::lobby::{mount_lobby, tals_ready_lobby_with_picks, texts, SAM};

/// The overlay.
const OVERLAY: &str = ".campaign-introduction";
/// The page's box.
const BOX: &str = ".campaign-introduction-box";
const READ: &str = "Read the campaign introduction";

/// The page Begin campaign made of the lobby, before any Start.
fn page() -> CampaignPageView {
    tals_page_with(&PICKS)
}

/// The page as `you` sees it when Begin campaign ends the lobby they were in.
async fn begun_for(you: AccountId) -> BoardHandle {
    let handle = mount_lobby(tals_ready_lobby_with_picks(&PICKS), you, false).await;
    assert!(!is_open(&handle), "still in the lobby");
    page_arrives(&handle, page(), you).await;
    handle
}

/// Whether the overlay is up.
fn is_open(handle: &BoardHandle) -> bool {
    common::count(&handle.root, OVERLAY) == 1
}

/// The texts `sel` matches in the overlay.
fn in_overlay(handle: &BoardHandle, sel: &str) -> Vec<String> {
    texts(handle, &format!("{OVERLAY} {sel}"))
}

#[wasm_bindgen_test]
async fn begin_campaign_opens_the_guides_two_sections_for_every_member_with_only_close() {
    for you in [YOU, SAM] {
        let mut handle = begun_for(you).await;

        assert_eq!(
            in_overlay(&handle, "h2"),
            ["The Ghouls Hunger…", "Campaign Setup"]
        );
        let steps = in_overlay(&handle, "li.guide-step");
        assert_eq!(steps.len(), 4);
        assert!(
            steps[0].starts_with("1. Choose investigator(s)."),
            "the printed number is kept: {}",
            steps[0]
        );
        assert_eq!(in_overlay(&handle, "li.sub-bullet").len(), 4);
        assert_eq!(
            in_overlay(&handle, "p").last().map(String::as_str),
            Some("Players are now ready to set up Part I: The Gathering.")
        );
        assert_eq!(in_overlay(&handle, "button"), ["Close"]);

        common::press(&handle, OVERLAY, "Close").await;
        assert!(!is_open(&handle));
        assert!(handle.rx.try_recv().is_err(), "closing sends nothing");
    }
}

/// The story is in italics. The paragraph that says what the campaign is isn't,
/// but for its titles, and neither is the one after it.
#[wasm_bindgen_test]
async fn the_story_is_in_italics_and_the_rest_upright_with_its_titles_in_italics() {
    common::inject_style();
    let handle = begun_for(SAM).await;

    let paragraphs: Vec<_> = common::all(&handle.root, &format!("{OVERLAY} p"))
        .iter()
        .map(common::styled_runs)
        .collect();

    for story in &paragraphs[..3] {
        assert!(matches!(&story[..], [(_, Style::Italic)]), "{story:?}");
    }
    let [(title, Style::Italic), (says, Style::Upright), (game, Style::Italic), (_, Style::Upright), (again, Style::Italic), (end, Style::Upright)] =
        &paragraphs[3][..]
    else {
        panic!("three titles in upright text: {:?}", paragraphs[3]);
    };
    assert_eq!(title, "Night of the Zealot");
    assert_eq!(says, " is a campaign for ");
    assert_eq!([game, again], ["Arkham Horror: The Card Game"; 2]);
    assert_eq!(end, " core set.");
    assert!(
        matches!(&paragraphs[4][..], [(_, Style::Upright)]),
        "{:?}",
        paragraphs[4]
    );
}

#[wasm_bindgen_test]
async fn each_step_opens_in_bold_with_its_number_and_no_marker_is_visible() {
    common::inject_style();
    let handle = begun_for(SAM).await;

    let opens: Vec<_> = common::all(&handle.root, &format!("{OVERLAY} li.guide-step"))
        .iter()
        .map(|step| common::styled_runs(step).swap_remove(0))
        .collect();

    assert_eq!(
        opens,
        [
            "1. Choose investigator(s).",
            "2. Each player assembles his or her investigator deck.",
            "3. Choose difficulty level.",
            "4. Assemble the campaign chaos bag.",
        ]
        .map(|open| (open.to_owned(), Style::Bold))
    );
    assert!(!in_overlay(&handle, ":is(h2, p, li)").concat().contains('*'));
}

/// *"Standard (I want a challenge): +1, 0, 0, –1, –1, –1, –2, –2, –3, –4,
/// \[skull\], \[skull\], \[cultist\], \[tablet\], \[auto_fail\],
/// \[elder_sign\]."*
#[wasm_bindgen_test]
async fn the_chaos_bags_symbols_are_drawn_as_icons() {
    let handle = begun_for(SAM).await;

    let bags = common::all(&handle.root, &format!("{OVERLAY} li.sub-bullet"));
    for bag in &bags {
        let icons: Vec<String> = common::all(bag, ".glyph")
            .iter()
            .filter_map(|icon| icon.get_attribute("title"))
            .collect();
        assert_eq!(
            icons,
            [
                "skull",
                "skull",
                "cultist",
                "tablet",
                "auto-fail",
                "elder sign"
            ]
        );
    }
    assert!(!in_overlay(&handle, "li").concat().contains('['));
    assert!(in_overlay(&handle, ".unknown-token").is_empty());
}

#[wasm_bindgen_test]
async fn opening_the_link_later_shows_the_box_and_its_button_opens_the_text() {
    let mut handle = mount_page(page(), SAM, true).await;
    assert!(!is_open(&handle));
    assert_eq!(texts(&handle, &format!("{BOX} h3")), ["The Ghouls Hunger…"]);

    common::press(&handle, BOX, READ).await;

    assert_eq!(in_overlay(&handle, "h2").len(), 2);
    assert!(handle.rx.try_recv().is_err(), "reading sends nothing");
}

/// The overlay opens under the pointer that pressed Begin campaign.
#[wasm_bindgen_test]
async fn the_second_click_of_a_double_click_does_not_close_it() {
    let handle = begun_for(YOU).await;

    click_counted(&common::one(&handle.root, &format!("{OVERLAY} .close")), 2).await;

    assert!(is_open(&handle));
}

#[wasm_bindgen_test]
async fn an_open_copy_is_read_and_closed_while_disconnected_and_the_box_is_locked() {
    let handle = begun_for(SAM).await;
    let button = format!("{BOX} button");
    assert!(!locked(&handle, &button));

    connection_becomes(&handle, ConnStatus::Reconnecting).await;

    assert!(locked(&handle, &button));
    let overlay = common::one(&handle.root, OVERLAY);
    common::assert_live(&overlay, OVERLAY);
    common::press(&handle, OVERLAY, "Close").await;
    assert!(!is_open(&handle));
}

/// The same element stays, so the reader keeps their place in it.
#[wasm_bindgen_test]
async fn another_members_change_leaves_a_reader_where_they_are() {
    let handle = begun_for(SAM).await;
    let before = common::one(&handle.root, OVERLAY);

    let mut changed = page();
    changed.investigators[0].ready = !changed.investigators[0].ready;
    page_arrives(&handle, changed, SAM).await;

    assert!(before.is_same_node(Some(&common::one(&handle.root, OVERLAY))));
}

#[wasm_bindgen_test]
async fn a_copy_still_open_when_the_creator_presses_start_closes() {
    let handle = begun_for(SAM).await;
    let game = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).as_card("01001"))
        .build();
    let outcome: EngineOutcome =
        test_support::awaiting_request(InputRequest::confirm("Keep this hand?"));

    let frame = common::hello_frame(protocol::build_id(), game, outcome, Vec::new());
    let hello: ServerMessage = serde_json::from_str(&frame).expect("a Hello parses");

    common::arrives(&handle, hello).await;

    assert!(!is_open(&handle));
}

#[wasm_bindgen_test]
async fn the_overlay_is_on_top_of_the_page() {
    common::inject_style();
    let handle = begun_for(SAM).await;
    let overlay = common::one(&handle.root, OVERLAY);

    let hit = common::hit_at_centre(&overlay).expect("the overlay is on screen");
    assert!(
        overlay.contains(Some(&hit)),
        "the overlay is on top at its centre, not <{}.{}>",
        hit.tag_name(),
        hit.class_name()
    );
}

/// Each line is laid out as a block of the page, below the one before it.
#[wasm_bindgen_test]
async fn the_overlays_lines_follow_each_other_down_the_page() {
    common::inject_style();
    let handle = begun_for(SAM).await;

    let lines = common::all(&handle.root, &format!("{OVERLAY} :is(h2, p, li)"));
    assert_eq!(lines.len(), 17);
    let boxes: Vec<_> = lines
        .iter()
        .map(Element::get_bounding_client_rect)
        .collect();
    for (pair, line) in boxes.windows(2).zip(&lines) {
        assert!(
            pair[0].bottom() <= pair[1].top(),
            "the next line overlaps {:?}",
            line.text_content()
        );
    }
    for (rect, line) in boxes.iter().zip(&lines) {
        assert!(
            rect.width() > 300.0,
            "{:?} is {} wide",
            line.text_content(),
            rect.width()
        );
    }
}

/// An id this client doesn't know reads as a campaign with no introduction does.
#[wasm_bindgen_test]
async fn a_campaign_with_no_introduction_shows_neither_the_overlay_nor_the_box() {
    let mut view = page();
    view.so_far.campaign = "_no_introduction".to_string();
    let handle = mount_lobby(tals_ready_lobby_with_picks(&PICKS), SAM, false).await;

    page_arrives(&handle, view, SAM).await;

    assert!(!is_open(&handle));
    assert!(texts(&handle, BOX).is_empty());
    assert_eq!(texts(&handle, ".campaign-page .next-scenario").len(), 1);
}
