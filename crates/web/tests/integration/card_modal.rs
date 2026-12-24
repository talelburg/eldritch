//! The card modal, mounted as the account answering a search: the searched
//! cards render as cards, each offered one with Draw, and the prompt strip
//! stands down (ADR 0011).
//!
//! Each prompt is the engine's own, reached through a test session over the
//! real corpus, and a click goes back through the in-process server.
#![cfg(target_arch = "wasm32")]

use card_dsl::card_data::CardCode;
use game_core::state::{
    GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame, MythosResume, Phase, UseKind,
};
use game_core::test_support::{
    self, location, seat, uses, BoardLookup as _, Printed, Seat, TestSession,
};
use leptos::task;
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web_sys::Element;

use crate::common::{self, Harness};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const ROLAND: &str = "01001";

const OLD_BOOK_OF_LORE: &str = "01031";
const RESEARCH_LIBRARIAN: &str = "01032";
const MEDICAL_TEXTS: &str = "01035";
const ARCANE_INITIATE: &str = "01063";
const SCRYING: &str = "01061";
const SHRIVELLING: &str = "01060";
const BEAT_COP: &str = "01018";
const MAGNIFYING_GLASS: &str = "01030";
const EMERGENCY_CACHE: &str = "01088";
const GUTS: &str = "01089";
const PERCEPTION: &str = "01090";

const ANCIENT_EVILS: &str = "01166";
const CRYPT_CHILL: &str = "01167";
const OBSCURING_FOG: &str = "01168";
const ROTTING_REMAINS: &str = "01163";
const MYSTERIOUS_CHANTING: &str = "01171";
const ACOLYTE: &str = "01169";
const WIZARD_OF_THE_ORDER: &str = "01170";

/// Roland at `HERE` with `deck`, top first.
fn roland(deck: &[&str]) -> Seat<Printed> {
    seat(1).as_card(ROLAND).at(HERE).deck(deck.iter().copied())
}

/// `investigator`, alone at `HERE`.
fn table(investigator: Seat<Printed>) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(investigator)
}

/// `investigator`'s turn, alone at `HERE`, as a session.
fn turn(investigator: Seat<Printed>) -> TestSession {
    table(investigator).open_turn(INV).session()
}

/// Mount the board on the prompt `session` rests at, as the account holding
/// every investigator.
async fn mount(session: TestSession) -> Harness {
    let outcome = test_support::awaiting_request(session.prompt().clone());
    Harness::mount(session.state().clone(), outcome).await
}

/// The names of the cards in the modal's own row, in order.
fn shown_names(h: &Harness) -> Vec<String> {
    common::texts_in(&h.board.root, ".card-modal > .card-modal-row .card-name")
}

/// Old Book of Lore 01031: *"That investigator searches the top 3 cards of his
/// or her deck for a card, draws it, and shuffles the remaining cards into his
/// or her deck."* The 3 cards are in the modal with Draw, nowhere else, and
/// clicking Draw takes that card into hand.
#[wasm_bindgen_test]
async fn old_book_of_lore_shows_the_top_three_with_draw_and_draws_the_one_clicked() {
    let session = turn(
        roland(&[BEAT_COP, MAGNIFYING_GLASS, EMERGENCY_CACHE, GUTS]).in_play([OLD_BOOK_OF_LORE]),
    );
    let mut h = mount(session.activate(INV, OLD_BOOK_OF_LORE, 0)).await;

    assert_eq!(
        shown_names(&h),
        common::names(&["Beat Cop", "Magnifying Glass", "Emergency Cache"]),
    );
    assert_eq!(
        common::offered(&h.board.root),
        [
            ("Beat Cop".to_owned(), "Draw".to_owned()),
            ("Magnifying Glass".to_owned(), "Draw".to_owned()),
            ("Emergency Cache".to_owned(), "Draw".to_owned()),
        ],
    );
    assert!(
        h.absent(".prompt-strip .strip-option") && h.absent(".prompt-strip .prompt"),
        "the strip lists neither the cards nor the prompt: the modal carries them",
    );

    let draws = h
        .board
        .root
        .query_selector_all(".card-modal .card-modal-verb")
        .expect("query");
    common::click(
        &draws
            .item(1)
            .and_then(|n| n.dyn_into::<Element>().ok())
            .expect("a second Draw"),
    );
    h.pump().await;

    assert!(h.absent(".card-modal"), "answering closes the modal");
    let inv = &h.state().investigators[&INV];
    assert_eq!(inv.hand, vec![CardCode::new(MAGNIFYING_GLASS)]);
    assert_eq!(inv.deck.len(), 3);
}

