//! What happened in a finished scenario: the record its game left compared
//! with the record at its Start, beside the result's experience lines.
//!
//! Roland Banks and Daisy Walker play The Gathering, which ends at
//! Resolution 1. Its campaign guide entry: *"In your Campaign Log, record that
//! your house has burned to the ground."* and *"The lead investigator suffers
//! 1 mental trauma from watching his or her home become a smoldering ruin."*

use cards::codes;
use cards::impls::{daisy_walker, roland_banks};
use cards::night_of_the_zealot_log::{
    CULTISTS_INTERROGATED, CULTISTS_WHO_GOT_AWAY, GHOUL_PRIEST_ALIVE, HOUSE_BURNED,
};
use game_core::scenario::ResolutionId;
use game_core::state::{
    AdjustmentSource, ChaosBag, ChaosToken, Difficulty, ExperienceLine, InvestigatorRecord,
};

use super::*;

/// A record with Roland and Daisy as `roland` and `daisy`.
fn record(roland: InvestigatorRecord, daisy: InvestigatorRecord) -> CampaignRecord {
    CampaignRecord::new(Difficulty::Standard, ChaosBag::new([ChaosToken::ElderSign]))
        .with_investigator(roland_banks::CODE, roland)
        .with_investigator(daisy_walker::CODE, daisy)
}

/// An entry with `mental_trauma`, and nothing else.
fn with_mental(mental_trauma: u8) -> InvestigatorRecord {
    InvestigatorRecord {
        mental_trauma,
        ..InvestigatorRecord::default()
    }
}

/// Roland's experience at Resolution 1: the Ghoul Priest 01116 in the victory
/// display, and the resolution's bonus.
fn rolands_experience() -> EarnedExperience {
    EarnedExperience {
        lines: vec![
            ExperienceLine::VictoryCard {
                code: CardCode::new("01116"),
                victory: 2,
            },
            ExperienceLine::Adjustment {
                source: AdjustmentSource::Resolution,
                amount: 2,
            },
        ],
        total: 4,
    }
}

/// The Gathering, finished at Resolution 1 from `before` to `after`, with
/// Roland's experience counted.
fn finished(before: Option<CampaignRecord>, after: CampaignRecord) -> FinishedScenario {
    FinishedScenario {
        game: GameId::new("the-gathering-game"),
        scenario: ScenarioId::new("the-gathering"),
        ending: ScenarioEnding::Resolution(ResolutionId::new(1)),
        finished_at: 3,
        record_at_start: before,
        record: after,
        result: StoredResult {
            experience: BTreeMap::from([(roland_banks::CODE, rolands_experience())]),
            offers: Vec::new(),
        },
    }
}

#[test]
fn the_first_scenario_lists_its_note_the_leads_trauma_and_the_experience_lines() {
    let before = record(InvestigatorRecord::default(), InvestigatorRecord::default());
    let after = record(with_mental(1), InvestigatorRecord::default()).with_note(HOUSE_BURNED);

    let happened = finished(Some(before), after).what_happened();

    assert_eq!(
        happened,
        WhatHappened {
            scenario: ScenarioId::new("the-gathering"),
            ending: ScenarioEnding::Resolution(ResolutionId::new(1)),
            finished_at: 3,
            notes: vec![HOUSE_BURNED],
            crossed_out: Vec::new(),
            lists: Vec::new(),
            investigators: vec![
                WhatHappenedTo {
                    investigator: roland_banks::CODE,
                    physical_trauma: 0,
                    mental_trauma: 1,
                    experience: Some(rolands_experience()),
                    fate: InvestigatorFate::Alive,
                },
                WhatHappenedTo {
                    investigator: daisy_walker::CODE,
                    physical_trauma: 0,
                    mental_trauma: 0,
                    experience: None,
                    fate: InvestigatorFate::Alive,
                },
            ],
        }
    );
}

#[test]
fn trauma_taken_is_what_the_scenario_added_to_the_record_at_start() {
    let before = record(with_mental(2), InvestigatorRecord::default());
    let after = record(with_mental(3), InvestigatorRecord::default());

    let happened = finished(Some(before), after).what_happened();

    assert_eq!(happened.investigators[0].mental_trauma, 1);
}

