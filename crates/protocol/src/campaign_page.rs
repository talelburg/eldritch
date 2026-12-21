//! The **campaign page**: a campaign between Begin campaign and Start.
//!
//! It holds its next scenario, what happened in the last one, its
//! investigators each with their holder and record, the seating and the lead
//! (ADR 0026).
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

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use cards::decklist::Decklist;
use game_core::action::RosterEntry;
use game_core::scenario::ScenarioId;
use game_core::state::{CampaignRecord, InvestigatorRecord};
use serde::{Deserialize, Serialize};

use crate::lobby::{Direction, Member};
use crate::membership::Membership;
use crate::permission::{self, CampaignPageCommand, RefusalKind, Stage, Standing};
use crate::scenario_result::{FinishedScenario, WhatHappened};
use crate::{AccountId, Assignment};

/// A campaign between Begin campaign and Start: who created it, its members,
/// its investigators in seating order, its lead and its campaign record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampaignPage {
    scenario_id: ScenarioId,
    /// Whether this build has the next scenario's module: Start waits for it
    /// otherwise. Worked out whenever the page is read, never stored, so a
    /// later build that has it lets the campaign go on.
    scenario_built: bool,
    membership: Membership,
    /// In seating order: the first sits in position 1. Never empty: Begin
    /// campaign needs an investigator.
    investigators: Vec<CampaignInvestigator>,
    /// The lead investigator's card code: one of the investigators'.
    lead: CardCode,
    /// What Start copies into the game.
    record: CampaignRecord,
    /// The scenario the campaign finished last, or `None` before its first
    /// Start.
    last_scenario: Option<FinishedScenario>,
}

impl CampaignPage {
    /// The page of a campaign whose next scenario is `scenario_id`, which is
    /// `scenario_built` or not, as it is stored: its `membership`,
    /// `investigators` in seating order, `lead` and `record`.
    #[must_use]
    pub fn new(
        scenario_id: ScenarioId,
        scenario_built: bool,
        membership: Membership,
        investigators: Vec<CampaignInvestigator>,
        lead: CardCode,
        record: CampaignRecord,
    ) -> Self {
        Self {
            scenario_id,
            scenario_built,
            membership,
            investigators,
            lead,
            record,
            last_scenario: None,
        }
    }

    /// This page with `last_scenario` as the scenario the campaign finished
    /// last, whose [`WhatHappened`] the page shows.
    #[must_use]
    pub fn with_last_scenario(mut self, last_scenario: Option<FinishedScenario>) -> Self {
        self.last_scenario = last_scenario;
        self
    }

    /// The campaign's creator and members.
    #[must_use]
    pub fn membership(&self) -> &Membership {
        &self.membership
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
        self.membership.join(member)
    }

    /// What the permission check reads of this page.
    #[must_use]
    pub fn standing(&self) -> Standing<'_> {
        Standing {
            membership: &self.membership,
            stage: Stage::CampaignPage {
                investigators: &self.investigators,
                scenario_built: self.scenario_built,
            },
        }
    }

    /// Refuses `command` from `account` as [`permission::check`] does.
    fn allow(
        &self,
        account: AccountId,
        command: CampaignPageCommand<'_>,
    ) -> Result<(), CampaignPageRefusal> {
        permission::check_campaign_page(self.standing(), account, command)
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

    /// The holder `account` marks `investigator` ready, or takes the mark
    /// back, as `ready` says.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`CampaignPageCommand::SetReady`].
    pub fn set_ready(
        &mut self,
        account: AccountId,
        investigator: &CardCode,
        ready: bool,
    ) -> Result<(), CampaignPageRefusal> {
        self.allow(
            account,
            CampaignPageCommand::SetReady {
                investigator,
                ready,
            },
        )?;
        if let Some(seated) = self
            .investigators
            .iter_mut()
            .find(|seated| seated.investigator == *investigator)
        {
            seated.ready = ready;
        }
        Ok(())
    }

    /// `account` starts the next scenario: what it starts from. The
    /// investigators, in seating order, become the roster, each with its
    /// imported decklist ([`Decklist::seated`]) and what the campaign record
    /// keeps for them: the basic weakness Begin campaign dealt, so every Start
    /// seats the same one, and the cards they have earned. The lead is the lead's position
    /// in the seating; and each investigator's holder holds them in the game.
    /// The page itself is unchanged: the room replaces it with the game once
    /// the game is stored.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`CampaignPageCommand::Start`],
    /// which waits for everyone to be ready and the scenario to be built.
    ///
    /// # Panics
    ///
    /// If the lead is none of the investigators: Begin campaign leads with
    /// the first, and the lead moves only to another of them.
    pub fn start(&self, account: AccountId) -> Result<Start, CampaignPageRefusal> {
        self.allow(account, CampaignPageCommand::Start)?;
        let roster = self
            .investigators
            .iter()
            .map(|seated| {
                let record = self.record.investigator_entry(&seated.investigator);
                seated.decklist.seated(&record)
            })
            .collect();
        let lead = self
            .investigators
            .iter()
            .position(|seated| seated.investigator == self.lead)
            .expect("start: the lead is one of the investigators");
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
            scenario_built: self.scenario_built,
            membership: self.membership.clone(),
            investigators: self.investigators.clone(),
            lead: self.lead.clone(),
            records: self
                .investigators
                .iter()
                .map(|seated| {
                    let entry = self.record.investigator_entry(&seated.investigator);
                    (seated.investigator.clone(), entry)
                })
                .collect(),
            what_happened: self
                .last_scenario
                .as_ref()
                .map(FinishedScenario::what_happened),
        }
    }
}

