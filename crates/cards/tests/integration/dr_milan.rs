//! Integration: Dr. Milan Christopher 01033 and his taboo version 01033-t1
//! end-to-end against the real `cards::REGISTRY` — the +1 intellect constant
//! ability and the after-successful-investigate reaction — and that he is
//! unique across the two.
//!
//! Taboo text (`data/arkhamdb-snapshot/taboos.json`, list 010):
//!
//! > This card's \[reaction\] ability now reads: "After you successfully
//! > investigate, exhaust Dr. Milan Christopher..."
//!
//! Runs against `cards::TEST_REGISTRIES`.

use card_dsl::card_data::CardCode;
use cards::impls::{dr_milan_christopher, dr_milan_christopher_t1, obscuring_fog};
use cards::TEST_REGISTRIES;
use game_core::assert_event;
use game_core::engine::enumerate::{self, PlaySource, TurnAction};
use game_core::engine::OptionTarget;
use game_core::event::Event;
use game_core::state::{
    CardInPlay, CardInstanceId, ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, LocationId,
    Owner, SkillKind,
};
use game_core::test_support::{self, seat, BoardLookup as _, Share, StagedLocation, TestSession};

const INV: InvestigatorId = InvestigatorId(1);
/// A second investigator, at the same location.
const OTHER: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
/// Obscuring Fog's instance, attached to the Study. A seat cannot attach a
/// card to a location, so its id is named here; seated cards are minted past
/// it.
const FOG_ID: CardInstanceId = CardInstanceId(2);

/// The investigator's turn at a 1-clue Study of shroud 2 (`study` adds to
/// it), with base intellect `intellect`, Dr. Milan in play, and a
/// `Numeric(0)` bag.
fn board(intellect: i8, study: impl FnOnce(StagedLocation) -> StagedLocation) -> TestSession {
    board_with(dr_milan_christopher::CODE, intellect, study)
}

/// [`board`], with `dr_milan`, one of his versions, in play.
fn board_with(
    dr_milan: CardCode,
    intellect: i8,
    study: impl FnOnce(StagedLocation) -> StagedLocation,
) -> TestSession {
    // shroud 2 by default
    let loc = study(test_support::location(HERE).clues(1));
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .at(HERE)
                .skill(SkillKind::Intellect, intellect)
                .in_play([dr_milan]),
        )
        .with_location(loc)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}

/// Investigate and commit nothing; the session rests at the after-investigate
/// reaction window, which offers Dr. Milan.
fn investigate_to_dr_milans_window(session: TestSession) -> (TestSession, OptionTarget) {
    investigate_to_the_window_of(dr_milan_christopher::CODE, session)
}

/// [`investigate_to_dr_milans_window`], of the version `dr_milan`.
fn investigate_to_the_window_of(
    dr_milan: CardCode,
    session: TestSession,
) -> (TestSession, OptionTarget) {
    let dr_milan = session.state().card(INV, dr_milan);
    let window = session
        .take(&TurnAction::Investigate { investigator: INV })
        .commit(&[]);
    assert_eq!(
        window.offered_at(&dr_milan),
        1,
        "the investigate should succeed and open Dr. Milan's window, got {:?}",
        window.prompt(),
    );
    (window, dr_milan)
}

/// Board: **base intellect 1**. Without Dr. Milan's +1 intellect the
/// Investigate (1 vs 2) would fail; with it (2 vs 2) it succeeds — so the
/// constant ability is load-bearing here.
#[test]
fn dr_milan_plus_one_intellect_succeeds_then_reaction_gains_resource() {
    let session = board(1, |loc| loc);
    let resources_before = session.state().investigators[&INV].resources;

    // Investigate → commit nothing → intellect 1 + Dr. Milan's +1 = 2 ≥ shroud
    // 2 → success → after-investigate window suspends, before the clue. The
    // Official FAQ (`data/official-faq/Frequently_Asked_Questions.md`): "Dr. Milan
    // Christopher’s ability is a reaction to succeeding at a skill test, and
    // therefore is triggered and resolved during step 6, after success is
    // determined. During step 7, the game result of the investigation
    // (discovering 1 clue), …".
    let (window, dr_milan) = investigate_to_dr_milans_window(session);
    assert_event!(window.events(), Event::SkillTestSucceeded { margin: 0, .. });
    assert_eq!(
        window.state().locations[&HERE].clues,
        1,
        "the clue is discovered at ST.7, after his reaction"
    );

    // Fire the reaction → gain 1 resource → clue discovered → back to the turn
    // menu.
    let resumed = window.pick(dr_milan);
    resumed.assert_at_turn_menu(INV);
    assert_eq!(resumed.state().locations[&HERE].clues, 0, "clue discovered");
    assert_eq!(
        resumed.state().investigators[&INV].resources,
        resources_before + 1,
        "Dr. Milan's reaction gained a resource",
    );
}

