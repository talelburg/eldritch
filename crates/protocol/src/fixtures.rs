//! The members, picks, investigators and offers the unit tests of the lobby,
//! the campaign page, the permission check and who a campaign waits on build
//! their campaigns from.

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use cards::decklist::Decklist;
use cards::impls::{emergency_cache, knife, lita_chantler};
use game_core::scenario::ScenarioId;
use game_core::state::InvestigatorFate;

use crate::campaign_page::CampaignInvestigator;
use crate::lobby::{ImportedDeck, Member, Pick};
use crate::membership::Membership;
use crate::offer::{AskedOffer, OfferAnswer};
use crate::AccountId;

/// The id of the campaign they play, Night of the Zealot.
pub(crate) const CAMPAIGN: &str = "night-of-the-zealot";

/// The member `account`, shown as `name`.
pub(crate) fn member(account: AccountId, name: &str) -> Member {
    Member {
        account,
        display_name: name.to_string(),
    }
}

/// How many cards [`decklist`] holds.
pub(crate) const DECKLIST_CARDS: usize = 4;

/// A small decklist for `investigator`: two Knives 01086 and two Emergency
/// Caches 01088, cards any investigator can seat.
pub(crate) fn decklist(investigator: CardCode) -> Decklist {
    Decklist {
        investigator,
        cards: BTreeMap::from([(knife::CODE, 2), (emergency_cache::CODE, 2)]),
        taboo: None,
        notes: Vec::new(),
        warnings: Vec::new(),
    }
}

/// [`decklist`] for `investigator`, as a member imports it from a link.
pub(crate) fn deck(investigator: CardCode) -> ImportedDeck {
    ImportedDeck {
        name: format!("{investigator}'s deck"),
        link: Some(format!("https://arkham.build/deck/view/{investigator}")),
        decklist: decklist(investigator),
    }
}

/// `account`'s pick of `investigator`, with [`deck`] imported for them, not
/// yet marked ready.
pub(crate) fn pick(investigator: CardCode, account: AccountId) -> Pick {
    Pick {
        investigator: investigator.clone(),
        account,
        deck: deck(investigator),
        ready: false,
    }
}

/// A campaign `creator` created, with `members` in the order they joined.
pub(crate) fn membership(creator: AccountId, members: &[(AccountId, &str)]) -> Membership {
    Membership::new(
        creator,
        members
            .iter()
            .map(|&(account, name)| member(account, name))
            .collect(),
    )
}

/// `pick`, marked ready.
pub(crate) fn ready(pick: Pick) -> Pick {
    Pick {
        ready: true,
        ..pick
    }
}

/// `picks` as the campaign page's investigators, in the same order.
pub(crate) fn seated(picks: Vec<Pick>) -> Vec<CampaignInvestigator> {
    picks
        .into_iter()
        .map(|pick| CampaignInvestigator {
            investigator: pick.investigator,
            holder: pick.account,
            decklist: pick.deck.decklist,
            link: pick.deck.link,
            ready: pick.ready,
            sitting_out: false,
            first_seated_for: None,
            deck_updated: false,
            fate: InvestigatorFate::Alive,
        })
        .collect()
}

/// `investigators`, each seated by a Start already: used.
pub(crate) fn used(investigators: Vec<CampaignInvestigator>) -> Vec<CampaignInvestigator> {
    investigators
        .into_iter()
        .map(|seated| CampaignInvestigator {
            first_seated_for: Some(ScenarioId::new("the-gathering")),
            ..seated
        })
        .collect()
}

/// Lita Chantler offered to `investigator`, or to nobody, at position 0, with
/// `answer`.
pub(crate) fn lita_offered(
    investigator: Option<CardCode>,
    answer: Option<OfferAnswer>,
) -> AskedOffer {
    AskedOffer {
        offer: 0,
        card: lita_chantler::CODE,
        investigator,
        answer,
    }
}
