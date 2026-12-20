//! The damage and horror tokens on the cards in the dock, and the deals in
//! progress that assign them, shared by the browser tests about them.

use game_core::engine::EngineOutcome;
use game_core::state::{
    Assignment, CardInstanceId, Continuation, DamageSource, DealDamageFrame, DealDamageStep,
    GameState, HarmDeal, InvestigatorId,
};
use game_core::test_support;
use web_sys::Element;

use crate::common::{self, BoardHandle};

/// The corner badge of `kind` shown on `slot`, in or over its card image.
pub(crate) fn token(slot: &Element, kind: &str) -> Element {
    let shown: Vec<Element> = common::all(slot, &format!(".corner-badge--{kind}"))
        .into_iter()
        .filter(common::shown)
        .collect();
    assert_eq!(shown.len(), 1, "one {kind} token");
    shown[0].clone()
}

/// Check that `slot`'s `kind` token shows `count`, is named `name`, and has the
/// dashed gold rim exactly when `assigned`.
pub(crate) fn assert_token(slot: &Element, kind: &str, count: &str, name: &str, assigned: bool) {
    let token = token(slot, kind);
    assert_eq!(token.text_content().as_deref(), Some(count), "{name}");
    common::assert_named(&token, name);
    // `--gold` #e0b84c.
    let rim = common::computed(&token, "border-top-style") == "dashed"
        && common::computed(&token, "border-top-color") == "rgb(224, 184, 76)";
    assert_eq!(rim, assigned, "{name}: the dashed gold rim");
}

/// The slot of the docked investigator's card.
pub(crate) fn investigator_slot(board: &BoardHandle) -> Element {
    common::one(&board.root, ".dock .investigator-card .card-slot")
}

/// The slot of the card named `name` in the docked investigator's play area.
pub(crate) fn slot(board: &BoardHandle, name: &str) -> Element {
    let cards = ".dock .in-play .card-slot";
    common::named(&board.root, cards, ".tile-name", name)
}

/// The board on `game` with a deal in progress for each of `deals`, innermost
/// last, each assigned and not yet placed. No card in the corpus deals an
/// investigator harm between another deal's two steps, so the frames are staged.
pub(crate) async fn mount_dealing(
    game: GameState,
    deals: impl IntoIterator<Item = (InvestigatorId, Assignment)>,
) -> BoardHandle {
    common::inject_style();
    common::mount_game(dealing(game, deals), EngineOutcome::Done).await
}

/// `game` with a deal in progress for each of `deals`, as [`mount_dealing`]
/// shows it.
pub(crate) fn dealing(
    mut game: GameState,
    deals: impl IntoIterator<Item = (InvestigatorId, Assignment)>,
) -> GameState {
    let deals = deals.into_iter().map(|(investigator, assignment)| {
        Continuation::DealDamage(DealDamageFrame {
            deal: HarmDeal::to_one(
                DamageSource::Effect { origin: None },
                investigator,
                assignment,
            ),
            direct: false,
            step: DealDamageStep::Finish,
        })
    });
    let frames: Vec<_> = game.continuations.iter().cloned().chain(deals).collect();
    game.continuations = test_support::from_frames_unchecked(frames);
    game
}

/// `damage` and `horror` assigned to the card `asset`.
pub(crate) fn to_asset(asset: CardInstanceId, damage: u8, horror: u8) -> Assignment {
    Assignment {
        asset_damage: [(asset, damage)].into(),
        asset_horror: [(asset, horror)].into(),
        ..Assignment::default()
    }
}

/// `damage` and `horror` assigned to the investigator.
pub(crate) fn to_investigator(damage: u8, horror: u8) -> Assignment {
    Assignment {
        investigator_damage: damage,
        investigator_horror: horror,
        ..Assignment::default()
    }
}

/// Where `slot`'s damage and horror tokens sit in it, as the left, top, width
/// and height of each.
pub(crate) fn token_boxes(slot: &Element) -> Vec<f64> {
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
