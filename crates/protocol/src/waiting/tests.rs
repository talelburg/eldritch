//! Who each account is told a campaign waits on.
//!
//! Tal (1) created the campaign and holds Roland, Sam (2) holds Daisy, and
//! Alex (3) is a member holding nobody unless a test says so.

use cards::impls::{agnes_baker, daisy_walker, lita_chantler, roland_banks, wendy_adams};
use game_core::state::InvestigatorFate;

use super::*;
use crate::fixtures;

const TAL: AccountId = AccountId(1);
const SAM: AccountId = AccountId(2);
const ALEX: AccountId = AccountId(3);

/// What Tal, Sam and Alex are told, in that order.
fn told(waits_on: impl Fn(AccountId) -> WaitsOn) -> [WaitsOn; 3] {
    [TAL, SAM, ALEX].map(waits_on)
}

fn waiting_for(accounts: &[AccountId]) -> WaitsOn {
    WaitsOn::Others(accounts.to_vec())
}

// In the lobby.

#[test]
fn an_unready_pick_needs_its_member_and_everyone_else_waits_for_them() {
    let picks = [
        fixtures::pick(daisy_walker::CODE, SAM),
        fixtures::ready(fixtures::pick(roland_banks::CODE, TAL)),
    ];

    assert_eq!(
        told(|account| in_lobby(TAL, &picks, account)),
        [
            waiting_for(&[SAM]),
            WaitsOn::You(vec![Need::NotReady(daisy_walker::CODE)]),
            waiting_for(&[SAM]),
        ]
    );
}

/// Sam's two picks are two things for him to do, and one account to wait for.
#[test]
fn two_unready_picks_of_one_member_need_them_twice_and_name_them_once() {
    let picks = [
        fixtures::pick(daisy_walker::CODE, SAM),
        fixtures::pick(wendy_adams::CODE, SAM),
        fixtures::pick(agnes_baker::CODE, ALEX),
    ];

    assert_eq!(
        told(|account| in_lobby(TAL, &picks, account)),
        [
            waiting_for(&[SAM, ALEX]),
            WaitsOn::You(vec![
                Need::NotReady(daisy_walker::CODE),
                Need::NotReady(wendy_adams::CODE),
            ]),
            WaitsOn::You(vec![Need::NotReady(agnes_baker::CODE)]),
        ]
    );
}

#[test]
fn a_lobby_with_every_pick_ready_is_the_creators_to_begin() {
    let picks = [fixtures::ready(fixtures::pick(daisy_walker::CODE, SAM))];

    assert_eq!(
        told(|account| in_lobby(TAL, &picks, account)),
        [
            WaitsOn::You(vec![Need::Begin]),
            WaitsOn::CreatorToBegin,
            WaitsOn::CreatorToBegin,
        ]
    );
}

#[test]
fn an_empty_lobby_waits_for_an_investigator_and_needs_nobody() {
    assert_eq!(
        told(|account| in_lobby(TAL, &[], account)),
        [const { WaitsOn::Investigator }; 3]
    );
}

// Between scenarios.

fn membership() -> Membership {
    fixtures::membership(TAL, &[(TAL, "Tal"), (SAM, "Sam"), (ALEX, "Alex")])
}

/// Sam's Daisy, then Tal's Roland, both used and ready.
fn everyone_ready() -> Vec<CampaignInvestigator> {
    fixtures::used(fixtures::seated(vec![
        fixtures::ready(fixtures::pick(daisy_walker::CODE, SAM)),
        fixtures::ready(fixtures::pick(roland_banks::CODE, TAL)),
    ]))
}

/// [`everyone_ready`], with everyone's changed by `change`.
fn everyone(change: impl Fn(&mut CampaignInvestigator)) -> Vec<CampaignInvestigator> {
    let mut investigators = everyone_ready();
    investigators.iter_mut().for_each(change);
    investigators
}

/// Alex's Wendy, added since the last scenario and marked ready.
fn wendy_added() -> Vec<CampaignInvestigator> {
    fixtures::seated(vec![fixtures::ready(fixtures::pick(
        wendy_adams::CODE,
        ALEX,
    ))])
}

/// What Tal, Sam and Alex are told on the page of `investigators`, asking
/// `offers`, with the next scenario `built` or not.
fn told_on_the_page(
    investigators: &[CampaignInvestigator],
    offers: &[AskedOffer],
    built: bool,
) -> [WaitsOn; 3] {
    let membership = membership();
    told(|account| between_scenarios(&membership, investigators, offers, built, account))
}

/// The next scenario isn't built, and Daisy's mark is still Sam's to give.
#[test]
fn an_unready_investigator_needs_their_holder_whether_or_not_the_next_scenario_is_built() {
    let mut investigators = everyone_ready();
    investigators[0].ready = false;

    for built in [true, false] {
        assert_eq!(
            told_on_the_page(&investigators, &[], built),
            [
                waiting_for(&[SAM]),
                WaitsOn::You(vec![Need::NotReady(daisy_walker::CODE)]),
                waiting_for(&[SAM]),
            ],
            "built: {built}"
        );
    }
}

