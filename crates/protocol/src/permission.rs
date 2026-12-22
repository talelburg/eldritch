//! Who may give which command to a campaign, and when: one pure check the
//! server runs before applying a command and the client runs on its copy.
//!
//! [`check`] takes what is known of the campaign (a [`Standing`]), the account
//! sending and the [`Command`], and returns `Ok` or the exact refusal;
//! [`check_lobby`] and [`check_campaign_page`] are its two halves for one kind
//! of command, with that kind's own refusal. The server reaches it through
//! [`Lobby`](crate::lobby::Lobby)'s and
//! [`CampaignPage`](crate::campaign_page::CampaignPage)'s commands and
//! [`LiveGame::reassign`](crate::live::LiveGame::reassign), which refuse by it
//! before changing anything, so a command is refused whatever the client
//! offered, and through its room, for a command sent to a stage the campaign
//! isn't at. The client asks it which controls to offer: a refusal's
//! [`RefusalKind`] says whether to leave the control out or to disable it and
//! say why.
//!
//! Deleting a campaign is [`delete`]: the "Your campaigns" row it is offered
//! on knows only the campaign's creator, and the rule needs nothing more.
//! Submitting an answer is not a command here: the live game decides it.

use card_dsl::card_data::CardCode;
use game_core::state::investigator::InvestigatorId;
use game_core::state::InvestigatorFate;

use crate::campaign_page::{CampaignInvestigator, CampaignPageRefusal};
use crate::lobby::{DeckRefusal, Direction, LobbyRefusal, Pick, MAX_PICKS};
use crate::membership::Membership;
use crate::offer::{AskedOffer, OfferAnswer};
use crate::{AbandonRefusal, AccountId, Assignment, ReassignRefusal};

/// What the check reads of a campaign: its creator and members, and its stage
/// with what that stage holds.
#[derive(Debug, Clone, Copy)]
pub struct Standing<'a> {
    /// The campaign's creator and members.
    pub membership: &'a Membership,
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
        /// The last finished scenario's offers the page asks, with their
        /// answers so far.
        offers: &'a [AskedOffer],
        /// Whether this build has the next scenario's module, so Start can
        /// play it.
        scenario_built: bool,
        /// Whether the campaign has ended: its players ended it, or nobody
        /// at all can play it. Every command is refused.
        ended: bool,
    },
    /// Playing a game.
    Playing {
        /// Which account holds each investigator.
        assigned: &'a Assignment,
        /// Whether the game has a prompt waiting, which a finished game
        /// hasn't.
        prompt_waiting: bool,
    },
    /// On its campaign page, with a current game this build can't resume
    /// (GLOSSARY **Unresumable game**). Every command but the creator's
    /// abandon is refused as while a game is being played, since a rollback
    /// brings the game back.
    Unresumable,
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
    /// Abandon the campaign's unfinished game, resumable or not.
    Abandon,
}

