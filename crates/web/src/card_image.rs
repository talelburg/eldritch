//! Card images: `ArkhamDB`'s scan of one printed side of a card (`GLOSSARY.md`,
//! UI vocabulary), shown in place of the card, with the text rendering kept
//! beside it as the fallback.
//!
//! Every card image URL comes from [`image_url`], under the base the mount
//! provides ([`provide_image_base`]): the binary provides [`ARKHAMDB`], and a
//! test provides a stub that loads a blank image without the network. Which sides a card has an
//! image of is [`image_side`]'s rule, by card type.
//!
//! [`CardImage::view`] renders the image and the fallback together, the
//! fallback hidden by `style.css` until the image's `error` event fires. Every
//! view of one [`CardImage`] shares that failure, so a hand card whose image
//! failed in its slot hovers its fallback too, rather than retrying the URL
//! that just failed.
//!
//! A face-down card shows no card image: it shows a [`CardBack`], one of the
//! two generic backs bundled with the client.

use card_dsl::card_data::{CardCode, CardMetadata, CardType};
use cards::taboo;
use game_core::card_registry::CardRegistry;
use leptos::prelude::*;
use protocol::card_names;

use crate::badge::{corner_badges, Badge, SlotHovers};
use crate::registry;

/// `ArkhamDB`'s base: card images are hotlinked from
/// `https://arkhamdb.com/bundles/cards/<code>.png`.
pub const ARKHAMDB: &str = "https://arkhamdb.com";

/// One printed side of a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Front,
    /// A double-sided card's other side (`GLOSSARY.md`, **Side in effect**),
    /// not the generic **card back** single-sided cards share.
    Back,
}

/// The card image URL for `code`'s `side` under `base`: `ArkhamDB` names a
/// front `<code>.png` and a back side `<code>b.png`.
///
/// A taboo version is asked for by its printed card's code, whose image it
/// shares.
#[must_use]
pub fn image_url(base: &str, code: &CardCode, side: Side) -> String {
    let code = taboo::printed_card_of(code).unwrap_or_else(|| code.clone());
    let suffix = match side {
        Side::Front => "",
        Side::Back => "b",
    };
    format!("{base}/bundles/cards/{code}{suffix}.png")
}

/// The card image showing `side` of a card of `card_type`, or `None` for a
/// single-sided card's back.
///
/// Every card has a front, and only locations, acts, agendas and investigators
/// have a back side. A single-sided card's back shows a card back, not a card
/// image. By type, not per card: a single-sided location's back-side request fails,
/// and takes the fallback.
#[must_use]
pub fn image_side(card_type: CardType, side: Side) -> Option<Side> {
    match side {
        Side::Front => Some(Side::Front),
        Side::Back => has_back_side(card_type).then_some(Side::Back),
    }
}

/// Whether a card of `card_type` is double-sided.
fn has_back_side(card_type: CardType) -> bool {
    match card_type {
        CardType::Investigator | CardType::Location | CardType::Act | CardType::Agenda => true,
        CardType::Asset
        | CardType::Event
        | CardType::Skill
        | CardType::Enemy
        | CardType::Treachery
        | CardType::Scenario
        | CardType::Story => false,
    }
}

/// Which way a card image is printed, which sets its shape (`style.css`). The
/// page orientation of the whole card image, not an **art crop** (`GLOSSARY.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    /// Taller than wide, 300:419: most cards.
    Portrait,
    /// Wider than tall, 418:300: an investigator's front, an act, an agenda.
    Landscape,
}

/// How `side` of a card of `card_type` is printed.
///
/// By type, because the shape is set before the image loads (or fails): an investigator's front and both sides of an act and an agenda
/// are landscape; an investigator's back side, both sides of a location, and
/// every other card are portrait.
#[must_use]
pub fn orientation(card_type: CardType, side: Side) -> Orientation {
    match (card_type, side) {
        (CardType::Investigator, Side::Front) | (CardType::Act | CardType::Agenda, _) => {
            Orientation::Landscape
        }
        _ => Orientation::Portrait,
    }
}

/// The context value carrying the image base.
#[derive(Clone, Copy)]
struct ImageBase(&'static str);

/// Provide `base` as the image base to everything mounted under the current
/// owner, the way `registry::provide_registries` provides the registries: once,
/// inside the mount closure, before the app's views.
pub fn provide_image_base(base: &'static str) {
    provide_context(ImageBase(base));
}

/// The image base provided at mount.
///
/// # Panics
///
/// Panics if no base was provided — a mount that skipped
/// [`provide_image_base`].
#[must_use]
pub fn use_image_base() -> &'static str {
    use_context::<ImageBase>()
        .expect("image base provided at mount (`card_image::provide_image_base`)")
        .0
}

