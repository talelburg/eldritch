//! The reminder that a deck hasn't been updated since the last finished
//! scenario: every member is sent it for a living investigator who earned
//! experience there, until their holder confirms an update.
//!
//! The finishing scenario gives 2 experience to whoever led last and none to
//! anyone else. Tal's Roland leads and resigns first, so that is Sam's Daisy.

use card_dsl::card_data::CardCode;
use cards::impls::daisy_walker;
use game_core::state::InvestigatorFate;
use protocol::campaign_page::CampaignPageView;
use protocol::deck_update::DeckDifference;

use super::abandon::abandon_seen_by_both;
use super::deck_update::{sam_checks_daisy, sam_confirms_daisy, FIRST};
use super::offers::decline_every_offer;
use super::{
    after_a_restart, page_now, page_seen_by_both, recv_page, sit_out, store_record, stored_record,
};
use crate::common::finishing::{
    FINISHING_CAMPAIGN, FINISHING_SCENARIO_ID, FOLLOWING_SCENARIO_ID, UNENDING_CAMPAIGN,
};
use crate::common::{self, OTHER_ACCOUNT};
use crate::scenario_result;

/// Each investigator `view` says wasn't updated, with the scenario it was
/// since.
fn reminders(view: &CampaignPageView) -> Vec<(CardCode, &str)> {
    view.investigators
        .iter()
        .filter_map(|seated| {
            let since = view.not_updated_since(seated)?;
            Some((seated.investigator.clone(), since.as_str()))
        })
        .collect()
}

/// Daisy's reminder since the finishing scenario, and nobody else's.
fn daisys_alone() -> Vec<(CardCode, &'static str)> {
    vec![(daisy_walker::CODE, FINISHING_SCENARIO_ID)]
}

#[tokio::test]
async fn after_a_scenario_every_member_is_reminded_of_who_earned_experience_and_nobody_before_it() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    assert_eq!(reminders(&page_now(&members).await), []);

    let _ = scenario_result::finish(&mut members).await;

    assert_eq!(reminders(&page_now(&members).await), daisys_alone());
    let mut sams = common::connect_as(members.addr, &members.campaign_id, OTHER_ACCOUNT).await;
    let (_, view, _) = recv_page(&mut sams).await;
    assert_eq!(reminders(&view), daisys_alone());
}

/// The update has the same cards, which is how Sam says they are saving the
/// experience. A check left unconfirmed is a cancelled one.
#[tokio::test]
async fn a_confirmed_update_ends_the_reminder_and_a_check_alone_doesnt() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;

    let checked = sam_checks_daisy(&mut members, None).await;
    assert_eq!(checked.difference, DeckDifference::default());
    assert_eq!(reminders(&page_now(&members).await), daisys_alone());

    let view = sam_confirms_daisy(&mut members, FIRST).await;
    assert_eq!(reminders(&view), []);
    let (stored, _) = after_a_restart(&members).await;
    assert_eq!(reminders(&stored), [], "as stored");
}

/// Daisy leads last in the following scenario too, so earns its experience,
/// and the update confirmed before it doesn't count.
#[tokio::test]
async fn the_reminder_returns_after_the_next_finished_scenario_and_names_it() {
    let mut members = scenario_result::begun_of(&UNENDING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    let _ = sam_checks_daisy(&mut members, None).await;
    let _ = sam_confirms_daisy(&mut members, FIRST).await;
    decline_every_offer(&mut members).await;

    let _ = scenario_result::finish(&mut members).await;

    assert_eq!(
        reminders(&page_now(&members).await),
        [(daisy_walker::CODE, FOLLOWING_SCENARIO_ID)]
    );
}

/// Daisy sitting out still has experience to spend. Killed or insane, she
/// never plays again.
#[tokio::test]
async fn sitting_out_keeps_the_reminder_and_nobody_killed_or_insane_has_one() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    let view = page_seen_by_both(&mut members, false, async |ws| {
        sit_out(ws, &daisy_walker::CODE).await;
    })
    .await;
    assert_eq!(reminders(&view), daisys_alone());

    for fate in [InvestigatorFate::Killed, InvestigatorFate::Insane] {
        let record = scenario_result::with_entry(
            &stored_record(&members.pool, &members.campaign_id).await,
            &daisy_walker::CODE,
            |daisy| daisy.fate = fate,
        );
        store_record(&members.pool, &members.campaign_id, &record).await;
        let (view, _) = after_a_restart(&members).await;
        assert_eq!(reminders(&view), [], "{fate:?}");
    }
}

/// Everyone is marked ready and Tal starts, with the reminder up: Sam may be
/// saving the experience. Neither the reminder nor its absence is changed by
/// abandoning that game, or by a server started afresh.
#[tokio::test]
async fn the_reminder_blocks_neither_ready_nor_start_and_outlives_an_abandoned_game_and_a_restart()
{
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    decline_every_offer(&mut members).await;

    let _ = scenario_result::start(&mut members).await;
    let (_, view) = abandon_seen_by_both(&mut members).await;
    assert_eq!(reminders(&view), daisys_alone());
    let (stored, _) = after_a_restart(&members).await;
    assert_eq!(reminders(&stored), daisys_alone());

    let _ = sam_checks_daisy(&mut members, None).await;
    let _ = sam_confirms_daisy(&mut members, FIRST).await;
    let _ = scenario_result::start(&mut members).await;
    let (_, view) = abandon_seen_by_both(&mut members).await;
    assert_eq!(reminders(&view), []);
}
