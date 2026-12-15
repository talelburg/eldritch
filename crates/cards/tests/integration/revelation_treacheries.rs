//! Integration: The Gathering's four one-shot Revelation treacheries
//! resolved through the real `cards` registry and the full
//! `apply` → commit-window → resolve → discard pipeline, against the real
//! corpus.
//!
//! The skill-test margin math and the suspended-revelation discard
//! mechanism are unit-tested in game-core; here we prove the
//! *card effects* resolve end-to-end against real corpus metadata.

use cards::impls::{
    ancient_evils, crypt_chill, grasping_hands, holy_rosary, magnifying_glass, rise_of_the_ghouls,
    rotting_remains, whats_going_on,
};
use cards::TEST_REGISTRIES;
use game_core::engine::OptionTarget;
use game_core::event::Event;
use game_core::state::{
    CardCode, ChaosBag, ChaosToken, DiscardPile, GameStateBuilder, InvestigatorId, LocationId,
    MythosPhaseFrame, MythosResume, Phase, SkillKind, Zone,
};
use game_core::test_support::{location, seat, BoardLookup as _, Seat, TestSession};
use game_core::{assert_event, assert_event_count};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(20);

/// Common board: Mythos step 1.4, with `investigator` at a location about to
/// draw, the named treachery on top of the encounter deck, and a single rigged
/// chaos token.
fn drawing_board(investigator: Seat, treachery: &str, token: ChaosToken) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(investigator)
        .with_location(location(HERE))
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([INV])
        .with_encounter_deck([treachery])
        .with_chaos_bag(ChaosBag::new([token]))
}

/// [`drawing_board`] with the printed `agenda` cards as the agenda deck.
fn board_seating(
    investigator: Seat,
    treachery: &str,
    token: ChaosToken,
    agenda: &[&str],
) -> TestSession {
    drawing_board(investigator, treachery, token)
        .with_agenda_deck(agenda.iter().copied())
        .session()
}

/// [`board_seating`] with a plain investigator at `HERE` and no agenda.
fn board_with(treachery: &str, token: ChaosToken) -> TestSession {
    board_seating(seat(1).at(HERE), treachery, token, &[])
}

/// Draw the encounter card for investigator 1, committing no cards at the
/// skill-test commit window, and drain to the investigator's turn.
fn reveal_committing_nothing(session: TestSession) -> TestSession {
    let session = session.confirm().commit(&[]);
    session.assert_at_turn_menu(INV);
    session
}

#[test]
fn grasping_hands_deals_one_damage_per_point_failed_then_discards() {
    // Agility 3 + Numeric(-2) = 1 vs difficulty 3 → fail by 2 → 2 damage.
    let session =
        reveal_committing_nothing(board_with(grasping_hands::CODE, ChaosToken::Numeric(-2)));
    let state = session.state();
    assert_eq!(
        state.investigators[&INV].damage(),
        2,
        "1 damage per point failed (failed by 2)",
    );
    assert!(
        state
            .encounter_discard
            .contains(&CardCode::new(grasping_hands::CODE)),
        "the treachery discards after its suspended Revelation resolves",
    );
    assert!(!state.has_skill_test_in_flight());
}

/// Regression for #426: `Count(SkillTestFailedBy)` deals all N damage in one
/// `Deal` evaluation, emitting a single `DamagePlacedOnInvestigator { amount: 2 }` event — not
/// two separate `DamagePlacedOnInvestigator { amount: 1 }` events.
#[test]
fn grasping_hands_fail_by_two_is_single_deal_of_two_damage() {
    // Agility 3 + Numeric(-2) = 1 vs difficulty 3 → fail by 2.
    let session =
        reveal_committing_nothing(board_with(grasping_hands::CODE, ChaosToken::Numeric(-2)));
    assert_eq!(session.state().investigators[&INV].damage(), 2);
    // Exactly one DamagePlacedOnInvestigator event, with amount == 2.
    assert_event_count!(
        session.events(),
        1,
        Event::DamagePlacedOnInvestigator { .. }
    );
    assert_event!(
        session.events(),
        Event::DamagePlacedOnInvestigator { investigator, amount: 2 } if *investigator == INV
    );
}