/// A command to a campaign's lobby, each the
/// [`Lobby`](crate::lobby::Lobby) function of the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LobbyCommand<'a> {
    /// Give up the sender's pick of the investigator.
    GiveUp(&'a CardCode),
    /// Import a deck for `investigator`: in place of the deck of the sender's
    /// pick of `replaces`, or picking them.
    Import {
        /// The deck's investigator.
        investigator: &'a CardCode,
        /// The pick whose replace box it was imported into, if any.
        replaces: Option<&'a CardCode>,
    },
    /// Mark the sender's pick of `investigator` ready, or take the mark back.
    SetReady {
        /// The picked investigator.
        investigator: &'a CardCode,
        /// Whether they are marked ready.
        ready: bool,
    },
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
    /// Mark the sender's investigator `investigator` ready, or take the mark
    /// back.
    SetReady {
        /// The investigator.
        investigator: &'a CardCode,
        /// Whether they are marked ready.
        ready: bool,
    },
    /// Sit the used, living investigator out of the next scenario.
    SitOut(&'a CardCode),
    /// Bring the investigator back from sitting out.
    ReturnToPlay(&'a CardCode),
    /// Add the investigator an imported deck plays, held by the sender, at
    /// the end of the seating.
    AddInvestigator(&'a CardCode),
    /// Update the sender's investigator's deck: both the check, before it
    /// fetches anything, and the confirm.
    UpdateDeck(&'a CardCode),
    /// Remove the investigator, not yet used, from the campaign.
    RemoveInvestigator(&'a CardCode),
    /// Answer the offer at position `offer` among the last result's offers,
    /// or change its answer.
    AnswerOffer {
        /// The offer's position ([`AskedOffer::offer`]).
        offer: usize,
        /// The answer.
        answer: &'a OfferAnswer,
    },
    /// Hand `investigator` to the member `to`, who holds them from then on.
    HandOver {
        /// The investigator who changes hands.
        investigator: &'a CardCode,
        /// The member who would hold them.
        to: AccountId,
    },
    /// The sender leaves the campaign.
    Leave,
    /// Remove the member from the campaign.
    RemoveMember(AccountId),
    /// Hand the creator's role to the member.
    HandOverCreator(AccountId),
    /// Start the next scenario.
    Start,
    /// End the campaign: no command is taken from then on.
    EndCampaign,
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
    /// An abandon's refusal, which the server sends as
    /// [`ServerMessage::AbandonRefused`](crate::ServerMessage::AbandonRefused).
    Abandon(AbandonRefusal),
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
            Self::Abandon(refusal) => refusal.kind(),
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
/// The exact refusal: a lobby command's in [`Refused::Lobby`], as
/// [`check_lobby`] gives it; a campaign page command's in
/// [`Refused::CampaignPage`], as [`check_campaign_page`] gives it; a
/// reassignment's in [`Refused::Reassign`], or [`Refused::NotStarted`] with no
/// game being played; and an abandon's in [`Refused::Abandon`].
pub fn check(
    standing: Standing<'_>,
    account: AccountId,
    command: Command<'_>,
) -> Result<(), Refused> {
    match command {
        Command::Lobby(command) => check_lobby(standing, account, command).map_err(Refused::Lobby),
        Command::CampaignPage(command) => {
            check_campaign_page(standing, account, command).map_err(Refused::CampaignPage)
        }
        Command::Reassign { investigator, to } => {
            let membership = standing.membership;
            if !membership.is_member(account) {
                return Err(Refused::Reassign(ReassignRefusal::SenderNotAMember));
            }
            let Stage::Playing {
                assigned,
                prompt_waiting,
            } = standing.stage
            else {
                return Err(Refused::NotStarted);
            };
            reassign(
                membership,
                assigned,
                prompt_waiting,
                account,
                investigator,
                to,
            )
            .map_err(Refused::Reassign)
        }
        Command::Abandon => abandon(standing, account).map_err(Refused::Abandon),
    }
}

/// [`check`] of `account`'s abandon of the current game of the campaign
/// `standing` describes: the creator's alone, while the game is unfinished. A
/// game being played is unfinished while a prompt waits, one that has reached
/// its ending included, and one this build can't resume always is, since a
/// finished game is no longer the current one.
fn abandon(standing: Standing<'_>, account: AccountId) -> Result<(), AbandonRefusal> {
    if !standing.membership.is_member(account) {
        return Err(AbandonRefusal::SenderNotAMember);
    }
    if account != standing.membership.creator {
        return Err(AbandonRefusal::NotCreator);
    }
    match standing.stage {
        Stage::Playing {
            prompt_waiting: true,
            ..
        }
        | Stage::Unresumable => Ok(()),
        Stage::Playing { .. } | Stage::Lobby { .. } | Stage::CampaignPage { .. } => {
            Err(AbandonRefusal::NoUnfinishedGame)
        }
    }
}

/// [`check`] of a lobby command, refused as the lobby refuses it.
///
/// # Errors
///
/// [`lobby_gate`]'s refusal, then the command's own.
pub fn check_lobby(
    standing: Standing<'_>,
    account: AccountId,
    command: LobbyCommand<'_>,
) -> Result<(), LobbyRefusal> {
    let picks = lobby_gate(standing, account)?;
    lobby(standing.membership, picks, account, command)
}

/// [`check`] of a campaign page command, refused as the page refuses it.
///
/// # Errors
///
/// [`campaign_page_gate`]'s refusal, then the command's own.
pub fn check_campaign_page(
    standing: Standing<'_>,
    account: AccountId,
    command: CampaignPageCommand<'_>,
) -> Result<(), CampaignPageRefusal> {
    let investigators = campaign_page_gate(standing, account)?;
    let (offers, scenario_built) = match standing.stage {
        Stage::CampaignPage {
            offers,
            scenario_built,
            ..
        } => (offers, scenario_built),
        Stage::Lobby { .. } | Stage::Playing { .. } | Stage::Unresumable => (&[][..], false),
    };
    campaign_page(
        &OnThePage {
            membership: standing.membership,
            investigators,
            offers,
            scenario_built,
        },
        account,
        command,
    )
}

/// What [`campaign_page`] reads of a campaign on its page.
struct OnThePage<'a> {
    /// Its creator and members.
    membership: &'a Membership,
    /// Its investigators, in seating order.
    investigators: &'a [CampaignInvestigator],
    /// The last finished scenario's offers it asks.
    offers: &'a [AskedOffer],
    /// Whether this build has its next scenario's module.
    scenario_built: bool,
}

/// The gate every lobby command passes first, whichever it is.
///
/// `account` is a member, and the campaign `standing` describes is in its
/// lobby, whose picks it returns.
///
/// # Errors
///
/// [`LobbyRefusal::SenderNotAMember`] for anyone but a member, and
/// [`LobbyRefusal::Begun`] once the campaign has begun.
pub fn lobby_gate(standing: Standing<'_>, account: AccountId) -> Result<&[Pick], LobbyRefusal> {
    if !standing.membership.is_member(account) {
        return Err(LobbyRefusal::SenderNotAMember);
    }
    match standing.stage {
        Stage::Lobby { picks } => Ok(picks),
        Stage::CampaignPage { .. } | Stage::Playing { .. } | Stage::Unresumable => {
            Err(LobbyRefusal::Begun)
        }
    }
}

/// The gate every campaign page command passes first, whichever it is.
///
/// `account` is a member, and the campaign `standing` describes is on its
/// campaign page, whose investigators it returns in seating order.
///
/// # Errors
///
/// [`CampaignPageRefusal::SenderNotAMember`] for anyone but a member,
/// [`CampaignPageRefusal::NotBegun`] in the lobby,
/// [`CampaignPageRefusal::Ended`] once the campaign has ended and
/// [`CampaignPageRefusal::Started`] once a game is being played, or is the
/// current one and can't be resumed.
pub fn campaign_page_gate(
    standing: Standing<'_>,
    account: AccountId,
) -> Result<&[CampaignInvestigator], CampaignPageRefusal> {
    if !standing.membership.is_member(account) {
        return Err(CampaignPageRefusal::SenderNotAMember);
    }
    match standing.stage {
        Stage::CampaignPage { ended: true, .. } => Err(CampaignPageRefusal::Ended),
        Stage::CampaignPage { investigators, .. } => Ok(investigators),
        Stage::Lobby { .. } => Err(CampaignPageRefusal::NotBegun),
        Stage::Playing { .. } | Stage::Unresumable => Err(CampaignPageRefusal::Started),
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

/// [`check_lobby`] of a command [`lobby_gate`] let through, on a lobby of
/// `membership` with `picks`.
fn lobby(
    membership: &Membership,
    picks: &[Pick],
    account: AccountId,
    command: LobbyCommand<'_>,
) -> Result<(), LobbyRefusal> {
    let creator = membership.creator;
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
        // An imported deck brings its own cards, so any investigator a
        // playable deck names can be picked.
        LobbyCommand::Import {
            investigator,
            replaces: None,
        } => free(picks, investigator),
        LobbyCommand::Import {
            investigator,
            replaces: Some(replaces),
        } => {
            own_pick(replaces)?;
            if investigator == replaces {
                Ok(())
            } else {
                Err(LobbyRefusal::DeckRefused {
                    replaces: Some(replaces.clone()),
                    reason: DeckRefusal::OtherInvestigator {
                        investigator: investigator.clone(),
                    },
                })
            }
        }
        LobbyCommand::GiveUp(investigator) | LobbyCommand::SetReady { investigator, .. } => {
            own_pick(investigator)
        }
        LobbyCommand::BeginCampaign => {
            creator_only()?;
            begin_waits(picks).into_iter().next().map_or(Ok(()), Err)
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
            } else if !membership.is_member(member) {
                Err(LobbyRefusal::NotAMember)
            } else {
                Ok(())
            }
        }
    }
}

/// Whether `investigator` may be picked in a lobby with `picks`: nobody holds
/// them, and the lobby has room. Appendix III step 1: *"Each player chooses a
/// different investigator"*.
fn free(picks: &[Pick], investigator: &CardCode) -> Result<(), LobbyRefusal> {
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

/// Everything Begin campaign waits for in a lobby with `picks`.
///
/// Each is the refusal it gives, in the order [`check`] refuses with them: a
/// pick, then every pick marked ready. Empty when Begin campaign is the
/// creator's to press. The client lists them beside Begin campaign.
#[must_use]
pub fn begin_waits(picks: &[Pick]) -> Vec<LobbyRefusal> {
    if picks.is_empty() {
        return vec![LobbyRefusal::NoPicks];
    }
    let not_ready: Vec<CardCode> = picks
        .iter()
        .filter(|pick| !pick.ready)
        .map(|pick| pick.investigator.clone())
        .collect();
    if not_ready.is_empty() {
        Vec::new()
    } else {
        vec![LobbyRefusal::NotReady {
            investigators: not_ready,
        }]
    }
}

/// Everything Start waits for on a campaign page with `investigators`,
/// asking `offers`, whose next scenario is `scenario_built` or not.
///
/// Each is the refusal it gives, in the order [`check`] refuses with them:
/// someone playing, every investigator playing marked ready, every offer
/// answered, then the scenario built. Empty when Start is the creator's to
/// press. The client lists them beside Start.
#[must_use]
pub fn start_waits(
    investigators: &[CampaignInvestigator],
    offers: &[AskedOffer],
    scenario_built: bool,
) -> Vec<CampaignPageRefusal> {
    let playing: Vec<&CampaignInvestigator> = investigators
        .iter()
        .filter(|seated| seated.is_playing())
        .collect();
    let not_ready: Vec<CardCode> = playing
        .iter()
        .filter(|seated| !seated.ready)
        .map(|seated| seated.investigator.clone())
        .collect();
    let mut waits = Vec::new();
    if playing.is_empty() {
        waits.push(CampaignPageRefusal::NobodyPlaying);
    }
    if !not_ready.is_empty() {
        waits.push(CampaignPageRefusal::NotReady {
            investigators: not_ready,
        });
    }
    waits.extend(
        offers
            .iter()
            .filter(|offer| offer.answer.is_none())
            .map(|offer| CampaignPageRefusal::OfferUnanswered {
                card: offer.card.clone(),
                investigator: offer.investigator.clone(),
            }),
    );
    if !scenario_built {
        waits.push(CampaignPageRefusal::NotBuilt);
    }
    waits
}

/// [`check_campaign_page`] of a command [`campaign_page_gate`] let through,
/// on the campaign `page` describes.
fn campaign_page(
    page: &OnThePage<'_>,
    account: AccountId,
    command: CampaignPageCommand<'_>,
) -> Result<(), CampaignPageRefusal> {
    let (membership, investigators) = (page.membership, page.investigators);
    let creator_only = || {
        if account == membership.creator {
            Ok(())
        } else {
            Err(CampaignPageRefusal::NotCreator)
        }
    };
    let position = |investigator: &CardCode| {
        investigators
            .iter()
            .position(|seated| seated.investigator == *investigator)
            .ok_or_else(|| CampaignPageRefusal::NotSeated {
                investigator: investigator.clone(),
            })
    };
    let holder_or_creator = |seated| holder_or_creator(membership, account, seated);
    match command {
        CampaignPageCommand::MoveInSeating(investigator, direction) => {
            creator_only()?;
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
        CampaignPageCommand::SetLead(investigator) => {
            creator_only()?;
            playing(&investigators[position(investigator)?])
        }
        CampaignPageCommand::SetReady { investigator, .. } => {
            let seated = &investigators[position(investigator)?];
            holder(account, seated)?;
            playing(seated)
        }
        CampaignPageCommand::SitOut(investigator) => {
            sit_out(membership, account, &investigators[position(investigator)?])
        }
        CampaignPageCommand::ReturnToPlay(investigator) => {
            let seated = &investigators[position(investigator)?];
            holder_or_creator(seated)?;
            alive(seated)?;
            if !seated.sitting_out {
                return Err(CampaignPageRefusal::AlreadyPlaying {
                    investigator: investigator.clone(),
                });
            }
            if !membership.is_member(seated.holder) {
                return Err(CampaignPageRefusal::HolderLeft {
                    investigator: investigator.clone(),
                });
            }
            room_to_play(investigators)
        }
        CampaignPageCommand::AddInvestigator(investigator) => addable(investigators, investigator),
        CampaignPageCommand::UpdateDeck(investigator) => {
            let seated = &investigators[position(investigator)?];
            holder(account, seated)?;
            alive(seated)
        }
        CampaignPageCommand::RemoveInvestigator(investigator) => {
            let seated = &investigators[position(investigator)?];
            holder_or_creator(seated)?;
            unused(seated)
        }
        CampaignPageCommand::AnswerOffer { offer, answer } => {
            answerable(page, account, offer, answer)
        }
        CampaignPageCommand::HandOver { investigator, to } => hand_over(
            membership,
            account,
            &investigators[position(investigator)?],
            to,
        ),
        CampaignPageCommand::Leave
        | CampaignPageCommand::RemoveMember(_)
        | CampaignPageCommand::HandOverCreator(_) => members(membership, account, command),
        CampaignPageCommand::Start => {
            creator_only()?;
            startable(page)
        }
        CampaignPageCommand::EndCampaign => {
            creator_only()?;
            started(investigators)
        }
    }
}

/// Refuses Start on the campaign `page` describes with the first thing it
/// waits for ([`start_waits`]).
fn startable(page: &OnThePage<'_>) -> Result<(), CampaignPageRefusal> {
    start_waits(page.investigators, page.offers, page.scenario_built)
        .into_iter()
        .next()
        .map_or(Ok(()), Err)
}

/// Refuses a campaign with `investigators` until its first Start, which used
/// those it seated.
fn started(investigators: &[CampaignInvestigator]) -> Result<(), CampaignPageRefusal> {
    if investigators.iter().any(CampaignInvestigator::is_used) {
        Ok(())
    } else {
        Err(CampaignPageRefusal::NotStartedYet)
    }
}

/// Refuses `account`'s `answer` to the offer at position `offer` on the
/// campaign `page` describes, unless the page asks it and it is theirs.
///
/// An offer naming an investigator is their holder's, who accepts it for
/// them or declines it. One naming nobody is the creator's, who gives it to
/// an investigator not yet used or declines it: The Gathering's Resolution 3
/// prints *"choose an investigator to earn the Lita Chantler card"* after
/// *"Each investigator who has not resigned is killed."*, and nothing in The
/// Gathering prints Resign, so those not yet used are the ones left.
fn answerable(
    page: &OnThePage<'_>,
    account: AccountId,
    offer: usize,
    answer: &OfferAnswer,
) -> Result<(), CampaignPageRefusal> {
    let seated = |investigator: &CardCode| {
        page.investigators
            .iter()
            .find(|seated| seated.investigator == *investigator)
            .ok_or_else(|| CampaignPageRefusal::NotSeated {
                investigator: investigator.clone(),
            })
    };
    let asked = page
        .offers
        .iter()
        .find(|asked| asked.offer == offer)
        .ok_or(CampaignPageRefusal::NoSuchOffer { offer })?;
    let Some(named) = &asked.investigator else {
        if account != page.membership.creator {
            return Err(CampaignPageRefusal::NotCreator);
        }
        return match answer {
            OfferAnswer::Accepted { investigator } => unused(seated(investigator)?),
            OfferAnswer::Declined => Ok(()),
        };
    };
    holder(account, seated(named)?)?;
    match answer {
        OfferAnswer::Accepted { investigator } if investigator != named => {
            Err(CampaignPageRefusal::NotOffered {
                investigator: investigator.clone(),
            })
        }
        OfferAnswer::Accepted { .. } | OfferAnswer::Declined => Ok(()),
    }
}

/// [`campaign_page`] of a command that changes `membership`: leaving,
/// removing a member and handing the creator's role on. The creator never
/// departs, so a campaign never loses its creator: they hand the role on
/// first.
fn members(
    membership: &Membership,
    account: AccountId,
    command: CampaignPageCommand<'_>,
) -> Result<(), CampaignPageRefusal> {
    let creator = membership.creator;
    let creator_only = || {
        if account == creator {
            Ok(())
        } else {
            Err(CampaignPageRefusal::NotCreator)
        }
    };
    match command {
        CampaignPageCommand::Leave => {
            if account == creator {
                Err(CampaignPageRefusal::CreatorStays)
            } else {
                Ok(())
            }
        }
        CampaignPageCommand::RemoveMember(removed) => {
            creator_only()?;
            if removed == creator {
                return Err(CampaignPageRefusal::CreatorStays);
            }
            member(membership, removed)
        }
        CampaignPageCommand::HandOverCreator(to) => {
            creator_only()?;
            member(membership, to)?;
            if to == creator {
                Err(CampaignPageRefusal::AlreadyCreator)
            } else {
                Ok(())
            }
        }
        // Every other command leaves the membership alone, and
        // `campaign_page` checks it.
        _ => Ok(()),
    }
}

/// Refuses `account` unless they hold `seated`.
fn holder(account: AccountId, seated: &CampaignInvestigator) -> Result<(), CampaignPageRefusal> {
    if account == seated.holder {
        Ok(())
    } else {
        Err(CampaignPageRefusal::NotHolder {
            investigator: seated.investigator.clone(),
        })
    }
}

/// Refuses `account` unless they hold `seated` or are the creator of
/// `membership`.
fn holder_or_creator(
    membership: &Membership,
    account: AccountId,
    seated: &CampaignInvestigator,
) -> Result<(), CampaignPageRefusal> {
    if account == seated.holder || account == membership.creator {
        Ok(())
    } else {
        Err(CampaignPageRefusal::NotHolder {
            investigator: seated.investigator.clone(),
        })
    }
}

/// [`campaign_page`] of `account` sitting `seated` out of the next scenario:
/// their holder or the creator, for a living investigator who is used and
/// playing.
fn sit_out(
    membership: &Membership,
    account: AccountId,
    seated: &CampaignInvestigator,
) -> Result<(), CampaignPageRefusal> {
    holder_or_creator(membership, account, seated)?;
    alive(seated)?;
    if !seated.is_used() {
        return Err(CampaignPageRefusal::NotUsed {
            investigator: seated.investigator.clone(),
        });
    }
    playing(seated)
}

/// [`campaign_page`] of `account` handing `seated` to `to`, as a
/// reassignment during a game: the creator or the holder, to any other
/// member (GLOSSARY **Reassignment**). Any investigator, used or not, playing
/// or not: the creator hands on one whose holder has left.
fn hand_over(
    membership: &Membership,
    account: AccountId,
    seated: &CampaignInvestigator,
    to: AccountId,
) -> Result<(), CampaignPageRefusal> {
    holder_or_creator(membership, account, seated)?;
    member(membership, to)?;
    if to == seated.holder {
        Err(CampaignPageRefusal::AlreadyHolds {
            investigator: seated.investigator.clone(),
        })
    } else {
        Ok(())
    }
}

/// Refuses `account` unless they are a member of `membership`.
fn member(membership: &Membership, account: AccountId) -> Result<(), CampaignPageRefusal> {
    if membership.is_member(account) {
        Ok(())
    } else {
        Err(CampaignPageRefusal::NotAMember)
    }
}

/// Refuses adding `investigator` to a campaign page with `investigators`: one
/// used, then one held, since used is the reason that lasts, then a fifth
/// playing.
fn addable(
    investigators: &[CampaignInvestigator],
    investigator: &CardCode,
) -> Result<(), CampaignPageRefusal> {
    if let Some(seated) = investigators
        .iter()
        .find(|seated| seated.investigator == *investigator)
    {
        unused(seated)?;
        return Err(CampaignPageRefusal::Taken {
            investigator: investigator.clone(),
            by: seated.holder,
        });
    }
    room_to_play(investigators)
}

/// Refuses another investigator playing alongside `investigators` once
/// [`MAX_PICKS`] play, the most a scenario seats.
fn room_to_play(investigators: &[CampaignInvestigator]) -> Result<(), CampaignPageRefusal> {
    let playing = investigators
        .iter()
        .filter(|seated| seated.is_playing())
        .count();
    if playing >= MAX_PICKS {
        Err(CampaignPageRefusal::Full)
    } else {
        Ok(())
    }
}

/// Refuses `seated` once a Start has seated them (GLOSSARY **Used
/// investigator**): `glossary/Campaign_Play.md`, *"he or she must choose an
/// investigator not previously used during this campaign."*
fn unused(seated: &CampaignInvestigator) -> Result<(), CampaignPageRefusal> {
    if seated.is_used() {
        Err(CampaignPageRefusal::Used {
            investigator: seated.investigator.clone(),
        })
    } else {
        Ok(())
    }
}

/// Refuses `seated` unless they are alive: a killed or insane investigator
/// plays no more of the campaign.
fn alive(seated: &CampaignInvestigator) -> Result<(), CampaignPageRefusal> {
    let investigator = seated.investigator.clone();
    match seated.fate {
        InvestigatorFate::Alive => Ok(()),
        InvestigatorFate::Killed => Err(CampaignPageRefusal::Killed { investigator }),
        InvestigatorFate::Insane => Err(CampaignPageRefusal::Insane { investigator }),
    }
}

/// Refuses `seated` unless they play the next scenario: alive, and not
/// sitting out.
fn playing(seated: &CampaignInvestigator) -> Result<(), CampaignPageRefusal> {
    alive(seated)?;
    if seated.sitting_out {
        Err(CampaignPageRefusal::SittingOut {
            investigator: seated.investigator.clone(),
        })
    } else {
        Ok(())
    }
}

/// [`check`] of the member `account`'s reassignment of `investigator` to `to`,
/// in a game of the campaign of `membership`, whose investigators are
/// `assigned`: the creator may reassign any investigator, and a holder only
/// their own.
fn reassign(
    membership: &Membership,
    assigned: &Assignment,
    prompt_waiting: bool,
    account: AccountId,
    investigator: InvestigatorId,
    to: AccountId,
) -> Result<(), ReassignRefusal> {
    if !prompt_waiting {
        return Err(ReassignRefusal::NoPrompt);
    }
    let Some(holder) = assigned.holder(investigator) else {
        return Err(ReassignRefusal::UnknownInvestigator);
    };
    if account != membership.creator && account != holder {
        return Err(ReassignRefusal::NotHolder);
    }
    if !membership.is_member(to) {
        return Err(ReassignRefusal::NotAMember);
    }
    if to == holder {
        return Err(ReassignRefusal::AlreadyHolds);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
