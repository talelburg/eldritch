//! The campaign page's commands, on a campaign Tal (1) created and Sam (2)
//! joined.
//!
//! Sam took Daisy, then Tal Roland and Agnes, and Tal pressed Begin campaign.

use cards::impls::{agnes_baker, amnesia, daisy_walker, paranoia, roland_banks, wendy_adams};
use cards::weakness_pool::{self, PoolShortfall};
use game_core::state::investigator::InvestigatorId;
use game_core::state::{ChaosBag, ChaosToken, Difficulty};

use super::*;
use crate::fixtures;
use crate::lobby::{Lobby, LobbyRefusal};

const TAL: AccountId = AccountId(1);
const SAM: AccountId = AccountId(2);

/// `investigator`, held by `holder` and marked ready, as Begin campaign seats
/// a ready pick.
fn seated(investigator: CardCode, holder: AccountId) -> CampaignInvestigator {
    CampaignInvestigator {
        decklist: fixtures::decklist(investigator.clone()),
        investigator,
        holder,
        ready: true,
    }
}

/// A record whose bag holds one token, so a test can tell it apart.
fn record() -> CampaignRecord {
    CampaignRecord::new(Difficulty::Standard, ChaosBag::new([ChaosToken::ElderSign]))
}

/// Tal's lobby, which Sam joined, with Sam's Daisy, then Tal's Roland and
/// Agnes, each marked ready by their holder.
fn lobby() -> Lobby {
    let mut lobby = Lobby::new(
        ScenarioId::new("the-gathering"),
        fixtures::membership(TAL, &[(TAL, "Tal")]),
    );
    lobby.join(fixtures::member(SAM, "Sam"));
    for (account, investigator) in [
        (SAM, daisy_walker::CODE),
        (TAL, roland_banks::CODE),
        (TAL, agnes_baker::CODE),
    ] {
        lobby
            .import(account, None, fixtures::deck(investigator.clone()))
            .expect("a free investigator");
        lobby
            .set_ready(account, &investigator, true)
            .expect("their holder marks them ready");
    }
    lobby
}

/// `lobby` begun by `account` with `record`, dealing from the core weakness
/// pool and drawing its first card left.
fn begin(lobby: &Lobby, account: AccountId) -> Result<CampaignPage, LobbyRefusal> {
    lobby.begin(
        account,
        true,
        record(),
        weakness_pool::weakness_pool(),
        |_| 0,
    )
}

fn begun() -> CampaignPage {
    begin(&lobby(), TAL).expect("Tal may begin")
}

#[test]
fn begin_campaign_seats_the_picks_in_the_order_taken_and_the_first_leads() {
    let view = begun().view();
    assert_eq!(view.scenario_id, ScenarioId::new("the-gathering"));
    assert_eq!(
        view.membership,
        fixtures::membership(TAL, &[(TAL, "Tal"), (SAM, "Sam")])
    );
    assert_eq!(
        view.investigators,
        [
            seated(daisy_walker::CODE, SAM),
            seated(roland_banks::CODE, TAL),
            seated(agnes_baker::CODE, TAL),
        ]
    );
    assert_eq!(view.lead, daisy_walker::CODE);
}

/// Each draw is the first card the pool has left, in seating order: Daisy
/// draws the first of its two Amnesias 01096, Roland the second, and Agnes
/// the first of its two Paranoias 01097.
#[test]
fn begin_campaign_deals_each_investigator_a_basic_weakness_into_the_record() {
    let page = begun();
    let dealt = |code: CardCode| {
        page.record().investigators()[&code]
            .basic_weaknesses
            .clone()
    };
    assert_eq!(dealt(daisy_walker::CODE), [amnesia::CODE]);
    assert_eq!(dealt(roland_banks::CODE), [amnesia::CODE]);
    assert_eq!(dealt(agnes_baker::CODE), [paranoia::CODE]);
    assert_eq!(page.record().chaos_bag(), record().chaos_bag());
}

/// The three random basic weaknesses can't be dealt from an empty pool.
#[test]
fn begin_campaign_is_refused_when_the_pool_is_too_small() {
    assert_eq!(
        lobby()
            .begin(TAL, true, record(), &[], |_| 0)
            .map(|page| page.view()),
        Err(LobbyRefusal::WeaknessPoolShortfall(PoolShortfall {
            needed: 3,
            available: 0
        }))
    );
}

#[test]
fn only_the_creator_may_begin_and_a_lobby_with_no_picks_cannot() {
    assert_eq!(
        begin(&lobby(), SAM).map(|page| page.view()),
        Err(LobbyRefusal::NotCreator)
    );
    let empty = Lobby::new(
        ScenarioId::new("the-gathering"),
        fixtures::membership(TAL, &[(TAL, "Tal")]),
    );
    assert_eq!(
        begin(&empty, TAL).map(|page| page.view()),
        Err(LobbyRefusal::NoPicks)
    );
}

