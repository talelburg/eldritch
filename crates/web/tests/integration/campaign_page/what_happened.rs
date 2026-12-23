//! The top of the campaign page: What happened in the last scenario, beside
//! the next one; and each investigator's row, with their portrait, trauma and
//! fate.
//!
//! Tal's Roland and Sam's Daisy finished The Gathering at Resolution 1. Its
//! campaign guide entry: *"In your Campaign Log, record that your house has
//! burned to the ground."* and *"The lead investigator suffers 1 mental trauma
//! from watching his or her home become a smoldering ruin."*

use card_dsl::card_data::CardCode;
use cards::codes::{PETER_WARREN, WOLF_MAN_DREW};
use cards::night_of_the_zealot_log::{CULTISTS_WHO_GOT_AWAY, GHOUL_PRIEST_ALIVE, HOUSE_BURNED};
use game_core::scenario::{ResolutionId, ScenarioEnding, ScenarioId};
use game_core::state::{
    AdjustmentSource, EarnedExperience, ExperienceLine, InvestigatorFate, InvestigatorRecord,
    LoggedList,
};
use protocol::campaign_page::{CampaignPage, CampaignPageView};
use protocol::scenario_result::{WhatHappened, WhatHappenedTo};
use protocol::AccountId;
use wasm_bindgen_test::*;

use super::{days_in, mount_page, next_of, tals_begun_page, tals_page_with};
use crate::common::YOU;
use crate::lobby::{texts, DAISY, ROLAND, SAM};

/// Tal's Roland, then Sam's Daisy: Roland leads.
const PICKS: [(&str, AccountId); 2] = [(ROLAND, YOU), (DAISY, SAM)];

/// What happened to someone who played and came out of it as they went in.
fn untouched(investigator: &str) -> WhatHappenedTo {
    WhatHappenedTo {
        investigator: CardCode::new(investigator),
        physical_trauma: 0,
        mental_trauma: 0,
        experience: None,
        fate: InvestigatorFate::Alive,
    }
}

/// The Gathering at Resolution 1: the note, Roland's mental trauma and his
/// experience from the Ghoul Priest 01116 and the bonus; and Daisy killed.
pub(crate) fn the_gathering() -> WhatHappened {
    WhatHappened {
        scenario: ScenarioId::new("the-gathering"),
        ending: ScenarioEnding::Resolution(ResolutionId::new(1)),
        finished_at: days_in(3),
        notes: vec![HOUSE_BURNED],
        crossed_out: Vec::new(),
        lists: Vec::new(),
        investigators: vec![
            WhatHappenedTo {
                mental_trauma: 1,
                experience: Some(EarnedExperience {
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
                }),
                ..untouched(ROLAND)
            },
            WhatHappenedTo {
                fate: InvestigatorFate::Killed,
                ..untouched(DAISY)
            },
        ],
    }
}

/// [`tals_page_with`]'s page after The Gathering: Roland with 1 mental trauma,
/// Daisy killed.
fn after_the_gathering() -> CampaignPageView {
    after_the_gathering_with(InvestigatorFate::Killed)
}

/// [`tals_page_with`]'s page after The Gathering, its record read as the
/// page reads it: Roland with 1 mental trauma, Daisy with `daisys_fate`.
pub(crate) fn after_the_gathering_with(daisys_fate: InvestigatorFate) -> CampaignPageView {
    let begun = tals_begun_page(&PICKS);
    let (roland, daisy) = (CardCode::new(ROLAND), CardCode::new(DAISY));
    let record = begun.record().clone();
    let rolands = InvestigatorRecord {
        mental_trauma: 1,
        ..record.investigator_entry(&roland)
    };
    let daisys = InvestigatorRecord {
        fate: daisys_fate,
        ..record.investigator_entry(&daisy)
    };
    let record = record
        .with_investigator(roland, rolands)
        .with_investigator(daisy, daisys);
    let view = begun.view();
    let mut view = CampaignPage::new(
        view.so_far.campaign.clone(),
        view.created_at,
        next_of(&view),
        view.membership,
        view.investigators,
        view.lead,
        record,
    )
    .view();
    view.so_far.finished = vec![the_gathering()];
    view
}