/// Each card in the modal is `ArkhamDB`'s scan of its front, named for the
/// card, with its verb button under it. The image base is the tests' stub, so
/// this asserts `src` and `alt`, and fires `error` itself.
#[wasm_bindgen_test]
async fn the_modal_shows_each_card_as_its_card_image_with_its_verb() {
    common::inject_style();
    let session = turn(
        roland(&[BEAT_COP, MAGNIFYING_GLASS, EMERGENCY_CACHE, GUTS]).in_play([OLD_BOOK_OF_LORE]),
    );
    let h = mount(session.activate(INV, OLD_BOOK_OF_LORE, 0)).await;

    assert_eq!(
        common::image_alts(
            &h.board.root,
            ".card-modal > .card-modal-row > .card-modal-card > .card-image > img"
        ),
        common::names(&["Beat Cop", "Magnifying Glass", "Emergency Cache"]),
    );
    let glass = common::named(
        &h.board.root,
        ".card-modal > .card-modal-row > .card-modal-card",
        ".card-name",
        "Magnifying Glass",
    );
    let img = common::one(&glass, ".card-image > img");
    common::assert_card_image(&img, "01030.png", "Magnifying Glass");
    assert!(
        common::shown(&common::one(&glass, ".card-modal-verb")),
        "Draw stays under the image"
    );
}

/// A modal card whose image fails falls back to the whole card, its text
/// readable, with its verb button still under it.
#[wasm_bindgen_test]
async fn a_modal_card_whose_image_fails_shows_the_whole_card() {
    common::inject_style();
    let session = turn(
        roland(&[BEAT_COP, MAGNIFYING_GLASS, EMERGENCY_CACHE, GUTS]).in_play([OLD_BOOK_OF_LORE]),
    );
    let h = mount(session.activate(INV, OLD_BOOK_OF_LORE, 0)).await;
    let cop = common::named(
        &h.board.root,
        ".card-modal > .card-modal-row > .card-modal-card",
        ".card-name",
        "Beat Cop",
    );

    common::fail_image(&common::one(&cop, ".card-image > img")).await;
    let card = common::one(&cop, ".card");
    assert!(
        common::shown(&card),
        "the whole card stands in for the image"
    );
    assert_eq!(common::text_of(&card, ".card-name"), "Beat Cop");
    assert!(common::shown(&common::one(&cop, ".card-modal-verb")));
}

/// The card modal is dismissed only by choosing a card, since every exit is
/// engine input: it has no button but its verbs, and a click on its backdrop
/// submits nothing and leaves it up.
#[wasm_bindgen_test]
async fn the_card_modal_has_no_close_control_and_its_backdrop_does_not_dismiss_it() {
    let session = turn(
        roland(&[BEAT_COP, MAGNIFYING_GLASS, EMERGENCY_CACHE, GUTS]).in_play([OLD_BOOK_OF_LORE]),
    );
    let mut h = mount(session.activate(INV, OLD_BOOK_OF_LORE, 0)).await;

    assert_eq!(
        common::count(&h.board.root, ".card-modal button"),
        common::count(&h.board.root, ".card-modal .card-modal-verb"),
        "every button in the modal is a card's verb: there is no close control",
    );

    h.find(".card-modal-backdrop").click();
    task::tick().await;

    assert!(
        h.board.rx.try_recv().is_err(),
        "a backdrop click submits nothing"
    );
    assert!(!h.absent(".card-modal"), "the modal is still up");
    assert_eq!(
        shown_names(&h),
        common::names(&["Beat Cop", "Magnifying Glass", "Emergency Cache"]),
        "the prompt is still unanswered",
    );
    assert!(h.state().investigators[&INV].hand.is_empty());
}

/// Arcane Initiate 01063: *"Search the top 3 cards of your deck for a
/// \[\[Spell\]\] card and draw it."* With one Spell among the 3, all 3 are
/// shown and only the Spell has Draw. Interactive play asks even for one
/// option, as the server does.
#[wasm_bindgen_test]
async fn arcane_initiate_with_one_spell_shows_all_three_with_draw_on_the_spell() {
    let session =
        turn(roland(&[GUTS, SHRIVELLING, PERCEPTION, EMERGENCY_CACHE]).in_play([ARCANE_INITIATE]))
            .edit_state(|state| state.interactive_acknowledge = true);
    let h = mount(session.activate(INV, ARCANE_INITIATE, 1)).await;

    assert_eq!(
        shown_names(&h),
        common::names(&["Guts", "Shrivelling", "Perception"]),
    );
    assert_eq!(
        common::offered(&h.board.root),
        [("Shrivelling".to_owned(), "Draw".to_owned())],
    );
    assert!(h.absent(".prompt-strip .strip-option"));
}

