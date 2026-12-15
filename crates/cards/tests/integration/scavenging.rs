//! Scavenging 01073 end-to-end against the real corpus.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01073):
//!
//! > [reaction] After you successfully investigate by 2 or more, exhaust
//! > Scavenging: Choose an [[Item]] card in your discard pile and add it to your
//! > hand.
//!
//! Rulings (<https://arkhamdb.com/card/01073>), the second:
//!
//! > Success is determined in Step 6 of the Skill Test Timing, and committed
//! > cards get discarded in Step 8, so you cannot use Scavenging to get back an
//! > ***Item*** card that you've just committed to the same investigation
//! > attempt.
//!
//! The Item is picked by its anchor, its position in the discard pile, and the
//! prompt names the whole pile as its area, like Scrying 01061's deck picks
//! (ADR 0011).
//!
//! Runs against `cards::TEST_REGISTRIES`.

use cards::impls::{flashlight, guts, knife, obscuring_fog, scavenging};
use cards::TEST_REGISTRIES;
use game_core::assert_event;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{OptionTarget, Responder};
use game_core::event::Event;
use game_core::state::{
    CardCode, CardInPlay, CardInstanceId, ChaosBag, ChaosToken, DiscardIndex, GameStateBuilder,
    InvestigatorId, LocationId, Owner, SkillKind,
};
use game_core::test_support::{location, seat, BoardLookup as _, Seat, TestSession};

// `flashlight::CODE`: Items: Flashlight (an `[intellect]` icon, so it can be committed to an
// investigation) and Knife.
// `guts::CODE`: Not an Item.
// `obscuring_fog::CODE`: *"Attached location gets +2 shroud. **Forced** - After attached location is
// successfully investigated: Discard Obscuring Fog."*

const INV: InvestigatorId = InvestigatorId(1);
/// A second investigator, at the same location.
const OTHER: InvestigatorId = InvestigatorId(2);
/// A shroud-2 Study with 1 clue.
const HERE: LocationId = LocationId(10);

/// Investigator 1 at `HERE` with Scavenging in play, intellect `intellect`,
/// and `discard` as their discard pile, bottom first.
fn scavenger(intellect: i8, discard: &[&str]) -> Seat {
    seat(1)
        .at(HERE)
        .skill(SkillKind::Intellect, intellect)
        .in_play([scavenging::CODE])
        .discard(discard.iter().copied())
}

fn board(investigator: Seat) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(investigator)
        .with_location(location(HERE).clues(1))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}

fn investigate(session: TestSession, commit: &[&str]) -> TestSession {
    session
        .take(&TurnAction::Investigate { investigator: INV })
        .commit(commit)
}

/// The card `index` cards above the bottom of the scavenger's discard pile.
fn discarded(index: u8) -> OptionTarget {
    OptionTarget::DiscardCard {
        investigator: INV,
        index: DiscardIndex(index),
    }
}

fn codes(cards: &[&str]) -> Vec<CardCode> {
    cards.iter().map(|c| CardCode::new(*c)).collect()
}

fn exhausted(session: &TestSession) -> bool {
    let scavenging = session.state().in_play(INV, scavenging::CODE);
    session.state().investigators[&INV]
        .cards_in_play
        .iter()
        .find(|c| c.instance_id == scavenging)
        .expect("Scavenging in play")
        .exhausted
}

#[test]
fn succeeding_by_two_offers_scavenging_and_takes_the_chosen_item_to_hand() {
    // Intellect 4 against shroud 2: succeeded by 2.
    let session = board(scavenger(4, &[flashlight::CODE, guts::CODE, knife::CODE]));
    let scavenging = session.state().card(INV, scavenging::CODE);

    let window = investigate(session, &[]);
    assert_eq!(window.offered_at(&scavenging), 1, "{:?}", window.prompt());

    let choice = window.pick(scavenging);
    assert!(exhausted(&choice), "exhausting Scavenging is its cost");
    assert_eq!(
        choice.offered_labels(),
        ["Flashlight", "Knife"],
        "only the Items in the discard pile are offered",
    );
    assert_eq!(
        choice.offered_targets(),
        [Some(discarded(0)), Some(discarded(2))],
        "each Item is anchored by its position in the pile",
    );
    assert_eq!(
        choice.prompt().target,
        Some(OptionTarget::DiscardPile(INV)),
        "the choice is made among the whole pile",
    );
    assert_eq!(choice.prompt().responder, Responder::Investigator(INV));

    let done = choice.pick(discarded(2));
    done.assert_at_turn_menu(INV);
    let inv = &done.state().investigators[&INV];
    assert!(
        inv.hand.contains(&CardCode::new(knife::CODE)),
        "Knife to hand"
    );
    assert_eq!(inv.discard, codes(&[flashlight::CODE, guts::CODE]));
    assert_event!(
        done.events(),
        Event::CardAddedToHandFromDiscard { investigator, code }
            if *investigator == INV && code.as_str() == knife::CODE
    );
}

