//! The offer panel on the campaign page: each offer of the last scenario,
//! its answer so far, and the answers this account may give; and the
//! checklist line for one unanswered.
//!
//! After no resolution or Resolution 1 The Gathering offers Lita Chantler
//! 01117 to the lead, whose holder answers. After Resolution 3 it offers her
//! to nobody, and the creator chooses a living investigator of the
//! campaign, or nobody.

use card_dsl::card_data::CardCode;
use game_core::state::InvestigatorFate;
use leptos::task;
use protocol::campaign_page::CampaignPageView;
use protocol::offer::{AskedOffer, OfferAnswer};
use protocol::{AccountId, ClientMessage};
use wasm_bindgen_test::*;

use super::{mount_page, tals_page_with, used_first, used_page};
use crate::common::YOU;
use crate::lobby::{click, sent, texts, AGNES, DAISY, ROLAND, SAM};

/// Lita Chantler 01117.
pub(crate) const LITA: &str = "01117";

/// Lita offered as the result's first offer to `investigator`, or to
/// nobody, answered with `answer` so far.
fn lita_offered(investigator: Option<&str>, answer: Option<OfferAnswer>) -> AskedOffer {
    AskedOffer {
        offer: 0,
        card: CardCode::new(LITA),
        investigator: investigator.map(CardCode::new),
        answer,
    }
}

/// Sam's Daisy and Tal's Roland, both used and ready, after a scenario that
/// offered Lita to Daisy, answered with `answer` so far.
pub(super) fn offered_to_daisy(answer: Option<OfferAnswer>) -> CampaignPageView {
    let mut view = used_page();
    view.offers = vec![lita_offered(Some(DAISY), answer)];
    view
}

/// Daisy and Roland killed by Resolution 3, Sam's Agnes added since and not
/// yet used, and Lita offered to nobody, answered with `answer` so far.
fn offered_to_nobody(answer: Option<OfferAnswer>) -> CampaignPageView {
    let mut view = used_first(
        tals_page_with(&[(DAISY, SAM), (ROLAND, YOU), (AGNES, SAM)]),
        2,
    );
    for seated in view.investigators.iter_mut().take(2) {
        seated.fate = InvestigatorFate::Killed;
    }
    view.offers = vec![lita_offered(None, answer)];
    view
}

/// Accepted for `investigator`.
pub(super) fn accepted(investigator: &str) -> OfferAnswer {
    OfferAnswer::Accepted {
        investigator: CardCode::new(investigator),
    }
}

#[wasm_bindgen_test]
async fn the_holder_of_the_investigator_named_accepts_or_declines() {
    let mut handle = mount_page(offered_to_daisy(None), SAM, false).await;

    assert_eq!(
        texts(&handle, ".offers .offer-text"),
        ["Lita Chantler is offered to Daisy Walker."]
    );
    assert_eq!(texts(&handle, ".offers .offer-answer"), ["Unanswered."]);
    assert_eq!(
        texts(&handle, ".offers button.offer-choice"),
        ["Accept", "Decline"]
    );
    click(&handle, ".offers button.offer-choice");
    task::tick().await;
    match sent(&mut handle) {
        ClientMessage::AnswerOffer { offer, answer } => {
            assert_eq!((offer, answer), (0, accepted(DAISY)));
        }
        other => panic!("expected an AnswerOffer, got {other:?}"),
    }
}

#[wasm_bindgen_test]
async fn another_member_sees_the_offer_and_its_answer_with_nothing_to_press() {
    let handle = mount_page(offered_to_daisy(Some(accepted(DAISY))), YOU, false).await;

    assert_eq!(texts(&handle, ".offers .offer-answer"), ["Accepted."]);
    assert_eq!(
        texts(&handle, ".offers button.offer-choice"),
        Vec::<String>::new(),
        "Tal, the creator, doesn't answer for Sam's Daisy"
    );
}

#[wasm_bindgen_test]
async fn the_answer_given_so_far_is_pressed_and_can_change() {
    let handle = mount_page(offered_to_daisy(Some(OfferAnswer::Declined)), SAM, false).await;

    assert_eq!(
        texts(&handle, ".offers button.offer-choice.chosen"),
        ["Decline"]
    );
    assert_eq!(
        texts(&handle, ".offers button.offer-choice:not([disabled])"),
        ["Accept", "Decline"]
    );
}

#[wasm_bindgen_test]
async fn start_waits_for_the_offer_and_the_checklist_names_who_answers() {
    let handle = mount_page(offered_to_daisy(None), YOU, false).await;

    assert_eq!(
        texts(&handle, ".campaign-page .checklist li"),
        ["Lita Chantler's offer is unanswered (Sam)."]
    );
    assert_eq!(
        texts(&handle, ".campaign-page button.start[disabled]").len(),
        1
    );
}

/// An offer whose investigator's holder has left is unanswered until the
/// investigator is handed to a member.
#[wasm_bindgen_test]
async fn an_offer_whose_holder_has_left_says_so_on_the_checklist() {
    let mut view = offered_to_daisy(None);
    view.investigators[0].holder = AccountId(9);
    let handle = mount_page(view, YOU, false).await;

    assert_eq!(
        texts(&handle, ".campaign-page .checklist li"),
        ["Lita Chantler's offer is unanswered (holder has left)."]
    );
}

/// Roland, used by an abandoned game, sat out the one that killed Daisy.
#[wasm_bindgen_test]
async fn the_creator_gives_lita_to_any_living_investigator_or_to_nobody() {
    let mut view = offered_to_nobody(None);
    view.investigators[1].fate = InvestigatorFate::Alive;
    view.investigators[1].sitting_out = true;
    let mut handle = mount_page(view, YOU, false).await;

    assert_eq!(
        texts(&handle, ".offers .offer-text"),
        ["Lita Chantler is offered to an investigator chosen by Tal."]
    );
    assert_eq!(
        texts(&handle, ".offers button.offer-choice"),
        ["Roland Banks", "Agnes Baker", "Nobody"],
        "Daisy, killed, isn't listed"
    );
    click(&handle, ".offers button.offer-choice");
    task::tick().await;
    match sent(&mut handle) {
        ClientMessage::AnswerOffer { offer, answer } => {
            assert_eq!((offer, answer), (0, accepted(ROLAND)));
        }
        other => panic!("expected an AnswerOffer, got {other:?}"),
    }
    assert_eq!(
        texts(&handle, ".campaign-page .checklist li"),
        ["Lita Chantler's offer is unanswered (Tal)."]
    );
}

#[wasm_bindgen_test]
async fn nobody_is_the_only_choice_until_an_investigator_is_added() {
    let mut view = offered_to_nobody(None);
    view.investigators.pop();
    let handle = mount_page(view, YOU, false).await;

    assert_eq!(texts(&handle, ".offers button.offer-choice"), ["Nobody"]);
}

#[wasm_bindgen_test]
async fn only_the_creator_answers_an_offer_naming_nobody() {
    let handle = mount_page(offered_to_nobody(Some(accepted(AGNES))), SAM, false).await;

    assert_eq!(
        texts(&handle, ".offers .offer-answer"),
        ["Given to Agnes Baker."]
    );
    assert_eq!(
        texts(&handle, ".offers button.offer-choice"),
        Vec::<String>::new()
    );
}

#[wasm_bindgen_test]
async fn a_page_with_no_offer_has_no_panel() {
    let mut view = offered_to_daisy(None);
    view.offers.clear();
    let handle = mount_page(view, YOU, false).await;

    assert_eq!(texts(&handle, ".offers").len(), 0);
}
