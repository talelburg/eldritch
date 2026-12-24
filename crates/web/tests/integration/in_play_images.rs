//! The cards in an investigator's play area, threat area and engaged with them
//! as card images: each shows `ArkhamDB`'s scan of its front, named for the
//! card, with the live state on it as corner badges, and an exhausted one's slot
//! marked exhausted (drawn rotated, `style.css`). A card whose image fails falls
//! back to the tile, as a hand card does.
//!
//! The image base is the tests' stub, a blank image that always loads: these
//! tests assert `src` and `alt`, and fire `error` themselves to drive the
//! fallback.
//! Real corpus cards throughout, named as `core.json` prints them.
#![cfg(target_arch = "wasm32")]

use card_dsl::card_data::CardCode;
use game_core::engine::EngineOutcome;
use game_core::state::{
    CardInPlay, CardInstanceId, Enemy, GameStateBuilder, InvestigatorId, Owner, UseKind,
};
use game_core::test_support::{self, clues, enemy, horror, seat, uses};
use leptos::prelude::*;
use leptos::task;
use wasm_bindgen_test::*;
use web::card::InPlayCardView;
use web::enemy_card::EnemyCard;
use web::registry::provide_registries;
use web_sys::Element;

use crate::common::{self, BoardElement, ViewElement};

/// Roland's .38 Special: "Uses (4 ammo)".
const THIRTY_EIGHT: &str = "01006";
/// Cover Up: a treachery that enters the threat area "with 3 clues on it".
const COVER_UP: &str = "01007";
/// The Necronomicon: an asset with neither health nor sanity that enters the
/// threat area "with 3 horror on it".
const THE_NECRONOMICON: &str = "01009";
/// Beat Cop: an ally, health 2, sanity 2.
const BEAT_COP: &str = "01018";
/// Ghoul Minion: an enemy, health 2.
const GHOUL_MINION: &str = "01160";

/// Roland with his .38 Special down to 3 ammo and a Beat Cop with 1 horror in
/// play, and Cover Up in his threat area; the board's root.
async fn rolands_dock() -> BoardElement {
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .as_card("01001")
                .in_play([
                    (THIRTY_EIGHT, uses(UseKind::Ammo, 3)),
                    (BEAT_COP, horror(1)),
                ])
                .threat_area([(COVER_UP, clues(3))]),
        )
        .build();
    common::mount_board(
        common::hello(state, EngineOutcome::Done),
        cards::TEST_REGISTRIES,
    )
    .await
    .into_root()
}

/// The value each badge of `kind` in `within` shows, in order.
fn badges(within: &Element, kind: &str) -> Vec<String> {
    common::texts_in(within, &format!(".corner-badge--{kind}"))
}

/// The in-play slot of the card named `name`.
fn slot_named(root: &Element, zone: &str, name: &str) -> Element {
    common::named(
        root,
        &format!(".dock {zone} .card-slot"),
        ".tile-name",
        name,
    )
}

#[wasm_bindgen_test]
async fn an_in_play_card_shows_its_card_image_with_its_uses_as_a_badge() {
    let root = rolands_dock().await;
    let slot = slot_named(&root, ".in-play", "Roland's .38 Special");

    common::assert_card_image(
        &common::one(&slot, "img"),
        &format!("{THIRTY_EIGHT}.png"),
        "Roland's .38 Special",
    );
    assert_eq!(badges(&slot, "uses"), vec!["3"]);
    assert_eq!(
        common::one(&slot, ".corner-badge--uses")
            .get_attribute("title")
            .as_deref(),
        Some("3 ammo")
    );
}

/// Beat Cop has 1 horror and no damage: a horror badge, and no damage badge
/// for the zero.
#[wasm_bindgen_test]
async fn the_horror_on_an_ally_is_a_badge_and_no_damage_is_none() {
    let root = rolands_dock().await;
    let slot = slot_named(&root, ".in-play", "Beat Cop");

    common::assert_card_image(
        &common::one(&slot, "img"),
        &format!("{BEAT_COP}.png"),
        "Beat Cop",
    );
    assert_eq!(badges(&slot, "horror"), vec!["1"]);
    assert!(
        common::absent(&slot, ".corner-badge--damage"),
        "zero damage"
    );
    assert!(common::absent(&slot, ".corner-badge--uses"), "no uses");
}

