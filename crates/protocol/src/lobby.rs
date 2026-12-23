//! A **lobby**: a campaign before Begin campaign (ADR 0026).
//!
//! It has a creator and a link. Every signed-in account that opens the link
//! becomes a member, and each member picks the investigators they will play
//! by importing a deck for each.
//!
//! [`Lobby`] holds the lobby's rules and does no I/O, as
//! [`LiveGame`](crate::live::LiveGame) does for a started game: the server's
//! room calls it, stores what it changed, and sends every member the
//! [`LobbyView`] it renders.
//!
//! Each command a member sends is one function here, which applies it, or
//! refuses it with a [`LobbyRefusal`] and changes nothing. Who may give it,
//! and when, is [`permission::check`]'s to decide.

use card_dsl::card_data::CardCode;
use cards::decklist::{Decklist, ImportRefusal};
use cards::weakness_pool::{self, PoolShortfall};
use game_core::card_registry::CardRegistry;
use game_core::scenario::ScenarioId;
use game_core::state::{CampaignRecord, InvestigatorFate};
use serde::{Deserialize, Serialize};

use crate::campaign_page::{CampaignInvestigator, CampaignPage, NextScenario, Sequence};
use crate::membership::Membership;
use crate::permission::{self, LobbyCommand, RefusalKind, Stage, Standing};
use crate::{card_names, AccountId};

/// The most investigators a lobby seats. Why four: `docs/product-decisions.md`,
/// Audience and scale.
pub const MAX_PICKS: usize = 4;

/// A campaign in its lobby: who created it, who has joined it, and the
/// investigators they have picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lobby {
    /// Which campaign is played: its `scenarios` id.
    campaign: String,
    scenario_id: ScenarioId,
    membership: Membership,
    /// In the order they were taken.
    picks: Vec<Pick>,
}

impl Lobby {
    /// A lobby that plays the campaign whose id is `campaign`, beginning with
    /// `scenario_id`, as it is stored, with its `membership` and nothing
    /// picked.
    #[must_use]
    pub fn new(campaign: String, scenario_id: ScenarioId, membership: Membership) -> Self {
        Self {
            campaign,
            scenario_id,
            membership,
            picks: Vec::new(),
        }
    }

    /// This lobby with `picks`, in the order they were taken, as they are
    /// stored.
    #[must_use]
    pub fn with_picks(mut self, picks: Vec<Pick>) -> Self {
        self.picks = picks;
        self
    }

    /// The campaign's creator, who controls the lobby, and its members.
    #[must_use]
    pub fn membership(&self) -> &Membership {
        &self.membership
    }

    /// The scenario the campaign begins with.
    #[must_use]
    pub fn scenario_id(&self) -> &ScenarioId {
        &self.scenario_id
    }

    /// Add `member` at the end of the members, unless their account is one
    /// already. Returns whether it was added.
    pub fn join(&mut self, member: Member) -> bool {
        self.membership.join(member)
    }