#[test]
fn obscuring_fog_forced_discard_precedes_dr_milan_reaction_window() {
    // Forced before reaction: the "after you successfully investigate"
    // timing point fires Obscuring Fog 01168's *forced* discard before Dr.
    // Milan 01033's *reaction* window opens (RR p.2). Observable: at the
    // moment the reaction window suspends, Obscuring Fog is already gone.
    //
    // Effective shroud is 2 (printed) + 2 (Obscuring Fog) = 4. Intellect 4 +
    // Dr. Milan's +1 = 5 ≥ 4 → success with a Numeric(0) draw.
    let session = board(4, |loc| {
        loc.attachments([CardInPlay::enter_play(
            obscuring_fog::CODE,
            FOG_ID,
            Owner::EncounterDeck,
        )])
    });

    // Investigate → commit nothing → success; Dr. Milan's reaction window is
    // open (suspended)...
    let (window, dr_milan) = investigate_to_dr_milans_window(session);
    // ...and Obscuring Fog's forced discard has ALREADY run (forced-before-
    // reaction): the attachment is gone and the card is in the encounter
    // discard, all before the reaction is resolved.
    assert!(
        window.state().locations[&HERE].attachments.is_empty(),
        "Obscuring Fog's forced discard must precede Dr. Milan's reaction window",
    );
    assert!(
        window
            .state()
            .encounter_discard
            .contains(&obscuring_fog::CODE),
        "Obscuring Fog discarded to the encounter discard before the reaction",
    );

    // Fire Dr. Milan's reaction → back to the turn menu.
    let resumed = window.pick(dr_milan);
    resumed.assert_at_turn_menu(INV);
    assert_eq!(resumed.state().locations[&HERE].clues, 0, "clue discovered");
}

/// *"After you successfully **investigate**"*: a successful intellect test that
/// is not an investigation does not offer him.
#[test]
fn a_successful_test_that_is_not_an_investigation_does_not_offer_his_reaction() {
    let session = board(3, |loc| loc)
        .test_skill(INV, SkillKind::Intellect, 2)
        .commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_event!(session.events(), Event::SkillTestSucceeded { .. });
    assert_eq!(session.state().investigators[&INV].resources, 5);
}

/// `OTHER`, with intellect `intellect`, investigates the shroud-2 Study beside
/// `INV`, who controls Dr. Milan. The session is back at `OTHER`'s turn menu, so
/// Dr. Milan was not offered.
fn another_investigates(intellect: i8) -> TestSession {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).at(HERE).in_play([dr_milan_christopher::CODE]))
        .with_seat(seat(2).at(HERE).skill(SkillKind::Intellect, intellect))
        .with_location(test_support::location(HERE).clues(1))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(OTHER)
        .session()
        .take(&TurnAction::Investigate {
            investigator: OTHER,
        })
        .commit(&[]);
    session.assert_at_turn_menu(OTHER);
    session
}

/// *"You get +1 \[intellect\]."*: "you" is his controller. Another
/// investigator's intellect 1 against shroud 2 fails by 1.
#[test]
fn another_investigator_at_the_location_gets_no_intellect() {
    let session = another_investigates(1);
    assert_event!(session.events(), Event::SkillTestFailed { by: 1, .. });
}

/// *"After **you** successfully investigate"*: another investigator's success
/// does not offer him, and his controller gains nothing.
#[test]
fn another_investigators_success_does_not_offer_his_reaction() {
    let session = another_investigates(3);
    assert_event!(session.events(), Event::SkillTestSucceeded { .. });
    assert_eq!(session.state().investigators[&INV].resources, 5);
}