/// What [`CampaignPage::start`] starts the game from: the creation inputs the
/// campaign decides, without its campaign record, and who holds each
/// investigator.
#[derive(Debug, Clone, PartialEq)]
pub struct Start {
    /// The scenario to play.
    pub scenario_id: ScenarioId,
    /// The investigators, in seating order, each with its complete deck.
    pub roster: Vec<RosterEntry>,
    /// The lead investigator, as an index into [`roster`](Self::roster).
    pub lead: usize,
    /// Each seated investigator held by their holder: the roster index plus
    /// one, as seating numbers them.
    pub assignment: Assignment,
}

/// One of a campaign's investigators from Begin campaign: who holds them, the
/// deck their pick imported, and whether they are ready.
///
/// TODO(#1664): investigators sit out, return and are added between
/// scenarios.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignInvestigator {
    /// The investigator's card code.
    pub investigator: CardCode,
    /// The member who answers for them.
    pub holder: AccountId,
    /// The deck their pick imported.
    pub decklist: Decklist,
    /// Whether their holder has marked them ready: their deck is settled for
    /// the next scenario. A finished scenario takes every mark back.
    pub ready: bool,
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
    /// The command is the investigator's holder's alone: marking them ready.
    NotHolder {
        /// The investigator named.
        investigator: CardCode,
    },
    /// Start waits for every investigator to be marked ready, and these
    /// aren't, in seating order.
    NotReady {
        /// The investigators not marked ready.
        investigators: Vec<CardCode>,
    },
    /// Start waits for the next scenario to be built: this build has no
    /// module for it.
    NotBuilt,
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
    /// refused them. The game was not started, and the page is unchanged.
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
            Self::NotCreator | Self::NotHolder { .. } | Self::SenderNotAMember => {
                RefusalKind::NotYours
            }
            Self::NotReady { .. }
            | Self::NotBuilt
            | Self::NotSeated { .. }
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
    /// Whether this build has its module: Start waits for it otherwise.
    pub scenario_built: bool,
    /// The campaign's creator and members.
    #[serde(flatten)]
    pub membership: Membership,
    /// The investigators, in seating order: the first sits in position 1.
    pub investigators: Vec<CampaignInvestigator>,
    /// The lead investigator's card code.
    pub lead: CardCode,
    /// Each investigator's entry in the campaign record, by card code: their
    /// trauma and fate among it.
    pub records: BTreeMap<CardCode, InvestigatorRecord>,
    /// What happened in the scenario the campaign finished last, or `None`
    /// before its first Start.
    pub what_happened: Option<WhatHappened>,
}

impl CampaignPageView {
    /// What the permission check reads of the page this view shows.
    #[must_use]
    pub fn standing(&self) -> Standing<'_> {
        Standing {
            membership: &self.membership,
            stage: Stage::CampaignPage {
                investigators: &self.investigators,
                scenario_built: self.scenario_built,
            },
        }
    }
}

#[cfg(test)]
mod tests;