/// Regression for #426: `Count(SkillTestFailedBy)` deals all N horror in one
/// `Deal` evaluation, emitting a single `HorrorPlacedOnInvestigator { amount: 2 }` event — not
/// two separate `HorrorPlacedOnInvestigator { amount: 1 }` events.
#[test]
fn rotting_remains_fail_by_two_is_single_deal_of_two_horror() {
    // Willpower 3 + Numeric(-2) = 1 vs difficulty 3 → fail by 2.
    let session =
        reveal_committing_nothing(board_with(rotting_remains::CODE, ChaosToken::Numeric(-2)));
    assert_eq!(session.state().investigators[&INV].horror(), 2);
    // Exactly one HorrorPlacedOnInvestigator event, with amount == 2.
    assert_event_count!(
        session.events(),
        1,
        Event::HorrorPlacedOnInvestigator { .. }
    );
    assert_event!(
        session.events(),
        Event::HorrorPlacedOnInvestigator { investigator, amount: 2 } if *investigator == INV
    );
}

/// **A resolved one-shot is discarded with an event**: Rotting Remains
/// lands in the encounter discard pile, its owner's, and the client is told
/// where it went. The card was in limbo while it resolved, so the event names
/// the deck it was drawn from.
#[test]
fn rotting_remains_is_discarded_to_the_encounter_discard_with_an_event() {
    let session =
        reveal_committing_nothing(board_with(rotting_remains::CODE, ChaosToken::Numeric(0)));
    assert_eq!(
        session.state().encounter_discard,
        vec![CardCode::new(rotting_remains::CODE)]
    );
    assert_event_count!(
        session.events(),
        1,
        Event::CardDiscarded {
            code,
            from: Zone::EncounterDeck,
            to: DiscardPile::Encounter,
        } if code.as_str() == rotting_remains::CODE
    );
}

/// *"Test \[willpower\] (4)"*: willpower 4 and nothing in any other skill
/// passes it on a `0` token, and the asset in play stays.
#[test]
fn crypt_chill_passed_with_willpower_4_does_nothing() {
    let session = reveal_committing_nothing(board_seating(
        seat(1)
            .at(HERE)
            .skill(SkillKind::Willpower, 4)
            .skill(SkillKind::Intellect, 0)
            .skill(SkillKind::Combat, 0)
            .skill(SkillKind::Agility, 0)
            .in_play([magnifying_glass::CODE]),
        crypt_chill::CODE,
        ChaosToken::Numeric(0),
        &[],
    ));

    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.cards_in_play.len(), 1);
    assert_eq!(inv.damage(), 0);
    assert_eq!(
        session.state().encounter_discard,
        vec![CardCode::new(crypt_chill::CODE)]
    );
}

#[test]
fn crypt_chill_with_no_asset_takes_two_damage_then_discards() {
    // Willpower 3 + Numeric(0) = 3 vs difficulty 4 → fail; no asset in
    // play → take 2 damage instead.
    let session = reveal_committing_nothing(board_with(crypt_chill::CODE, ChaosToken::Numeric(0)));
    assert_eq!(
        session.state().investigators[&INV].damage(),
        2,
        "no asset controlled → 2 damage fallback",
    );
    assert!(session
        .state()
        .encounter_discard
        .contains(&CardCode::new(crypt_chill::CODE)));
}

#[test]
fn crypt_chill_with_an_asset_discards_the_asset_not_damage() {
    // AutoFail forces the test to fail regardless of Holy Rosary's
    // +1-willpower buff, so the failure branch reliably runs. A real corpus
    // asset (Holy Rosary 01059) is in play.
    let session = reveal_committing_nothing(board_seating(
        seat(1).at(HERE).in_play([holy_rosary::CODE]),
        crypt_chill::CODE,
        ChaosToken::AutoFail,
        &[],
    ));
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.damage(), 0, "controlled an asset → no damage");
    assert!(
        inv.cards_in_play.is_empty(),
        "the asset was discarded out of play",
    );
    assert!(inv.discard.contains(&CardCode::new(holy_rosary::CODE)));
    assert_event!(
        session.events(),
        Event::CardDiscarded { code, from, to: DiscardPile::Investigator(investigator) }
            if *investigator == INV
                && *code == CardCode::new(holy_rosary::CODE)
                && *from == Zone::InPlay
    );
}