/// Where a card image sits, which sets its size (`style.css`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    /// A small slot, sized by the surface around it; its fallback is the
    /// card's tile.
    Slot,
    /// A hover popover, at the image's native size (about 300 px wide); its
    /// fallback is the whole rendered `Card`.
    Hover,
    /// A card laid out whole to be read where it lies, as the card modal and a
    /// choice row show their cards, in the room the whole `Card` takes; its
    /// fallback is that `Card`.
    Whole,
    /// A square marker in a map node's rail: an **art crop** (`GLOSSARY.md`)
    /// of the card image, drawn as the wrapper's background at the card
    /// type's [`crop`]. The `<img>` stays in the DOM, hidden, as a probe: its
    /// `error` is what tells a missing image from a blank square, and the
    /// marker then falls back to its text token.
    Marker,
}

impl Frame {
    fn class(self) -> &'static str {
        match self {
            Self::Slot => "card-image card-image--slot",
            Self::Hover => "card-image card-image--hover",
            Self::Whole => "card-image card-image--whole",
            Self::Marker => "card-image card-image--marker",
        }
    }
}

/// The rectangle of a card image an art crop shows.
///
/// The image is drawn at `zoom` percent of the marker's width, offset to `x` /
/// `y` percent (CSS `background-position`, so 0 is the image's left / top edge
/// flush with the marker's and 100 its right / bottom edge).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crop {
    pub zoom: u16,
    pub x: u8,
    pub y: u8,
}

impl Crop {
    /// The middle of the card: the crop of a card whose type is unknown.
    pub const MIDDLE: Self = Self {
        zoom: 200,
        x: 50,
        y: 50,
    };

    /// The marker's inline style: the image URL and this crop, as the custom
    /// properties `style.css` draws the marker's background from.
    #[must_use]
    pub fn style(self, src: &str) -> String {
        let Self { zoom, x, y } = self;
        format!("--marker-image:url(\"{src}\");--crop-zoom:{zoom}%;--crop-x:{x}%;--crop-y:{y}%;")
    }
}

/// The art crop of a card of `card_type`'s front: one rectangle per type,
/// because each type prints its illustration in the same place on every card.
///
/// The investigator and enemy crops are tuned on Roland Banks
/// 01001 (the portrait on the left of a landscape front) and Ghoul Priest
/// 01116 (an enemy's art fills its bottom half). The rest are set by the same
/// reading of the printed layout, untuned on real images: a player card's and a
/// treachery's art sits in the top half, under the title, a location's a little
/// lower. Acts, agendas, scenario and story cards never stand in a rail, so
/// they take the middle.
#[must_use]
pub fn crop(card_type: CardType) -> Crop {
    let at = |zoom, x, y| Crop { zoom, x, y };
    match card_type {
        CardType::Investigator => at(255, 22, 52),
        CardType::Enemy => at(215, 48, 92),
        CardType::Asset | CardType::Event | CardType::Skill => at(200, 50, 16),
        CardType::Treachery => at(200, 50, 14),
        CardType::Location => at(200, 50, 22),
        CardType::Act | CardType::Agenda | CardType::Scenario | CardType::Story => Crop::MIDDLE,
    }
}

/// One card image of one card: its URL, its `alt` (the card's name), its
/// [`Orientation`], and whether it has failed to load. Clones share the
/// failure.
#[derive(Debug, Clone)]
pub struct CardImage {
    src: String,
    alt: String,
    orientation: Orientation,
    /// The art crop a [`Frame::Marker`] shows.
    crop: Crop,
    broken: RwSignal<bool>,
}

impl CardImage {
    /// `code`'s front, under the provided base, named from the provided card
    /// registry (a code it can't resolve is named by the code).
    #[must_use]
    pub fn front(code: &CardCode) -> Self {
        let cards = registry::use_cards();
        Self::of(cards, cards.metadata_for(code), code, Side::Front)
    }

    /// `code`'s back side, or `None` for a single-sided card, which shows a
    /// card back instead. A code the registry can't resolve is given its back
    /// side, whose request then fails into the fallback. Its `alt` is the
    /// name the back side prints, where it prints its own.
    #[must_use]
    pub fn back(code: &CardCode) -> Option<Self> {
        let cards = registry::use_cards();
        let meta = cards.metadata_for(code);
        let side = match meta {
            Some(meta) => image_side(meta.card_type(), Side::Back)?,
            None => Side::Back,
        };
        Some(Self::of(cards, meta, code, side))
    }

    /// `code`'s back side, or its front for a single-sided card, which has no
    /// back side to show.
    #[must_use]
    pub fn back_or_front(code: &CardCode) -> Self {
        Self::back(code).unwrap_or_else(|| Self::front(code))
    }

