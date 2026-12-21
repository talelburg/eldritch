//! A **lobby**: a campaign before Begin campaign (ADR 0026).
//!
//! It has a creator and a link. Every signed-in account that opens the link
//! becomes a member, and each member takes the investigators they will play.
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
use cards::decklist::{Decklist, ImportRefusal, UnplayableCard};
use cards::decks::{self, BasicWeakness, PoolShortfall, WeaknessChoice};
use game_core::scenario::ScenarioId;
use game_core::state::CampaignRecord;
use serde::{Deserialize, Serialize};

use crate::campaign_page::{CampaignInvestigator, CampaignPage};
use crate::membership::Membership;
use crate::permission::{self, LobbyCommand, RefusalKind, Stage, Standing};
use crate::AccountId;

/// The most investigators a lobby seats. Why four: `docs/product-decisions.md`,
/// Audience and scale.
pub const MAX_PICKS: usize = 4;

/// A campaign in its lobby: who created it, who has joined it, and the
/// investigators they have picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lobby {
    scenario_id: ScenarioId,
    membership: Membership,
    /// In the order they were taken.
    picks: Vec<Pick>,
}

impl Lobby {
    /// A lobby of `scenario_id` as it is stored, with its `membership` and
    /// nothing picked.
    #[must_use]
    pub fn new(scenario_id: ScenarioId, membership: Membership) -> Self {
        Self {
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

    /// `account` takes `investigator`, after every pick already taken.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`LobbyCommand::Take`].
    pub fn take(&mut self, account: AccountId, investigator: CardCode) -> Result<(), LobbyRefusal> {
        self.allow(account, LobbyCommand::Take(&investigator))?;
        self.picks.push(Pick {
            investigator,
            account,
            weakness: WeaknessChoice::default(),
            deck: None,
        });
        Ok(())
    }

    /// `account` imports `deck`. With no investigator it `replaces`, the
    /// deck's investigator is picked, after every pick already taken. With
    /// one, the deck replaces the deck of the sender's pick of them, which
    /// keeps its place. Either way the pick's basic weakness is random: its
    /// deck has no fixed one. TODO(#1730): the default decks and the weakness
    /// choice go, and every pick is imported.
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
            weakness: WeaknessChoice::Random,
            deck: Some(deck),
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

    /// `account` sets how its pick of `investigator` meets the card back's
    /// *"1 random basic weakness"*: the default deck's fixed weakness, or a
    /// random one drawn at Begin campaign. Begin campaign fixes the choice.
    /// TODO(#1664): investigators sit out, return and are added between
    /// scenarios.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`LobbyCommand::SetWeakness`].
    pub fn set_weakness(
        &mut self,
        account: AccountId,
        investigator: &CardCode,
        choice: WeaknessChoice,
    ) -> Result<(), LobbyRefusal> {
        self.allow(account, LobbyCommand::SetWeakness(investigator))?;
        for pick in &mut self.picks {
            if pick.investigator == *investigator {
                pick.weakness = choice;
            }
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

    /// `account` presses **Begin campaign**: the campaign page it opens onto.
    /// The picks, in the order they were taken, become the campaign's
    /// investigators in seating order, each held by the member who took it
    /// with its weakness choice, and the first leads (Appendix III step 3:
    /// *"Choose one of those investigators to be the lead investigator for
    /// this game."*, which the creator changes on the page). `record` is the
    /// campaign record it begins with, to which each investigator is added
    /// with the basic weakness [`decks::deal_basic_weaknesses`] deals them,
    /// in seating order, from `pool` with the randomness `next_index`. Every
    /// Start seats that weakness. The lobby itself is unchanged: the room
    /// replaces it with the page once the page is stored.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`LobbyCommand::BeginCampaign`];
    /// [`LobbyRefusal::NoPicks`] if nobody has picked an investigator; and
    /// [`LobbyRefusal::WeaknessPoolShortfall`] if `pool` has too few cards for
    /// the random basic weaknesses.
    ///
    /// # Panics
    ///
    /// If a pick with no imported deck is of an investigator with no default
    /// deck: the permission gate refuses to take one
    /// ([`LobbyRefusal::NotInPool`]).
    pub fn begin(
        &self,
        account: AccountId,
        mut record: CampaignRecord,
        pool: &[CardCode],
        next_index: impl FnMut(usize) -> usize,
    ) -> Result<CampaignPage, LobbyRefusal> {
        self.allow(account, LobbyCommand::BeginCampaign)?;
        let wanted: Vec<BasicWeakness> = self
            .picks
            .iter()
            .map(|pick| match pick.deck {
                Some(_) => BasicWeakness::Random,
                None => decks::default_deck(&pick.investigator)
                    .expect("begin: a pick with no imported deck has a default deck")
                    .basic_weakness(pick.weakness),
            })
            .collect();
        let dealt = decks::deal_basic_weaknesses(pool, &wanted, next_index).map_err(
            |PoolShortfall { needed, available }| LobbyRefusal::WeaknessPoolShortfall {
                needed,
                available,
            },
        )?;
        for (pick, weakness) in self.picks.iter().zip(dealt) {
            let mut investigator = record
                .investigators()
                .get(&pick.investigator)
                .cloned()
                .unwrap_or_default();
            investigator.basic_weaknesses = vec![weakness];
            record = record.with_investigator(pick.investigator.clone(), investigator);
        }
        let investigators: Vec<CampaignInvestigator> = self
            .picks
            .iter()
            .map(|pick| CampaignInvestigator {
                investigator: pick.investigator.clone(),
                holder: pick.account,
                weakness: pick.weakness,
                decklist: pick.deck.as_ref().map(|deck| deck.decklist.clone()),
            })
            .collect();
        let lead = investigators
            .first()
            .map(|first| first.investigator.clone())
            .ok_or(LobbyRefusal::NoPicks)?;
        Ok(CampaignPage::new(
            self.scenario_id.clone(),
            self.membership.clone(),
            investigators,
            lead,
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
    /// moment earlier, by a member whose Take arrived first.
    Taken {
        /// The investigator asked for.
        investigator: CardCode,
        /// The member who holds them.
        by: AccountId,
    },
    /// [`MAX_PICKS`] investigators are already picked.
    LobbyFull,
    /// The investigator has no default deck to play, so isn't in the pool.
    NotInPool {
        /// The investigator asked for.
        investigator: CardCode,
    },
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
    /// The campaign has begun, and its investigators are fixed.
    /// TODO(#1664): investigators sit out, return and are added between
    /// scenarios.
    Begun,
    /// Begin campaign needs at least one pick.
    NoPicks,
    /// Begin campaign deals each investigator a basic weakness, and the
    /// weakness pool holds too few cards for the random ones.
    WeaknessPoolShortfall {
        /// How many investigators need a random basic weakness.
        needed: usize,
        /// How many cards the pool holds, less the fixed weaknesses.
        available: usize,
    },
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
    /// The pick's deck is imported, so its basic weakness is random, drawn at
    /// Begin campaign: it has no fixed one to choose. TODO(#1730): the choice
    /// goes.
    ImportedDeckDrawsAtRandom {
        /// The investigator named.
        investigator: CardCode,
    },
    /// The lobby accepted the command but it couldn't be saved. Nothing
    /// changed, and the member may try again. The server logs the cause;
    /// none of it crosses the wire.
    Failed,
}

/// Why an import's deck wasn't imported: the body of
/// [`LobbyRefusal::DeckRefused`].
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
    /// The deck plays a parallel investigator, this card.
    Parallel {
        /// The parallel card's code, as the deck names it.
        investigator: CardCode,
    },
    /// The deck holds cards Eldritch can't play, every one listed.
    Unplayable {
        /// The cards, each with its count.
        cards: Vec<UnplayableCard>,
    },
    /// The deck is for another investigator than the pick whose replace box
    /// it was imported into.
    OtherInvestigator {
        /// The deck's investigator.
        investigator: CardCode,
    },
}

impl From<ImportRefusal> for DeckRefusal {
    fn from(refusal: ImportRefusal) -> Self {
        match refusal {
            ImportRefusal::Parallel { investigator } => Self::Parallel { investigator },
            ImportRefusal::Unplayable { cards } => Self::Unplayable { cards },
        }
    }
}

impl LobbyRefusal {
    /// Which kind of refusal this is: a command that is only the creator's,
    /// or only a pick's holder's, or a member's, is not the sender's;
    /// everything else turns on how the lobby stands.
    #[must_use]
    pub fn kind(&self) -> RefusalKind {
        match self {
            Self::NotYourPick { .. }
            | Self::ImportedDeckDrawsAtRandom { .. }
            | Self::NotCreator
            | Self::CreatorStays
            | Self::SenderNotAMember => RefusalKind::NotYours,
            Self::Taken { .. }
            | Self::LobbyFull
            | Self::NotInPool { .. }
            | Self::NotAMember
            | Self::Begun
            | Self::NoPicks
            | Self::WeaknessPoolShortfall { .. }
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
    /// How the pick's default deck meets its *"1 random basic weakness"*:
    /// [`WeaknessChoice::Fixed`] until its member sets it, and always
    /// [`WeaknessChoice::Random`] with an imported deck.
    pub weakness: WeaknessChoice,
    /// The deck its member imported, or `None` for the investigator's
    /// default deck. TODO(#1730): every pick has one.
    #[serde(default)]
    pub deck: Option<ImportedDeck>,
}

/// A deck a member imported from arkham.build for their pick: the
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
    use cards::impls::{
        agnes_baker, automatic_45, daisy_walker, roland_banks, skids_otoole, wendy_adams,
    };

    fn tals_lobby() -> Lobby {
        Lobby::new(
            ScenarioId::new("the-gathering"),
            fixtures::membership(AccountId(1), &[(AccountId(1), "Tal")]),
        )
    }

    /// Tal's lobby, which Sam joined, with Sam's Daisy, then Tal's Roland and
    /// Agnes picked.
    fn three_picked() -> Lobby {
        let mut lobby = tals_lobby();
        lobby.join(fixtures::member(AccountId(2), "Sam"));
        lobby
            .take(AccountId(2), daisy_walker::CODE)
            .expect("Daisy is free");
        lobby
            .take(AccountId(1), roland_banks::CODE)
            .expect("Roland is free");
        lobby
            .take(AccountId(1), agnes_baker::CODE)
            .expect("Agnes is free");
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
    fn picks_are_kept_in_the_order_they_were_taken() {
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
    fn taking_an_investigator_already_picked_is_refused() {
        let mut lobby = three_picked();
        let before = lobby.clone();
        assert_eq!(
            lobby.take(AccountId(2), roland_banks::CODE),
            Err(LobbyRefusal::Taken {
                investigator: roland_banks::CODE,
                by: AccountId(1),
            })
        );
        assert_eq!(lobby, before);
    }

    #[test]
    fn a_fifth_take_is_refused() {
        let mut lobby = three_picked();
        lobby
            .take(AccountId(2), skids_otoole::CODE)
            .expect("a fourth fits");
        let before = lobby.clone();
        assert_eq!(
            lobby.take(AccountId(2), wendy_adams::CODE),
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
    fn a_stored_lobby_keeps_its_picks() {
        let stored = three_picked().view();
        let restored = tals_lobby().with_picks(stored.picks.clone()).view();
        assert_eq!(restored.picks, stored.picks);
    }

    #[test]
    fn taking_an_investigator_with_no_default_deck_is_refused() {
        let mut lobby = three_picked();
        let before = lobby.clone();
        assert_eq!(
            lobby.take(AccountId(2), automatic_45::CODE),
            Err(LobbyRefusal::NotInPool {
                investigator: automatic_45::CODE
            })
        );
        assert_eq!(lobby, before);
    }

    #[test]
    fn a_member_sets_their_picks_weakness_to_random() {
        let mut lobby = three_picked();
        lobby
            .set_weakness(AccountId(2), &daisy_walker::CODE, WeaknessChoice::Random)
            .expect("Sam holds Daisy");
        let view = lobby.view();
        assert_eq!(
            view.picks,
            [
                Pick {
                    weakness: WeaknessChoice::Random,
                    ..fixtures::pick(daisy_walker::CODE, AccountId(2))
                },
                fixtures::pick(roland_banks::CODE, AccountId(1)),
                fixtures::pick(agnes_baker::CODE, AccountId(1))
            ]
        );
    }

    #[test]
    fn setting_another_members_picks_weakness_is_refused() {
        let mut lobby = three_picked();
        let before = lobby.clone();
        assert_eq!(
            lobby.set_weakness(AccountId(1), &daisy_walker::CODE, WeaknessChoice::Random),
            Err(LobbyRefusal::NotYourPick {
                investigator: daisy_walker::CODE
            })
        );
        assert_eq!(lobby, before);
    }

    #[test]
    fn setting_the_weakness_of_an_investigator_nobody_picked_is_refused() {
        let mut lobby = three_picked();
        assert_eq!(
            lobby.set_weakness(AccountId(1), &wendy_adams::CODE, WeaknessChoice::Random),
            Err(LobbyRefusal::NotYourPick {
                investigator: wendy_adams::CODE
            })
        );
    }
}