    /// What the permission check reads of this lobby.
    #[must_use]
    pub fn standing(&self) -> Standing<'_> {
        Standing {
            membership: &self.membership,
            stage: Stage::Lobby { picks: &self.picks },
        }
    }

    /// Refuses `command` from `account` as [`permission::check`] does.
    fn allow(&self, account: AccountId, command: LobbyCommand<'_>) -> Result<(), LobbyRefusal> {
        permission::check_lobby(self.standing(), account, command)
    }

    /// `account` imports `deck`. With no investigator it `replaces`, the
    /// deck's investigator is picked, after every pick already taken. With
    /// one, the deck replaces the deck of the sender's pick of them, which
    /// keeps its place. Either way the pick isn't ready: a new deck is not yet
    /// settled.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`LobbyCommand::Import`].
    pub fn import(
        &mut self,
        account: AccountId,
        replaces: Option<&CardCode>,
        deck: ImportedDeck,
    ) -> Result<(), LobbyRefusal> {
        let investigator = deck.decklist.investigator.clone();
        self.allow(
            account,
            LobbyCommand::Import {
                investigator: &investigator,
                replaces,
            },
        )?;
        let pick = Pick {
            investigator,
            account,
            deck,
            ready: false,
        };
        match self
            .picks
            .iter_mut()
            .find(|held| Some(&held.investigator) == replaces)
        {
            Some(held) => *held = pick,
            None => self.picks.push(pick),
        }
        Ok(())
    }

    /// `account` gives up its pick of `investigator`.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`LobbyCommand::GiveUp`].
    pub fn give_up(
        &mut self,
        account: AccountId,
        investigator: &CardCode,
    ) -> Result<(), LobbyRefusal> {
        self.allow(account, LobbyCommand::GiveUp(investigator))?;
        self.picks.retain(|pick| pick.investigator != *investigator);
        Ok(())
    }

    /// `account` marks its pick of `investigator` ready, or takes the mark
    /// back, as `ready` says.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`LobbyCommand::SetReady`].
    pub fn set_ready(
        &mut self,
        account: AccountId,
        investigator: &CardCode,
        ready: bool,
    ) -> Result<(), LobbyRefusal> {
        self.allow(
            account,
            LobbyCommand::SetReady {
                investigator,
                ready,
            },
        )?;
        if let Some(pick) = self
            .picks
            .iter_mut()
            .find(|pick| pick.investigator == *investigator)
        {
            pick.ready = ready;
        }
        Ok(())
    }

    /// `account` leaves the lobby: it stops being a member, and every pick of
    /// its is given up as [`give_up`](Self::give_up) gives one up.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`LobbyCommand::Leave`].
    pub fn leave(&mut self, account: AccountId) -> Result<(), LobbyRefusal> {
        self.allow(account, LobbyCommand::Leave)?;
        self.depart(account);
        Ok(())
    }

    /// The creator `by` removes `member` from the lobby, with what
    /// [`leave`](Self::leave) does to a member and its picks.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`LobbyCommand::Remove`].
    pub fn remove(&mut self, by: AccountId, member: AccountId) -> Result<(), LobbyRefusal> {
        self.allow(by, LobbyCommand::Remove(member))?;
        self.depart(member);
        Ok(())
    }

    /// `account` stops being a member, and every pick of its is given up as
    /// [`give_up`](Self::give_up) gives one up.
    fn depart(&mut self, account: AccountId) {
        self.membership.remove(account);
        self.picks.retain(|pick| pick.account != account);
    }

    /// `account` presses **Begin campaign** in the campaign created at
    /// `created_at` (unix millis): the campaign page it opens onto, whose first
    /// scenario is `scenario_built` or not.
    /// The picks, in the order they were taken, become the campaign's
    /// investigators in seating order, each held by the member who took it
    /// with its imported decklist and still ready, and the first leads (Appendix III step 3:
    /// *"Choose one of those investigators to be the lead investigator for
    /// this game."*, which the creator changes on the page). `record` is the
    /// campaign record it begins with, to which each investigator is added
    /// with the random basic weakness [`weakness_pool::deal_basic_weaknesses`] deals
    /// them, in seating order, from `pool` with the randomness `next_index`.
    /// Every Start seats that weakness. The lobby itself is unchanged: the room
    /// replaces it with the page once the page is stored.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`LobbyCommand::BeginCampaign`],
    /// which waits for a pick and for every pick to be ready; and
    /// [`LobbyRefusal::WeaknessPoolShortfall`] if `pool` has too few cards for
    /// the random basic weaknesses.
    pub fn begin(
        &self,
        account: AccountId,
        created_at: i64,
        scenario_built: bool,
        mut record: CampaignRecord,
        pool: &[CardCode],
        next_index: impl FnMut(usize) -> usize,
    ) -> Result<CampaignPage, LobbyRefusal> {
        self.allow(account, LobbyCommand::BeginCampaign)?;
        let dealt = weakness_pool::deal_basic_weaknesses(pool, self.picks.len(), next_index)
            .map_err(LobbyRefusal::WeaknessPoolShortfall)?;
        for (pick, weakness) in self.picks.iter().zip(dealt) {
            let mut investigator = record.investigator_entry(&pick.investigator);
            investigator.basic_weaknesses = vec![weakness];
            record = record.with_investigator(pick.investigator.clone(), investigator);
        }
        let investigators: Vec<CampaignInvestigator> = self
            .picks
            .iter()
            .map(|pick| CampaignInvestigator {
                investigator: pick.investigator.clone(),
                holder: pick.account,
                decklist: pick.deck.decklist.clone(),
                link: pick.deck.link.clone(),
                ready: pick.ready,
                sitting_out: false,
                first_seated_for: None,
                deck_updated: false,
                fate: InvestigatorFate::Alive,
            })
            .collect();
        let lead = investigators
            .first()
            .map(|first| first.investigator.clone())
            .ok_or(LobbyRefusal::NoPicks)?;
        Ok(CampaignPage::new(
            self.campaign.clone(),
            created_at,
            Sequence::Next(NextScenario {
                scenario: self.scenario_id.clone(),
                built: scenario_built,
            }),
            self.membership.clone(),
            investigators,
            Some(lead),
            record,
        ))
    }

    /// What every member is sent of the lobby.
    #[must_use]
    pub fn view(&self) -> LobbyView {
        LobbyView {
            scenario_id: self.scenario_id.clone(),
            membership: self.membership.clone(),
            picks: self.picks.clone(),
        }
    }
}