    /// `side` of `code`, whose metadata is `meta`. A code the registry can't
    /// resolve is shaped portrait, like most cards, and cropped to its middle.
    fn of(cards: &CardRegistry, meta: Option<&CardMetadata>, code: &CardCode, side: Side) -> Self {
        let card_type = meta.map(CardMetadata::card_type);
        let orientation = card_type.map_or(Orientation::Portrait, |t| orientation(t, side));
        // A back side is named as it is printed: an act's or agenda's back
        // side has a name of its own ("A Lapse in Time" behind What's Going
        // On?! 01105); a card that prints none is named by its front.
        let back_name = meta
            .filter(|_| side == Side::Back)
            .and_then(|meta| meta.back_name.clone());
        Self {
            src: image_url(use_image_base(), code, side),
            alt: back_name.unwrap_or_else(|| card_names::card_name(cards, code)),
            orientation,
            crop: card_type.map_or(Crop::MIDDLE, crop),
            broken: RwSignal::new(false),
        }
    }

    /// The image's URL.
    #[must_use]
    pub fn src(&self) -> &str {
        &self.src
    }

    /// The image's `alt`: the card's name, as printed on the side shown.
    #[must_use]
    pub fn alt(&self) -> &str {
        &self.alt
    }

    /// The image in `frame`, with `fallback` beside it: a `.card-image` holding
    /// the `<img>` and a `.card-image-fallback`. The image's `error` marks the
    /// wrapper (and every other view of this image) `.broken`, which hides the
    /// image and shows the fallback. A landscape image's wrapper is also
    /// `.card-image--landscape`, which gives it the 418:300 shape.
    ///
    /// The fallback is always mounted, hidden while the image stands, so text
    /// read from it (`.tile-name`, `.card-name`) reads the same either way.
    ///
    /// In a [`Frame::Marker`] the `<img>` is a hidden probe: the wrapper draws
    /// the card's art crop ([`Crop::style`]) and, while the image stands, is a
    /// `role="img"` named by the `alt`, which the hidden probe can't give it.
    /// Once broken it is just its fallback, which names itself.
    pub fn view(&self, frame: Frame, fallback: impl IntoView + 'static) -> impl IntoView {
        self.view_with_badges(frame, [], None, fallback)
    }

    /// [`view`](Self::view), with `badges` laid over the image's corners
    /// ([`corner_badges`]). They stand down with the image when it fails: the
    /// fallback carries the live state itself. `hovers` are those of the card
    /// in a slot the image is on, whose badges open popovers of their own
    /// ([`badge_view`](crate::badge::badge_view)), and `None` for an image
    /// whose badges take no pointer.
    pub fn view_with_badges(
        &self,
        frame: Frame,
        badges: impl IntoIterator<Item = Badge>,
        hovers: Option<SlotHovers>,
        fallback: impl IntoView + 'static,
    ) -> impl IntoView {
        let badges: Vec<Badge> = badges.into_iter().collect();
        let broken = self.broken;
        let landscape = self.orientation == Orientation::Landscape;
        let marker = frame == Frame::Marker;
        let style = marker.then(|| self.crop.style(&self.src));
        let alt = self.alt.clone();
        let standing_marker = move || marker && !broken.get();
        view! {
            <div
                class=frame.class()
                class:card-image--landscape=landscape
                class:broken=move || broken.get()
                style=style
                role=move || standing_marker().then_some("img")
                aria-label=move || standing_marker().then(|| alt.clone())
            >
                <img
                    src=self.src.clone()
                    alt=self.alt.clone()
                    on:error=move |_| broken.set(true)
                />
                {corner_badges(&badges, hovers)}
                <div class="card-image-fallback">{fallback}</div>
            </div>
        }
    }
}

/// The generic back a face-down card shows (`GLOSSARY.md`, **Card back**): the
/// back of the deck it came from, never a card's own back side.
///
/// The two backs are bundled with the client (`assets/backs/`, with their
/// provenance) and drawn by `style.css` as the element's background, so a back
/// carries no URL into the DOM, let alone a card code: a hidden hand's backs
/// say nothing about the cards behind them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardBack {
    /// A player card's back: an investigator's deck.
    Player,
    /// An encounter card's back: the encounter deck.
    Encounter,
}

impl CardBack {
    /// The back's CSS classes, which pick its image in `style.css`.
    #[must_use]
    pub fn class(self) -> &'static str {
        match self {
            Self::Player => "deck-back",
            Self::Encounter => "deck-back encounter-back",
        }
    }

    /// The back's accessible name.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Player => "Player card back",
            Self::Encounter => "Encounter card back",
        }
    }

    /// One face-down card showing this back: a `.deck-back` (and, for an
    /// encounter card, `.encounter-back`) named by [`label`](Self::label).
    pub fn view(self) -> impl IntoView {
        view! { <div class=self.class() role="img" aria-label=self.label()></div> }
    }
}