/// Research Librarian 01032: *"Search your deck for a \[\[Tome\]\] asset and
/// add it to your hand. Shuffle your deck."* The Tomes have Draw, and the rest
/// of the deck folds under a count.
#[wasm_bindgen_test]
async fn research_librarian_shows_the_tomes_and_collapses_the_rest() {
    let session = turn(
        roland(&[OLD_BOOK_OF_LORE, GUTS, MEDICAL_TEXTS, PERCEPTION])
            .hand([RESEARCH_LIBRARIAN])
            .resources(5),
    )
    .play(INV, RESEARCH_LIBRARIAN);
    let librarian = session.state().card(INV, RESEARCH_LIBRARIAN);
    let h = mount(session.pick(librarian)).await;

    assert_eq!(
        common::offered(&h.board.root),
        [
            ("Old Book of Lore".to_owned(), "Draw".to_owned()),
            ("Medical Texts".to_owned(), "Draw".to_owned()),
        ],
    );
    assert_eq!(
        common::text_of(&h.board.root, ".card-modal-others > summary"),
        "2 other cards searched",
    );
    assert_eq!(
        common::texts_in(&h.board.root, ".card-modal-others .card-name"),
        common::names(&["Guts", "Perception"]),
        "the rest of the deck can be looked at, with no Draw",
    );
    assert_eq!(
        common::image_alts(&h.board.root, ".card-modal-others .card-image > img"),
        common::names(&["Guts", "Perception"]),
        "as card images",
    );
    assert!(h.absent(".card-modal-others .card-modal-verb"));
    assert!(h.absent(".prompt-strip .strip-option"));
}

/// The names of the cards in the modal's "placed so far" row, top first.
fn placed_names(h: &Harness) -> Vec<String> {
    common::texts_in(&h.board.root, ".card-modal-placed .card-name")
}

/// Click the verb button under the card named `name` in the modal's own row.
async fn place_next(h: &mut Harness, name: &str) {
    let card = common::named(
        &h.board.root,
        ".card-modal > .card-modal-row > .card-modal-card",
        ".card-name",
        name,
    );
    common::click(&common::one(&card, ".card-modal-verb"));
    h.pump().await;
}

/// The deck decision's branches on Scrying, in printed order.
const INVESTIGATOR_DECK: usize = 0;
const ENCOUNTER_DECK: usize = 1;

/// Scrying 01061: *"Look at the top 3 cards of any investigator's deck or the
/// encounter deck. Return them to the top of that deck in any order."* Each
/// pick places one card next from the top; the cards placed so far sit in a
/// row labelled "top", and the deck ends in the order picked.
#[wasm_bindgen_test]
async fn scrying_a_deck_places_each_card_next_and_shows_those_placed() {
    let session = turn(
        roland(&[GUTS, PERCEPTION, EMERGENCY_CACHE, BEAT_COP])
            .in_play([(SCRYING, uses(UseKind::Charges, 3))]),
    );
    let mut h = mount(
        session
            .activate(INV, SCRYING, 0)
            .pick_nth(INVESTIGATOR_DECK),
    )
    .await;

    assert_eq!(
        common::offered(&h.board.root),
        [
            ("Guts".to_owned(), "Place next".to_owned()),
            ("Perception".to_owned(), "Place next".to_owned()),
            ("Emergency Cache".to_owned(), "Place next".to_owned()),
        ],
    );
    assert!(h.absent(".card-modal-placed"), "nothing is placed yet");
    assert!(
        h.absent(".prompt-strip .strip-option") && h.absent(".prompt-strip .prompt"),
        "the strip lists neither the cards nor the prompt: the modal carries them",
    );

    place_next(&mut h, "Emergency Cache").await;

    assert_eq!(placed_names(&h), common::names(&["Emergency Cache"]));
    assert_eq!(
        common::image_alts(&h.board.root, ".card-modal-placed .card-image > img"),
        common::names(&["Emergency Cache"]),
        "placed as its card image",
    );
    assert_eq!(
        common::text_of(&h.board.root, ".card-modal-placed .card-modal-placed-label"),
        "top",
    );
    assert_eq!(
        common::offered(&h.board.root),
        [
            ("Guts".to_owned(), "Place next".to_owned()),
            ("Perception".to_owned(), "Place next".to_owned()),
        ],
    );
    assert!(h.absent(".prompt-strip .strip-option"));

    place_next(&mut h, "Perception").await;

    assert!(h.absent(".card-modal"), "the last card needs no pick");
    assert_eq!(
        h.state().investigators[&INV].deck,
        [EMERGENCY_CACHE, PERCEPTION, GUTS, BEAT_COP].map(CardCode::new),
    );
}