/// Why a lobby command was refused: the body of
/// [`ServerMessage::LobbyRefused`](crate::ServerMessage::LobbyRefused), sent
/// only to the account that sent it. Nothing changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LobbyRefusal {
    /// The investigator is already picked, by the account `by`: most likely a
    /// moment earlier, by a member whose import arrived first.
    Taken {
        /// The investigator asked for.
        investigator: CardCode,
        /// The member who holds them.
        by: AccountId,
    },
    /// [`MAX_PICKS`] investigators are already picked.
    LobbyFull,
    /// The command names a pick the sending account doesn't hold.
    NotYourPick {
        /// The investigator named.
        investigator: CardCode,
    },
    /// The command is the creator's alone: removing a member, and Begin
    /// campaign.
    NotCreator,
    /// The creator can't leave the lobby or be removed from it.
    CreatorStays,
    /// The command names an account that isn't a member of the lobby.
    NotAMember,
    /// The account sending the command isn't a member of the campaign: most
    /// likely it was removed, or left, while its command waited.
    SenderNotAMember,
    /// The campaign has begun: its investigators are the campaign page's to
    /// add, remove, sit out and return.
    Begun,
    /// Begin campaign needs at least one pick.
    NoPicks,
    /// Begin campaign waits for every pick to be marked ready, and these
    /// aren't, in the order they were picked.
    NotReady {
        /// The picks not marked ready.
        investigators: Vec<CardCode>,
    },
    /// Begin campaign deals each investigator a basic weakness, and the
    /// weakness pool holds too few cards for the random ones.
    WeaknessPoolShortfall(PoolShortfall),
    /// The deck an import names wasn't imported, for `reason`. The sender's
    /// picks are as they were.
    DeckRefused {
        /// The investigator whose replace box sent the import, or `None` for
        /// the box that picks a new investigator: where the client shows the
        /// refusal.
        replaces: Option<CardCode>,
        /// Why.
        reason: DeckRefusal,
    },
    /// The lobby accepted the command but it couldn't be saved. Nothing
    /// changed, and the member may try again. The server logs the cause;
    /// none of it crosses the wire.
    Failed,
}

