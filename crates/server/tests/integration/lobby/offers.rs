//! Lita's offer on the campaign page: the finished scenario's offers
//! are asked there, Start waits until each is answered, and Start writes an
//! accepted card into the record, so every later Start seats it.
//!
//! The finishing scenario's "no resolution" offers Lita Chantler to the lead,
//! who is Daisy, Sam's: Roland leads and resigns first, so Daisy leads last
//! (`ResolutionCx::lead`, *"who leads, or who led last when nobody is
//! left"*). The killing scenario's ending has the shape of The Gathering's
//! Resolution 3: *"Each investigator who has not resigned is killed."* and
//! *"If the lead investigator was killed, choose an investigator to earn the
//! Lita Chantler card."*, so it kills everyone in the game and offers her to
//! nobody.

use card_dsl::card_data::CardCode;
use cards::impls::{daisy_walker, lita_chantler, roland_banks, wendy_adams};
use game_core::state::InvestigatorFate;
use protocol::campaign_page::{CampaignPageRefusal, CampaignPageView};
use protocol::offer::{AskedOffer, OfferAnswer};
use protocol::ClientMessage;

use super::adding::{add_investigator, remove_investigator, sam_adds_wendy};
use super::{
    after_a_restart, deck_link, page_now, page_seen_by_both, ready_everyone, recv_hello, recv_page,
    recv_page_refusal, return_to_play, set_ready, sit_out, stored_record, TwoMembers,
};
use crate::common::arkham_build::DAISY_STARTER;
use crate::common::finishing::{FINISHING_CAMPAIGN, KILLING_CAMPAIGN, UNENDING_CAMPAIGN};
use crate::common::{self, Client};
use crate::lobby::abandon::abandon_seen_by_both;
use crate::scenario_result;

/// Send an `AnswerOffer` of `answer` to the offer at `offer` on `ws`.
pub(crate) async fn answer_offer(ws: &mut Client, offer: usize, answer: OfferAnswer) {
    common::send(ws, &ClientMessage::AnswerOffer { offer, answer }).await;
}

/// An answer accepting the card for `investigator`.
pub(crate) fn accepted(investigator: CardCode) -> OfferAnswer {
    OfferAnswer::Accepted { investigator }
}

/// Lita offered as the result's first offer to `investigator`, or to
/// nobody, answered with `answer` so far.
fn lita_offered(investigator: Option<CardCode>, answer: Option<OfferAnswer>) -> AskedOffer {
    AskedOffer {
        offer: 0,
        card: lita_chantler::CODE,
        investigator,
        answer,
    }
}

/// Tal, if `by_tal`, or Sam sends `answer` to the offer at position 0, and
/// both sockets of `members` read the page it brings. Returns the view the
/// other socket was sent.
pub(crate) async fn answered_by(
    members: &mut TwoMembers,
    by_tal: bool,
    answer: OfferAnswer,
) -> CampaignPageView {
    page_seen_by_both(members, by_tal, async |ws| {
        answer_offer(ws, 0, answer).await;
    })
    .await
}

/// Tal presses Start, and both sockets read their `Hello`.
pub(crate) async fn tal_starts(members: &mut TwoMembers) {
    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    let _ = recv_hello(&mut members.tal_ws).await;
    let _ = recv_hello(&mut members.sam_ws).await;
}

/// The deck the campaign's current game seats `investigator` with, read from
/// its stored creation inputs, or `None` if it doesn't seat them.
pub(crate) async fn seated_deck(
    members: &TwoMembers,
    investigator: &CardCode,
) -> Option<Vec<CardCode>> {
    let game_id = common::current_game(&members.pool, &members.campaign_id)
        .await
        .expect("Start made a current game");
    common::stored_inputs(&members.pool, game_id.as_str())
        .await
        .roster
        .into_iter()
        .find(|entry| entry.investigator == *investigator)
        .map(|entry| entry.deck)
}

/// How many copies of Lita `deck` holds.
fn litas(deck: &[CardCode]) -> usize {
    deck.iter()
        .filter(|card| **card == lita_chantler::CODE)
        .count()
}

/// The earned cards the stored record holds for `investigator`.
async fn earned(members: &TwoMembers, investigator: &CardCode) -> Vec<CardCode> {
    stored_record(&members.pool, &members.campaign_id)
        .await
        .investigator_entry(investigator)
        .earned_cards
}

