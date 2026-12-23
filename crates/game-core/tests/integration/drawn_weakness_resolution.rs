//! Weaknesses drawn together from their bearer's deck resolve as encounter
//! cards in the order their drawer picks, against a mock registry.
//!
//! `glossary/Weakness.md`:
//!
//! > When an investigator draws a weakness with an encounter cardtype *(for
//! > example, an enemy or a treachery weakness)*, resolve that card as if it
//! > were just drawn from the encounter deck.
//!
//! The one-shot weakness treacheries themselves (Amnesia 01096, Paranoia 01097,
//! Abandoned and Alone 01015) are tested from their printed cards in
//! `crates/cards/tests`, and so is what one of them does to another that is
//! still waiting (`drawn_weakness_order.rs`). What stays here is what doesn't
//! depend on a printed card: how often the drawer is asked, and when each
//! weakness is revealed. So two synthetic one-shot weakness treacheries model
//! the primitive (ADR 0016), drawn by resolving a "draw N" effect.

use std::sync::LazyLock;

use card_dsl::card_data::{CardKind, CardMetadata, WeaknessKind};
use card_dsl::dsl::{self, InvestigatorTarget};
use game_core::engine::{OptionTarget, Registries, Responder};
use game_core::event::Event;
use game_core::scenario::ScenarioRegistry;
use game_core::state::{GameStateBuilder, InvestigatorId, LocationId};
use game_core::test_support::{self, seat, MockRegistry, Seat, TestSession};
use game_core::{assert_event_sequence, assert_no_event};

/// A one-shot weakness treachery whose Revelation gains its drawer 1 resource.
const ONE_SHOT_A: &str = "TEST-DWR-ONE-SHOT-A";
/// A second, gaining 2, so the two Revelations' order shows.
const ONE_SHOT_B: &str = "TEST-DWR-ONE-SHOT-B";

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

fn metadata(code: &str, weakness: Option<WeaknessKind>, kind: CardKind) -> CardMetadata {
    CardMetadata {
        code: code.into(),
        name: code.to_string(),
        text: None,
        traits: vec![],
        back_name: None,
        back_text: None,
        pack_code: "test".to_string(),
        weakness,
        is_unique: false,
        kind,
    }
}

fn weakness_treachery(code: &str) -> CardMetadata {
    metadata(
        code,
        Some(WeaknessKind::Basic),
        CardKind::Treachery {
            surge: false,
            peril: false,
            quantity: 1,
        },
    )
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(weakness_treachery(ONE_SHOT_A))
            .with_card(weakness_treachery(ONE_SHOT_B))
            .with_abilities(ONE_SHOT_A, || {
                dsl::abilities![dsl::revelation(dsl::gain_resources(
                    InvestigatorTarget::You,
                    1,
                ))]
            })
            .with_abilities(ONE_SHOT_B, || {
                dsl::abilities![dsl::revelation(dsl::gain_resources(
                    InvestigatorTarget::You,
                    2,
                ))]
            })
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// `investigator` at `HERE`, on their open turn.
fn board(investigator: Seat) -> TestSession {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(investigator.at(HERE).actions(3).resources(0))
        .with_location(test_support::location(HERE))
        .open_turn(INV)
        .session()
}

/// The bearer's hand card at `hand_index`.
fn hand_card(hand_index: u8) -> OptionTarget {
    OptionTarget::HandCard {
        investigator: INV,
        hand_index,
    }
}

/// **The drawer picks which of two weaknesses resolves first**, on the cards
/// in their hand, and the last one resolves unasked. Each is revealed when it
/// starts to resolve, after the one before it is finished.
/// `data/official-faq/Frequently_Asked_Questions.md`: *"once all of the cards
/// have been drawn, you must resolve all Revelation abilities on those cards
/// (in an order of your choosing)."*
#[test]
fn the_drawer_picks_which_of_two_drawn_weaknesses_resolves_first() {
    let session = board(seat(1).deck([ONE_SHOT_A, ONE_SHOT_B]))
        .resolve(INV, &dsl::draw_cards(InvestigatorTarget::You, 2_u8));

    assert_eq!(
        session.offered_targets(),
        [Some(hand_card(0)), Some(hand_card(1))]
    );
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));
    assert_no_event!(session.events(), Event::CardRevealed { .. });

    let session = session.pick(hand_card(1));

    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.resources, 3, "both Revelations resolved");
    assert!(inv.hand.is_empty());
    assert_event_sequence!(
        session.events(),
        Event::CardRevealed { code, .. } if code.as_str() == ONE_SHOT_B,
        Event::ResourcesGained { amount: 2, .. },
        Event::CardDiscarded { code, .. } if code.as_str() == ONE_SHOT_B,
        Event::CardRevealed { code, .. } if code.as_str() == ONE_SHOT_A,
        Event::ResourcesGained { amount: 1, .. },
        Event::CardDiscarded { code, .. } if code.as_str() == ONE_SHOT_A,
    );
}

/// Of three weaknesses, the drawer picks the first, sees it resolve in full,
/// then picks the second. The third is not asked about.
#[test]
fn three_drawn_weaknesses_are_asked_about_twice() {
    let session = board(seat(1).deck([ONE_SHOT_A, ONE_SHOT_B, ONE_SHOT_A]))
        .resolve(INV, &dsl::draw_cards(InvestigatorTarget::You, 3_u8))
        .pick(hand_card(1));

    assert_eq!(
        session.state().investigators[&INV].resources,
        2,
        "the first has resolved before the second is asked for"
    );
    assert_eq!(
        session.offered_targets(),
        [Some(hand_card(0)), Some(hand_card(1))]
    );
    let session = session.pick(hand_card(0));

    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().investigators[&INV].resources, 4);
}

/// A lone weakness resolves with no prompt.
#[test]
fn a_single_drawn_weakness_resolves_unasked() {
    let session = board(seat(1).deck([ONE_SHOT_A, ONE_SHOT_B]))
        .resolve(INV, &dsl::draw_cards(InvestigatorTarget::You, 1_u8));

    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.resources, 1);
    assert_eq!(inv.discard, [ONE_SHOT_A.into()]);
}