/// Why a deck wasn't imported: the body of [`LobbyRefusal::DeckRefused`] and
/// [`CampaignPageRefusal::DeckRefused`](crate::campaign_page::CampaignPageRefusal::DeckRefused).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeckRefusal {
    /// What was pasted is neither JSON nor a link to a deck on arkham.build.
    NotALink,
    /// What was pasted, or what arkham.build served, isn't an arkham.build
    /// deck.
    NotADeck,
    /// arkham.build has no deck at the link: it doesn't exist, or it is kept
    /// only on its owner's device, not saved to an arkham.build account.
    NotFound,
    /// arkham.build couldn't be reached: it timed out, with no `status`, or
    /// answered with this one, such as 429 or a 5xx.
    Unreachable {
        /// The HTTP status it answered with, if it answered.
        status: Option<u16>,
    },
    /// The importer refused the deck: it plays a parallel investigator, or
    /// holds cards Eldritch can't play.
    Import(ImportRefusal),
    /// The deck is for another investigator than the pick whose replace box
    /// it was imported into, or the one whose deck it was checked to update.
    OtherInvestigator {
        /// The deck's investigator.
        investigator: CardCode,
    },
}

/// What a player is told of a deck refused for `reason`, naming cards from
/// `cards`: an import box shows it under itself.
///
/// A sentence, then, for a deck holding cards that can't be played, each of
/// them with its count, by name and any level above 0, or by code for a card
/// the corpus doesn't hold.
#[must_use]
pub fn deck_refusal_text(cards: &CardRegistry, reason: &DeckRefusal) -> (String, Vec<String>) {
    let name = |investigator: &CardCode| card_names::card_name(cards, investigator);
    let sentence = match reason {
        DeckRefusal::NotALink => {
            "That isn't a link to an arkham.build deck. Paste the address of the deck's page, \
             or the JSON its Export JSON saves."
                .to_string()
        }
        DeckRefusal::NotADeck => "That isn't an arkham.build deck.".to_string(),
        DeckRefusal::NotFound => "arkham.build has no deck at that link: either it doesn't \
             exist, or it isn't saved to an arkham.build account. If the deck's page says it is \
             stored on this device, press Upload there, then try again."
            .to_string(),
        DeckRefusal::Unreachable {
            status: Some(status),
        } => {
            format!("arkham.build couldn't be reached (status {status}), try again.")
        }
        DeckRefusal::Unreachable { status: None } => {
            "arkham.build couldn't be reached (it timed out), try again.".to_string()
        }
        DeckRefusal::Import(ImportRefusal::Parallel { investigator }) => format!(
            "This deck plays a parallel investigator ({}), which Eldritch can't play yet.",
            name(investigator)
        ),
        DeckRefusal::OtherInvestigator { investigator } => format!(
            "This deck is for {}. To play them, import it as a new investigator.",
            name(investigator)
        ),
        DeckRefusal::Import(ImportRefusal::Unplayable { .. }) => {
            "Eldritch can't play every card in this deck yet. Swap these out:".to_string()
        }
    };
    let unplayable = match reason {
        DeckRefusal::Import(ImportRefusal::Unplayable { cards: refused }) => refused
            .iter()
            .map(|card| {
                let name = card.name.clone().unwrap_or_else(|| card.code.to_string());
                let name = card_names::with_level(cards, &card.code, name);
                format!("{}× {name}", card.count)
            })
            .collect(),
        _ => Vec::new(),
    };
    (sentence, unplayable)
}

impl LobbyRefusal {
    /// Which kind of refusal this is: a command that is only the creator's,
    /// or only a pick's holder's, or a member's, is not the sender's;
    /// everything else turns on how the lobby stands.
    #[must_use]
    pub fn kind(&self) -> RefusalKind {
        match self {
            Self::NotYourPick { .. }
            | Self::NotCreator
            | Self::CreatorStays
            | Self::SenderNotAMember => RefusalKind::NotYours,
            Self::Taken { .. }
            | Self::LobbyFull
            | Self::NotAMember
            | Self::Begun
            | Self::NoPicks
            | Self::NotReady { .. }
            | Self::WeaknessPoolShortfall(_)
            | Self::DeckRefused { .. }
            | Self::Failed => RefusalKind::NotNow,
        }
    }
}

