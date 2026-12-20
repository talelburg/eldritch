//! The **campaign page**: a campaign between Begin campaign and Start, with
//! its next scenario, its investigators each with their holder, the seating
//! and the lead (ADR 0026).
//!
//! [`CampaignPage`] holds the page's rules and does no I/O, as
//! [`Lobby`](crate::lobby::Lobby) does for the lobby: the server's room calls
//! it, stores what it changed, and sends every member the [`CampaignPageView`]
//! it renders. Begin campaign makes one from the lobby
//! ([`Lobby::begin`](crate::lobby::Lobby::begin)), and Start makes a game of
//! it.
//!
//! Each command a member sends is one function here, which applies it, or
//! refuses it with a [`CampaignPageRefusal`] and changes nothing. Who may give
//! it, and when, is [`permission::check`]'s to decide.

use card_dsl::card_data::CardCode;
use cards::decks::{self, PickedDeck, WeaknessChoice};
use game_core::scenario::ScenarioId;
use game_core::state::CampaignRecord;
use serde::{Deserialize, Serialize};

use crate::lobby::{Direction, Member};
use crate::permission::{self, CampaignPageCommand, RefusalKind, Stage, Standing};
use crate::{AccountId, Assignment};

/// A campaign between Begin campaign and Start: who created it, its members,
/// its investigators in seating order, its lead and its campaign record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampaignPage {
    scenario_id: ScenarioId,
    creator: AccountId,
    /// In the order they joined, the creator first.
    members: Vec<Member>,
    /// In seating order: the first sits in position 1. Never empty: Begin
    /// campaign needs an investigator.
    investigators: Vec<CampaignInvestigator>,
    /// The lead investigator's card code: one of the investigators'.
    lead: CardCode,
    /// What Start copies into the game.
    record: CampaignRecord,
}

impl CampaignPage {
    /// The page of a campaign whose next scenario is `scenario_id`, as it is
    /// stored: created by `creator`, with `members` in the order they joined,
    /// `investigators` in seating order, `lead` and `record`.
    #[must_use]
    pub fn new(
        scenario_id: ScenarioId,
        creator: AccountId,
        members: Vec<Member>,
        investigators: Vec<CampaignInvestigator>,
        lead: CardCode,
        record: CampaignRecord,
    ) -> Self {
        Self {
            scenario_id,
            creator,
            members,
            investigators,
            lead,
            record,
        }
    }

    /// The account that created the campaign.
    #[must_use]
    pub fn creator(&self) -> AccountId {
        self.creator
    }

    /// The campaign record Start copies into the game.
    #[must_use]
    pub fn record(&self) -> &CampaignRecord {
        &self.record
    }

    /// Add `member` at the end of the members, unless their account is one
    /// already, as a viewer: investigators can't be added after Begin
    /// campaign. Returns whether it was added.
    pub fn join(&mut self, member: Member) -> bool {
        if self.is_member(member.account) {
            return false;
        }
        self.members.push(member);
        true
    }

    /// Whether `account` is a member.
    #[must_use]
    pub fn is_member(&self, account: AccountId) -> bool {
        self.members.iter().any(|member| member.account == account)
    }

