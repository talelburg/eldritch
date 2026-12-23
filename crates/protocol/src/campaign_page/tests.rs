//! The campaign page's commands, on a campaign Tal (1) created and Sam (2)
//! joined.
//!
//! Sam took Daisy, then Tal Roland and Agnes, and Tal pressed Begin campaign.

use std::collections::BTreeMap;

use cards::impls::{
    agnes_baker, amnesia, daisy_walker, dr_milan_christopher, dr_milan_christopher_t1, elusive,
    elusive_t4, paranoia, roland_banks, wendy_adams,
};
use cards::taboo;
use cards::weakness_pool::{self, PoolShortfall};
use game_core::scenario::ScenarioEnding;
use game_core::state::investigator::InvestigatorId;
use game_core::state::{ChaosBag, ChaosToken, Difficulty, InvestigatorFate};

use super::*;
use crate::fixtures;
use crate::lobby::{Lobby, LobbyRefusal};
use crate::scenario_result::StoredResult;
use crate::GameId;

const TAL: AccountId = AccountId(1);
const SAM: AccountId = AccountId(2);

/// When the campaign was created.
const CREATED_AT: i64 = 1;
/// When its players pressed End campaign.
const ENDED_AT: i64 = 9;

/// `investigator`, held by `holder` and marked ready, as Begin campaign seats
/// a ready pick.
fn seated(investigator: CardCode, holder: AccountId) -> CampaignInvestigator {
    CampaignInvestigator {
        decklist: fixtures::decklist(investigator.clone()),
        link: fixtures::deck(investigator.clone()).link,
        investigator,
        holder,
        ready: true,
        sitting_out: false,
        first_seated_for: None,
        deck_updated: false,
        fate: InvestigatorFate::Alive,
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
        fixtures::CAMPAIGN.to_string(),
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
        CREATED_AT,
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
    assert_eq!(
        view.ahead,
        Ahead::Next(NextScenario {
            scenario: ScenarioId::new("the-gathering"),
            built: true
        })
    );
    assert_eq!(view.created_at, CREATED_AT);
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
    assert_eq!(view.lead, Some(daisy_walker::CODE));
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
            .begin(TAL, CREATED_AT, true, record(), &[], |_| 0)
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
        fixtures::CAMPAIGN.to_string(),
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

/// The deck Start seats Daisy with when hers, of one Dr. Milan Christopher
/// 01033 and one Elusive 01050, is on the taboo list `taboo`.
fn seated_on_list(taboo: Option<u32>) -> Vec<CardCode> {
    let mut page = begun();
    let decklist = &mut page.investigators[0].decklist;
    decklist.cards = BTreeMap::from([(dr_milan_christopher::CODE, 1), (elusive::CODE, 1)]);
    decklist.taboo = taboo;
    let start = page.start(TAL).expect("Tal may start");
    assert_eq!(
        page.investigators[0]
            .decklist
            .cards
            .keys()
            .collect::<Vec<_>>(),
        [&dr_milan_christopher::CODE, &elusive::CODE],
        "the decklist keeps the printed codes"
    );
    let mut deck = start.roster[0].deck.clone();
    assert_eq!(deck.pop(), Some(amnesia::CODE), "the basic weakness");
    deck
}

/// The lists changed Dr. Milan from the first, and Elusive's text from the
/// fourth: before it they changed only its experience cost.
#[test]
fn start_seats_each_card_as_the_version_on_the_decks_own_taboo_list() {
    const DR_MILAN: CardCode = dr_milan_christopher::CODE;
    const DR_MILAN_T1: CardCode = dr_milan_christopher_t1::CODE;
    const ELUSIVE: CardCode = elusive::CODE;
    const ELUSIVE_T4: CardCode = elusive_t4::CODE;
    for (list, seated) in [
        (None, [DR_MILAN, ELUSIVE]),
        (Some(3), [DR_MILAN_T1, ELUSIVE]),
        (Some(4), [DR_MILAN_T1, ELUSIVE_T4]),
        (Some(10), [DR_MILAN_T1, ELUSIVE_T4]),
        (Some(taboo::newest_list() + 1), [DR_MILAN_T1, ELUSIVE_T4]),
    ] {
        assert_eq!(seated_on_list(list), seated, "list {list:?}");
    }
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
    assert_eq!(view.lead, Some(daisy_walker::CODE));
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
    assert_eq!(view.lead, Some(roland_banks::CODE));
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
        view.so_far.campaign.clone(),
        view.created_at,
        Sequence::Next(view.next().expect("a next scenario").clone()),
        view.membership.clone(),
        view.investigators.clone(),
        view.lead.clone(),
        page.record().clone(),
    );
    assert_eq!(restored, page);
}

/// [`begun`]'s page after its first Start, every investigator used, with
/// `record` in place of the one Begin campaign dealt, as the page is read
/// back.
fn after_a_start(record: impl FnOnce(&CampaignRecord) -> CampaignRecord) -> CampaignPage {
    let page = begun();
    let view = page.view();
    CampaignPage::new(
        view.so_far.campaign.clone(),
        view.created_at,
        Sequence::Next(view.next().expect("a next scenario").clone()),
        view.membership,
        view.investigators
            .into_iter()
            .map(|seated| CampaignInvestigator {
                first_seated_for: Some(ScenarioId::new("the-gathering")),
                ..seated
            })
            .collect(),
        view.lead,
        record(page.record()),
    )
}

/// [`after_a_start`] with the record Begin campaign dealt.
fn used() -> CampaignPage {
    after_a_start(Clone::clone)
}

/// Each investigator of `page`, in seating order, with whether they sit out
/// and whether they are ready.
fn standing_of(page: &CampaignPage) -> Vec<(CardCode, bool, bool)> {
    page.view()
        .investigators
        .into_iter()
        .map(|seated| (seated.investigator, seated.sitting_out, seated.ready))
        .collect()
}

#[test]
fn sitting_the_lead_out_takes_their_mark_back_and_the_first_investigator_playing_leads() {
    let mut page = used();
    page.sit_out(SAM, &daisy_walker::CODE)
        .expect("Sam holds Daisy");
    assert_eq!(
        standing_of(&page),
        [
            (daisy_walker::CODE, true, false),
            (roland_banks::CODE, false, true),
            (agnes_baker::CODE, false, true),
        ]
    );
    assert_eq!(page.view().lead, Some(roland_banks::CODE));
}

#[test]
fn start_seats_only_the_investigators_playing_in_seating_order() {
    let mut page = used();
    page.sit_out(TAL, &roland_banks::CODE)
        .expect("Tal holds Roland");
    let start = page.start(TAL).expect("Daisy and Agnes are ready");
    assert_eq!(
        roster(&start),
        [
            (daisy_walker::CODE, Some(amnesia::CODE)),
            (agnes_baker::CODE, Some(paranoia::CODE))
        ]
    );
    assert_eq!(start.lead, 0);
    assert_eq!(
        start.assignment,
        Assignment::from_iter([(InvestigatorId(1), SAM), (InvestigatorId(2), TAL)])
    );
}

#[test]
fn start_leads_with_the_lead_by_their_position_among_those_playing() {
    let mut page = used();
    page.set_lead(TAL, &agnes_baker::CODE)
        .expect("Agnes is playing");
    page.sit_out(TAL, &roland_banks::CODE)
        .expect("Tal holds Roland");
    assert_eq!(page.start(TAL).map(|start| start.lead), Ok(1));
}

#[test]
fn an_investigator_returns_unready_in_their_place_and_the_lead_stays() {
    let mut page = used();
    page.sit_out(SAM, &daisy_walker::CODE)
        .expect("Sam holds Daisy");
    page.return_to_play(TAL, &daisy_walker::CODE)
        .expect("the creator returns Daisy");
    assert_eq!(
        standing_of(&page),
        [
            (daisy_walker::CODE, false, false),
            (roland_banks::CODE, false, true),
            (agnes_baker::CODE, false, true),
        ]
    );
    assert_eq!(page.view().lead, Some(roland_banks::CODE));
}

#[test]
fn with_nobody_playing_there_is_no_lead_and_the_first_to_return_leads() {
    let mut page = used();
    for investigator in [daisy_walker::CODE, roland_banks::CODE, agnes_baker::CODE] {
        page.sit_out(TAL, &investigator)
            .expect("the creator sits anyone out");
    }
    assert_eq!(page.view().lead, None);
    assert_eq!(
        page.start(TAL).map(|start| start.lead),
        Err(CampaignPageRefusal::NobodyPlaying)
    );
    page.return_to_play(TAL, &agnes_baker::CODE)
        .expect("Agnes sits out");
    assert_eq!(page.view().lead, Some(agnes_baker::CODE));
}

/// A lead the record says was killed is no longer
/// playing, so the page, read back, leads with the first investigator who
/// is. The page carries each investigator's fate from the record.
#[test]
fn a_lead_the_record_says_was_killed_moves_to_the_first_investigator_playing() {
    let page = after_a_start(|record| {
        let mut daisy = record.investigator_entry(&daisy_walker::CODE);
        daisy.fate = InvestigatorFate::Killed;
        record.clone().with_investigator(daisy_walker::CODE, daisy)
    });
    let view = page.view();
    assert_eq!(view.lead, Some(roland_banks::CODE));
    assert_eq!(view.investigators[0].fate, InvestigatorFate::Killed);
    assert_eq!(
        roster(&page.start(TAL).expect("Roland and Agnes are ready"))
            .into_iter()
            .map(|(investigator, _)| investigator)
            .collect::<Vec<_>>(),
        [roland_banks::CODE, agnes_baker::CODE],
        "Daisy isn't seated"
    );
}

#[test]
fn after_end_campaign_every_command_is_refused_as_ended() {
    let mut page = used();
    assert_eq!(page.view().ended(), None);
    page.end_campaign(TAL, ENDED_AT)
        .expect("Tal may end it after a Start");
    assert_eq!(
        page.view().ended(),
        Some(&Ended {
            how: HowItEnded::ByThePlayers,
            at: ENDED_AT
        })
    );
    assert_eq!(
        page.set_ready(SAM, &daisy_walker::CODE, false, &[], |_| 0),
        Err(CampaignPageRefusal::Ended)
    );
    assert_eq!(page.start(TAL), Err(CampaignPageRefusal::Ended));
}

/// Every investigator [`begun`] seats.
const ALL_THREE: [CardCode; 3] = [daisy_walker::CODE, roland_banks::CODE, agnes_baker::CODE];

/// [`after_a_start`] with the investigators `lost` each come to `fate`.
fn with_fate(lost: &[CardCode], fate: InvestigatorFate) -> CampaignPage {
    after_a_start(|record| {
        lost.iter().fold(record.clone(), |record, investigator| {
            let mut entry = record.investigator_entry(investigator);
            entry.fate = fate;
            record.with_investigator(investigator.clone(), entry)
        })
    })
}

/// The Gathering, finished at `finished_at` with nothing to tell.
fn finished(finished_at: i64) -> FinishedScenario {
    FinishedScenario {
        game: GameId::new("a-game"),
        scenario: ScenarioId::new("the-gathering"),
        ending: ScenarioEnding::NoResolution,
        finished_at,
        record_at_start: None,
        record: record(),
        result: StoredResult {
            experience: BTreeMap::new(),
            offers: Vec::new(),
        },
    }
}

/// With Daisy, Roland and Agnes killed, nobody at all can play
/// once they are every investigator there is, and the page has ended when the
/// last scenario finished. While Wendy is still unused, or one of them alive,
/// it hasn't.
#[test]
fn a_campaign_nobody_can_play_has_ended() {
    let ended = |page: CampaignPage, playable: &[CardCode]| {
        page.with_finished(vec![finished(5), finished(7)], None)
            .with_ended(None, || playable.to_vec())
            .view()
            .ended()
            .cloned()
    };
    let killed = |investigators: &[CardCode]| with_fate(investigators, InvestigatorFate::Killed);
    assert_eq!(
        ended(killed(&ALL_THREE), &ALL_THREE),
        Some(Ended {
            how: HowItEnded::NobodyCanPlay,
            at: 7
        })
    );
    let with_wendy = [ALL_THREE.as_slice(), &[wendy_adams::CODE]].concat();
    assert_eq!(
        ended(killed(&ALL_THREE), &with_wendy),
        None,
        "Wendy can still be added"
    );
    assert_eq!(
        ended(killed(&ALL_THREE[..2]), &ALL_THREE),
        None,
        "Agnes is alive"
    );
    assert_eq!(
        ended(used(), &[]),
        None,
        "an investigator alive plays on, whatever the corpus"
    );
}

/// `page`, its two scenarios finished and its sequence over, read as won, with
/// Daisy, Roland and Agnes every investigator there is.
fn won(page: CampaignPage, ended_by_players: Option<i64>) -> CampaignPage {
    CampaignPage {
        sequence: Sequence::Over(CampaignReading::Won),
        ..page
    }
    .with_finished(vec![finished(5), finished(7)], None)
    .with_ended(ended_by_players, || ALL_THREE.to_vec())
}

/// The guide prints *"The investigators win!"* whatever the ending's trauma
/// did to the last of them.
#[test]
fn a_won_campaign_reads_won_though_everyone_was_driven_insane_and_nobody_is_left() {
    let page = won(with_fate(&ALL_THREE, InvestigatorFate::Insane), None);
    assert_eq!(
        page.view().ended(),
        Some(&Ended {
            how: HowItEnded::SequenceOver {
                reading: CampaignReading::Won,
                scenarios: 2
            },
            at: 7
        })
    );
}

/// End campaign comes before both the sequence and nobody being left.
#[test]
fn a_campaign_its_players_ended_has_ended_by_them_whatever_else_is_true_of_it() {
    let by_the_players = Ended {
        how: HowItEnded::ByThePlayers,
        at: ENDED_AT,
    };
    for page in [
        used().with_ended(Some(ENDED_AT), Vec::new),
        with_fate(&ALL_THREE, InvestigatorFate::Killed)
            .with_ended(Some(ENDED_AT), || ALL_THREE.to_vec()),
        won(
            with_fate(&ALL_THREE, InvestigatorFate::Insane),
            Some(ENDED_AT),
        ),
    ] {
        assert_eq!(page.view().ended(), Some(&by_the_players));
    }
}
