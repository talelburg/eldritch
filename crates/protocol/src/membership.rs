//! Who a campaign belongs to: its creator and its members, which every stage
//! of it carries, the lobby, the campaign page and a game being played.

use serde::{Deserialize, Serialize};

use crate::lobby::Member;
use crate::AccountId;

/// A campaign's creator and every member, in the order they joined.
///
/// A view carries it flattened, so its fields sit beside the view's own on
/// the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Membership {
    /// The account that created the campaign, which controls it.
    pub creator: AccountId,
    /// Every member, in the order they joined, the creator first.
    pub members: Vec<Member>,
}

impl Membership {
    /// The membership of a campaign `creator` created, with `members` in the
    /// order they joined.
    #[must_use]
    pub fn new(creator: AccountId, members: Vec<Member>) -> Self {
        Self { creator, members }
    }

    /// Whether `account` is a member.
    #[must_use]
    pub fn is_member(&self, account: AccountId) -> bool {
        self.members.iter().any(|member| member.account == account)
    }

    /// Add `member` at the end of the members, unless their account is one
    /// already. Returns whether it was added.
    pub fn join(&mut self, member: Member) -> bool {
        if self.is_member(member.account) {
            return false;
        }
        self.members.push(member);
        true
    }

    /// `account` stops being a member.
    pub fn remove(&mut self, account: AccountId) {
        self.members.retain(|member| member.account != account);
    }

    /// The display name of the member `account`, if it is one.
    #[must_use]
    pub fn member_name(&self, account: AccountId) -> Option<&str> {
        self.members
            .iter()
            .find(|member| member.account == account)
            .map(|member| member.display_name.as_str())
    }
}
