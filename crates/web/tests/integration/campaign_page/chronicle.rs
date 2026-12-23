//! An ended campaign's page: its chronicle, which tells how the campaign ended,
//! each finished scenario, and each investigator as they ended up.
//!
//! Tal's Roland and Sam's Daisy finished The Gathering at Resolution 1, then
//! The Midnight Masks at an ending this build has no text for.

use card_dsl::card_data::CardCode;
use game_core::scenario::ScenarioId;
use game_core::state::InvestigatorFate;
use protocol::campaign_page::CampaignPageView;
use protocol::{CampaignReading, HowItEnded};
use wasm_bindgen_test::*;
use web::dates;

use super::offers::LITA;
use super::{
    after_the_gathering_with, days_in, ended_page, mount_page, record_mut, tals_page_with,
    the_gathering, used_first, used_page, CREATED_AT, PICKS,
};
use crate::campaign_log_drawer::{the_midnight_masks, AMNESIA, PARANOIA};
use crate::common::{self, YOU};
use crate::lobby::{texts, AGNES, DAISY, HEADER, ROLAND, SAM};
use crate::more_menu::open_menu;

/// The campaign won after its two scenarios.
const WON: HowItEnded = HowItEnded::SequenceOver {
    reading: CampaignReading::Won,
    scenarios: 2,
};

/// The Gathering finished at Resolution 1, both investigators used in it,
/// Daisy with `daisys_fate`.
fn played(daisys_fate: InvestigatorFate) -> CampaignPageView {
    used_first(after_the_gathering_with(daisys_fate), 2)
}

#[wasm_bindgen_test]
async fn the_top_says_how_the_campaign_ended_its_dates_and_the_last_endings_story() {
    let handle = mount_page(ended_page(played(InvestigatorFate::Alive), WON), SAM, false).await;

    assert_eq!(texts(&handle, ".chronicle-top .how-it-ended"), ["Won"]);
    assert_eq!(
        texts(&handle, ".chronicle-top .box-label"),
        [format!(
            "{} to {}",
            dates::local_date(CREATED_AT),
            dates::local_date(days_in(30))
        )]
    );
    assert_eq!(
        texts(&handle, ".chronicle-top .chronicle-ending"),
        ["The Gathering: Resolution 1"]
    );
    let story = texts(&handle, ".chronicle-top .resolution-story p");
    assert!(
        story[0].starts_with("You nod and allow the red-haired woman"),
        "{story:?}"
    );
    assert!(
        texts(&handle, ".chronicle-top li").is_empty(),
        "the instructions stay under Read the resolution"
    );
}

#[wasm_bindgen_test]
async fn each_way_to_end_has_its_word() {
    let sequence_over = |reading| HowItEnded::SequenceOver {
        reading,
        scenarios: 1,
    };
    for (how, word) in [
        (sequence_over(CampaignReading::Won), "Won"),
        (sequence_over(CampaignReading::Lost), "Lost"),
        (sequence_over(CampaignReading::Survived), "Survived"),
        (HowItEnded::NobodyCanPlay, "Lost"),
        (HowItEnded::ByThePlayers, "Ended by the players"),
    ] {
        let view = ended_page(played(InvestigatorFate::Alive), how);
        let handle = mount_page(view, SAM, false).await;
        assert_eq!(texts(&handle, ".how-it-ended"), [word]);
    }
}

#[wasm_bindgen_test]
async fn a_last_scenario_with_no_text_shows_its_ending_alone() {
    let mut view = played(InvestigatorFate::Alive);
    view.so_far.finished.push(the_midnight_masks());
    let handle = mount_page(ended_page(view, WON), SAM, false).await;

    assert_eq!(
        texts(&handle, ".chronicle-top .chronicle-ending"),
        ["The Midnight Masks: Resolution 1"]
    );
    assert!(texts(&handle, ".chronicle-top p").is_empty());
}

