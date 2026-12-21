//! Wendy's Amulet 01014 end to end against the real card registry.
//!
//! Card text (verbatim, `data/arkhamdb-snapshot/pack/core/core.json`):
//!
//! > Wendy Adams deck only.
//! > You may play the topmost event in your discard pile as if it were in your hand.
//! > <b>Forced</b> - After you play an event or discard an event from play: Place it on the bottom of your deck instead of in your discard pile.
//!
//! Rulings (<https://arkhamdb.com/card/01014>):
//!
//! > If your deck is empty, and Wendy’s Amulet would have you place an event
//! > “on the bottom of your deck,” that event becomes your new deck.
//!
//! > 'Play' and 'Commit' are two different game terms. Wendy's Amulet allows
//! > you to 'play' the topmost event card in your discard pile, but it does not
//! > allow you to 'commit' it to a skill test.
//!
//! The redirect is tested at both of its sites: a played event's step-4
//! placement, and an event leaving play (Barricade 01038, which stays in play
//! attached to a location). The play permission is tested from the turn menu
//! and from a reaction window ("Look what I found!" 01079), each option
//! anchored on Wendy's discard pile.
//!
//! Runs against `cards::TEST_REGISTRIES`.

use card_dsl::card_data::CardCode;
use cards::impls::{
    barricade, dark_memory, emergency_cache, guts, heirloom_of_hyperborea, look_what_i_found,
    rabbits_foot, wendys_amulet, whats_going_on,
};
use cards::TEST_REGISTRIES;
use game_core::action::{Action, InputResponse, PlayerAction};
use game_core::engine::enumerate::{self, PlaySource, TurnAction};
use game_core::engine::{OptionId, OptionTarget};
use game_core::event::Event;
use game_core::state::{
    ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{enemy, location, seat, BoardLookup as _, Seat, TestSession};
use game_core::{assert_event, assert_event_sequence, assert_no_event};

// Emergency Cache 01088: Event. `Supply.` Gain 3 resources.
// Dark Memory 01013: Event. `Spell.` Places 1 doom on the current agenda.
// Barricade 01038: an event that stays in play, attached to the location.
// Guts 01089: deck filler, and a non-event discard card.
// "Look what I found!" 01079: Fast event. *"Play after you fail a skill test
// by 2 or less while investigating."* Two intellect icons, so it could be
// committed if a discard-pile card could be.

const INV: InvestigatorId = InvestigatorId(1);
const INV2: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const THERE: LocationId = LocationId(11);
const ATTACKER: EnemyId = EnemyId(7);

/// `investigator`'s open turn at `HERE`, solo, with The Gathering's first
/// agenda current (Dark Memory places its doom there).
fn board(investigator: Seat) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(investigator)
        .open_turn(INV)
        .with_agenda_deck([whats_going_on::CODE])
        .session()
}

fn codes(codes: &[CardCode]) -> Vec<CardCode> {
    codes.to_vec()
}

#[test]
fn a_played_event_goes_to_the_bottom_of_the_deck() {
    let s = board(
        seat(1)
            .at(HERE)
            .in_play([wendys_amulet::CODE])
            .hand([emergency_cache::CODE])
            .deck([guts::CODE]),
    )
    .play(INV, emergency_cache::CODE);

    s.assert_at_turn_menu(INV);
    let inv = &s.state().investigators[&INV];
    assert_eq!(
        inv.deck,
        codes(&[guts::CODE, emergency_cache::CODE]),
        "placed on the bottom"
    );
    assert!(inv.discard.is_empty(), "instead of in the discard pile");
    assert_event!(
        s.events(),
        Event::CardPlacedOnBottomOfDeck { investigator: INV, code } if code == &emergency_cache::CODE
    );
    assert_no_event!(s.events(), Event::CardDiscarded { .. });
    assert_event!(s.events(), Event::PlayCommenced { .. });
}

#[test]
fn into_an_empty_deck_the_event_becomes_the_deck() {
    let s = board(
        seat(1)
            .at(HERE)
            .in_play([wendys_amulet::CODE])
            .hand([emergency_cache::CODE]),
    )
    .play(INV, emergency_cache::CODE);

    s.assert_at_turn_menu(INV);
    let inv = &s.state().investigators[&INV];
    assert_eq!(inv.deck, codes(&[emergency_cache::CODE]));
    assert!(inv.discard.is_empty());
}

