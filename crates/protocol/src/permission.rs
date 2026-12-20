//! Who may give which command to a campaign, and when: one pure check the
//! server runs before applying a command and the client runs on its copy.
//!
//! [`check`] takes what is known of the campaign (a [`Standing`]), the account
//! sending and the [`Command`], and returns `Ok` or the exact refusal. The
//! server reaches it through [`Lobby`](crate::lobby::Lobby)'s and
//! [`CampaignPage`](crate::campaign_page::CampaignPage)'s commands and
//! [`LiveGame::reassign`](crate::live::LiveGame::reassign), which refuse by it
//! before changing anything, so a command is refused whatever the client
//! offered. The client asks it which controls to offer: a refusal's
//! [`RefusalKind`] says whether to leave the control out or to disable it and
//! say why.
//!
//! Deleting a campaign is [`delete`]: the "Your campaigns" row it is offered
//! on knows only the campaign's creator, and the rule needs nothing more.
//! Submitting an answer is not a command here: the live game decides it.

use card_dsl::card_data::CardCode;
use cards::decks;
use game_core::state::investigator::InvestigatorId;

use crate::campaign_page::{CampaignInvestigator, CampaignPageRefusal};
use crate::lobby::{Direction, LobbyRefusal, Member, Pick, MAX_PICKS};
use crate::{AccountId, Assignment, ReassignRefusal};

/// What the check reads of a campaign: its creator, and its stage with what
/// that stage holds.
#[derive(Debug, Clone, Copy)]
pub struct Standing<'a> {
    /// The account that created the campaign.
    pub creator: AccountId,
    /// Every member, in the order they joined.
    pub members: &'a [Member],
    /// The stage the campaign is in.
    pub stage: Stage<'a>,
}

/// The stage of a [`Standing`]'s campaign, with what the check reads of it.
#[derive(Debug, Clone, Copy)]
pub enum Stage<'a> {
    /// In its lobby, with these picks in the order they were taken.
    Lobby {
        /// The picks.
        picks: &'a [Pick],
    },
    /// Between Begin campaign and Start, on its campaign page, with these
    /// investigators in seating order.
    CampaignPage {
        /// The investigators, the first in position 1.
        investigators: &'a [CampaignInvestigator],
    },
    /// Playing a game.
    Playing {
        /// Which account holds each investigator.
        assigned: &'a Assignment,
        /// Whether the game has a prompt waiting, which a finished game
        /// hasn't.
        prompt_waiting: bool,
    },
}