#[test]
fn two_unready_investigators_of_one_account_need_it_for_each() {
    let investigators = everyone(|seated| {
        seated.ready = false;
        seated.holder = TAL;
    });

    assert_eq!(
        told_on_the_page(&investigators, &[], true),
        [
            WaitsOn::You(vec![
                Need::NotReady(daisy_walker::CODE),
                Need::NotReady(roland_banks::CODE),
            ]),
            waiting_for(&[TAL]),
            waiting_for(&[TAL]),
        ]
    );
}

#[test]
fn an_investigator_sitting_out_or_killed_needs_nobody_to_ready_them() {
    let mut sat_out = everyone_ready();
    sat_out[0].ready = false;
    sat_out[0].sitting_out = true;
    let mut killed = everyone_ready();
    killed[0].ready = false;
    killed[0].fate = InvestigatorFate::Killed;

    for investigators in [sat_out, killed] {
        assert_eq!(
            told_on_the_page(&investigators, &[], true)[1],
            WaitsOn::CreatorToStart
        );
    }
}

/// Roland's offer is Tal's to answer, beside Sam's unready Daisy: the campaign
/// needs both at once.
#[test]
fn an_offer_naming_an_investigator_needs_their_holder() {
    let mut investigators = everyone_ready();
    investigators[0].ready = false;
    let offers = [fixtures::lita_offered(Some(roland_banks::CODE), None)];

    assert_eq!(
        told_on_the_page(&investigators, &offers, true),
        [
            WaitsOn::You(vec![Need::Offer {
                card: lita_chantler::CODE,
                investigator: roland_banks::CODE,
            }]),
            WaitsOn::You(vec![Need::NotReady(daisy_walker::CODE)]),
            waiting_for(&[SAM, TAL]),
        ]
    );
}

/// After the guide's Resolution 3 everyone who played is killed, and *"choose
/// an investigator to earn the Lita Chantler card"* has nobody to name.
#[test]
fn an_offer_naming_nobody_needs_the_creator_only_once_someone_can_be_given_it() {
    let mut investigators = everyone(|seated| seated.fate = InvestigatorFate::Killed);
    let offers = [fixtures::lita_offered(None, None)];
    assert_eq!(
        told_on_the_page(&investigators, &offers, false),
        [const { WaitsOn::Investigator }; 3]
    );

    investigators.extend(wendy_added());
    assert_eq!(
        told_on_the_page(&investigators, &offers, false),
        [
            WaitsOn::You(vec![Need::ChooseWhoEarns(lita_chantler::CODE)]),
            waiting_for(&[TAL]),
            waiting_for(&[TAL]),
        ]
    );
}

/// An abandoned game leaves an investigator used and alive, and the guide's
/// Resolution 3 lets the creator choose them.
#[test]
fn an_offer_naming_nobody_needs_the_creator_when_the_living_are_all_used() {
    let offers = [fixtures::lita_offered(None, None)];

    assert_eq!(
        told_on_the_page(&everyone_ready(), &offers, true),
        [
            WaitsOn::You(vec![Need::ChooseWhoEarns(lita_chantler::CODE)]),
            waiting_for(&[TAL]),
            waiting_for(&[TAL]),
        ]
    );
}

#[test]
fn an_answered_offer_needs_nobody() {
    let offers = [
        fixtures::lita_offered(Some(roland_banks::CODE), Some(OfferAnswer::Declined)),
        fixtures::lita_offered(None, Some(OfferAnswer::Declined)),
    ];

    assert_eq!(
        told_on_the_page(&everyone_ready(), &offers, true)[0],
        WaitsOn::You(vec![Need::Start])
    );
}

#[test]
fn a_campaign_nobody_is_playing_waits_for_an_investigator_built_or_not() {
    let investigators = everyone(|seated| {
        seated.sitting_out = true;
        seated.ready = false;
    });

    for built in [true, false] {
        assert_eq!(
            told_on_the_page(&investigators, &[], built),
            [const { WaitsOn::Investigator }; 3]
        );
    }
}

#[test]
fn with_nothing_else_left_an_unbuilt_scenario_needs_nobody() {
    assert_eq!(
        told_on_the_page(&everyone_ready(), &[], false),
        [const { WaitsOn::NextScenario }; 3]
    );
}

#[test]
fn with_nothing_else_left_it_is_the_creators_to_start() {
    assert_eq!(
        told_on_the_page(&everyone_ready(), &[], true),
        [
            WaitsOn::You(vec![Need::Start]),
            WaitsOn::CreatorToStart,
            WaitsOn::CreatorToStart,
        ]
    );
}