/// After no resolution: *"The lead investigator
/// earns the Lita Chantler card and may include it in his or her deck."* The
/// offer names Daisy, so Sam, who holds her, answers, and Start waits for
/// him. Accepting writes Lita into Daisy's earned cards at Start, and the
/// Start after seats her again.
#[tokio::test]
async fn after_no_resolution_start_waits_for_the_holders_answer_and_accepting_seats_lita_at_every_start(
) {
    let mut members = scenario_result::begun_of(&UNENDING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    assert_eq!(
        page_now(&members).await.offers,
        [lita_offered(Some(daisy_walker::CODE), None)]
    );

    ready_everyone(&mut members).await;
    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    assert_eq!(
        recv_page_refusal(&mut members.tal_ws).await,
        CampaignPageRefusal::OfferUnanswered {
            card: lita_chantler::CODE,
            investigator: Some(daisy_walker::CODE),
        }
    );
    answer_offer(&mut members.tal_ws, 0, accepted(daisy_walker::CODE)).await;
    assert_eq!(
        recv_page_refusal(&mut members.tal_ws).await,
        CampaignPageRefusal::NotHolder {
            investigator: daisy_walker::CODE
        },
        "the creator doesn't answer for Sam's Daisy"
    );

    let view = answered_by(&mut members, false, accepted(daisy_walker::CODE)).await;
    assert_eq!(
        view.offers,
        [lita_offered(
            Some(daisy_walker::CODE),
            Some(accepted(daisy_walker::CODE))
        )]
    );
    let board = scenario_result::start(&mut members).await;
    assert_eq!(
        earned(&members, &daisy_walker::CODE).await,
        [lita_chantler::CODE]
    );
    let deck = seated_deck(&members, &daisy_walker::CODE)
        .await
        .expect("Daisy is seated");
    assert_eq!(litas(&deck), 1, "seated with Lita: {deck:?}");

    // The following scenario finishes too, and offers Lita to its lead again:
    // declined, and Daisy is still seated with the one she earned.
    let _ = scenario_result::resign(&mut members, board, 2).await;
    let _ = scenario_result::finish_page(&mut members).await;
    decline_every_offer(&mut members).await;
    ready_everyone(&mut members).await;
    tal_starts(&mut members).await;
    let deck = seated_deck(&members, &daisy_walker::CODE)
        .await
        .expect("Daisy is seated");
    assert_eq!(litas(&deck), 1, "every later Start seats her: {deck:?}");
}

/// Declined, Lita is left out. The Official FAQ: *"There is no rule
/// which allows you to remove cards from your deck at will."*, nor to add
/// one the campaign didn't give.
#[tokio::test]
async fn declining_leaves_lita_out() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;

    let view = answered_by(&mut members, false, OfferAnswer::Declined).await;
    assert_eq!(
        view.offers,
        [lita_offered(
            Some(daisy_walker::CODE),
            Some(OfferAnswer::Declined)
        )]
    );
    let _ = scenario_result::start(&mut members).await;

    assert_eq!(earned(&members, &daisy_walker::CODE).await, []);
    let deck = seated_deck(&members, &daisy_walker::CODE)
        .await
        .expect("Daisy is seated");
    assert_eq!(litas(&deck), 0, "{deck:?}");
}

/// An answer can change until Start, and then sticks. Abandoning the game that
/// Start made leaves the campaign on its page with the same last result: its
/// offer isn't asked again, and Lita isn't granted twice.
#[tokio::test]
async fn an_answer_changes_until_start_and_then_sticks() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;

    let _ = answered_by(&mut members, false, OfferAnswer::Declined).await;
    let view = answered_by(&mut members, false, accepted(daisy_walker::CODE)).await;
    assert_eq!(
        view.offers[0].answer,
        Some(accepted(daisy_walker::CODE)),
        "the last answer counts"
    );
    let _ = scenario_result::start(&mut members).await;
    answer_offer(&mut members.sam_ws, 0, OfferAnswer::Declined).await;
    assert_eq!(
        recv_page_refusal(&mut members.sam_ws).await,
        CampaignPageRefusal::Started
    );

    let (_, view) = abandon_seen_by_both(&mut members).await;
    assert_eq!(view.offers, [], "applied answers aren't asked again");
    assert_eq!(
        earned(&members, &daisy_walker::CODE).await,
        [lita_chantler::CODE],
        "she stays earned"
    );
    tal_starts(&mut members).await;
    assert_eq!(
        earned(&members, &daisy_walker::CODE).await,
        [lita_chantler::CODE]
    );
    let deck = seated_deck(&members, &daisy_walker::CODE)
        .await
        .expect("Daisy is seated");
    assert_eq!(litas(&deck), 1, "granted once: {deck:?}");
}