#[test]
fn a_note_recorded_before_the_scenario_is_not_one_it_recorded() {
    let before = record(InvestigatorRecord::default(), InvestigatorRecord::default())
        .with_note(GHOUL_PRIEST_ALIVE);
    let after = before.clone().with_note(HOUSE_BURNED);

    let happened = finished(Some(before), after).what_happened();

    assert_eq!(happened.notes, [HOUSE_BURNED]);
}

#[test]
fn an_investigator_killed_in_the_scenario_is_listed_killed() {
    let before = record(InvestigatorRecord::default(), InvestigatorRecord::default());
    let killed = InvestigatorRecord {
        fate: InvestigatorFate::Killed,
        ..InvestigatorRecord::default()
    };
    let insane = InvestigatorRecord {
        fate: InvestigatorFate::Insane,
        ..InvestigatorRecord::default()
    };
    let after = record(killed, insane);

    let happened = finished(Some(before), after).what_happened();

    let fates: Vec<InvestigatorFate> = happened.investigators.iter().map(|i| i.fate).collect();
    assert_eq!(fates, [InvestigatorFate::Killed, InvestigatorFate::Insane]);
}

#[test]
fn a_result_with_no_record_at_start_is_compared_with_an_empty_record() {
    let after = record(with_mental(2), InvestigatorRecord::default())
        .with_note(GHOUL_PRIEST_ALIVE)
        .with_note(HOUSE_BURNED);

    let happened = finished(None, after).what_happened();

    assert_eq!(happened.notes, [GHOUL_PRIEST_ALIVE, HOUSE_BURNED]);
    assert_eq!(happened.investigators[0].mental_trauma, 2);
}

/// A record of two untouched investigators, with an empty log.
fn untouched() -> CampaignRecord {
    record(InvestigatorRecord::default(), InvestigatorRecord::default())
}

#[test]
fn a_note_the_scenario_crossed_out_is_named_and_one_crossed_out_before_is_not() {
    let before = untouched()
        .with_crossed_out_note(&HOUSE_BURNED)
        .with_note(GHOUL_PRIEST_ALIVE);
    let after = before.clone().with_crossed_out_note(&GHOUL_PRIEST_ALIVE);

    let happened = finished(Some(before), after).what_happened();

    assert_eq!(happened.crossed_out, [GHOUL_PRIEST_ALIVE]);
    assert_eq!(happened.notes, []);
}

#[test]
fn a_note_recorded_and_crossed_out_in_the_scenario_is_both() {
    let after = untouched().with_crossed_out_note(&GHOUL_PRIEST_ALIVE);

    let happened = finished(Some(untouched()), after).what_happened();

    assert_eq!(happened.notes, [GHOUL_PRIEST_ALIVE]);
    assert_eq!(happened.crossed_out, [GHOUL_PRIEST_ALIVE]);
}

#[test]
fn a_list_names_only_the_cards_the_scenario_added_to_it() {
    let before = untouched()
        .with_listed_card(CULTISTS_INTERROGATED, codes::WOLF_MAN_DREW)
        .with_listed_card(CULTISTS_WHO_GOT_AWAY, codes::HERMAN_COLLINS);
    let after = before
        .clone()
        .with_listed_card(CULTISTS_WHO_GOT_AWAY, codes::PETER_WARREN);

    let happened = finished(Some(before), after).what_happened();

    assert_eq!(
        happened.lists,
        [LoggedList {
            name: CULTISTS_WHO_GOT_AWAY,
            cards: vec![codes::PETER_WARREN],
        }]
    );
}

#[test]
fn a_list_the_scenario_started_is_named_with_its_cards() {
    let after = untouched()
        .with_listed_card(CULTISTS_INTERROGATED, codes::WOLF_MAN_DREW)
        .with_listed_card(CULTISTS_INTERROGATED, codes::HERMAN_COLLINS);

    let happened = finished(Some(untouched()), after).what_happened();

    assert_eq!(
        happened.lists,
        [LoggedList {
            name: CULTISTS_INTERROGATED,
            cards: vec![codes::WOLF_MAN_DREW, codes::HERMAN_COLLINS],
        }]
    );
}