    /// What the permission check reads of this page.
    #[must_use]
    pub fn standing(&self) -> Standing<'_> {
        Standing {
            creator: self.creator,
            members: &self.members,
            stage: Stage::CampaignPage {
                investigators: &self.investigators,
            },
        }
    }

    /// Refuses `command` from `account` as [`permission::check`] does.
    fn allow(
        &self,
        account: AccountId,
        command: CampaignPageCommand<'_>,
    ) -> Result<(), CampaignPageRefusal> {
        permission::campaign_page(
            self.creator,
            &self.members,
            &self.investigators,
            account,
            command,
        )
    }

    /// The creator `account` moves `investigator` one position along the
    /// seating, swapping them with their neighbour that way. The lead stays
    /// with its investigator wherever they move.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of
    /// [`CampaignPageCommand::MoveInSeating`].
    pub fn move_in_seating(
        &mut self,
        account: AccountId,
        investigator: &CardCode,
        direction: Direction,
    ) -> Result<(), CampaignPageRefusal> {
        self.allow(
            account,
            CampaignPageCommand::MoveInSeating(investigator, direction),
        )?;
        if let Some(position) = self
            .investigators
            .iter()
            .position(|seated| seated.investigator == *investigator)
        {
            let neighbour = match direction {
                Direction::Earlier => position - 1,
                Direction::Later => position + 1,
            };
            self.investigators.swap(position, neighbour);
        }
        Ok(())
    }

    /// The creator `account` makes `investigator` the lead investigator: the
    /// players' choice, which the creator enters (Appendix III step 3:
    /// *"Choose one of those investigators to be the lead investigator for
    /// this game."*).
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`CampaignPageCommand::SetLead`].
    pub fn set_lead(
        &mut self,
        account: AccountId,
        investigator: &CardCode,
    ) -> Result<(), CampaignPageRefusal> {
        self.allow(account, CampaignPageCommand::SetLead(investigator))?;
        self.lead = investigator.clone();
        Ok(())
    }

    /// `account` starts the next scenario: what it starts from. The
    /// investigators, in seating order, become the roster, each with its
    /// default deck and its weakness choice; the lead is the lead's position
    /// in the seating; and each investigator's holder holds them in the game.
    /// The page itself is unchanged: the room replaces it with the game once
    /// the game is stored.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`CampaignPageCommand::Start`], and
    /// [`CampaignPageRefusal::Seating`] for an investigator with no default
    /// deck.
    pub fn start(&self, account: AccountId) -> Result<Start, CampaignPageRefusal> {
        self.allow(account, CampaignPageCommand::Start)?;
        let roster = self
            .investigators
            .iter()
            .map(|seated| {
                decks::default_deck(&seated.investigator)
                    .map(|deck| deck.picked(seated.weakness))
                    .ok_or_else(|| {
                        CampaignPageRefusal::Seating(format!(
                            "{} has no default deck",
                            seated.investigator.as_str()
                        ))
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let lead = self
            .investigators
            .iter()
            .position(|seated| seated.investigator == self.lead)
            // The lead is always one of the investigators.
            .unwrap_or(0);
        Ok(Start {
            scenario_id: self.scenario_id.clone(),
            roster,
            lead,
            assignment: Assignment::in_seating_order(
                self.investigators.iter().map(|seated| seated.holder),
            ),
        })
    }

    /// What every member is sent of the page.
    #[must_use]
    pub fn view(&self) -> CampaignPageView {
        CampaignPageView {
            scenario_id: self.scenario_id.clone(),
            creator: self.creator,
            members: self.members.clone(),
            investigators: self.investigators.clone(),
            lead: self.lead.clone(),
        }
    }
}

/// What [`CampaignPage::start`] starts the game from: the creation inputs the
/// campaign decides, before any random basic weakness is drawn and without
/// its campaign record, and who holds each investigator.
#[derive(Debug, Clone, PartialEq)]
pub struct Start {
    /// The scenario to play.
    pub scenario_id: ScenarioId,
    /// The investigators, in seating order, each with its default deck. The
    /// host draws the random basic weaknesses they still need.
    pub roster: Vec<PickedDeck>,
    /// The lead investigator, as an index into [`roster`](Self::roster).
    pub lead: usize,
    /// Each seated investigator held by their holder: the roster index plus
    /// one, as seating numbers them.
    pub assignment: Assignment,
}

/// One of a campaign's investigators from Begin campaign: who holds them, and
/// how their default deck meets its *"1 random basic weakness"*, fixed until
/// #1664.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignInvestigator {
    /// The investigator's card code.
    pub investigator: CardCode,
    /// The member who answers for them.
    pub holder: AccountId,
    /// The weakness choice their pick had at Begin campaign.
    pub weakness: WeaknessChoice,
}

/// Why a campaign page command was refused: the body of
/// [`ServerMessage::CampaignPageRefused`](crate::ServerMessage::CampaignPageRefused),
/// sent only to the account that sent it. Nothing changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CampaignPageRefusal {
    /// The command is the creator's alone: ordering the seating, choosing the
    /// lead and starting the game.
    NotCreator,
    /// The account sending the command isn't a member of the campaign.
    SenderNotAMember,
    /// The command names an investigator the campaign doesn't have.
    NotSeated {
        /// The investigator named.
        investigator: CardCode,
    },
    /// The investigator sits at the end of the seating the move points past,
    /// so has no neighbour to swap with.
    NoNeighbour {
        /// The investigator named.
        investigator: CardCode,
    },
    /// The campaign is still in its lobby: Begin campaign comes first.
    NotBegun,
    /// The game has started.
    Started,
    /// The investigators couldn't be seated, for this reason: the engine
    /// refused them, or the weakness pool holds too few cards for the random
    /// basic weaknesses they need. The game was not started, and the page is
    /// unchanged.
    Seating(String),
    /// The page accepted the command but it couldn't be saved. Nothing
    /// changed, and the member may try again. The server logs the cause;
    /// none of it crosses the wire.
    Failed,
}

impl CampaignPageRefusal {
    /// Which kind of refusal this is: a command that is only the creator's,
    /// or only a member's, is not the sender's; everything else turns on how
    /// the campaign stands.
    #[must_use]
    pub fn kind(&self) -> RefusalKind {
        match self {
            Self::NotCreator | Self::SenderNotAMember => RefusalKind::NotYours,
            Self::NotSeated { .. }
            | Self::NoNeighbour { .. }
            | Self::NotBegun
            | Self::Started
            | Self::Seating(_)
            | Self::Failed => RefusalKind::NotNow,
        }
    }
}

/// The body of [`ServerMessage::CampaignPage`](crate::ServerMessage::CampaignPage):
/// the whole campaign page as every member sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignPageView {
    /// The scenario Start plays next.
    pub scenario_id: ScenarioId,
    /// The account that created the campaign.
    pub creator: AccountId,
    /// Every member, in the order they joined.
    pub members: Vec<Member>,
    /// The investigators, in seating order: the first sits in position 1.
    pub investigators: Vec<CampaignInvestigator>,
    /// The lead investigator's card code.
    pub lead: CardCode,
}

impl CampaignPageView {
    /// What the permission check reads of the page this view shows.
    #[must_use]
    pub fn standing(&self) -> Standing<'_> {
        Standing {
            creator: self.creator,
            members: &self.members,
            stage: Stage::CampaignPage {
                investigators: &self.investigators,
            },
        }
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

#[cfg(test)]
mod tests;