/// Whether `OTHER` is offered the Dr. Milan in their hand, on their turn.
fn other_is_offered_dr_milan(session: &TestSession) -> bool {
    enumerate::legal_actions(session.state(), TEST_REGISTRIES.cards).contains(
        &TurnAction::PlayCard {
            investigator: OTHER,
            source: PlaySource::Hand(0),
        },
    )
}

/// `INV` with `in_play` in play, and `OTHER`, on their turn, with `in_hand` in
/// hand and the resources to play him.
fn one_in_play_and_one_in_hand(in_play: CardCode, in_hand: CardCode) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).at(HERE).in_play([in_play]))
        .with_seat(seat(2).at(HERE).hand([in_hand]).resources(4))
        .with_location(test_support::location(HERE))
        .open_turn(OTHER)
        .session()
}

/// Dr. Milan is unique, and `glossary/Unique.md` counts the whole table:
/// *"There can be no more than one instance of each unique card, by title, in
/// play at any given time."* Another investigator isn't offered theirs while
/// `INV` has him in play, and is once he has been defeated.
#[test]
fn another_investigators_dr_milan_is_offered_only_once_the_first_has_left_play() {
    let session =
        one_in_play_and_one_in_hand(dr_milan_christopher::CODE, dr_milan_christopher::CODE);
    assert!(!other_is_offered_dr_milan(&session));

    let first = session.state().card(INV, dr_milan_christopher::CODE);
    let session = session
        .take_damage(INV, 1)
        .assign([(first, Share::damage(1))]);
    assert!(other_is_offered_dr_milan(&session));
}

/// *"by title"*: a printed Dr. Milan and the taboo version are one title, so
/// either in play stops the other.
#[test]
fn a_printed_dr_milan_and_a_taboo_one_are_not_in_play_together() {
    const PRINTED: CardCode = dr_milan_christopher::CODE;
    const TABOO: CardCode = dr_milan_christopher_t1::CODE;
    for (in_play, in_hand) in [(PRINTED, TABOO), (TABOO, PRINTED)] {
        let session = one_in_play_and_one_in_hand(in_play.clone(), in_hand.clone());
        assert!(
            !other_is_offered_dr_milan(&session),
            "{in_hand} is offered with {in_play} in play"
        );

        let first = session.state().card(INV, in_play);
        let session = session
            .take_damage(INV, 1)
            .assign([(first, Share::damage(1))]);
        assert!(other_is_offered_dr_milan(&session), "{in_hand} alone");
    }
}

/// Whether the version `dr_milan`, in play under `INV`, is exhausted.
fn exhausted(session: &TestSession, dr_milan: CardCode) -> bool {
    session.state().card_in_play(INV, dr_milan).exhausted
}

/// *"After you successfully investigate, exhaust Dr. Milan Christopher..."*:
/// exhausting him is the reaction's cost, so he pays once and isn't offered
/// again while exhausted. The second investigation succeeds, intellect 1 and
/// his +1 against shroud 2, so he gives the +1 while exhausted.
#[test]
fn the_taboo_version_exhausts_to_react_once_and_keeps_his_intellect() {
    const TABOO: CardCode = dr_milan_christopher_t1::CODE;
    let session = board_with(TABOO, 1, |loc| loc.clues(2));
    let resources_before = session.state().investigators[&INV].resources;
    assert!(!exhausted(&session, TABOO));

    let (window, dr_milan) = investigate_to_the_window_of(TABOO, session);
    let session = window.pick(dr_milan);
    session.assert_at_turn_menu(INV);
    assert!(exhausted(&session, TABOO), "the cost exhausted him");
    let resources = session.state().investigators[&INV].resources;
    assert_eq!(resources, resources_before + 1);

    let session = session
        .take(&TurnAction::Investigate { investigator: INV })
        .commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 0, .. }
    );
    assert_eq!(session.state().investigators[&INV].resources, resources);
}

/// The printed reaction has no cost, so it answers every investigation.
#[test]
fn the_printed_dr_milan_doesnt_exhaust_and_reacts_again() {
    let mut session = board(1, |loc| loc.clues(2));
    let resources_before = session.state().investigators[&INV].resources;
    for _ in 0..2 {
        let (window, dr_milan) = investigate_to_dr_milans_window(session);
        session = window.pick(dr_milan);
        assert!(!exhausted(&session, dr_milan_christopher::CODE));
    }
    assert_eq!(
        session.state().investigators[&INV].resources,
        resources_before + 2
    );
}