/// On an asset and on an engaged enemy, ready and exhausted: an exhausted
/// card's badges turn with its image.
#[wasm_bindgen_test]
async fn the_pointer_reaches_the_damage_and_horror_badges_in_the_dock() {
    common::inject_style();
    for exhausted in [false, true] {
        let mut minion = enemy(3)
            .as_card(GHOUL_MINION)
            .damage(1)
            .engaged_with(InvestigatorId(1));
        let mut cop = horror(1);
        if exhausted {
            minion = minion.exhausted();
            cop = cop.and(test_support::exhausted());
        }
        let state = GameStateBuilder::new()
            .with_registries(cards::TEST_REGISTRIES)
            .with_seat(seat(1).as_card("01001").in_play([(BEAT_COP, cop)]))
            .with_enemy(minion)
            .build();
        let root = common::mount_game(state, EngineOutcome::Done)
            .await
            .into_root();

        for (zone, name, kind, text) in [
            (".in-play", "Beat Cop", "horror", "1 horror"),
            (".threat", "Ghoul Minion", "damage", "1 damage"),
        ] {
            let slot = slot_named(&root, zone, name);
            let badge = common::one(&slot, &format!(".corner-badge--{kind}"));
            common::assert_named(&badge, text);
            common::assert_badge_takes_the_pointer(&slot, &badge).await;
        }
    }
}

/// An exhausted card's image is turned, its badges with it, and their popovers
/// are not.
#[wasm_bindgen_test]
async fn an_exhausted_cards_damage_badge_opens_its_popover_upright_at_the_pointer() {
    common::inject_style();
    let cop = test_support::damage(1).and(test_support::exhausted());
    let minion = enemy(3)
        .as_card(GHOUL_MINION)
        .damage(1)
        .engaged_with(InvestigatorId(1))
        .exhausted();
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).as_card("01001").in_play([(BEAT_COP, cop)]))
        .with_enemy(minion)
        .build();
    let root = common::mount_game(state, EngineOutcome::Done)
        .await
        .into_root();

    // In each quarter of the window the popover opens another way.
    for (x, y) in [(40, 30), (900, 30), (40, 500), (900, 500)] {
        for (zone, name) in [(".in-play", "Beat Cop"), (".threat", "Ghoul Minion")] {
            let slot = slot_named(&root, zone, name);
            let badge = common::one(&slot, ".corner-badge--damage");
            common::hover(&slot).await;
            common::hover_at(&badge, x, y).await;
            assert_eq!(common::only_popover(&slot), "1 damage", "the card's closed");

            let popover = common::one(&slot, ".popover").get_bounding_client_rect();
            let beside = |near: f64, far: f64, at: i32| {
                let at = f64::from(at);
                (near - at - 14.0).abs() < 0.5 || (at - far - 14.0).abs() < 0.5
            };
            assert!(
                beside(popover.left(), popover.right(), x)
                    && beside(popover.top(), popover.bottom(), y),
                "{name}: ({}, {})-({}, {}) for a pointer at ({x}, {y})",
                popover.left(),
                popover.top(),
                popover.right(),
                popover.bottom(),
            );
            assert!(popover.width() > popover.height(), "{name}: upright");
            common::unhover(&badge).await;
            common::unhover(&slot).await;
        }
    }
}

/// The enemy's text stands in for a failed image: its fight, health and evade
/// in one chip, which opens the words for them in place of the whole card.
#[wasm_bindgen_test]
async fn an_enemys_stat_chip_opens_what_its_numbers_are() {
    common::inject_style();
    let minion = enemy(3)
        .as_card(GHOUL_MINION)
        .engaged_with(InvestigatorId(1))
        .exhausted();
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).as_card("01001"))
        .with_enemy(minion)
        .build();
    let root = common::mount_game(state, EngineOutcome::Done)
        .await
        .into_root();
    let slot = slot_named(&root, ".threat", "Ghoul Minion");
    common::fail_image(&common::one(&slot, "img")).await;

    let chip = common::one(&slot, ".tile .chip--enemy-stat");
    common::assert_named(&chip, "fight · health · evade");
    assert_eq!(chip.get_attribute("role").as_deref(), Some("group"));
    common::hover(&slot).await;
    common::hover(&chip).await;
    assert_eq!(common::only_popover(&slot), "fight · health · evade");
    let popover = common::one(&slot, ".popover");
    assert!(
        popover.closest(".tile").expect("closest").is_none(),
        "outside the faded tile"
    );
    common::unhover(&chip).await;
    common::unhover(&slot).await;
}