#[test]
fn succeeding_by_one_does_not_offer_scavenging() {
    // Intellect 3 against shroud 2: succeeded by 1.
    let done = investigate(board(scavenger(3, &[flashlight::CODE])), &[]);
    done.assert_at_turn_menu(INV);
    assert_eq!(
        done.state().investigators[&INV].discard,
        codes(&[flashlight::CODE])
    );
}

/// *"After you successfully **investigate** by 2 or more"*: an intellect test
/// that is not an investigation, succeeded by 2, does not offer it.
#[test]
fn a_test_that_is_not_an_investigation_does_not_offer_scavenging() {
    let done = board(scavenger(4, &[flashlight::CODE]))
        .test_skill(INV, SkillKind::Intellect, 2)
        .commit(&[]);
    done.assert_at_turn_menu(INV);
    assert_event!(done.events(), Event::SkillTestSucceeded { margin: 2, .. });
    assert_eq!(
        done.state().investigators[&INV].discard,
        codes(&[flashlight::CODE])
    );
}

#[test]
fn scavenging_is_not_offered_with_no_item_in_the_discard_pile() {
    let done = investigate(board(scavenger(4, &[guts::CODE])), &[]);
    done.assert_at_turn_menu(INV);
    let scavenging = done.state().in_play(INV, scavenging::CODE);
    assert!(!exhausted(&done), "{scavenging:?} was never used");
}

#[test]
fn an_item_committed_to_the_same_investigation_cannot_be_fetched() {
    // Intellect 3 + Flashlight's [intellect] icon = 4 against shroud 2:
    // succeeded by 2. The committed Flashlight is still in limbo at ST.6, so
    // the only Item in the discard pile is the Knife, which is taken without a
    // choice.
    let session = board(scavenger(3, &[knife::CODE]).hand([flashlight::CODE]));
    let scavenging = session.state().card(INV, scavenging::CODE);

    let window = investigate(session, &[flashlight::CODE]);
    let done = window.pick(scavenging);
    done.assert_at_turn_menu(INV);
    let inv = &done.state().investigators[&INV];
    assert_eq!(
        inv.hand,
        codes(&[knife::CODE]),
        "the Knife, not the Flashlight"
    );
    assert_eq!(
        inv.discard,
        codes(&[flashlight::CODE]),
        "the committed Flashlight is discarded at ST.8, after Scavenging resolved",
    );
}

#[test]
fn only_a_committed_item_leaves_scavenging_unoffered() {
    // The committed Flashlight is the only Item, and it isn't in the discard
    // pile yet when the after cell opens.
    let session = board(scavenger(3, &[guts::CODE]).hand([flashlight::CODE]));
    let done = investigate(session, &[flashlight::CODE]);
    done.assert_at_turn_menu(INV);
    assert_eq!(
        done.state().investigators[&INV].discard,
        codes(&[guts::CODE, flashlight::CODE])
    );
}

/// *"After **you** successfully investigate by 2 or more"*: another
/// investigator's success by 2 does not offer it, with an Item in its
/// controller's discard pile.
#[test]
fn another_investigators_success_does_not_offer_scavenging() {
    let done = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(scavenger(3, &[flashlight::CODE]))
        .with_seat(seat(2).at(HERE).skill(SkillKind::Intellect, 4))
        .with_location(location(HERE).clues(1))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(OTHER)
        .session()
        .take(&TurnAction::Investigate {
            investigator: OTHER,
        })
        .commit(&[]);

    done.assert_at_turn_menu(OTHER);
    assert_event!(done.events(), Event::SkillTestSucceeded { margin: 2, .. });
    assert_eq!(
        done.state().investigators[&INV].discard,
        codes(&[flashlight::CODE])
    );
}

/// *"**After** you successfully investigate"* shares its moment with Obscuring
/// Fog's Forced, which resolves first. Intellect 6 against shroud 2 + 2
/// succeeds by 2, and the Fog is already discarded when Scavenging is offered.
#[test]
fn scavenging_is_offered_after_obscuring_fogs_forced_discard() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(scavenger(6, &[flashlight::CODE]))
        .with_location(location(HERE).clues(1).attachments([CardInPlay::enter_play(
            CardCode::new(obscuring_fog::CODE),
            // A seat cannot attach a card to a location, so its id is named
            // here; seated cards are minted past it.
            CardInstanceId(2),
            Owner::EncounterDeck,
        )]))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session();
    let scavenging = session.state().card(INV, scavenging::CODE);

    let window = investigate(session, &[]);
    assert_eq!(window.offered_at(&scavenging), 1, "{:?}", window.prompt());
    assert!(window.state().locations[&HERE].attachments.is_empty());
    assert_eq!(
        window.state().encounter_discard,
        codes(&[obscuring_fog::CODE])
    );
}