#[test]
fn a_new_member_joins_the_page_as_a_viewer() {
    let mut page = begun();
    assert!(page.join(fixtures::member(AccountId(3), "Alex")));
    let view = page.view();
    assert_eq!(view.membership.members.len(), 3);
    assert_eq!(view.investigators.len(), 3, "nobody is seated for Alex");
    assert!(!page.join(fixtures::member(AccountId(3), "Alex")));
}

/// The investigators a Start seats, and the last card of each deck.
fn roster(start: &Start) -> Vec<(CardCode, Option<CardCode>)> {
    start
        .roster
        .iter()
        .map(|entry| (entry.investigator.clone(), entry.deck.last().cloned()))
        .collect()
}

#[test]
fn start_seats_the_investigators_in_seating_order_each_with_the_weakness_begin_dealt() {
    let start = begun().start(TAL).expect("Tal may start");
    assert_eq!(start.scenario_id, ScenarioId::new("the-gathering"));
    assert_eq!(
        roster(&start),
        [
            (daisy_walker::CODE, Some(amnesia::CODE)),
            (roland_banks::CODE, Some(amnesia::CODE)),
            (agnes_baker::CODE, Some(paranoia::CODE))
        ],
        "each deck ends with the basic weakness the record keeps"
    );
    assert_eq!(
        start.roster[0].deck.len(),
        fixtures::DECKLIST_CARDS + 1,
        "Daisy's decklist and her basic weakness"
    );
}

#[test]
fn start_gives_each_seated_investigator_to_their_holder() {
    let start = begun().start(TAL).expect("Tal may start");
    assert_eq!(
        start.assignment,
        Assignment::from_iter([
            (InvestigatorId(1), SAM),
            (InvestigatorId(2), TAL),
            (InvestigatorId(3), TAL),
        ])
    );
}

#[test]
fn start_leads_with_the_lead_by_their_position_in_the_seating() {
    let mut page = begun();
    assert_eq!(page.start(TAL).map(|start| start.lead), Ok(0));
    page.set_lead(TAL, &agnes_baker::CODE)
        .expect("Agnes is seated");
    assert_eq!(page.start(TAL).map(|start| start.lead), Ok(2));
}

#[test]
fn only_the_creator_may_start() {
    assert_eq!(
        begun().start(SAM).map(|start| start.lead),
        Err(CampaignPageRefusal::NotCreator)
    );
}

#[test]
fn the_creator_moves_an_investigator_earlier_and_the_lead_stays_with_its_investigator() {
    let mut page = begun();
    page.move_in_seating(TAL, &agnes_baker::CODE, Direction::Earlier)
        .expect("Agnes has a neighbour before her");
    let view = page.view();
    let order: Vec<_> = view
        .investigators
        .iter()
        .map(|seated| seated.investigator.clone())
        .collect();
    assert_eq!(
        order,
        [daisy_walker::CODE, agnes_baker::CODE, roland_banks::CODE]
    );
    assert_eq!(view.lead, daisy_walker::CODE);
}

#[test]
fn a_lead_set_by_the_creator_stays_with_its_investigator_across_moves() {
    let mut page = begun();
    page.set_lead(TAL, &roland_banks::CODE)
        .expect("Roland is seated");
    page.move_in_seating(TAL, &roland_banks::CODE, Direction::Later)
        .expect("Roland has a neighbour after him");
    page.move_in_seating(TAL, &daisy_walker::CODE, Direction::Later)
        .expect("Daisy has a neighbour after her");
    let view = page.view();
    let order: Vec<_> = view
        .investigators
        .iter()
        .map(|seated| seated.investigator.clone())
        .collect();
    assert_eq!(
        order,
        [agnes_baker::CODE, daisy_walker::CODE, roland_banks::CODE]
    );
    assert_eq!(view.lead, roland_banks::CODE);
}

#[test]
fn a_refused_command_changes_nothing() {
    let mut page = begun();
    let before = page.clone();
    assert_eq!(
        page.move_in_seating(TAL, &daisy_walker::CODE, Direction::Earlier),
        Err(CampaignPageRefusal::NoNeighbour {
            investigator: daisy_walker::CODE
        })
    );
    assert_eq!(
        page.set_lead(SAM, &roland_banks::CODE),
        Err(CampaignPageRefusal::NotCreator)
    );
    assert_eq!(
        page.set_lead(TAL, &wendy_adams::CODE),
        Err(CampaignPageRefusal::NotSeated {
            investigator: wendy_adams::CODE
        })
    );
    assert_eq!(page, before);
}

#[test]
fn a_stored_page_keeps_its_seating_lead_and_record() {
    let mut page = begun();
    page.set_lead(TAL, &agnes_baker::CODE)
        .expect("Agnes is seated");
    let view = page.view();
    let restored = CampaignPage::new(
        view.scenario_id.clone(),
        view.scenario_built,
        view.membership.clone(),
        view.investigators.clone(),
        view.lead.clone(),
        page.record().clone(),
    );
    assert_eq!(restored, page);
}