#[wasm_bindgen_test]
async fn before_the_first_start_the_campaign_introduction_is_beside_the_next_scenario() {
    let handle = mount_page(tals_page_with(&PICKS), SAM, false).await;

    assert!(texts(&handle, ".what-happened").is_empty());
    assert_eq!(
        texts(&handle, ".page-top .campaign-introduction-box h3"),
        ["The Ghouls Hunger…"]
    );
    assert_eq!(
        texts(&handle, ".page-top .next-scenario"),
        ["Next: The Gathering"]
    );
}

#[wasm_bindgen_test]
async fn after_a_scenario_the_page_says_what_happened_in_it() {
    let handle = mount_page(after_the_gathering(), SAM, false).await;

    assert_eq!(
        texts(&handle, ".page-top .what-happened .last-scenario"),
        ["The Gathering: Resolution 1"]
    );
    assert!(texts(&handle, ".campaign-introduction-box").is_empty());
    assert_eq!(
        texts(&handle, ".what-happened li"),
        [
            "Campaign log: your house has burned to the ground.",
            "Roland Banks: 1 mental trauma.",
            "Roland Banks earns 4 experience: Ghoul Priest 2, bonus 2.",
            "Daisy Walker was killed.",
        ]
    );
}

#[wasm_bindgen_test]
async fn a_scenario_says_which_notes_it_crossed_out_and_which_cards_it_listed() {
    let mut view = after_the_gathering();
    view.so_far.finished[0] = WhatHappened {
        crossed_out: vec![GHOUL_PRIEST_ALIVE],
        lists: vec![LoggedList {
            name: CULTISTS_WHO_GOT_AWAY,
            cards: vec![WOLF_MAN_DREW, PETER_WARREN],
        }],
        ..the_gathering()
    };
    let handle = mount_page(view, SAM, false).await;

    assert_eq!(
        texts(&handle, ".what-happened li")[..4],
        [
            "Campaign log: your house has burned to the ground.",
            "Crossed out of the campaign log: the Ghoul Priest is still alive.",
            "Cultists Who Got Away: \"Wolf-Man\" Drew, Peter Warren.",
            "Roland Banks: 1 mental trauma.",
        ]
    );
}

#[wasm_bindgen_test]
async fn each_row_shows_trauma_and_fate_and_nothing_for_an_empty_field() {
    let handle = mount_page(
        after_the_gathering_with(InvestigatorFate::Alive),
        SAM,
        false,
    )
    .await;

    assert_eq!(
        texts(&handle, ".seating-position .position-trauma"),
        ["1 mental trauma"],
        "only Roland has trauma"
    );
    assert!(texts(&handle, ".seating-position .position-fate").is_empty());
}

#[wasm_bindgen_test]
async fn a_killed_investigators_row_says_so() {
    let handle = mount_page(after_the_gathering(), SAM, false).await;

    assert_eq!(
        texts(&handle, ".seating-position .position-fate"),
        ["Killed"]
    );
}

#[wasm_bindgen_test]
async fn each_row_shows_its_investigators_portrait() {
    let handle = mount_page(tals_page_with(&PICKS), SAM, false).await;

    let portraits = handle
        .root
        .query_selector_all(".seating-position .position-portrait .card-image--marker img")
        .expect("query");
    let alts: Vec<String> = (0..portraits.length())
        .filter_map(|i| portraits.item(i))
        .filter_map(|node| {
            wasm_bindgen::JsCast::dyn_into::<web_sys::Element>(node)
                .ok()?
                .get_attribute("alt")
        })
        .collect();
    assert_eq!(alts, ["Roland Banks", "Daisy Walker"]);
}