#[test]
fn without_the_amulet_a_played_event_is_discarded() {
    let s = board(
        seat(1)
            .at(HERE)
            .hand([emergency_cache::CODE])
            .deck([guts::CODE]),
    )
    .play(INV, emergency_cache::CODE);

    s.assert_at_turn_menu(INV);
    let inv = &s.state().investigators[&INV];
    assert_eq!(inv.deck, codes(&[guts::CODE]));
    assert_eq!(inv.discard, codes(&[emergency_cache::CODE]));
    assert_no_event!(s.events(), Event::CardPlacedOnBottomOfDeck { .. });
}

/// *"After **you** play"*, and *"**your** deck"*: another investigator's
/// Amulet does not reach investigator 1's event.
#[test]
fn another_investigators_amulet_does_not_redirect_your_event() {
    let s = TestSession::new(
        GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_location(location(HERE))
            .with_seat(seat(1).at(HERE).hand([emergency_cache::CODE]))
            .with_seat(seat(2).at(HERE).in_play([wendys_amulet::CODE]))
            .open_turn(INV)
            .build(),
        TEST_REGISTRIES,
    )
    .play(INV, emergency_cache::CODE);

    s.assert_at_turn_menu(INV);
    assert_eq!(
        s.state().investigators[&INV].discard,
        codes(&[emergency_cache::CODE])
    );
    assert!(s.state().investigators[&INV2].deck.is_empty());
}

/// Official FAQ: *"An effect that triggers “after you play” an event but does
/// not modify where the event goes (such as Heirloom of Hyberborea’s ability)
/// would naturally trigger just after step 4."* — so Heirloom's window opens
/// with Dark Memory already on the bottom of the deck, and its draw takes the
/// top card.
#[test]
fn an_after_you_play_reaction_still_fires_after_placement() {
    let s = board(
        seat(1)
            .at(HERE)
            .in_play([wendys_amulet::CODE, heirloom_of_hyperborea::CODE])
            .hand([dark_memory::CODE])
            .resources(5)
            .deck([guts::CODE]),
    )
    .play(INV, dark_memory::CODE);

    let heirloom = s.state().card(INV, heirloom_of_hyperborea::CODE);
    assert_eq!(s.offered_at(&heirloom), 1, "Heirloom is offered");
    assert_eq!(
        s.state().investigators[&INV].deck,
        codes(&[guts::CODE, dark_memory::CODE]),
        "Dark Memory is already on the bottom when the window opens",
    );

    let s = s.pick(heirloom);
    s.assert_at_turn_menu(INV);
    let inv = &s.state().investigators[&INV];
    assert_eq!(inv.hand, codes(&[guts::CODE]), "Heirloom drew the top card");
    assert_eq!(inv.deck, codes(&[dark_memory::CODE]));
}

/// The from-play arm with a printed card: Barricade stays in play attached to
/// the location, and its own Forced discards it when an investigator leaves.
/// Barricade is a Seeker card Wendy cannot take; a test board is not
/// deckbuilding-validated.
#[test]
fn an_event_discarded_from_play_goes_to_the_bottom_of_the_deck() {
    let s = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).connections([THERE]))
        .with_location(location(THERE).connections([HERE]))
        .with_seat(
            seat(1)
                .at(HERE)
                .in_play([wendys_amulet::CODE])
                .hand([barricade::CODE])
                .deck([guts::CODE]),
        )
        .open_turn(INV)
        .session()
        .play(INV, barricade::CODE);
    s.assert_at_turn_menu(INV);
    assert_eq!(
        s.state().investigators[&INV].deck,
        codes(&[guts::CODE]),
        "an attached event is not placed by its play",
    );

    let s = s.take(&TurnAction::Move {
        investigator: INV,
        destination: THERE,
    });

    s.assert_at_turn_menu(INV);
    let inv = &s.state().investigators[&INV];
    assert_eq!(inv.deck, codes(&[guts::CODE, barricade::CODE]));
    assert!(inv.discard.is_empty());
    assert!(s.state().locations[&HERE].attachments.is_empty());
    assert_event!(
        s.events(),
        Event::CardPlacedOnBottomOfDeck { investigator: INV, code } if code == &barricade::CODE
    );
    assert_no_event!(s.events(), Event::CardDiscarded { .. });
}

// --- Playing the topmost event in the discard pile -----------------------

/// The labels of the options anchored on `target`.
fn labels_at(s: &TestSession, target: &OptionTarget) -> Vec<String> {
    s.prompt()
        .options
        .iter()
        .filter(|o| o.target.as_ref() == Some(target))
        .map(|o| o.label.clone())
        .collect()
}