/// Which way [`CampaignPage::move_in_seating`] moves an investigator along
/// the seating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// ◀: one position nearer position 1.
    Earlier,
    /// ▶: one position further from position 1.
    Later,
}

/// An account that has opened a campaign's link, with the name it is shown by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// The member's account.
    pub account: AccountId,
    /// The name the host set for it, shown in the lobby and at the table.
    pub display_name: String,
}

/// One investigator a member has picked to play.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    /// The investigator's card code.
    pub investigator: CardCode,
    /// The member who picked them, and will hold them once the campaign
    /// begins.
    pub account: AccountId,
    /// The deck its member imported for them.
    pub deck: ImportedDeck,
    /// Whether its member has marked it ready: their deck is settled for the
    /// first scenario. An import, into either box, takes the mark back.
    pub ready: bool,
}

/// A deck a member imported from arkham.build for their investigator: the
/// [`Decklist`] Start seats, and what every member is shown of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedDeck {
    /// The deck's name on arkham.build.
    pub name: String,
    /// The arkham.build link it was fetched from, or `None` for pasted JSON.
    pub link: Option<String>,
    /// What Start seats.
    pub decklist: Decklist,
}

/// The body of [`ServerMessage::Lobby`](crate::ServerMessage::Lobby): the
/// whole lobby as every member sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LobbyView {
    /// The scenario the campaign begins with.
    pub scenario_id: ScenarioId,
    /// The campaign's creator, who controls the lobby, and its members.
    #[serde(flatten)]
    pub membership: Membership,
    /// The picks, in the order they were taken.
    pub picks: Vec<Pick>,
}

