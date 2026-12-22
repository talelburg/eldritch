//! The members and picks the lobby, campaign page and permission unit tests
//! build their campaigns from.

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use cards::decklist::Decklist;
use cards::impls::{emergency_cache, knife};

use crate::lobby::{ImportedDeck, Member, Pick};
use crate::membership::Membership;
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
