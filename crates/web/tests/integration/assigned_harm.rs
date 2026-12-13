//! Damage and horror assigned to a card and not yet placed on it: a token where
//! the card's badge sits, showing placed plus assigned as one number, with a
//! dashed gold rim until the harm lands.
#![cfg(target_arch = "wasm32")]

use game_core::engine::enumerate::TurnAction;
use game_core::engine::EngineOutcome;
use game_core::state::{
    Assignment, CardInPlay, CardInstanceId, Continuation, DamageSource, DealDamageFrame,
    DealDamageStep, EnemyId, GameState, GameStateBuilder, InvestigatorId, LocationId,
};
use game_core::test_support::{self, enemy, location, seat, BoardLookup as _, TestSession};
use protocol::AccountId;
use wasm_bindgen_test::*;
use web_sys::Element;

use crate::common::{self, BoardHandle, YOU};
use crate::lobby::SAM;
use crate::tabs::{self, AGNES, ALEX, DAISY, ROLAND};

/// Guard Dog: an ally, health 3, sanity 1. *"\[reaction\] When an enemy attack
/// deals damage to Guard Dog: Deal 1 damage to the attacking enemy."*
const GUARD_DOG: &str = "01021";

const HERE: LocationId = LocationId(10);

/// The corner badge of `kind` shown on `slot`, in or over its card image.
fn token(slot: &Element, kind: &str) -> Element {
    let shown: Vec<Element> = common::all(slot, &format!(".corner-badge--{kind}"))
        .into_iter()
        .filter(common::shown)
        .collect();
    assert_eq!(shown.len(), 1, "one {kind} token");
    shown[0].clone()
}

/// Check that `slot`'s `kind` token shows `count`, says `title`, and has the
/// dashed gold rim exactly when `assigned`.
fn assert_token(slot: &Element, kind: &str, count: &str, title: &str, assigned: bool) {
    let token = token(slot, kind);
    assert_eq!(token.text_content().as_deref(), Some(count), "{title}");
    assert_eq!(token.get_attribute("title").as_deref(), Some(title));
    // `--gold` #e0b84c.
    let rim = common::computed(&token, "border-top-style") == "dashed"
        && common::computed(&token, "border-top-color") == "rgb(224, 184, 76)";
    assert_eq!(rim, assigned, "{title}: the dashed gold rim");
}

/// The slot of the docked investigator's card.
fn investigator_slot(board: &BoardHandle) -> Element {
    common::one(&board.root, ".dock .investigator-card .card-slot")
}

/// The slot of the card named `name` in the docked investigator's play area.
fn slot(board: &BoardHandle, name: &str) -> Element {
    let cards = ".dock .in-play .card-slot";
    common::named(&board.root, cards, ".tile-name", name)
}

/// Agnes Baker 01004 on her turn with a Guard Dog, drawing a card beside an
/// enemy that attacks her for 1 damage and 1 horror. Roland and Daisy are at
/// the table too.
fn attack_on_agnes() -> TestSession {
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(ROLAND.0).as_card("01001").at(HERE))
        .with_seat(
            seat(AGNES.0)
                .as_card("01004")
                .at(HERE)
                .in_play([GUARD_DOG])
                .deck(["01088", "01088"]),
        )
        .with_seat(seat(DAISY.0).as_card("01002").at(HERE))
        .with_enemy(
            enemy(EnemyId(100))
                .health(4)
                .attack_damage(1)
                .attack_horror(1)
                .engaged_with(AGNES),
        )
        .open_turn(AGNES)
        .session()
        .take(&TurnAction::Draw {
            investigator: AGNES,
        })
}

/// Agnes's board as `you` sees `session`'s prompt.
async fn agness_board(you: AccountId, session: &TestSession) -> BoardHandle {
    let board = tabs::mount_as(you, session).await;
    common::click_tab(&board.root, "Agnes Baker").await;
    board
}

/// The holder, another player and a viewer all see each point as it is
/// assigned, dashed while Guard Dog's reaction to it is offered, and solid,
/// counted once, while Agnes's *"After 1 or more horror is placed on Agnes
/// Baker"* is.
#[wasm_bindgen_test]
async fn every_account_sees_harm_assigned_until_it_is_placed() {
    common::inject_style();
    for you in [YOU, SAM, ALEX] {
        let session = attack_on_agnes();
        let dog = session.state().card(AGNES, GUARD_DOG);
        let agnes = session.state().investigators[&AGNES].card_anchor();

        let session = session.pick(dog.clone());
        let board = agness_board(you, &session).await;
        assert_token(
            &slot(&board, "Guard Dog"),
            "damage",
            "1",
            "0 damage placed, 1 assigned",
            true,
        );
        assert!(common::absent(&investigator_slot(&board), ".corner-badge"));

        let session = session.pick(agnes.clone());
        assert_eq!(session.offered_at(&dog), 1, "the dog's reaction");
        let board = agness_board(you, &session).await;
        assert_token(
            &slot(&board, "Guard Dog"),
            "damage",
            "1",
            "0 damage placed, 1 assigned",
            true,
        );
        assert_token(
            &investigator_slot(&board),
            "horror",
            "1",
            "0 horror placed, 1 assigned",
            true,
        );

        let session = session.pick(dog);
        assert_eq!(session.offered_at(&agnes), 1, "Agnes's reaction");
        let board = agness_board(you, &session).await;
        assert_token(&slot(&board, "Guard Dog"), "damage", "1", "1 damage", false);
        assert_token(
            &investigator_slot(&board),
            "horror",
            "1",
            "1 horror, 7 of 8 sanity left",
            false,
        );
    }
}