/// The labels of the options anchored on Wendy's discard pile.
fn labels_at_discard_pile(s: &TestSession) -> Vec<String> {
    labels_at(s, &OptionTarget::DiscardPile(INV))
}

#[test]
fn in_her_turn_she_plays_the_top_event_of_her_discard_pile() {
    let s = board(
        seat(1)
            .at(HERE)
            .in_play([wendys_amulet::CODE])
            .discard([guts::CODE, emergency_cache::CODE])
            .deck([guts::CODE]),
    );
    assert_eq!(
        labels_at_discard_pile(&s),
        ["Play Emergency Cache (Wendy's Amulet)"],
        "offered on her discard pile, naming the event and the Amulet",
    );
    assert!(
        labels_at(&s, &s.state().card(INV, wendys_amulet::CODE)).is_empty(),
        "the Amulet itself offers no play: {:?}",
        s.prompt(),
    );
    let (resources, actions) = {
        let inv = &s.state().investigators[&INV];
        (inv.resources, inv.actions_remaining)
    };

    let permission = s.state().in_play(INV, wendys_amulet::CODE);
    let s = s.take(&TurnAction::PlayCard {
        investigator: INV,
        source: PlaySource::TopOfDiscardPile { permission },
    });

    s.assert_at_turn_menu(INV);
    let inv = &s.state().investigators[&INV];
    assert_eq!(inv.resources, resources + 3, "Emergency Cache resolved");
    assert_eq!(
        inv.discard,
        codes(&[guts::CODE]),
        "it left the discard pile"
    );
    assert_eq!(
        inv.deck,
        codes(&[guts::CODE, emergency_cache::CODE]),
        "and the Forced placed it on the bottom of the deck",
    );
    assert_eq!(
        inv.actions_remaining,
        actions - 1,
        "a play from the menu is an action"
    );
    assert_event!(
        s.events(),
        Event::PlayCommenced { investigator: INV, code } if code == &emergency_cache::CODE
    );
}

/// A play from the discard pile is a play like one from hand, so a non-Fast
/// event played while engaged with a ready enemy provokes an attack of
/// opportunity, before the event resolves (`glossary/Attack_of_Opportunity.md`:
/// *"An attack of opportunity is made immediately after all costs of initiating
/// the action that provoked the attack have been paid, but before the
/// application of that action's effect upon the game state."*).
#[test]
fn playing_from_the_discard_pile_while_engaged_provokes_an_attack_of_opportunity() {
    let s = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(
            seat(1)
                .at(HERE)
                .in_play([wendys_amulet::CODE])
                .discard([emergency_cache::CODE])
                .deck([guts::CODE]),
        )
        .open_turn(INV)
        .with_enemy(
            enemy(ATTACKER)
                .attack_damage(1)
                .attack_horror(0)
                .engaged_with(INV),
        )
        .session();
    let resources = s.state().investigators[&INV].resources;

    let permission = s.state().in_play(INV, wendys_amulet::CODE);
    let s = s.take(&TurnAction::PlayCard {
        investigator: INV,
        source: PlaySource::TopOfDiscardPile { permission },
    });

    s.assert_at_turn_menu(INV);
    let inv = &s.state().investigators[&INV];
    assert_eq!(inv.damage(), 1, "the engaged enemy attacked");
    assert_eq!(inv.resources, resources + 3, "Emergency Cache resolved");
    assert_event_sequence!(
        s.events(),
        Event::DamagePlacedOnInvestigator {
            investigator: INV,
            amount: 1
        },
        Event::ResourcesGained {
            investigator: INV,
            amount: 3
        },
    );
}

#[test]
fn a_non_event_top_card_is_not_offered() {
    // Emergency Cache is an event, but it is below the top.
    let s = board(
        seat(1)
            .at(HERE)
            .in_play([wendys_amulet::CODE])
            .discard([emergency_cache::CODE, guts::CODE]),
    );
    assert!(labels_at_discard_pile(&s).is_empty(), "{:?}", s.prompt());
}

#[test]
fn without_the_amulet_the_discard_pile_offers_nothing() {
    let s = board(seat(1).at(HERE).discard([emergency_cache::CODE]));
    let legal = enumerate::legal_actions(s.state(), TEST_REGISTRIES.cards);
    assert!(
        !legal.iter().any(|action| matches!(
            action,
            TurnAction::PlayCard {
                source: PlaySource::TopOfDiscardPile { .. },
                ..
            }
        )),
        "{legal:?}",
    );
}