/// The whole route after an ending shaped like The Gathering's Resolution 3:
/// finish, add an investigator, mark them ready (their weakness is drawn),
/// answer the offer, Start. Nobody who played can play again, "nobody" is the
/// only answer until Wendy is added, and the creator gives her Lita.
#[tokio::test]
async fn after_everyone_is_killed_the_creator_gives_lita_to_an_investigator_added_since() {
    let mut members = scenario_result::begun_of(&KILLING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    let view = page_now(&members).await;
    assert_eq!(view.offers, [lita_offered(None, None)]);
    assert!(
        view.investigators
            .iter()
            .all(|seated| seated.fate == InvestigatorFate::Killed),
        "everyone who played was killed"
    );
    add_investigator(&mut members.sam_ws, &deck_link(DAISY_STARTER)).await;
    assert_eq!(
        recv_page_refusal(&mut members.sam_ws).await,
        CampaignPageRefusal::Used {
            investigator: daisy_walker::CODE
        },
        "nobody who played can play again"
    );
    answer_offer(&mut members.tal_ws, 0, accepted(wendy_adams::CODE)).await;
    assert_eq!(
        recv_page_refusal(&mut members.tal_ws).await,
        CampaignPageRefusal::NotSeated {
            investigator: wendy_adams::CODE
        },
        "nobody is the only answer until an investigator is added"
    );

    let _ = sam_adds_wendy(&mut members).await;
    let view = page_seen_by_both(&mut members, false, async |ws| {
        set_ready(ws, &wendy_adams::CODE, true).await;
    })
    .await;
    assert_eq!(
        view.so_far
            .record_of(&wendy_adams::CODE)
            .map(|wendy| wendy.basic_weaknesses.len()),
        Some(1),
        "her first mark draws her weakness"
    );
    answer_offer(&mut members.sam_ws, 0, accepted(wendy_adams::CODE)).await;
    assert_eq!(
        recv_page_refusal(&mut members.sam_ws).await,
        CampaignPageRefusal::NotCreator,
        "the creator chooses"
    );
    let view = answered_by(&mut members, true, accepted(wendy_adams::CODE)).await;
    assert_eq!(
        view.offers,
        [lita_offered(None, Some(accepted(wendy_adams::CODE)))]
    );

    tal_starts(&mut members).await;
    assert_eq!(
        earned(&members, &wendy_adams::CODE).await,
        [lita_chantler::CODE]
    );
    let deck = seated_deck(&members, &wendy_adams::CODE)
        .await
        .expect("Wendy is seated");
    assert_eq!(litas(&deck), 1, "{deck:?}");
    for killed in [roland_banks::CODE, daisy_walker::CODE] {
        assert_eq!(seated_deck(&members, &killed).await, None, "{killed:?}");
    }
}

/// Removing the investigator an offer naming nobody was given to
/// resets its answer to unanswered, as stored.
#[tokio::test]
async fn removing_the_investigator_lita_was_given_to_resets_the_answer() {
    let mut members = scenario_result::begun_of(&KILLING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    let _ = sam_adds_wendy(&mut members).await;
    let _ = answered_by(&mut members, true, accepted(wendy_adams::CODE)).await;

    remove_investigator(&mut members.sam_ws, &wendy_adams::CODE).await;
    let _ = recv_page(&mut members.sam_ws).await;
    let (_, view, _) = recv_page(&mut members.tal_ws).await;
    assert_eq!(view.offers, [lita_offered(None, None)]);

    let (view, _) = after_a_restart(&members).await;
    assert_eq!(view.offers, [lita_offered(None, None)], "as stored");
}

/// A member who leaves holding the investigator Lita was
/// given, not yet used, takes them out of the campaign, and the answer is
/// unanswered again.
#[tokio::test]
async fn the_answer_is_reset_when_the_holder_of_the_investigator_given_lita_leaves() {
    let mut members = scenario_result::begun_of(&KILLING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    let _ = sam_adds_wendy(&mut members).await;
    let _ = answered_by(&mut members, true, accepted(wendy_adams::CODE)).await;

    common::send(&mut members.sam_ws, &ClientMessage::LeaveCampaign).await;
    let (_, view, _) = recv_page(&mut members.tal_ws).await;
    assert_eq!(view.offers, [lita_offered(None, None)]);
    assert_eq!(
        page_now(&members).await.offers,
        [lita_offered(None, None)],
        "as stored"
    );
}

/// The killing campaign's first game is abandoned, which used Daisy, and she
/// sits out the second, which kills Roland alone and offers Lita to nobody.
/// Both sockets have read the page.
async fn daisy_outlived_the_ending_that_killed_roland() -> TwoMembers {
    let mut members = scenario_result::begun_of(&KILLING_CAMPAIGN).await;
    let _ = scenario_result::start(&mut members).await;
    let _ = abandon_seen_by_both(&mut members).await;
    let _ = page_seen_by_both(&mut members, false, async |ws| {
        sit_out(ws, &daisy_walker::CODE).await;
    })
    .await;
    let board = scenario_result::start(&mut members).await;
    let _ = scenario_result::resign(&mut members, board, 1).await;
    let view = scenario_result::finish_page(&mut members).await;
    assert_eq!(view.offers, [lita_offered(None, None)]);
    members
}

/// The guide's *"choose an investigator to earn the Lita Chantler card"* sets
/// no limit: Daisy, used by an abandoned game and sitting out, is given Lita,
/// and the Start that seats Daisy again includes the card. Roland, killed, is
/// refused.
#[tokio::test]
async fn the_creator_gives_lita_to_an_investigator_only_an_abandoned_game_seated() {
    let mut members = daisy_outlived_the_ending_that_killed_roland().await;
    answer_offer(&mut members.tal_ws, 0, accepted(roland_banks::CODE)).await;
    assert_eq!(
        recv_page_refusal(&mut members.tal_ws).await,
        CampaignPageRefusal::Killed {
            investigator: roland_banks::CODE
        }
    );

    let view = answered_by(&mut members, true, accepted(daisy_walker::CODE)).await;
    assert_eq!(
        view.offers,
        [lita_offered(None, Some(accepted(daisy_walker::CODE)))]
    );
    let view = page_seen_by_both(&mut members, false, async |ws| {
        return_to_play(ws, &daisy_walker::CODE).await;
    })
    .await;
    assert_eq!(
        view.offers,
        [lita_offered(None, Some(accepted(daisy_walker::CODE)))],
        "returning keeps the answer"
    );

    let _ = page_seen_by_both(&mut members, false, async |ws| {
        set_ready(ws, &daisy_walker::CODE, true).await;
    })
    .await;
    tal_starts(&mut members).await;
    assert_eq!(
        earned(&members, &daisy_walker::CODE).await,
        [lita_chantler::CODE]
    );
    let deck = seated_deck(&members, &daisy_walker::CODE)
        .await
        .expect("Daisy is seated");
    assert_eq!(litas(&deck), 1, "{deck:?}");
}

/// A used investigator stays in the campaign when their holder leaves, so the
/// answer giving them Lita stands.
#[tokio::test]
async fn the_answer_stands_when_the_holder_of_the_used_investigator_given_lita_leaves() {
    let mut members = daisy_outlived_the_ending_that_killed_roland().await;
    let _ = answered_by(&mut members, true, accepted(daisy_walker::CODE)).await;

    common::send(&mut members.sam_ws, &ClientMessage::LeaveCampaign).await;
    let (_, view, _) = recv_page(&mut members.tal_ws).await;
    let given = [lita_offered(None, Some(accepted(daisy_walker::CODE)))];
    assert_eq!(view.offers, given);

    let (view, _) = after_a_restart(&members).await;
    assert_eq!(view.offers, given, "as stored");
}

/// Every offer the page asks is declined by whoever answers it, the holder
/// of the investigator it names, or Tal, the creator, for one naming nobody,
/// and both sockets read the page each answer brings: for a test whose next
/// Start isn't about the offer.
pub(crate) async fn decline_every_offer(members: &mut TwoMembers) {
    let view = page_now(members).await;
    for asked in &view.offers {
        let by_tal = asked.investigator.as_ref().is_none_or(|named| {
            view.investigators
                .iter()
                .any(|seated| seated.investigator == *named && seated.holder == members.tal)
        });
        page_seen_by_both(members, by_tal, async |ws| {
            answer_offer(ws, asked.offer, OfferAnswer::Declined).await;
        })
        .await;
    }
}
