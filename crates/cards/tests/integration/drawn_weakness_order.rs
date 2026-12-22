//! The order of weaknesses drawn together, from their printed cards: the drawer
//! picks which resolves next, and what each does to the ones still waiting.
//!
//! `data/official-faq/Frequently_Asked_Questions.md`: *"once all of the cards
//! have been drawn, you must resolve all Revelation abilities on those cards
//! (in an order of your choosing)."*
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`):
//!
//! - Amnesia 01096: *"**Revelation** - Choose and discard all but 1 card from
//!   your hand."* Its ruling (<https://arkhamdb.com/card/01096>) has a weakness
//!   in hand be the card kept.
//! - Abandoned and Alone 01015: *"**Revelation** - Take 2 direct horror and
//!   remove all cards in your discard pile from the game."*
//! - Paranoia 01097: *"**Revelation** - Discard all your resources."*
//! - The Necronomicon 01009, an asset, enters the threat area; Mob Enforcer
//!   01101, an enemy with no Revelation, spawns; and Dark Memory 01013, an
//!   event, does nothing when drawn.
//!
//! Each test resolves a "draw N" effect for the drawer, so it draws as many
//! cards as it is about. Cryptic Research 01043's draw of 3 is in
//! `cryptic_research.rs`.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, InvestigatorTarget};
use cards::impls::{
    abandoned_and_alone, amnesia, dark_memory, guts, holy_rosary, leather_coat, lucky,
    mob_enforcer, paranoia, the_necronomicon,
};
use cards::TEST_REGISTRIES;
use game_core::engine::{OptionTarget, Responder};
use game_core::event::Event;
use game_core::state::{GameStateBuilder, Investigator, InvestigatorId, LocationId, Status};
use game_core::test_support::{self, seat, BoardLookup as _, Seat, TestSession};
use game_core::{assert_event_count, assert_event_sequence, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const TEAMMATE: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);

/// `drawer` at `HERE`, on their open turn, has drawn `count` cards with one
/// effect.
fn drew(drawer: Seat, count: u8) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(test_support::location(HERE))
        .with_seat(drawer.at(HERE))
        .open_turn(INV)
        .session()
        .resolve(INV, &dsl::draw_cards(InvestigatorTarget::You, count))
}

fn hand_card(hand_index: u8) -> OptionTarget {
    hand_card_of(INV, hand_index)
}

fn hand_card_of(investigator: InvestigatorId, hand_index: u8) -> OptionTarget {
    OptionTarget::HandCard {
        investigator,
        hand_index,
    }
}

fn drawer(session: &TestSession) -> &Investigator {
    &session.state().investigators[&INV]
}

fn sorted(codes: &[CardCode]) -> Vec<CardCode> {
    let mut codes = codes.to_vec();
    codes.sort();
    codes
}

/// What the session's prompt offers: each option's label and anchor.
fn offered(session: &TestSession) -> Vec<(&str, Option<OptionTarget>)> {
    session
        .prompt()
        .options
        .iter()
        .map(|option| (option.label.as_str(), option.target.clone()))
        .collect()
}

/// Amnesia, Abandoned and Alone and Lucky! drawn into a hand of Guts, over a
/// discard pile of Leather Coat.
fn drew_amnesia_and_abandoned_and_alone() -> TestSession {
    drew(
        seat(1)
            .hand([guts::CODE])
            .discard([leather_coat::CODE])
            .deck([
                amnesia::CODE,
                abandoned_and_alone::CODE,
                lucky::CODE,
                holy_rosary::CODE,
            ]),
        3,
    )
}

/// Both weaknesses are offered on their hand cards, and nothing else is. The
/// prompt names neither: the other players read its text while the cards are
/// still hidden in hand.
#[test]
fn both_weaknesses_are_offered_on_their_hand_cards() {
    let session = drew_amnesia_and_abandoned_and_alone();

    assert_eq!(
        offered(&session),
        [
            ("Amnesia", Some(hand_card(1))),
            ("Abandoned and Alone", Some(hand_card(2))),
        ]
    );
    assert_eq!(
        session.prompt().prompt,
        "Choose which weakness to resolve next."
    );
    assert_no_event!(session.events(), Event::CardRevealed { .. });
}

/// Amnesia first finds Abandoned and Alone still in hand, so that is the card
/// kept, with no choice. Abandoned and Alone then removes the pile Amnesia
/// filled, Amnesia included.
#[test]
fn amnesia_first_keeps_the_waiting_abandoned_and_alone() {
    let session = drew_amnesia_and_abandoned_and_alone().pick(hand_card(1));

    session.assert_at_turn_menu(INV);
    let inv = drawer(&session);
    assert!(inv.hand.is_empty());
    assert_eq!(inv.discard, [abandoned_and_alone::CODE]);
    assert_eq!(
        sorted(&inv.removed_from_game),
        sorted(&[leather_coat::CODE, guts::CODE, lucky::CODE, amnesia::CODE])
    );
    assert_eq!(inv.horror(), 2);
    assert_event_sequence!(
        session.events(),
        Event::CardRevealed { code, .. } if *code == amnesia::CODE,
        Event::CardDiscarded { code, .. } if *code == amnesia::CODE,
        Event::CardRevealed { code, .. } if *code == abandoned_and_alone::CODE,
        Event::DiscardPileRemovedFromGame { .. },
    );
}

/// Abandoned and Alone first removes the old pile. Amnesia then finds no
/// weakness in hand, so the drawer chooses the card to keep and the others stay
/// in the discard pile.
#[test]
fn abandoned_and_alone_first_leaves_what_amnesia_discards_in_the_pile() {
    let session = drew_amnesia_and_abandoned_and_alone().pick(hand_card(2));

    assert_eq!(drawer(&session).removed_from_game, [leather_coat::CODE]);
    assert_eq!(
        offered(&session),
        [("Guts", Some(hand_card(0))), ("Lucky!", Some(hand_card(1)))]
    );
    let session = session.pick(hand_card(1));

    session.assert_at_turn_menu(INV);
    let inv = drawer(&session);
    assert_eq!(inv.hand, [lucky::CODE]);
    assert_eq!(
        inv.discard,
        [abandoned_and_alone::CODE, guts::CODE, amnesia::CODE]
    );
    assert_eq!(inv.removed_from_game, [leather_coat::CODE]);
}

/// The second investigator, 2 horror from defeat, has drawn Mob Enforcer and
/// Abandoned and Alone on the first's turn.
fn a_teammate_near_defeat_drew_the_enforcer() -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(test_support::location(HERE))
        .with_seat(seat(1).at(HERE))
        .with_seat(seat(2).at(HERE).harm(0, 6).deck([
            mob_enforcer::CODE,
            abandoned_and_alone::CODE,
            holy_rosary::CODE,
        ]))
        .open_turn(INV)
        .session()
        .resolve(TEAMMATE, &dsl::draw_cards(InvestigatorTarget::You, 2_u8))
}

/// The drawer is asked, though it is another investigator's turn. Mob Enforcer
/// first is in play before the horror defeats its bearer, and stays there.
#[test]
fn an_enemy_weakness_picked_first_is_in_play_when_its_bearer_is_defeated() {
    let session = a_teammate_near_defeat_drew_the_enforcer();

    assert_eq!(
        session.prompt().responder,
        Responder::Investigator(TEAMMATE)
    );
    assert_eq!(
        offered(&session),
        [
            ("Mob Enforcer", Some(hand_card_of(TEAMMATE, 0))),
            ("Abandoned and Alone", Some(hand_card_of(TEAMMATE, 1))),
        ]
    );
    let session = session.pick(hand_card_of(TEAMMATE, 0));

    assert_eq!(
        session.state().investigators[&TEAMMATE].status,
        Status::Defeated
    );
    assert!(session
        .state()
        .enemies
        .values()
        .any(|enemy| enemy.code == mob_enforcer::CODE));
}

/// Abandoned and Alone first defeats the drawer while Mob Enforcer waits in
/// their hand: it is removed from the game with their other cards, is never
/// revealed, and nothing more is asked.
#[test]
fn a_weakness_waiting_when_its_drawer_is_defeated_is_removed_from_the_game() {
    let session = a_teammate_near_defeat_drew_the_enforcer().pick(hand_card_of(TEAMMATE, 1));

    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&TEAMMATE];
    assert_eq!(inv.status, Status::Defeated);
    assert!(inv.removed_from_game.contains(&mob_enforcer::CODE));
    assert!(session.state().enemies.is_empty());
    assert_no_event!(
        session.events(),
        Event::CardRevealed { code, .. } if *code == mob_enforcer::CODE
    );
}

/// The Necronomicon has entered play with its printed 3 horror.
fn assert_the_necronomicon_entered_play(session: &TestSession) {
    let necronomicon = session.state().card_in_play(INV, the_necronomicon::CODE);
    assert_eq!(necronomicon.accumulated_horror, 3);
}

/// The Necronomicon is in the choice, although it is an asset, and picked
/// second it enters the threat area.
#[test]
fn an_asset_weakness_is_offered_beside_a_treachery() {
    let session = drew(
        seat(1)
            .resources(5)
            .deck([the_necronomicon::CODE, paranoia::CODE, holy_rosary::CODE]),
        2,
    );

    assert_eq!(
        offered(&session)
            .into_iter()
            .map(|(_, target)| target)
            .collect::<Vec<_>>(),
        [Some(hand_card(0)), Some(hand_card(1))]
    );
    let session = session.pick(hand_card(1));

    session.assert_at_turn_menu(INV);
    assert_the_necronomicon_entered_play(&session);
    let inv = drawer(&session);
    assert_eq!(inv.resources, 0);
    assert!(inv.hand.is_empty());
    assert_event_sequence!(
        session.events(),
        Event::ResourcesDiscarded { .. },
        Event::CardRevealed { code, .. } if *code == the_necronomicon::CODE,
        Event::CardEnteredThreatArea { code, .. } if *code == the_necronomicon::CODE,
    );
}

/// Dark Memory does nothing when drawn, so Amnesia is the only weakness
/// waiting: no order is asked, and Amnesia keeps Dark Memory.
#[test]
fn a_weakness_that_does_nothing_when_drawn_is_not_offered() {
    let session = drew(
        seat(1)
            .hand([guts::CODE])
            .deck([dark_memory::CODE, amnesia::CODE, holy_rosary::CODE]),
        2,
    );

    session.assert_at_turn_menu(INV);
    assert_eq!(drawer(&session).hand, [dark_memory::CODE]);
}

/// Amnesia, The Necronomicon and Paranoia drawn together, Amnesia picked first
/// and resting at its choice of which weakness to keep.
fn amnesia_over_the_necronomicon_and_paranoia() -> TestSession {
    drew(
        seat(1).resources(5).deck([
            amnesia::CODE,
            the_necronomicon::CODE,
            paranoia::CODE,
            holy_rosary::CODE,
        ]),
        3,
    )
    .pick(hand_card(0))
}

/// Whether both weaknesses that waited behind Amnesia have resolved.
fn assert_the_necronomicon_and_paranoia_resolved(session: &TestSession) {
    session.assert_at_turn_menu(INV);
    assert_the_necronomicon_entered_play(session);
    let inv = drawer(session);
    assert_eq!(inv.resources, 0, "Paranoia resolved");
    assert!(inv.hand.is_empty());
    assert_eq!(
        sorted(&inv.discard),
        sorted(&[amnesia::CODE, paranoia::CODE])
    );
}

/// Amnesia never cancels a waiting weakness: Paranoia, discarded by it, is
/// offered by name with no anchor and still resolves.
#[test]
fn a_waiting_treachery_amnesia_discards_still_resolves() {
    let session = amnesia_over_the_necronomicon_and_paranoia().pick(hand_card(0));

    assert!(drawer(&session).discard.contains(&paranoia::CODE));
    assert_eq!(
        session.offered_targets(),
        [Some(hand_card(0)), None],
        "The Necronomicon in hand, Paranoia in the discard pile"
    );
    let session = session.pick_unanchored("Paranoia");

    assert_the_necronomicon_and_paranoia_resolved(&session);
}

/// The same with the asset discarded: it enters play from the discard pile.
#[test]
fn a_waiting_asset_amnesia_discards_still_resolves() {
    let session = amnesia_over_the_necronomicon_and_paranoia().pick(hand_card(1));

    assert_eq!(session.offered_targets(), [None, Some(hand_card(0))]);
    let session = session.pick_unanchored("The Necronomicon");

    assert_the_necronomicon_and_paranoia_resolved(&session);
}

/// Paranoia, discarded by Amnesia and then removed from the game by Abandoned
/// and Alone, doesn't resolve. `glossary/Removed_from_Game.md`: a removed card
/// *"has no further interaction with the game in any manner for the duration of
/// its removal."*
#[test]
fn a_waiting_weakness_removed_from_the_game_does_not_resolve() {
    let session = drew(
        seat(1).resources(5).deck([
            amnesia::CODE,
            abandoned_and_alone::CODE,
            paranoia::CODE,
            holy_rosary::CODE,
        ]),
        3,
    )
    .pick(hand_card(0))
    // Amnesia keeps Abandoned and Alone.
    .pick(hand_card(0))
    // Which resolves next.
    .pick(hand_card(0));

    session.assert_at_turn_menu(INV);
    let inv = drawer(&session);
    assert_eq!(inv.resources, 5);
    assert!(inv.removed_from_game.contains(&paranoia::CODE));
    assert_no_event!(
        session.events(),
        Event::CardRevealed { code, .. } if *code == paranoia::CODE
    );
}

/// Two copies of Paranoia in the discard pile have nothing to tell them apart,
/// so they are one option, offered again until both have resolved.
#[test]
fn two_discarded_copies_are_one_option_and_both_resolve() {
    let session = drew(
        seat(1).deck([
            amnesia::CODE,
            abandoned_and_alone::CODE,
            paranoia::CODE,
            paranoia::CODE,
            holy_rosary::CODE,
        ]),
        4,
    )
    .pick(hand_card(0))
    // Amnesia keeps Abandoned and Alone.
    .pick(hand_card(0));

    let both = [
        ("Abandoned and Alone", Some(hand_card(0))),
        ("Paranoia", None),
    ];
    assert_eq!(offered(&session), both);
    let session = session.pick_unanchored("Paranoia");
    assert_eq!(offered(&session), both);
    let session = session.pick_unanchored("Paranoia");

    session.assert_at_turn_menu(INV);
    assert_event_count!(
        session.events(),
        1,
        Event::CardRevealed { code, .. } if *code == abandoned_and_alone::CODE
    );
    assert_eq!(drawer(&session).discard, [abandoned_and_alone::CODE]);
}

/// `glossary/Drawing_Cards.md`: *"upon completion of the entire draw takes one
/// horror."* So the horror is placed before the order is asked.
#[test]
fn the_empty_deck_horror_is_placed_before_the_order_is_asked() {
    let session = drew(
        seat(1).discard([paranoia::CODE, abandoned_and_alone::CODE]),
        2,
    );

    assert_eq!(
        session.offered_targets(),
        [Some(hand_card(0)), Some(hand_card(1))]
    );
    assert_eq!(drawer(&session).horror(), 1);
    assert_no_event!(session.events(), Event::CardRevealed { .. });
}