/// `investigator`'s open turn at a shroud-4 location holding 3 clues, with a
/// lone `Numeric(0)` in the bag: at intellect 2, an Investigate fails by 2.
fn failed_investigation_board(investigator: Seat) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(investigator)
        .with_location(location(HERE).shroud(4).clues(3))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}

#[test]
fn look_what_i_found_on_top_of_the_discard_pile_is_offered_in_its_window() {
    let s = failed_investigation_board(
        seat(1)
            .at(HERE)
            .skill(SkillKind::Intellect, 2)
            .resources(5)
            .in_play([wendys_amulet::CODE])
            .discard([look_what_i_found::CODE]),
    )
    .take(&TurnAction::Investigate { investigator: INV })
    .commit(&[]);
    assert_eq!(
        labels_at_discard_pile(&s),
        ["Play \"Look what I found!\" (Wendy's Amulet)"],
    );

    let s = s.pick(OptionTarget::DiscardPile(INV));

    s.assert_at_turn_menu(INV);
    let inv = &s.state().investigators[&INV];
    assert_eq!(inv.clues, 2, "discovered 2 clues");
    assert_eq!(inv.resources, 3, "its cost of 2 was paid");
    assert!(inv.discard.is_empty());
    assert_eq!(
        inv.deck,
        codes(&[look_what_i_found::CODE]),
        "then went to the deck"
    );
}

/// With an empty deck the played event becomes the deck, so Rabbit's Foot 01075
/// redraws it, and that same reaction window offers it again.
#[test]
fn look_what_i_found_redrawn_with_rabbits_foot_is_played_twice_in_one_window() {
    let in_hand = OptionTarget::HandCardByCode {
        investigator: INV,
        code: look_what_i_found::CODE,
    };
    let window = failed_investigation_board(
        seat(1)
            .at(HERE)
            .skill(SkillKind::Intellect, 2)
            .resources(5)
            .in_play([wendys_amulet::CODE, rabbits_foot::CODE])
            .hand([look_what_i_found::CODE]),
    )
    .take(&TurnAction::Investigate { investigator: INV })
    .commit(&[]);
    let foot = window.state().card(INV, rabbits_foot::CODE);

    let played = window.pick(in_hand.clone());
    assert_eq!(
        played.state().investigators[&INV].deck,
        codes(&[look_what_i_found::CODE]),
        "the event became the deck",
    );
    assert_eq!(played.offered_at(&in_hand), 0, "{:?}", played.prompt());

    let redrawn = played.pick(foot);
    assert_eq!(redrawn.offered_at(&in_hand), 1, "{:?}", redrawn.prompt());

    let done = redrawn.pick(in_hand);
    done.assert_at_turn_menu(INV);
    let inv = &done.state().investigators[&INV];
    assert_eq!(inv.clues, 3, "2 clues, then the last one");
    assert_eq!(inv.resources, 1, "5 less two costs of 2");
}

/// Playing the topmost event uncovers the next, which is then the topmost and
/// joins the window.
#[test]
fn an_event_uncovered_on_the_discard_pile_joins_the_window() {
    let window = failed_investigation_board(
        seat(1)
            .at(HERE)
            .skill(SkillKind::Intellect, 2)
            .resources(5)
            .in_play([wendys_amulet::CODE])
            .discard([look_what_i_found::CODE, look_what_i_found::CODE]),
    )
    .take(&TurnAction::Investigate { investigator: INV })
    .commit(&[]);
    let pile = OptionTarget::DiscardPile(INV);
    assert_eq!(window.offered_at(&pile), 1, "only the topmost");

    let first = window.pick(pile.clone());
    assert_eq!(first.offered_at(&pile), 1, "{:?}", first.prompt());

    let done = first.pick(pile);
    done.assert_at_turn_menu(INV);
    let inv = &done.state().investigators[&INV];
    assert_eq!(inv.clues, 3, "2 clues, then the last one");
    assert_eq!(inv.resources, 1, "5 less two costs of 2");
    assert!(inv.discard.is_empty());
}

#[test]
fn a_discard_pile_card_cannot_be_committed() {
    // The commit window's choices are hand positions: with an empty hand there
    // is no position for "Look what I found!" to be chosen at.
    let s = board(
        seat(1)
            .at(HERE)
            .in_play([wendys_amulet::CODE])
            .discard([look_what_i_found::CODE]),
    )
    .test_skill(INV, SkillKind::Intellect, 2);

    s.assert_rejects(|s| {
        s.apply(Action::Player(PlayerAction::ResolveInput {
            investigator: INV,
            response: InputResponse::PickMultiple {
                selected: vec![OptionId(0)],
            },
        }))
    });
}