/// Roland 01001 with `harm` (damage, horror) on him and a Guard Dog.
fn roland_with_his_dog(harm: (u8, u8)) -> GameState {
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(
            seat(ROLAND.0)
                .as_card("01001")
                .harm(harm.0, harm.1)
                .in_play([GUARD_DOG]),
        )
        .build()
}

/// The Guard Dog in `game`, to change its state.
fn guard_dog(game: &mut GameState) -> &mut CardInPlay {
    let roland = game
        .investigators
        .get_mut(&ROLAND)
        .expect("Roland is seated");
    &mut roland.cards_in_play[0]
}

/// The board on `game` with a deal in progress for each of `deals`, innermost
/// last, each assigned and not yet placed. No card in the corpus deals an
/// investigator harm between another deal's two steps, so the frames are staged.
async fn mount_dealing(
    mut game: GameState,
    deals: impl IntoIterator<Item = (InvestigatorId, Assignment)>,
) -> BoardHandle {
    common::inject_style();
    let deals = deals.into_iter().map(|(investigator, assignment)| {
        Continuation::DealDamage(DealDamageFrame {
            investigator,
            source: DamageSource::Effect,
            direct: false,
            assignment,
            step: DealDamageStep::Finish,
        })
    });
    let frames: Vec<_> = game.continuations.iter().cloned().chain(deals).collect();
    game.continuations = test_support::from_frames_unchecked(frames);
    common::mount_game(game, EngineOutcome::Done).await
}

/// `damage` and `horror` assigned to the card `asset`.
fn to_asset(asset: CardInstanceId, damage: u8, horror: u8) -> Assignment {
    Assignment {
        asset_damage: [(asset, damage)].into(),
        asset_horror: [(asset, horror)].into(),
        ..Assignment::default()
    }
}

/// `damage` and `horror` assigned to the investigator.
fn to_investigator(damage: u8, horror: u8) -> Assignment {
    Assignment {
        investigator_damage: damage,
        investigator_horror: horror,
        ..Assignment::default()
    }
}

/// Roland has 2 damage and 1 horror, and is assigned 1 horror more: a dashed
/// 2 on his horror and a solid 2 on his damage, on both images of his card.
#[wasm_bindgen_test]
async fn a_token_shows_placed_plus_assigned_on_the_card_and_its_large_image() {
    let game = roland_with_his_dog((2, 1));
    let board = mount_dealing(game, [(ROLAND, to_investigator(0, 1))]).await;
    let slot = investigator_slot(&board);
    let check = |image: &Element| {
        let damage = "2 damage, 7 of 9 health left";
        assert_token(image, "damage", "2", damage, false);
        assert_token(image, "horror", "2", "1 horror placed, 1 assigned", true);
    };
    check(&slot);

    common::hover(&slot).await;
    check(&common::one(&slot, ".popover"));
    common::unhover(&slot).await;
}

/// A deal interrupting another adds to it, and one against another
/// investigator shows on none of Roland's cards.
#[wasm_bindgen_test]
async fn a_deal_inside_another_hides_neither() {
    let mut game = roland_with_his_dog((0, 0));
    let dog = guard_dog(&mut game).instance_id;
    let outer = Assignment {
        investigator_damage: 1,
        ..to_asset(dog, 1, 0)
    };
    let inner = Assignment {
        investigator_horror: 1,
        ..to_asset(dog, 1, 1)
    };
    let deals = [
        (ROLAND, outer),
        (ROLAND, inner),
        (AGNES, to_investigator(3, 3)),
    ];
    let board = mount_dealing(game, deals).await;

    let dogs = slot(&board, "Guard Dog");
    assert_token(&dogs, "damage", "2", "0 damage placed, 2 assigned", true);
    assert_token(&dogs, "horror", "1", "0 horror placed, 1 assigned", true);
    let rolands = investigator_slot(&board);
    assert_token(&rolands, "damage", "1", "0 damage placed, 1 assigned", true);
    assert_token(&rolands, "horror", "1", "0 horror placed, 1 assigned", true);
}

/// Where `slot`'s damage and horror tokens sit in it, as the left, top, width
/// and height of each.
fn token_boxes(slot: &Element) -> Vec<f64> {
    let outer = slot.get_bounding_client_rect();
    ["damage", "horror"]
        .into_iter()
        .flat_map(|kind| {
            let rect = token(slot, kind).get_bounding_client_rect();
            [
                rect.left() - outer.left(),
                rect.top() - outer.top(),
                rect.width(),
                rect.height(),
            ]
        })
        .collect()
}