#[cfg(test)]
mod tests {
    use cards::impls::elusive_t4;

    use super::*;
    use Orientation::{Landscape, Portrait};

    #[test]
    fn a_front_is_the_codes_png_under_the_base() {
        assert_eq!(
            image_url("https://arkhamdb.com", &CardCode::new("01020"), Side::Front),
            "https://arkhamdb.com/bundles/cards/01020.png"
        );
    }

    #[test]
    fn a_back_side_is_the_codes_b_png() {
        assert_eq!(
            image_url("https://arkhamdb.com", &CardCode::new("01111"), Side::Back),
            "https://arkhamdb.com/bundles/cards/01111b.png"
        );
    }

    /// Every type shows its front as its front; only locations, acts, agendas
    /// and investigators have a back side to show, and the other five have
    /// none (a face-down one shows a card back, not a card image).
    #[test]
    fn only_locations_acts_agendas_and_investigators_have_a_back_side() {
        let cases = [
            (CardType::Investigator, Some(Side::Back)),
            (CardType::Asset, None),
            (CardType::Event, None),
            (CardType::Skill, None),
            (CardType::Enemy, None),
            (CardType::Treachery, None),
            (CardType::Location, Some(Side::Back)),
            (CardType::Act, Some(Side::Back)),
            (CardType::Agenda, Some(Side::Back)),
        ];
        for (card_type, back) in cases {
            assert_eq!(
                image_side(card_type, Side::Front),
                Some(Side::Front),
                "{card_type:?} front"
            );
            assert_eq!(
                image_side(card_type, Side::Back),
                back,
                "{card_type:?} back"
            );
        }
    }

    /// `ArkhamDB` has no image of its own for a taboo version.
    #[test]
    fn a_taboo_versions_image_is_the_printed_cards() {
        assert_eq!(
            image_url("https://arkhamdb.com", &elusive_t4::CODE, Side::Front),
            "https://arkhamdb.com/bundles/cards/01050.png"
        );
    }

    /// An art crop zooms in on the illustration, which sits where each card
    /// type prints it. The investigator and enemy crops are
    /// tuned on Roland Banks 01001 and Ghoul Priest 01116:
    /// an investigator's portrait on the left of its landscape front, an
    /// enemy's art in the bottom half. A player card's and a treachery's art
    /// is in the top half, a location's under its title.
    #[test]
    fn each_card_type_crops_to_where_its_art_is_printed() {
        let at = |zoom, x, y| Crop { zoom, x, y };
        let cases = [
            (CardType::Investigator, at(255, 22, 52)),
            (CardType::Enemy, at(215, 48, 92)),
            (CardType::Asset, at(200, 50, 16)),
            (CardType::Event, at(200, 50, 16)),
            (CardType::Skill, at(200, 50, 16)),
            (CardType::Treachery, at(200, 50, 14)),
            (CardType::Location, at(200, 50, 22)),
        ];
        for (card_type, expected) in cases {
            assert_eq!(crop(card_type), expected, "{card_type:?}");
        }
    }

    /// The crop reaches the marker as custom properties the stylesheet draws
    /// the background with.
    #[test]
    fn a_crop_is_written_as_custom_properties() {
        assert_eq!(
            crop(CardType::Enemy).style("https://x.invalid/bundles/cards/01116.png"),
            "--marker-image:url(\"https://x.invalid/bundles/cards/01116.png\");\
             --crop-zoom:215%;--crop-x:48%;--crop-y:92%;"
        );
    }

    /// An investigator's front and both sides of an act and an agenda are
    /// printed landscape (418:300); an investigator's back side, a location's
    /// two sides and every player and encounter card are portrait.
    #[test]
    fn investigator_fronts_acts_and_agendas_are_landscape() {
        let cases = [
            (CardType::Investigator, Landscape, Portrait),
            (CardType::Asset, Portrait, Portrait),
            (CardType::Event, Portrait, Portrait),
            (CardType::Skill, Portrait, Portrait),
            (CardType::Enemy, Portrait, Portrait),
            (CardType::Treachery, Portrait, Portrait),
            (CardType::Location, Portrait, Portrait),
            (CardType::Act, Landscape, Landscape),
            (CardType::Agenda, Landscape, Landscape),
        ];
        for (card_type, front, back) in cases {
            assert_eq!(
                orientation(card_type, Side::Front),
                front,
                "{card_type:?} front"
            );
            assert_eq!(
                orientation(card_type, Side::Back),
                back,
                "{card_type:?} back"
            );
        }
    }
}