impl LobbyView {
    /// What the permission check reads of the lobby this view shows.
    #[must_use]
    pub fn standing(&self) -> Standing<'_> {
        Standing {
            membership: &self.membership,
            stage: Stage::Lobby { picks: &self.picks },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;
    use cards::impls::{agnes_baker, daisy_walker, roland_banks, skids_otoole, wendy_adams};

    fn tals_lobby() -> Lobby {
        Lobby::new(
            fixtures::CAMPAIGN.to_string(),
            ScenarioId::new("the-gathering"),
            fixtures::membership(AccountId(1), &[(AccountId(1), "Tal")]),
        )
    }

    /// `account` imports a deck for `investigator` into the box that picks a
    /// new investigator.
    fn pick(
        lobby: &mut Lobby,
        account: AccountId,
        investigator: CardCode,
    ) -> Result<(), LobbyRefusal> {
        lobby.import(account, None, fixtures::deck(investigator))
    }

    /// Tal's lobby, which Sam joined, with Sam's Daisy, then Tal's Roland and
    /// Agnes picked.
    fn three_picked() -> Lobby {
        let mut lobby = tals_lobby();
        lobby.join(fixtures::member(AccountId(2), "Sam"));
        pick(&mut lobby, AccountId(2), daisy_walker::CODE).expect("Daisy is free");
        pick(&mut lobby, AccountId(1), roland_banks::CODE).expect("Roland is free");
        pick(&mut lobby, AccountId(1), agnes_baker::CODE).expect("Agnes is free");
        lobby
    }

    #[test]
    fn a_new_member_joins_at_the_end() {
        let mut lobby = tals_lobby();
        assert!(lobby.join(fixtures::member(AccountId(2), "Sam")));
        assert_eq!(
            lobby.view().membership.members,
            [
                fixtures::member(AccountId(1), "Tal"),
                fixtures::member(AccountId(2), "Sam")
            ]
        );
    }

    #[test]
    fn a_member_joining_again_changes_nothing() {
        let mut lobby = tals_lobby();
        assert!(!lobby.join(fixtures::member(AccountId(1), "Tal")));
        assert_eq!(
            lobby.view().membership.members,
            [fixtures::member(AccountId(1), "Tal")]
        );
    }

    #[test]
    fn a_new_lobby_has_no_picks() {
        let view = tals_lobby().view();
        assert_eq!(view.membership.creator, AccountId(1));
        assert!(view.picks.is_empty());
    }

    #[test]
    fn picks_are_kept_in_the_order_they_were_made() {
        let view = three_picked().view();
        assert_eq!(
            view.picks,
            [
                fixtures::pick(daisy_walker::CODE, AccountId(2)),
                fixtures::pick(roland_banks::CODE, AccountId(1)),
                fixtures::pick(agnes_baker::CODE, AccountId(1))
            ]
        );
    }

    #[test]
    fn picking_an_investigator_already_picked_is_refused() {
        let mut lobby = three_picked();
        let before = lobby.clone();
        assert_eq!(
            pick(&mut lobby, AccountId(2), roland_banks::CODE),
            Err(LobbyRefusal::Taken {
                investigator: roland_banks::CODE,
                by: AccountId(1),
            })
        );
        assert_eq!(lobby, before);
    }

    #[test]
    fn a_fifth_pick_is_refused() {
        let mut lobby = three_picked();
        pick(&mut lobby, AccountId(2), skids_otoole::CODE).expect("a fourth fits");
        let before = lobby.clone();
        assert_eq!(
            pick(&mut lobby, AccountId(2), wendy_adams::CODE),
            Err(LobbyRefusal::LobbyFull)
        );
        assert_eq!(lobby, before);
    }

    #[test]
    fn giving_up_a_pick_closes_the_gap() {
        let mut lobby = three_picked();
        lobby
            .give_up(AccountId(1), &roland_banks::CODE)
            .expect("Tal holds Roland");
        let view = lobby.view();
        assert_eq!(
            view.picks,
            [
                fixtures::pick(daisy_walker::CODE, AccountId(2)),
                fixtures::pick(agnes_baker::CODE, AccountId(1))
            ]
        );
    }

    #[test]
    fn giving_up_another_members_pick_is_refused() {
        let mut lobby = three_picked();
        let before = lobby.clone();
        assert_eq!(
            lobby.give_up(AccountId(1), &daisy_walker::CODE),
            Err(LobbyRefusal::NotYourPick {
                investigator: daisy_walker::CODE
            })
        );
        assert_eq!(lobby, before);
    }

    #[test]
    fn giving_up_an_investigator_nobody_picked_is_refused() {
        let mut lobby = three_picked();
        assert_eq!(
            lobby.give_up(AccountId(1), &wendy_adams::CODE),
            Err(LobbyRefusal::NotYourPick {
                investigator: wendy_adams::CODE
            })
        );
    }

    #[test]
    fn a_holder_marks_their_pick_ready_and_takes_the_mark_back() {
        let mut lobby = three_picked();
        lobby
            .set_ready(AccountId(2), &daisy_walker::CODE, true)
            .expect("Sam holds Daisy");
        let ready = |lobby: &Lobby| -> Vec<bool> {
            lobby.view().picks.iter().map(|pick| pick.ready).collect()
        };
        assert_eq!(ready(&lobby), [true, false, false]);
        lobby
            .set_ready(AccountId(2), &daisy_walker::CODE, false)
            .expect("Sam holds Daisy");
        assert_eq!(ready(&lobby), [false, false, false]);
    }

    #[test]
    fn importing_into_a_picks_replace_box_takes_its_ready_mark_back() {
        let mut lobby = three_picked();
        lobby
            .set_ready(AccountId(2), &daisy_walker::CODE, true)
            .expect("Sam holds Daisy");
        lobby
            .import(
                AccountId(2),
                Some(&daisy_walker::CODE),
                fixtures::deck(daisy_walker::CODE),
            )
            .expect("Sam replaces Daisy's deck");
        assert!(!lobby.view().picks[0].ready);
    }

    #[test]
    fn a_stored_lobby_keeps_its_picks() {
        let stored = three_picked().view();
        let restored = tals_lobby().with_picks(stored.picks.clone()).view();
        assert_eq!(restored.picks, stored.picks);
    }
}