#[wasm_bindgen_test]
async fn a_threat_area_treachery_shows_its_card_image_with_its_clues_as_a_badge() {
    let root = rolands_dock().await;
    let slot = slot_named(&root, ".threat", "Cover Up");

    common::assert_card_image(
        &common::one(&slot, "img"),
        &format!("{COVER_UP}.png"),
        "Cover Up",
    );
    assert_eq!(badges(&slot, "clues"), vec!["3"]);
}

/// A failed image shows the tile, which carries the live state itself, so
/// the badges stand down with the image.
#[wasm_bindgen_test]
async fn an_in_play_card_whose_image_fails_shows_its_tile_and_hovers_its_card() {
    common::inject_style();
    let root = rolands_dock().await;
    let slot = slot_named(&root, ".in-play", "Roland's .38 Special");

    common::fail_image(&common::one(&slot, "img")).await;
    let tile = common::one(&slot, ".tile");
    assert!(common::shown(&tile), "the tile stands in for the image");
    assert_eq!(common::text_of(&tile, ".chip--live"), "3 ammo");
    assert!(
        !common::shown(&common::one(&slot, ".corner-badge--uses")),
        "the tile shows the uses, not a badge"
    );

    common::hover(&slot).await;
    let card = common::one(&common::one(&slot, ".popover"), ".card");
    assert!(
        common::shown(&card),
        "the whole card stands in for the image"
    );
    assert_eq!(common::text_of(&card, ".card-name"), "Roland's .38 Special");
    common::unhover(&slot).await;
}

/// Regression for #1454: the horror on The Necronomicon, which prints no
/// sanity, shows on its image and on the tile that stands in for it.
#[wasm_bindgen_test]
async fn the_horror_on_a_card_without_sanity_shows_on_its_image_and_its_tile() {
    common::inject_style();
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .as_card("01002")
                .threat_area([(THE_NECRONOMICON, horror(3))]),
        )
        .build();
    let root = common::mount_board(
        common::hello(state, EngineOutcome::Done),
        cards::TEST_REGISTRIES,
    )
    .await
    .into_root();
    let slot = slot_named(&root, ".threat", "The Necronomicon");
    assert_eq!(badges(&slot, "horror"), vec!["3"]);

    common::fail_image(&common::one(&slot, "img")).await;
    let tile = common::one(&slot, ".tile");
    assert!(common::shown(&tile), "the tile stands in for the image");
    assert_eq!(common::texts_in(&tile, ".chip--live"), vec!["horror 3"]);
}

#[wasm_bindgen_test]
async fn hovering_an_in_play_card_shows_its_card_image_at_native_size() {
    common::inject_style();
    let root = rolands_dock().await;
    let slot = slot_named(&root, ".threat", "Cover Up");

    common::hover(&slot).await;
    let img = common::one(&common::one(&slot, ".popover"), "img");
    common::assert_card_image(&img, &format!("{COVER_UP}.png"), "Cover Up");
    assert_eq!(
        common::computed(&img, "width"),
        "300px",
        "ArkhamDB's 300 px"
    );
    common::unhover(&slot).await;
}

/// Mount the .38 Special alone, `exhausted` or not, with 3 ammo; its slot.
async fn thirty_eight(exhausted: bool) -> ViewElement {
    let mut gun = CardInPlay::enter_play(
        CardCode::new(THIRTY_EIGHT),
        CardInstanceId(6),
        Owner::Investigator(InvestigatorId(1)),
    );
    gun.exhausted = exhausted;
    gun.uses.insert(UseKind::Ammo, 3);
    let (_, root) = common::mount(move || {
        provide_registries(cards::TEST_REGISTRIES);
        common::provide_stub_images();
        view! { <InPlayCardView instance=gun.clone()/> }
    });
    task::tick().await;
    root.into_one(".card-slot")
}

/// An exhausted .38 Special: its slot is marked exhausted (and so
/// drawn rotated), and keeps its uses badge.
#[wasm_bindgen_test]
async fn an_exhausted_card_is_marked_exhausted_and_keeps_its_badges() {
    let slot = thirty_eight(true).await;
    assert!(slot.class_list().contains("card-slot--exhausted"));
    common::assert_card_image(
        &common::one(&slot, "img"),
        &format!("{THIRTY_EIGHT}.png"),
        "Roland's .38 Special",
    );
    assert_eq!(badges(&slot, "uses"), vec!["3"]);
}

#[wasm_bindgen_test]
async fn a_ready_card_is_not_marked_exhausted() {
    let slot = thirty_eight(false).await;
    assert!(!slot.class_list().contains("card-slot--exhausted"));
}

