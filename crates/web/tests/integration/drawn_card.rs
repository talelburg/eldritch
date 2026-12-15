//! The drawn encounter card's modal, mounted as the account that answers for
//! the drawer.
//!
//! The prompt is the engine's own, reached by clicking Draw over the real
//! corpus, and the Resolve click goes back through the in-process server.
#![cfg(target_arch = "wasm32")]

use game_core::state::{
    GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame, MythosResume, Phase,
};
use game_core::test_support::{self, location, seat, TestSession};
use wasm_bindgen_test::*;

use crate::common::{self, Harness};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

/// Ancient Evils 01166: *"**Revelation** - Place 1 doom on the current agenda.
/// This effect can cause the current agenda to advance."* The player draws it
/// and sees it before the doom lands, and Resolve places it.
#[wasm_bindgen_test]
async fn the_drawer_sees_ancient_evils_and_resolves_it() {
    common::inject_style();
    let mut state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).as_card("01001").at(HERE))
        .with_seating([INV])
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([INV])
        .with_agenda_deck(["01105"])
        .with_encounter_deck(["01166"])
        .with_interactive_acknowledge(true)
        .build();
    let session = TestSession::new(state, cards::TEST_REGISTRIES);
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
    assert_eq!(h.state().agenda_doom, 0);

    h.find(".drawn-card-resolve").click();
    h.pump().await;

    assert!(h.absent(".drawn-card"), "resolving takes the card away");
    assert_eq!(h.state().agenda_doom, 1);
}