/// A command the check decides: one per
/// [`ClientMessage`](crate::ClientMessage) that changes a campaign, but
/// `Submit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command<'a> {
    /// A command to the campaign's lobby.
    Lobby(LobbyCommand<'a>),
    /// A command to the campaign's page.
    CampaignPage(CampaignPageCommand<'a>),
    /// Reassign `investigator` to the member `to` in the game being played.
    Reassign {
        /// The investigator who changes hands.
        investigator: InvestigatorId,
        /// The member who would hold them.
        to: AccountId,
    },
}

/// A command to a campaign's lobby, each the
/// [`Lobby`](crate::lobby::Lobby) function of the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LobbyCommand<'a> {
    /// Take the investigator.
    Take(&'a CardCode),
    /// Give up the sender's pick of the investigator.
    GiveUp(&'a CardCode),
    /// Set the weakness choice of the sender's pick of the investigator.
    SetWeakness(&'a CardCode),
    /// Begin the campaign.
    BeginCampaign,
    /// The sender leaves.
    Leave,
    /// Remove the member.
    Remove(AccountId),
}

/// A command to a campaign's page, each the
/// [`CampaignPage`](crate::campaign_page::CampaignPage) function of the same
/// name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampaignPageCommand<'a> {
    /// Move the investigator one position along the seating.
    MoveInSeating(&'a CardCode, Direction),
    /// Make the investigator the lead.
    SetLead(&'a CardCode),
    /// Start the next scenario.
    Start,
}

/// Why [`check`] or [`delete`] refused a command, as its sender is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// A lobby command's refusal, which the server sends as
    /// [`ServerMessage::LobbyRefused`](crate::ServerMessage::LobbyRefused).
    Lobby(LobbyRefusal),
    /// A campaign page command's refusal, which the server sends as
    /// [`ServerMessage::CampaignPageRefused`](crate::ServerMessage::CampaignPageRefused).
    CampaignPage(CampaignPageRefusal),
    /// A reassignment's refusal, which the server sends as
    /// [`Refusal::Reassign`](crate::Refusal::Reassign).
    Reassign(ReassignRefusal),
    /// A reassignment sent to a campaign with no game being played, which the
    /// server sends as [`Refusal::NotStarted`](crate::Refusal::NotStarted).
    NotStarted,
    /// A delete from anyone but the campaign's creator.
    NotCreator,
}

/// Which of two kinds a refusal is, which decides how the client shows the
/// control that would send the command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalKind {
    /// The command is never the sender's to give, here: the client leaves
    /// its control out.
    NotYours,
    /// The command is the sender's, but not possible as the campaign stands:
    /// the client disables its control and says why, where it has one.
    NotNow,
}

impl Refused {
    /// Which kind of refusal this is.
    #[must_use]
    pub fn kind(&self) -> RefusalKind {
        match self {
            Self::Lobby(refusal) => refusal.kind(),
            Self::CampaignPage(refusal) => refusal.kind(),
            Self::Reassign(refusal) => refusal.kind(),
            Self::NotStarted => RefusalKind::NotNow,
            Self::NotCreator => RefusalKind::NotYours,
        }
    }
}

/// Whether `account` may give `command` to the campaign `standing` describes.
///
/// A sender who isn't a member is refused every command, as not theirs: one
/// removed while its command waited must not change the campaign after.
///
/// # Errors
///
/// The exact refusal: a lobby command's in [`Refused::Lobby`], including
/// [`LobbyRefusal::Begun`] once the campaign has begun; a campaign page
/// command's in [`Refused::CampaignPage`], including
/// [`CampaignPageRefusal::NotBegun`] in the lobby and
/// [`CampaignPageRefusal::Started`] once a game is being played; and a
/// reassignment's in [`Refused::Reassign`], or [`Refused::NotStarted`] with no
/// game being played.
pub fn check(
    standing: Standing<'_>,
    account: AccountId,
    command: Command<'_>,
) -> Result<(), Refused> {
    let member = is_member(standing.members, account);
    match (command, standing.stage) {
        (Command::Lobby(command), Stage::Lobby { picks }) => {
            lobby(standing.creator, standing.members, picks, account, command)
                .map_err(Refused::Lobby)
        }
        (Command::Lobby(_), Stage::CampaignPage { .. } | Stage::Playing { .. }) => {
            Err(Refused::Lobby(if member {
                LobbyRefusal::Begun
            } else {
                LobbyRefusal::SenderNotAMember
            }))
        }
        (Command::CampaignPage(command), Stage::CampaignPage { investigators }) => campaign_page(
            standing.creator,
            standing.members,
            investigators,
            account,
            command,
        )
        .map_err(Refused::CampaignPage),
        (Command::CampaignPage(_), Stage::Lobby { .. }) => Err(Refused::CampaignPage(if member {
            CampaignPageRefusal::NotBegun
        } else {
            CampaignPageRefusal::SenderNotAMember
        })),
        (Command::CampaignPage(_), Stage::Playing { .. }) => {
            Err(Refused::CampaignPage(if member {
                CampaignPageRefusal::Started
            } else {
                CampaignPageRefusal::SenderNotAMember
            }))
        }
        (
            Command::Reassign { investigator, to },
            Stage::Playing {
                assigned,
                prompt_waiting,
            },
        ) => reassign(
            standing.creator,
            standing.members,
            assigned,
            prompt_waiting,
            account,
            investigator,
            to,
        )
        .map_err(Refused::Reassign),
        (Command::Reassign { .. }, Stage::Lobby { .. } | Stage::CampaignPage { .. }) => {
            if member {
                Err(Refused::NotStarted)
            } else {
                Err(Refused::Reassign(ReassignRefusal::SenderNotAMember))
            }
        }
    }
}

/// Whether `account` may delete the campaign `creator` created: only the
/// creator may.
///
/// # Errors
///
/// [`Refused::NotCreator`] for anyone else.
pub fn delete(creator: AccountId, account: AccountId) -> Result<(), Refused> {
    if account == creator {
        Ok(())
    } else {
        Err(Refused::NotCreator)
    }
}

/// [`check`] of a lobby command, on a lobby created by `creator`, with
/// `members` and `picks`.
pub(crate) fn lobby(
    creator: AccountId,
    members: &[Member],
    picks: &[Pick],
    account: AccountId,
    command: LobbyCommand<'_>,
) -> Result<(), LobbyRefusal> {
    if !is_member(members, account) {
        return Err(LobbyRefusal::SenderNotAMember);
    }
    let creator_only = || {
        if account == creator {
            Ok(())
        } else {
            Err(LobbyRefusal::NotCreator)
        }
    };
    let own_pick = |investigator: &CardCode| {
        if picks
            .iter()
            .any(|pick| pick.investigator == *investigator && pick.account == account)
        {
            Ok(())
        } else {
            Err(LobbyRefusal::NotYourPick {
                investigator: investigator.clone(),
            })
        }
    };
    match command {
        // Appendix III step 1: *"Each player chooses a different
        // investigator"*. Start seats each pick with its default deck, so an
        // investigator without one isn't in the pool.
        LobbyCommand::Take(investigator) => {
            if decks::default_deck(investigator).is_none() {
                return Err(LobbyRefusal::NotInPool {
                    investigator: investigator.clone(),
                });
            }
            if let Some(held) = picks.iter().find(|pick| pick.investigator == *investigator) {
                return Err(LobbyRefusal::Taken {
                    investigator: investigator.clone(),
                    by: held.account,
                });
            }
            if picks.len() >= MAX_PICKS {
                return Err(LobbyRefusal::LobbyFull);
            }
            Ok(())
        }
        LobbyCommand::GiveUp(investigator) | LobbyCommand::SetWeakness(investigator) => {
            own_pick(investigator)
        }
        LobbyCommand::BeginCampaign => {
            creator_only()?;
            if picks.is_empty() {
                Err(LobbyRefusal::NoPicks)
            } else {
                Ok(())
            }
        }
        // The creator never departs, so the lobby always has someone to
        // press Begin campaign.
        LobbyCommand::Leave => {
            if account == creator {
                Err(LobbyRefusal::CreatorStays)
            } else {
                Ok(())
            }
        }
        LobbyCommand::Remove(member) => {
            creator_only()?;
            if member == creator {
                Err(LobbyRefusal::CreatorStays)
            } else if !is_member(members, member) {
                Err(LobbyRefusal::NotAMember)
            } else {
                Ok(())
            }
        }
    }
}

/// [`check`] of a campaign page command, on a campaign created by `creator`,
/// with `members` and `investigators` in seating order.
pub(crate) fn campaign_page(
    creator: AccountId,
    members: &[Member],
    investigators: &[CampaignInvestigator],
    account: AccountId,
    command: CampaignPageCommand<'_>,
) -> Result<(), CampaignPageRefusal> {
    if !is_member(members, account) {
        return Err(CampaignPageRefusal::SenderNotAMember);
    }
    if account != creator {
        return Err(CampaignPageRefusal::NotCreator);
    }
    let position = |investigator: &CardCode| {
        investigators
            .iter()
            .position(|seated| seated.investigator == *investigator)
            .ok_or_else(|| CampaignPageRefusal::NotSeated {
                investigator: investigator.clone(),
            })
    };
    match command {
        CampaignPageCommand::MoveInSeating(investigator, direction) => {
            let position = position(investigator)?;
            let has_neighbour = match direction {
                Direction::Earlier => position > 0,
                Direction::Later => position + 1 < investigators.len(),
            };
            if has_neighbour {
                Ok(())
            } else {
                Err(CampaignPageRefusal::NoNeighbour {
                    investigator: investigator.clone(),
                })
            }
        }
        CampaignPageCommand::SetLead(investigator) => position(investigator).map(|_| ()),
        CampaignPageCommand::Start => Ok(()),
    }
}

/// [`check`] of `account`'s reassignment of `investigator` to `to`, in a game
/// of the campaign created by `creator`, with `members`, whose investigators
/// are `assigned`: the creator may reassign any investigator, and a holder
/// only their own.
pub(crate) fn reassign(
    creator: AccountId,
    members: &[Member],
    assigned: &Assignment,
    prompt_waiting: bool,
    account: AccountId,
    investigator: InvestigatorId,
    to: AccountId,
) -> Result<(), ReassignRefusal> {
    if !is_member(members, account) {
        return Err(ReassignRefusal::SenderNotAMember);
    }
    if !prompt_waiting {
        return Err(ReassignRefusal::NoPrompt);
    }
    let Some(holder) = assigned.holder(investigator) else {
        return Err(ReassignRefusal::UnknownInvestigator);
    };
    if account != creator && account != holder {
        return Err(ReassignRefusal::NotHolder);
    }
    if !is_member(members, to) {
        return Err(ReassignRefusal::NotAMember);
    }
    if to == holder {
        return Err(ReassignRefusal::AlreadyHolds);
    }
    Ok(())
}

/// Whether `account` is one of `members`.
fn is_member(members: &[Member], account: AccountId) -> bool {
    members.iter().any(|member| member.account == account)
}

#[cfg(test)]
mod tests;