/// Two controlled assets — Holy Rosary 01059 and Magnifying Glass 01030 — with
/// Crypt Chill to draw and an `AutoFail` token forcing the failure.
fn crypt_chill_with_two_assets() -> TestSession {
    board_seating(
        seat(1)
            .at(HERE)
            .in_play([holy_rosary::CODE, magnifying_glass::CODE]),
        crypt_chill::CODE,
        ChaosToken::AutoFail,
        &[],
    )
}

/// The suspended discard pick names each asset by its card, not by the
/// `Debug` form of its instance id.
#[test]
fn crypt_chill_discard_options_are_labelled_with_card_names() {
    let s = crypt_chill_with_two_assets().confirm().commit(&[]);
    let rosary = s.state().in_play(INV, holy_rosary::CODE);
    let glass = s.state().in_play(INV, magnifying_glass::CODE);
    let labels: Vec<_> = s
        .prompt()
        .options
        .iter()
        .map(|o| (o.target.clone(), o.label.as_str()))
        .collect();
    assert_eq!(
        labels,
        vec![
            (Some(OptionTarget::CardInstance(rosary)), "Holy Rosary"),
            (Some(OptionTarget::CardInstance(glass)), "Magnifying Glass"),
        ],
    );
}

#[test]
fn crypt_chill_with_two_assets_suspends_and_discards_the_chosen_one() {
    // Two controlled assets ⇒ the fail branch suspends for the controller's
    // choice. AutoFail forces the failure.
    let session = crypt_chill_with_two_assets();
    let glass = session.state().card(INV, magnifying_glass::CODE);

    // Commit nothing at the test window, then pick the second asset
    // (Magnifying Glass) at the discard choice, by the instance it anchors to.
    let session = session.confirm().commit(&[]).pick(glass);

    // The choice was consumed: play went on into the investigator's turn.
    session.assert_at_turn_menu(INV);
    let inv = &session.state().investigators[&INV];
    assert_eq!(
        inv.damage(),
        0,
        "an asset was discarded → no damage fallback"
    );
    // The chosen asset (Magnifying Glass) is gone; the other stays in play.
    assert!(
        inv.discard.contains(&CardCode::new(magnifying_glass::CODE)),
        "the chosen asset was discarded",
    );
    assert_eq!(
        inv.cards_in_play.len(),
        1,
        "only the unchosen asset remains in play",
    );
    assert_eq!(
        inv.cards_in_play[0].code,
        CardCode::new(holy_rosary::CODE),
        "the unchosen Holy Rosary stays",
    );
}

#[test]
fn ancient_evils_places_doom_on_the_current_agenda_then_discards() {
    // No skill test — Numeric token is unused by this revelation. The draw is
    // staged after Mythos step 1.2's doom, so the Revelation's is the only one.
    let drawing = board_seating(
        seat(1).at(HERE),
        ancient_evils::CODE,
        ChaosToken::Numeric(0),
        &[whats_going_on::CODE],
    );
    let doom_before = drawing.state().agenda_doom;

    let session = drawing.confirm();
    session.assert_at_turn_menu(INV);
    assert_eq!(
        session.state().agenda_doom,
        doom_before + 1,
        "Ancient Evils places 1 doom on the current agenda",
    );
    assert!(session
        .state()
        .encounter_discard
        .contains(&CardCode::new(ancient_evils::CODE)));
}

/// *"This effect can cause the current agenda to advance."* With 2 doom on
/// What's Going On?! 01105 (threshold 3), Ancient Evils' doom advances it at
/// once. 01105's reverse asks the lead to choose; its second branch is *"the
/// lead investigator takes 2 horror"*.
#[test]
fn ancient_evils_can_advance_the_agenda() {
    let session = drawing_board(
        seat(1).at(HERE),
        ancient_evils::CODE,
        ChaosToken::Numeric(0),
    )
    .with_agenda_deck([whats_going_on::CODE, rise_of_the_ghouls::CODE])
    .with_agenda_doom(2)
    .session()
    .confirm()
    .pick_nth(1);

    session.assert_at_turn_menu(INV);
    assert_event!(session.events(), Event::AgendaAdvanced { from: 0 });
    assert_eq!(session.state().agenda_index, 1);
    assert_eq!(session.state().agenda_doom, 0);
    assert_eq!(session.state().investigators[&INV].horror(), 2);
}