/// Agnes joined for The Midnight Masks. Her Paranoia comes before it.
#[wasm_bindgen_test]
async fn the_entries_are_in_order_with_each_scenarios_date_and_its_resolution_unfolds_in_place() {
    let picks = [(ROLAND, YOU), (DAISY, SAM), (AGNES, SAM)];
    let mut view = used_first(tals_page_with(&picks), 3);
    for (investigator, weakness) in [(ROLAND, AMNESIA), (DAISY, AMNESIA), (AGNES, PARANOIA)] {
        record_mut(&mut view, investigator).basic_weaknesses = vec![CardCode::new(weakness)];
    }
    view.so_far.investigators[2].first_seated_for = Some(ScenarioId::new("the-midnight-masks"));
    let mut masks = the_midnight_masks();
    masks.finished_at = days_in(10);
    view.so_far.finished = vec![the_gathering(), masks];
    let handle = mount_page(ended_page(view, WON), SAM, false).await;

    assert_eq!(
        texts(
            &handle,
            ".chronicle :is(.history-entry h3, .drawn-line, .history-date)"
        ),
        [
            "The Ghouls Hunger…".to_owned(),
            "Roland Banks drew Amnesia.".to_owned(),
            "Daisy Walker drew Amnesia.".to_owned(),
            "The Gathering: Resolution 1".to_owned(),
            dates::local_date(days_in(3)),
            "Agnes Baker drew Paranoia.".to_owned(),
            "The Midnight Masks: Resolution 1".to_owned(),
            dates::local_date(days_in(10)),
        ]
    );
    let folded = common::all(&handle.root, ".chronicle details");
    assert_eq!(folded.len(), 2, "the introduction's and The Gathering's");
    assert!(folded.iter().all(|text| !text.has_attribute("open")));

    common::click(&common::one(&folded[1], "summary"));

    assert!(folded[1].has_attribute("open"));
    assert!(
        common::texts_in(&folded[1], ".resolution-instructions li").contains(
            &"In your Campaign Log, record that your house has burned to the ground.".to_owned()
        )
    );
    assert_eq!(common::count(&handle.root, ".resolution-overlay"), 0);
}

/// Agnes was added and never played. Sam has left, still holding Daisy.
#[wasm_bindgen_test]
async fn each_used_investigator_is_shown_as_they_ended_up() {
    let picks = [(ROLAND, YOU), (DAISY, SAM), (AGNES, YOU)];
    let mut view = used_first(tals_page_with(&picks), 2);
    let roland = record_mut(&mut view, ROLAND);
    roland.mental_trauma = 1;
    roland.earned_cards = vec![CardCode::new(LITA)];
    view.membership
        .members
        .retain(|member| member.account != SAM);
    let agnes_drew = |handle: &common::BoardHandle| {
        let drawn = texts(handle, ".drawn-line");
        drawn.iter().any(|line| line.starts_with("Agnes Baker"))
    };

    let handle = mount_page(ended_page(view.clone(), WON), YOU, false).await;

    assert_eq!(
        texts(&handle, ".ended-up"),
        [
            "Roland BanksTal1 mental traumaLita Chantler",
            "Daisy Walkerholder has leftNo trauma",
        ]
    );
    assert_eq!(
        common::count(&handle.root, ".ended-up .position-portrait img"),
        2
    );
    assert!(!agnes_drew(&handle), "nor are her weaknesses told");
}

/// Daisy was killed in The Gathering with trauma and a story card, and Roland
/// was driven insane in it.
#[wasm_bindgen_test]
async fn an_investigator_killed_or_insane_says_in_which_scenario_and_nothing_else() {
    let mut view = played(InvestigatorFate::Killed);
    let daisy = record_mut(&mut view, DAISY);
    daisy.physical_trauma = 2;
    daisy.earned_cards = vec![CardCode::new(LITA)];
    view.investigators[0].fate = InvestigatorFate::Insane;
    view.so_far.finished[0].investigators[0].fate = InvestigatorFate::Insane;
    // A later scenario says nothing of either's fate.
    view.so_far.finished.push(the_midnight_masks());
    let handle = mount_page(ended_page(view, HowItEnded::NobodyCanPlay), SAM, false).await;

    assert_eq!(
        texts(&handle, ".ended-up"),
        [
            "Roland BanksTalDriven insane in The Gathering",
            "Daisy WalkerSamKilled in The Gathering",
        ]
    );
}

/// The campaign's only game was abandoned.
#[wasm_bindgen_test]
async fn a_campaign_with_no_finished_scenario_says_so_and_tells_who_was_used() {
    let view = ended_page(used_page(), HowItEnded::ByThePlayers);
    let handle = mount_page(view, SAM, false).await;

    assert_eq!(texts(&handle, ".how-it-ended"), ["Ended by the players"]);
    assert_eq!(
        texts(&handle, ".chronicle-ending"),
        ["No scenario was finished"]
    );
    assert_eq!(
        texts(&handle, ".chronicle .history-entry h3"),
        ["The Ghouls Hunger…"]
    );
    assert_eq!(texts(&handle, ".chronicle .drawn-line").len(), PICKS.len());
    assert_eq!(texts(&handle, ".ended-up").len(), PICKS.len());
}

#[wasm_bindgen_test]
async fn the_chronicle_has_no_control_but_the_creators_delete_campaign() {
    let view = ended_page(played(InvestigatorFate::Alive), WON);
    for you in [YOU, SAM] {
        let handle = mount_page(view.clone(), you, false).await;
        assert!(texts(
            &handle,
            ".campaign-page button:not(.more-menu-toggle):not(.copy-link)"
        )
        .is_empty());
    }
    let sams = mount_page(view.clone(), SAM, false).await;
    assert!(texts(&sams, &format!("{HEADER} .more-menu-toggle")).is_empty());
    let handle = mount_page(view, YOU, false).await;
    assert_eq!(open_menu(&handle, HEADER).await, ["Delete campaign"]);
}
