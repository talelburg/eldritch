//! [`Continuation::take_limbo_cards`]: what each frame gives up to
//! elimination's sweep, and what it keeps.

use super::*;
use crate::test_support;

const MINE: InvestigatorId = InvestigatorId(1);
const OTHER: InvestigatorId = InvestigatorId(2);

fn limbo_card() -> CardCode {
    CardCode::new("_limbo")
}

/// `MINE`'s non-fast card play, parked over its attacks of opportunity.
fn parked_play(card: Option<CardCode>) -> Continuation {
    Continuation::ActionResolution(ActionResolutionFrame {
        investigator: MINE,
        resume: ActionResume::PlayCard { card },
    })
}

/// `MINE`'s card play, beneath its effect.
fn play_from_hand(card: Option<CardCode>) -> Continuation {
    Continuation::PlayFromHand(PlayFromHandFrame {
        investigator: MINE,
        card,
    })
}

/// `MINE`'s make-room prompt for an asset they are taking control of.
fn slot_discard(card: Option<CardInPlay>) -> Continuation {
    Continuation::SlotDiscard(SlotDiscardFrame {
        investigator: MINE,
        card,
        entry: AssetEntry::ControlTaken,
    })
}

/// An asset the scenario owns, as it owns Lita Chantler 01117.
fn scenario_asset() -> CardInPlay {
    CardInPlay::enter_play(limbo_card(), CardInstanceId(1), Owner::Scenario)
}

/// `MINE`'s resolving encounter card, at `step`.
fn encounter_card(step: EncounterCardStep, owner: Owner) -> Continuation {
    Continuation::EncounterCard(EncounterCardFrame {
        owner,
        step,
        ..test_support::test_encounter_card(MINE, limbo_card())
    })
}

/// A drawn enemy waiting for its spawn choice.
fn spawn_choice(card: Option<CardCode>, owner: Owner) -> Continuation {
    Continuation::SpawnChoice(SpawnChoiceFrame {
        card,
        owner,
        candidates: SpawnCandidates::Investigators(vec![MINE, OTHER]),
    })
}

#[test]
fn taking_limbo_cards_empties_a_play_parked_on_an_action_resolution() {
    let mut frame = parked_play(Some(limbo_card()));
    assert_eq!(
        frame.take_limbo_cards(MINE),
        vec![(limbo_card(), Owner::Investigator(MINE))]
    );
    assert_eq!(frame, parked_play(None));
}

#[test]
fn taking_limbo_cards_empties_a_play_from_hand() {
    let mut frame = play_from_hand(Some(limbo_card()));
    assert_eq!(
        frame.take_limbo_cards(MINE),
        vec![(limbo_card(), Owner::Investigator(MINE))]
    );
    assert_eq!(frame, play_from_hand(None));
}

/// The owner is the one the instance records, not the investigator taking
/// control of it.
#[test]
fn taking_limbo_cards_returns_a_slot_discards_asset_with_its_recorded_owner() {
    let mut frame = slot_discard(Some(scenario_asset()));
    assert_eq!(
        frame.take_limbo_cards(MINE),
        vec![(limbo_card(), Owner::Scenario)]
    );
    assert_eq!(frame, slot_discard(None));
}

#[test]
fn taking_limbo_cards_leaves_another_investigators_play_on_its_frame() {
    for before in [
        parked_play(Some(limbo_card())),
        play_from_hand(Some(limbo_card())),
        slot_discard(Some(scenario_asset())),
    ] {
        let mut frame = before.clone();
        assert_eq!(frame.take_limbo_cards(OTHER), vec![], "{before:?}");
        assert_eq!(frame, before);
    }
}

/// The frame still names the card it gave up.
#[test]
fn taking_limbo_cards_takes_a_resolving_weakness_its_bearer_owns() {
    let owner = Owner::Investigator(MINE);
    let mut frame = encounter_card(EncounterCardStep::InLimbo, owner);
    assert_eq!(frame.take_limbo_cards(MINE), vec![(limbo_card(), owner)]);
    assert_eq!(frame, encounter_card(EncounterCardStep::ReadSurge, owner));
}

/// A weakness already discarded or spawned is taken from where it is, not a
/// second time off the frame that drew it.
#[test]
fn taking_limbo_cards_leaves_a_disposed_weakness_on_its_frame() {
    let before = encounter_card(EncounterCardStep::ReadSurge, Owner::Investigator(MINE));
    let mut frame = before.clone();
    assert_eq!(frame.take_limbo_cards(MINE), vec![]);
    assert_eq!(frame, before);
}

#[test]
fn taking_limbo_cards_leaves_another_bearers_weakness_on_its_frame() {
    let before = encounter_card(EncounterCardStep::InLimbo, Owner::Investigator(MINE));
    let mut frame = before.clone();
    assert_eq!(frame.take_limbo_cards(OTHER), vec![]);
    assert_eq!(frame, before);
}

/// The frame's own disposal files it, to the encounter discard.
#[test]
fn taking_limbo_cards_leaves_an_encounter_decks_card_on_its_frame() {
    let before = encounter_card(EncounterCardStep::InLimbo, Owner::EncounterDeck);
    let mut frame = before.clone();
    assert_eq!(frame.take_limbo_cards(MINE), vec![]);
    assert_eq!(frame, before);
}

/// Elimination takes only the eliminated investigator's own committed cards,
/// whoever's test they sit on, and leaves every other committer's card on the
/// test for its teardown to discard.
#[test]
fn taking_limbo_cards_takes_only_the_named_committers_cards() {
    let (performer, helper) = (MINE, OTHER);
    let mine_a = CommittedCard::new(CardCode::new("_mine_a"), performer);
    let theirs = CommittedCard::new(CardCode::new("_theirs"), helper);
    let mine_b = CommittedCard::new(CardCode::new("_mine_b"), performer);
    let test_holding = |committed| {
        Continuation::SkillTest(InFlightSkillTest {
            committed,
            ..test_support::test_skill_test(
                SkillTestId(0),
                performer,
                SkillKind::Willpower,
                SkillTestKind::Plain,
                3,
            )
        })
    };
    let mut frame = test_holding(vec![mine_a.clone(), theirs.clone(), mine_b.clone()]);

    assert_eq!(
        frame.take_limbo_cards(helper),
        vec![(theirs.code, Owner::Investigator(helper))],
        "a helper's own card is taken off the performer's test",
    );
    assert_eq!(frame, test_holding(vec![mine_a.clone(), mine_b.clone()]));
    assert_eq!(
        frame.take_limbo_cards(performer),
        vec![
            (mine_a.code, Owner::Investigator(performer)),
            (mine_b.code, Owner::Investigator(performer)),
        ],
    );
    assert_eq!(frame, test_holding(vec![]));
}

/// As on the encounter-card frame it came from: a weakness its bearer owns is
/// taken, and the encounter deck's card stays.
#[test]
fn taking_limbo_cards_takes_only_the_bearers_enemy_off_a_spawn_choice() {
    let owner = Owner::Investigator(MINE);
    let mut frame = spawn_choice(Some(limbo_card()), owner);
    assert_eq!(frame.take_limbo_cards(OTHER), vec![]);
    assert_eq!(frame.take_limbo_cards(MINE), vec![(limbo_card(), owner)]);
    assert_eq!(frame, spawn_choice(None, owner));

    let mut frame = spawn_choice(Some(limbo_card()), Owner::EncounterDeck);
    assert_eq!(frame.take_limbo_cards(MINE), vec![]);
}
