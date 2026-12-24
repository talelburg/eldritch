//! The drawn encounter card's modal, mounted as the account that answers for
//! the drawer.
//!
//! The prompt is the engine's own, reached by clicking Draw over the real
//! corpus, and the Resolve click goes back through the in-process server.
#![cfg(target_arch = "wasm32")]

use game_core::test_support;
use wasm_bindgen_test::*;

use crate::common::{self, Harness};

/// Ancient Evils 01166: *"**Revelation** - Place 1 doom on the current agenda.
/// This effect can cause the current agenda to advance."* The player draws it
/// and sees it before the doom lands, and Resolve places it.
#[wasm_bindgen_test]
async fn the_drawer_sees_ancient_evils_and_resolves_it() {
    common::inject_style();
    let session = common::roland_about_to_draw();
    let outcome = test_support::awaiting_request(session.prompt().clone());
    let mut h = Harness::mount(session.state().clone(), outcome).await;
    assert!(h.absent(".drawn-card"));

    h.find(".encounter-draw").click();
    h.pump().await;

    assert_eq!(
        common::text_of(&h.board.root, ".drawn-card .drawn-card-header"),
        "Roland Banks drew"
    );
    let img = common::one(&h.board.root, ".drawn-card .card-image > img");
    common::assert_card_image(&img, "01166.png", "Ancient Evils");
    assert!(
        h.absent(".prompt-strip"),
        "the modal is the prompt's sole surface"
    );
    assert_eq!(h.state().agenda_doom(), 0);

    h.find(".drawn-card-resolve").click();
    h.pump().await;

    assert!(h.absent(".drawn-card"), "resolving takes the card away");
    assert_eq!(h.state().agenda_doom(), 1);
}
