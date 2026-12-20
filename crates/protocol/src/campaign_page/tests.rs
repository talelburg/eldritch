//! Tal (1) created the campaign and Sam (2) joined it. Sam took Daisy, then
//! Tal Roland and Agnes, and Tal pressed Begin campaign.

use cards::impls::{agnes_baker, daisy_walker, roland_banks, wendy_adams};
use game_core::state::investigator::InvestigatorId;
use game_core::state::{ChaosBag, ChaosToken, Difficulty};

use super::*;
use crate::lobby::{Lobby, LobbyRefusal};

const TAL: AccountId = AccountId(1);
const SAM: AccountId = AccountId(2);

fn member(account: AccountId, name: &str) -> Member {
    Member {
        account,
        display_name: name.to_string(),
    }
}

fn seated(investigator: CardCode, holder: AccountId) -> CampaignInvestigator {
    CampaignInvestigator {
        investigator,
        holder,
        weakness: WeaknessChoice::Fixed,
    }
}

/// A record whose bag holds one token, so a test can tell it apart.
fn record() -> CampaignRecord {
    CampaignRecord::new(Difficulty::Standard, ChaosBag::new([ChaosToken::ElderSign]))
}

/// Tal's lobby, which Sam joined, with Sam's Daisy, then Tal's Roland and
/// Agnes, with Roland's weakness random.
fn lobby() -> Lobby {
    let mut lobby = Lobby::new(
        ScenarioId::new("the-gathering"),
        TAL,
        vec![member(TAL, "Tal")],
    );
    lobby.join(member(SAM, "Sam"));
    for (account, investigator) in [
        (SAM, daisy_walker::CODE),
        (TAL, roland_banks::CODE),
        (TAL, agnes_baker::CODE),
    ] {
        lobby
            .take(account, investigator)
            .expect("a free investigator");
    }
    lobby
        .set_weakness(TAL, &roland_banks::CODE, WeaknessChoice::Random)
        .expect("Tal holds Roland");
    lobby
}

fn begun() -> CampaignPage {
    lobby().begin(TAL, record()).expect("Tal may begin")
}

#[test]
fn begin_campaign_seats_the_picks_in_the_order_taken_and_the_first_leads() {
    let view = begun().view();
    assert_eq!(view.scenario_id, ScenarioId::new("the-gathering"));
    assert_eq!(view.members, [member(TAL, "Tal"), member(SAM, "Sam")]);
    assert_eq!(
        view.investigators,
        [
            seated(daisy_walker::CODE, SAM),
            CampaignInvestigator {
                weakness: WeaknessChoice::Random,
                ..seated(roland_banks::CODE, TAL)
            },
            seated(agnes_baker::CODE, TAL),
        ]
    );
    assert_eq!(view.lead, daisy_walker::CODE);
}

#[test]
fn begin_campaign_keeps_the_record_it_was_given() {
    assert_eq!(begun().record(), &record());
}

#[test]
fn only_the_creator_may_begin_and_a_lobby_with_no_picks_cannot() {
    assert_eq!(
        lobby().begin(SAM, record()).map(|page| page.view()),
        Err(LobbyRefusal::NotCreator)
    );
    let empty = Lobby::new(
        ScenarioId::new("the-gathering"),
        TAL,
        vec![member(TAL, "Tal")],
    );
    assert_eq!(
        empty.begin(TAL, record()).map(|page| page.view()),
        Err(LobbyRefusal::NoPicks)
    );
}

#[test]
fn a_new_member_joins_the_page_as_a_viewer() {
    let mut page = begun();
    assert!(page.join(member(AccountId(3), "Alex")));
    let view = page.view();
    assert_eq!(view.members.len(), 3);
    assert_eq!(view.investigators.len(), 3, "nobody is seated for Alex");
    assert!(!page.join(member(AccountId(3), "Alex")));
}

/// The investigators a Start seats, and the fixed weakness each brings.
fn roster(start: &Start) -> Vec<(CardCode, bool)> {
    start
        .roster
        .iter()
        .map(|entry| {
            let deck =
                decks::default_deck(&entry.investigator).expect("a default deck's investigator");
            (
                entry.investigator.clone(),
                !entry.needs_weakness && entry.deck.contains(&deck.weakness),
            )
        })
        .collect()
}

#[test]
fn start_seats_the_investigators_in_seating_order_each_with_its_default_deck_and_weakness() {
    let start = begun().start(TAL).expect("Tal may start");
    assert_eq!(start.scenario_id, ScenarioId::new("the-gathering"));
    assert_eq!(
        roster(&start),
        [
            (daisy_walker::CODE, true),
            (roland_banks::CODE, false),
            (agnes_baker::CODE, true)
        ],
        "Roland's weakness is random, the others' fixed"
    );
    assert!(start.roster[1].needs_weakness);
    assert_eq!(
        start.roster[0].deck.len(),
        33,
        "Daisy's 30 cards, her two signatures and her fixed weakness"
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
        view.creator,
        view.members.clone(),
        view.investigators.clone(),
        view.lead.clone(),
        record(),
    );
    assert_eq!(restored, page);
}