/// Scrying on the encounter deck: the encounter cards render by name and
/// text, through the card component's generic face.
#[wasm_bindgen_test]
async fn scrying_the_encounter_deck_shows_encounter_cards_by_name_and_text() {
    let session = table(roland(&[GUTS]).in_play([(SCRYING, uses(UseKind::Charges, 3))]))
        .with_encounter_deck([ANCIENT_EVILS, CRYPT_CHILL, OBSCURING_FOG, ROTTING_REMAINS])
        .open_turn(INV)
        .session();
    let mut h = mount(session.activate(INV, SCRYING, 0).pick_nth(ENCOUNTER_DECK)).await;

    assert_eq!(
        shown_names(&h),
        common::names(&["Ancient Evils", "Crypt Chill", "Obscuring Fog"]),
    );
    assert!(
        common::text_of(&h.board.root, ".card-modal-card .card-text")
            .contains("Place 1 doom on the current agenda"),
        "Ancient Evils' text is on its card",
    );
    assert!(h.absent(".prompt-strip .strip-option"));

    place_next(&mut h, "Crypt Chill").await;
    assert_eq!(placed_names(&h), common::names(&["Crypt Chill"]));
    assert_eq!(
        shown_names(&h),
        common::names(&["Ancient Evils", "Obscuring Fog"])
    );

    place_next(&mut h, "Obscuring Fog").await;
    assert!(h.absent(".card-modal"));
    assert_eq!(
        h.state().encounter_deck.iter().cloned().collect::<Vec<_>>(),
        [CRYPT_CHILL, OBSCURING_FOG, ANCIENT_EVILS, ROTTING_REMAINS].map(CardCode::new),
    );
}

/// Mysterious Chanting 01171: *"If there are no \[\[Cultist\]\] enemies in
/// play, search the encounter deck and discard pile for a \[\[Cultist\]\] enemy
/// and draw it."* Each pile's Cultists are under its name, the rest of both
/// folds under one count, and Draw on the discarded Acolyte draws that one.
#[wasm_bindgen_test]
async fn mysterious_chanting_shows_each_piles_cultists_in_a_row_under_its_name() {
    let session = table(roland(&[GUTS]))
        // Empty, so the Acolyte has somewhere to spawn.
        .with_location(location(LocationId(11)))
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([INV])
        .with_encounter_deck([
            MYSTERIOUS_CHANTING,
            ACOLYTE,
            ANCIENT_EVILS,
            WIZARD_OF_THE_ORDER,
            ACOLYTE,
        ])
        .with_encounter_discard([ACOLYTE, CRYPT_CHILL])
        .session()
        .confirm();
    let mut h = mount(session).await;

    let labels = h
        .board
        .root
        .query_selector_all(".card-modal > .card-modal-row-label")
        .expect("query");
    let rows: Vec<(String, Vec<String>)> = (0..labels.length())
        .filter_map(|i| labels.item(i)?.dyn_into::<Element>().ok())
        .map(|label| {
            let row = label.next_element_sibling().expect("a row under its label");
            (
                label.text_content().unwrap_or_default(),
                common::texts_in(&row, ".card-name"),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (
                "Encounter deck".to_owned(),
                common::names(&["Acolyte", "Wizard of the Order"])
            ),
            ("Discard pile".to_owned(), common::names(&["Acolyte"])),
        ],
    );
    assert_eq!(
        common::offered(&h.board.root),
        ["Acolyte", "Wizard of the Order", "Acolyte"]
            .map(|name| (name.to_owned(), "Draw".to_owned())),
    );
    assert_eq!(
        common::text_of(&h.board.root, ".card-modal-others > summary"),
        "3 other cards searched",
    );
    assert_eq!(
        common::texts_in(&h.board.root, ".card-modal-others .card-name"),
        common::names(&["Ancient Evils", "Acolyte", "Crypt Chill"]),
    );
    assert!(h.absent(".prompt-strip .strip-option") && h.absent(".prompt-strip .prompt"));

    let draws = h
        .board
        .root
        .query_selector_all(".card-modal .card-modal-verb")
        .expect("query");
    common::click(
        &draws
            .item(2)
            .and_then(|n| n.dyn_into::<Element>().ok())
            .expect("a third Draw"),
    );
    h.pump().await;

    assert!(h.absent(".card-modal"), "answering closes the modal");
    let state = h.state();
    assert_eq!(state.sole_enemy().code, CardCode::new(ACOLYTE));
    assert_eq!(
        state.encounter_discard,
        [CRYPT_CHILL, MYSTERIOUS_CHANTING].map(CardCode::new),
    );
    assert_eq!(state.encounter_deck.len(), 4, "the deck keeps its cards");
}