/// Mount `enemy` as an engaged enemy; its slot.
async fn engaged(enemy: Enemy) -> ViewElement {
    let (_, root) = common::mount(move || {
        provide_registries(cards::TEST_REGISTRIES);
        common::provide_stub_images();
        view! { <EnemyCard enemy=enemy.clone()/> }
    });
    task::tick().await;
    root.into_one(".card-slot")
}

#[wasm_bindgen_test]
async fn an_engaged_enemy_shows_its_card_image_with_its_damage_and_exhaustion() {
    let minion = enemy(3)
        .as_card(GHOUL_MINION)
        .damage(1)
        .exhausted()
        .mint(cards::TEST_REGISTRIES, 1);
    let slot = engaged(minion).await;

    common::assert_card_image(
        &common::one(&slot, "img"),
        &format!("{GHOUL_MINION}.png"),
        "Ghoul Minion",
    );
    assert_eq!(badges(&slot, "damage"), vec!["1"]);
    assert!(slot.class_list().contains("card-slot--exhausted"));
}

#[wasm_bindgen_test]
async fn a_ready_undamaged_enemy_has_no_badge_and_no_exhausted_mark() {
    let minion = enemy(4)
        .as_card(GHOUL_MINION)
        .mint(cards::TEST_REGISTRIES, 1);
    let slot = engaged(minion).await;

    assert!(
        common::absent(&slot, ".corner-badge"),
        "no damage, no badge"
    );
    assert!(!slot.class_list().contains("card-slot--exhausted"));
}

#[wasm_bindgen_test]
async fn an_engaged_enemy_whose_image_fails_shows_its_tile() {
    common::inject_style();
    let minion = enemy(5)
        .as_card(GHOUL_MINION)
        .damage(1)
        .mint(cards::TEST_REGISTRIES, 1);
    let slot = engaged(minion).await;

    common::fail_image(&common::one(&slot, "img")).await;
    let tile = common::one(&slot, ".tile.card--enemy");
    assert!(common::shown(&tile), "the tile stands in for the image");
    assert_eq!(common::text_of(&tile, ".tile-name"), "Ghoul Minion");
    assert_eq!(common::text_of(&tile, ".chip--live"), "1 damage");
}

/// The doom on an engaged enemy is a badge as well as its damage, and reads in
/// the tile and the whole card that stand in for its image.
#[wasm_bindgen_test]
async fn an_engaged_enemy_shows_its_doom_as_a_badge_and_in_its_text() {
    common::inject_style();
    let minion = enemy(6)
        .as_card(GHOUL_MINION)
        .damage(1)
        .doom(2)
        .mint(cards::TEST_REGISTRIES, 1);
    let slot = engaged(minion).await;
    assert_eq!(badges(&slot, "damage"), ["1"]);
    assert_eq!(badges(&slot, "doom"), ["2"]);

    common::fail_image(&common::one(&slot, "img")).await;
    let tile = common::one(&slot, ".tile");
    assert!(common::shown(&tile), "the tile stands in for the image");
    assert_eq!(
        common::texts_in(&tile, ".chip--live"),
        ["1 damage", "2 doom"]
    );
    common::hover(&slot).await;
    let card = common::one(&slot, ".popover .card");
    assert_eq!(common::texts_in(&card, ".chip--live"), ["doom 2"]);
    common::unhover(&slot).await;
}

/// Only the agenda's doom badge opens a popover: over an enemy's or an asset's,
/// the pointer is on the card.
#[wasm_bindgen_test]
async fn the_doom_badges_in_the_dock_leave_the_pointer_to_the_card() {
    common::inject_style();
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .as_card("01001")
                .in_play([(BEAT_COP, test_support::doom(1))]),
        )
        .with_enemy(
            enemy(3)
                .as_card(GHOUL_MINION)
                .doom(1)
                .engaged_with(InvestigatorId(1)),
        )
        .build();
    let root = common::mount_game(state, EngineOutcome::Done)
        .await
        .into_root();
    for (zone, name) in [(".in-play", "Beat Cop"), (".threat", "Ghoul Minion")] {
        let slot = slot_named(&root, zone, name);
        let badge = common::one(&slot, ".corner-badge--doom");
        let hit = common::hit_at_centre(&badge).expect("the badge's centre is on screen");
        assert_ne!(hit, badge, "{name}: the pointer passes through the badge");
        assert!(slot.contains(Some(&hit)), "{name}: onto its card");
    }
}
