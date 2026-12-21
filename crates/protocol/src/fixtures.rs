//! The members and picks the lobby, campaign page and permission unit tests
//! build their campaigns from.

use card_dsl::card_data::CardCode;
use cards::decks::WeaknessChoice;

use crate::lobby::{Member, Pick};
use crate::membership::Membership;
use crate::AccountId;

/// The member `account`, shown as `name`.
pub(crate) fn member(account: AccountId, name: &str) -> Member {
    Member {
        account,
        display_name: name.to_string(),
    }
}

/// `account`'s pick of `investigator`, with its weakness fixed.
pub(crate) fn pick(investigator: CardCode, account: AccountId) -> Pick {
    Pick {
        investigator,
        account,
        weakness: WeaknessChoice::Fixed,
        deck: None,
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