/// On Roland, and on his Guard Dog ready and exhausted: 1 damage and 1 horror
/// sit in the same place assigned as placed, and the pointer reaches them.
#[wasm_bindgen_test]
async fn an_assigned_token_sits_where_the_placed_badge_does() {
    for exhausted in [false, true] {
        let mut placed = roland_with_his_dog((1, 1));
        let dog = guard_dog(&mut placed);
        dog.exhausted = exhausted;
        let mut assigned = roland_with_his_dog((0, 0));
        guard_dog(&mut assigned).exhausted = exhausted;
        dog.accumulated_damage = 1;
        dog.accumulated_horror = 1;
        let deal = Assignment {
            investigator_damage: 1,
            investigator_horror: 1,
            ..to_asset(guard_dog(&mut assigned).instance_id, 1, 1)
        };

        let placed = mount_dealing(placed, []).await;
        let assigned = mount_dealing(assigned, [(ROLAND, deal)]).await;
        for (card, placed, assigned) in [
            (
                "Roland",
                investigator_slot(&placed),
                investigator_slot(&assigned),
            ),
            (
                "the dog",
                slot(&placed, "Guard Dog"),
                slot(&assigned, "Guard Dog"),
            ),
        ] {
            let (was, is) = (token_boxes(&placed), token_boxes(&assigned));
            assert!(
                was.iter().zip(&is).all(|(a, b)| (a - b).abs() < 0.5),
                "{card}, exhausted {exhausted}: placed at {was:?}, assigned at {is:?}"
            );
            for kind in ["damage", "horror"] {
                let token = token(&assigned, kind);
                common::assert_badge_takes_the_pointer(&assigned, &token).await;
            }
        }
    }
}

/// A count of two digits is wider than it is tall, so it shows which way up a
/// token is.
#[wasm_bindgen_test]
async fn an_exhausted_cards_assigned_token_is_upright() {
    let mut game = roland_with_his_dog((0, 0));
    let dog = guard_dog(&mut game);
    dog.exhausted = true;
    let dog = dog.instance_id;
    let board = mount_dealing(game, [(ROLAND, to_asset(dog, 10, 10))]).await;
    for kind in ["damage", "horror"] {
        let token = token(&slot(&board, "Guard Dog"), kind);
        assert_eq!(token.text_content().as_deref(), Some("10"));
        let rect = token.get_bounding_client_rect();
        assert!(
            rect.width() > rect.height() + 1.0,
            "{kind}: {} wide, {} tall",
            rect.width(),
            rect.height()
        );
    }
}

/// The text in place of a failed image keeps counting what is placed, and the
/// tokens stand in a row just below it, damage left and horror right, also
/// with only one of the two. The large card on hover shows no token.
#[wasm_bindgen_test]
async fn a_card_whose_image_failed_shows_its_assigned_tokens_below_its_text() {
    for exhausted in [false, true] {
        let mut game = roland_with_his_dog((1, 0));
        let dog = guard_dog(&mut game);
        dog.exhausted = exhausted;
        dog.accumulated_damage = 1;
        let deal = Assignment {
            investigator_horror: 2,
            ..to_asset(dog.instance_id, 1, 1)
        };
        let board = mount_dealing(game, [(ROLAND, deal)]).await;
        let dogs = slot(&board, "Guard Dog");
        let rolands = investigator_slot(&board);
        for (slot, chips) in [
            (&dogs, ["dmg 1/3", "hor 0/1"]),
            (&rolands, ["dmg 1/9", "hor 0/5"]),
        ] {
            common::fail_image(&common::one(slot, "img")).await;
            let tile = common::one(slot, ".tile");
            assert_eq!(
                common::texts_in(&tile, ".chip--live"),
                common::names(&chips)
            );
        }
        assert_token(&dogs, "damage", "2", "1 damage placed, 1 assigned", true);
        assert_token(&dogs, "horror", "1", "0 horror placed, 1 assigned", true);
        assert_token(&rolands, "horror", "2", "0 horror placed, 2 assigned", true);

        for (slot, kind, left) in [
            (&dogs, "damage", true),
            (&dogs, "horror", false),
            (&rolands, "horror", false),
        ] {
            let tile = common::rect(slot, ".tile");
            let token = token(slot, kind).get_bounding_client_rect();
            let below = token.top() - tile.bottom();
            assert!((0.0..10.0).contains(&below), "{kind}: {below} px below");
            let edge = if left {
                token.left() - tile.left()
            } else {
                tile.right() - token.right()
            };
            assert!((0.0..10.0).contains(&edge), "{kind}: {edge} px in");
            let slot = slot.get_bounding_client_rect();
            assert!(token.bottom() <= slot.bottom() + 0.5, "{kind}: in the slot");
        }

        common::hover(&dogs).await;
        let large = common::one(&dogs, ".popover");
        let tokens = common::all(&large, ".corner-badge");
        assert!(!tokens.iter().any(common::shown), "the large card has none");
        common::unhover(&dogs).await;
    }
}
