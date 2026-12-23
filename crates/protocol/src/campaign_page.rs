//! The **campaign page**: a campaign with no game being played, from Begin
//! campaign until it is deleted, once it has ended included.
//!
//! It holds what is ahead of it, its next scenario or that it has ended, the
//! scenarios it has finished, its investigators each with their holder and
//! record, the seating and the lead (ADR 0026).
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
use cards::decklist::Decklist;
use cards::weakness_pool::{self, PoolShortfall};
use game_core::action::RosterEntry;
use game_core::scenario::ScenarioId;
use game_core::state::{CampaignLog, CampaignRecord, InvestigatorFate};
use serde::{Deserialize, Serialize};

use crate::campaign_so_far::{CampaignSoFar, InvestigatorSoFar};
use crate::deck_update::DeckUpdate;
use crate::lobby::{DeckRefusal, Direction, ImportedDeck, Member};
use crate::membership::Membership;
use crate::offer::{self, AskedOffer, OfferAnswer, OfferAnswers};
use crate::permission::{self, CampaignPageCommand, RefusalKind, Stage, Standing};
use crate::scenario_result::FinishedScenario;
use crate::{AccountId, Assignment, CampaignReading, HowItEnded, UnresumableSummary};

/// The scenario a campaign plays next.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NextScenario {
    /// Which scenario.
    pub scenario: ScenarioId,
    /// Whether this build has its module: Start waits for it otherwise. Worked
    /// out whenever the page is read, never stored, so a later build that has
    /// it lets the campaign go on.
    pub built: bool,
}

/// What the campaign's sequence says comes after the scenarios it has finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sequence {
    /// This scenario.
    Next(NextScenario),
    /// None: the sequence is over, and its last ending reads so.
    Over(CampaignReading),
}

/// What is ahead of a campaign on its page: its next scenario, or nothing, once
/// it has ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ahead {
    /// The scenario Start plays next.
    Next(NextScenario),
    /// Nothing: the campaign has ended (GLOSSARY **Ended campaign**), and the
    /// page takes no command.
    Ended(Ended),
}

impl Ahead {
    /// The scenario Start plays next, or `None` once the campaign has ended.
    #[must_use]
    pub fn next(&self) -> Option<&NextScenario> {
        match self {
            Self::Next(next) => Some(next),
            Self::Ended(_) => None,
        }
    }
}

/// How a campaign ended, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    /// How it ended.
    pub how: HowItEnded,
    /// When it ended, in unix millis: when End campaign was pressed, if it
    /// was, and otherwise when its last scenario finished.
    pub at: i64,
}

/// A campaign between Begin campaign and Start: who created it, its members,
/// its investigators in seating order, its lead and its campaign record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampaignPage {
    /// Which campaign is played: its `scenarios` id.
    campaign: String,
    /// When the campaign was created, in unix millis.
    created_at: i64,
    sequence: Sequence,
    membership: Membership,
    /// In seating order: the first sits in position 1, whether they play or
    /// not. Empty once every investigator not yet used is removed. Each
    /// one's fate is the record's.
    investigators: Vec<CampaignInvestigator>,
    /// The lead investigator's card code: one of the investigators playing,
    /// or `None` while nobody plays.
    lead: Option<CardCode>,
    /// What Start copies into the game.
    record: CampaignRecord,
    /// The scenarios the campaign has finished, in the order they finished.
    finished: Vec<FinishedScenario>,
    /// The last scenario's offers the page asks, with their answers so far:
    /// none once a Start has applied them.
    offers: Vec<AskedOffer>,
    /// When its players ended the campaign, in unix millis, or `None` while
    /// they haven't.
    ended_by_players: Option<i64>,
    /// Whether nobody at all can play it ([`with_ended`](Self::with_ended)).
    nobody_can_play: bool,
    /// Why the campaign's current game can't be resumed, on the page shown
    /// in the game's place ([`with_unresumable`](Self::with_unresumable)):
    /// every page command is refused.
    unresumable: Option<UnresumableSummary>,
}

impl CampaignPage {
    /// The page of a campaign that plays the one whose id is `campaign`,
    /// created at `created_at` (unix millis), whose sequence says `sequence`,
    /// as it is stored: its `membership`, `investigators` in seating order,
    /// `lead` and `record`.
    ///
    /// Each investigator's fate is read from `record`, whatever
    /// `investigators` says. A `lead` who isn't playing, such as one the
    /// finished scenario killed, moves to the first investigator playing.
    #[must_use]
    pub fn new(
        campaign: String,
        created_at: i64,
        sequence: Sequence,
        membership: Membership,
        investigators: Vec<CampaignInvestigator>,
        lead: Option<CardCode>,
        record: CampaignRecord,
    ) -> Self {
        let investigators = investigators
            .into_iter()
            .map(|seated| CampaignInvestigator {
                fate: record.investigator_entry(&seated.investigator).fate,
                ..seated
            })
            .collect();
        let mut page = Self {
            campaign,
            created_at,
            sequence,
            membership,
            investigators,
            lead,
            record,
            finished: Vec::new(),
            offers: Vec::new(),
            ended_by_players: None,
            nobody_can_play: false,
            unresumable: None,
        };
        page.keep_a_lead_playing();
        page
    }

    /// Move the lead to the first investigator playing, in seating order,
    /// unless they are playing: none while nobody plays, and the first to
    /// return then leads.
    fn keep_a_lead_playing(&mut self) {
        let playing = |code: &CardCode| {
            self.investigators
                .iter()
                .any(|seated| seated.investigator == *code && seated.is_playing())
        };
        if self.lead.as_ref().is_some_and(playing) {
            return;
        }
        self.lead = self
            .investigators
            .iter()
            .find(|seated| seated.is_playing())
            .map(|seated| seated.investigator.clone());
    }

    /// The investigator `code`, to change.
    fn investigator_mut(&mut self, code: &CardCode) -> Option<&mut CampaignInvestigator> {
        self.investigators
            .iter_mut()
            .find(|seated| seated.investigator == *code)
    }

    /// This page with `finished` as the scenarios the campaign has finished, in
    /// the order they finished. The page asks the last one's offers, with
    /// `answers`, the answers the campaign stores.
    ///
    /// Stored answers count only for the game whose result they answer, and
    /// once a Start has applied them the page asks nothing. An offer naming
    /// an investigator the page holds killed or insane, or doesn't hold, isn't
    /// asked: it counts as declined.
    #[must_use]
    pub fn with_finished(
        mut self,
        finished: Vec<FinishedScenario>,
        answers: Option<OfferAnswers>,
    ) -> Self {
        let answers = answers.filter(|answers| {
            finished
                .last()
                .is_some_and(|last| last.game == answers.game)
        });
        let applied = answers.as_ref().is_some_and(|answers| answers.applied);
        self.offers = match finished.last() {
            Some(last) if !applied => last
                .result
                .offers
                .iter()
                .enumerate()
                .filter(|(_, offer)| {
                    offer.investigator.as_ref().is_none_or(|named| {
                        self.investigators.iter().any(|seated| {
                            seated.investigator == *named && seated.fate == InvestigatorFate::Alive
                        })
                    })
                })
                .map(|(position, offer)| AskedOffer {
                    offer: position,
                    card: offer.card.clone(),
                    investigator: offer.investigator.clone(),
                    answer: answers
                        .as_ref()
                        .and_then(|answers| answers.answers.get(&position).cloned()),
                })
                .collect(),
            _ => Vec::new(),
        };
        self.finished = finished;
        self
    }

    /// The answers the campaign stores for the offers the page asks, not yet
    /// applied, or `None` while it asks none.
    #[must_use]
    pub fn offer_answers(&self) -> Option<OfferAnswers> {
        self.answers_marked(false)
    }

    /// The offers' answers, keyed to the last scenario's game and marked
    /// `applied` or not, or `None` while the page asks no offer.
    fn answers_marked(&self, applied: bool) -> Option<OfferAnswers> {
        let last = self.finished.last()?;
        if self.offers.is_empty() {
            return None;
        }
        Some(OfferAnswers {
            game: last.game.clone(),
            answers: self
                .offers
                .iter()
                .filter_map(|asked| Some((asked.offer, asked.answer.clone()?)))
                .collect(),
            applied,
        })
    }

    /// The campaign record a Start copies into the game and stores, and the
    /// answers it stores with it: the page's record with every accepted
    /// offer's card in that investigator's earned cards, and the answers
    /// marked applied, so they are never asked or applied again. `None` for
    /// the answers while the page asks no offer.
    #[must_use]
    pub fn record_at_start(&self) -> (CampaignRecord, Option<OfferAnswers>) {
        (
            offer::apply(&self.offers, &self.record),
            self.answers_marked(true),
        )
    }

    /// This page of a campaign its players ended at `ended_by_players` (unix
    /// millis), or haven't. Without that it has ended too if nobody at all can
    /// play it: no investigator is alive, and every investigator in
    /// `playable`, the investigators a deck can be imported for, has been
    /// used. That is worked out whenever the page is read, never stored;
    /// `playable` is called only once no investigator is alive.
    #[must_use]
    pub fn with_ended(
        mut self,
        ended_by_players: Option<i64>,
        playable: impl FnOnce() -> Vec<CardCode>,
    ) -> Self {
        let none_alive = self
            .investigators
            .iter()
            .all(|seated| seated.fate != InvestigatorFate::Alive);
        let every_one_used = || {
            playable().iter().all(|code| {
                self.investigators
                    .iter()
                    .any(|seated| seated.investigator == *code && seated.is_used())
            })
        };
        self.nobody_can_play = none_alive && every_one_used();
        self.ended_by_players = ended_by_players;
        self
    }

    /// What is ahead of the campaign. Of the three ways it can have ended, its
    /// players' End campaign comes first, then its sequence being over, then
    /// nobody at all being able to play it.
    fn ahead(&self) -> Ahead {
        let how = match &self.sequence {
            _ if self.ended_by_players.is_some() => HowItEnded::ByThePlayers,
            Sequence::Over(reading) => HowItEnded::SequenceOver {
                reading: *reading,
                scenarios: self.finished.len(),
            },
            Sequence::Next(_) if self.nobody_can_play => HowItEnded::NobodyCanPlay,
            Sequence::Next(next) => return Ahead::Next(next.clone()),
        };
        // A campaign ends without End campaign only by a finished scenario:
        // one that was its last, or that killed or drove insane whoever was
        // left.
        let last_finish = self.finished.last().map(|last| last.finished_at);
        Ahead::Ended(Ended {
            how,
            at: self
                .ended_by_players
                .or(last_finish)
                .expect("ahead: only End campaign or a finished scenario ends a campaign"),
        })
    }

    /// The scenario Start plays next, or `None` once the campaign has ended.
    #[must_use]
    pub fn next(&self) -> Option<NextScenario> {
        self.ahead().next().cloned()
    }

    /// This page of a campaign whose current game this build can't resume, for
    /// `summary`: it takes no page command until the creator abandons the
    /// game, since a rollback would bring the game back.
    #[must_use]
    pub fn with_unresumable(mut self, summary: UnresumableSummary) -> Self {
        self.unresumable = Some(summary);
        self
    }

    /// Why the campaign's current game can't be resumed, or `None` with no
    /// current game.
    #[must_use]
    pub fn unresumable(&self) -> Option<&UnresumableSummary> {
        self.unresumable.as_ref()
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
    /// already, holding no investigator until they add one
    /// ([`add_investigator`](Self::add_investigator)). Returns whether it was
    /// added.
    pub fn join(&mut self, member: Member) -> bool {
        self.membership.join(member)
    }

    /// What the permission check reads of this page.
    #[must_use]
    pub fn standing(&self) -> Standing<'_> {
        Standing {
            membership: &self.membership,
            stage: match self.ahead() {
                _ if self.unresumable.is_some() => Stage::Unresumable,
                Ahead::Next(next) => Stage::CampaignPage {
                    investigators: &self.investigators,
                    offers: &self.offers,
                    scenario_built: next.built,
                },
                Ahead::Ended(_) => Stage::Ended,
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
        self.lead = Some(investigator.clone());
        Ok(())
    }

    /// The holder `account` marks `investigator` ready, or takes the mark
    /// back, as `ready` says.
    ///
    /// The first mark of an investigator whose record entry holds no basic
    /// weakness, a late joiner's, draws them one: from `pool` less
    /// the copies investigators still alive hold, the remaining pool Start
    /// passes ([`weakness_pool::remaining_pool`]), with `next_index` as the
    /// randomness, as Begin campaign deals. The record keeps it, so a removed
    /// and re-added investigator is never dealt another.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`CampaignPageCommand::SetReady`],
    /// and [`CampaignPageRefusal::WeaknessPoolShortfall`] when the remaining
    /// pool is empty.
    ///
    /// # Panics
    ///
    /// Never: [`permission::check`] refuses an investigator the page doesn't
    /// seat.
    pub fn set_ready(
        &mut self,
        account: AccountId,
        investigator: &CardCode,
        ready: bool,
        pool: &[CardCode],
        next_index: impl FnMut(usize) -> usize,
    ) -> Result<(), CampaignPageRefusal> {
        self.allow(
            account,
            CampaignPageCommand::SetReady {
                investigator,
                ready,
            },
        )?;
        let mut entry = self.record.investigator_entry(investigator);
        if ready && entry.basic_weaknesses.is_empty() {
            let remaining = weakness_pool::remaining_pool(pool, &self.record);
            entry.basic_weaknesses =
                weakness_pool::deal_basic_weaknesses(&remaining, 1, next_index)
                    .map_err(CampaignPageRefusal::WeaknessPoolShortfall)?;
            self.record = self
                .record
                .clone()
                .with_investigator(investigator.clone(), entry);
        }
        self.investigator_mut(investigator)
            .expect("set_ready: the check found the row")
            .ready = ready;
        Ok(())
    }

    /// `account` adds the investigator `deck` plays, held by them, at the
    /// end of the seating: unready, and as their record entry stands. A new
    /// investigator has none, so no experience and no trauma
    /// (`glossary/Campaign_Play.md`: *"That player begins as if it were his
    /// or her first scenario in the campaign, with no experience and no
    /// trauma."*);
    /// one removed and added again has the basic weakness they were dealt.
    /// With nobody else playing, they lead.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of
    /// [`CampaignPageCommand::AddInvestigator`].
    pub fn add_investigator(
        &mut self,
        account: AccountId,
        deck: ImportedDeck,
    ) -> Result<(), CampaignPageRefusal> {
        let ImportedDeck { link, decklist, .. } = deck;
        let investigator = decklist.investigator.clone();
        self.allow(account, CampaignPageCommand::AddInvestigator(&investigator))?;
        let fate = self.record.investigator_entry(&investigator).fate;
        self.investigators.push(CampaignInvestigator {
            investigator,
            holder: account,
            decklist,
            link,
            ready: false,
            sitting_out: false,
            first_seated_for: None,
            deck_updated: false,
            fate,
        });
        self.keep_a_lead_playing();
        Ok(())
    }

    /// The investigator `investigator`, if `account` may update their deck:
    /// what the server asks before it fetches the deck to check, and where it
    /// reads the link the campaign keeps.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`CampaignPageCommand::UpdateDeck`].
    ///
    /// # Panics
    ///
    /// Never: [`permission::check`] refuses an investigator the page doesn't
    /// seat.
    pub fn updatable(
        &self,
        account: AccountId,
        investigator: &CardCode,
    ) -> Result<&CampaignInvestigator, CampaignPageRefusal> {
        self.allow(account, CampaignPageCommand::UpdateDeck(investigator))?;
        Ok(self
            .investigators
            .iter()
            .find(|seated| seated.investigator == *investigator)
            .expect("updatable: the check found the row"))
    }

    /// The holder `account` checks `deck` against the one `investigator` has.
    /// `fixed_link` is whether the deck's link stays on this version
    /// ([`CheckedDeck::fixed_link`](crate::deck_update::CheckedDeck::fixed_link)).
    /// Returns the update a confirm applies
    /// ([`update_deck`](Self::update_deck)), and changes nothing.
    ///
    /// # Errors
    ///
    /// As [`updatable`](Self::updatable), and
    /// [`CampaignPageRefusal::DeckRefused`] for another investigator's deck.
    pub fn check_update(
        &self,
        account: AccountId,
        investigator: &CardCode,
        deck: ImportedDeck,
        fixed_link: bool,
    ) -> Result<DeckUpdate, CampaignPageRefusal> {
        let seated = self.updatable(account, investigator)?;
        if deck.decklist.investigator != *investigator {
            return Err(CampaignPageRefusal::DeckRefused(
                DeckRefusal::OtherInvestigator {
                    investigator: deck.decklist.investigator,
                },
            ));
        }
        Ok(DeckUpdate {
            deck,
            fixed_link,
            compared_with: seated.decklist.clone(),
        })
    }

    /// The holder `account` gives `investigator` the deck of `update`, the
    /// one their connection checked last, if it holds one. It replaces their
    /// decklist and its link, takes their ready mark back, and marks their
    /// deck updated.
    ///
    /// # Errors
    ///
    /// As [`updatable`](Self::updatable), and
    /// [`CampaignPageRefusal::CheckAgain`] without an `update`, with one for
    /// another investigator, or once `investigator`'s decklist is no longer
    /// the one it was compared with.
    ///
    /// # Panics
    ///
    /// Never: [`permission::check`] refuses an investigator the page doesn't
    /// seat.
    pub fn update_deck(
        &mut self,
        account: AccountId,
        investigator: &CardCode,
        update: Option<&DeckUpdate>,
    ) -> Result<(), CampaignPageRefusal> {
        let current = &self.updatable(account, investigator)?.decklist;
        let deck = &update
            .filter(|update| update.compared_with == *current)
            .ok_or(CampaignPageRefusal::CheckAgain)?
            .deck;
        let seated = self
            .investigator_mut(investigator)
            .expect("update_deck: the check found the row");
        seated.decklist = deck.decklist.clone();
        seated.link.clone_from(&deck.link);
        seated.ready = false;
        seated.deck_updated = true;
        Ok(())
    }

    /// The holder or the creator, `account`, removes `investigator`, not yet
    /// used, from the campaign. Their record entry stays, so a basic weakness
    /// they were dealt stays out of the pool, and is theirs again if they are
    /// added again, since dropping and re-adding an investigator doesn't
    /// reroll it. If they led, the first investigator playing leads.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of
    /// [`CampaignPageCommand::RemoveInvestigator`].
    pub fn remove_investigator(
        &mut self,
        account: AccountId,
        investigator: &CardCode,
    ) -> Result<(), CampaignPageRefusal> {
        self.allow(
            account,
            CampaignPageCommand::RemoveInvestigator(investigator),
        )?;
        self.remove(investigator);
        self.keep_a_lead_playing();
        Ok(())
    }

    /// Drop `investigator`'s row, keeping their record entry: what removing
    /// an investigator not yet used does, whoever asks. An offer given to
    /// them is unanswered again, so it never names someone absent.
    fn remove(&mut self, investigator: &CardCode) {
        self.investigators
            .retain(|seated| seated.investigator != *investigator);
        for asked in &mut self.offers {
            if asked.accepted_for(investigator) {
                asked.answer = None;
            }
        }
    }

    /// The holder or the creator, `account`, hands `investigator` to the
    /// member `to`, who holds them from then on, as a reassignment during a
    /// game does (GLOSSARY **Reassignment**). The handover takes their ready
    /// mark back, so the new holder confirms the deck they've been given.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`CampaignPageCommand::HandOver`].
    ///
    /// # Panics
    ///
    /// Never: [`permission::check`] refuses an investigator the page doesn't
    /// seat.
    pub fn hand_over(
        &mut self,
        account: AccountId,
        investigator: &CardCode,
        to: AccountId,
    ) -> Result<(), CampaignPageRefusal> {
        self.allow(account, CampaignPageCommand::HandOver { investigator, to })?;
        let seated = self
            .investigator_mut(investigator)
            .expect("hand_over: the check found the row");
        seated.holder = to;
        seated.ready = false;
        Ok(())
    }

    /// The member `account` leaves the campaign: each
    /// investigator of theirs a Start has seated sits out, still held by
    /// them, so opening the link again gets them back; each not yet used is
    /// removed, their record entry kept. If they led, the first investigator
    /// playing leads.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`CampaignPageCommand::Leave`]:
    /// the creator stays.
    pub fn leave(&mut self, account: AccountId) -> Result<(), CampaignPageRefusal> {
        self.allow(account, CampaignPageCommand::Leave)?;
        self.depart(account);
        Ok(())
    }

    /// The creator `by` removes the member `member` from the campaign, which
    /// does what their [`leave`](Self::leave) would.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of
    /// [`CampaignPageCommand::RemoveMember`].
    pub fn remove_member(
        &mut self,
        by: AccountId,
        member: AccountId,
    ) -> Result<(), CampaignPageRefusal> {
        self.allow(by, CampaignPageCommand::RemoveMember(member))?;
        self.depart(member);
        Ok(())
    }

    /// `account` stops being a member: their used investigators sit out,
    /// unready, and those not yet used are removed.
    fn depart(&mut self, account: AccountId) {
        self.membership.remove(account);
        let (used, unused): (Vec<_>, Vec<_>) = self
            .investigators
            .iter()
            .filter(|seated| seated.holder == account)
            .map(|seated| (seated.investigator.clone(), seated.is_used()))
            .partition(|(_, used)| *used);
        for (investigator, _) in used {
            self.investigator_mut(&investigator)
                .expect("depart: the row was just read")
                .sit_out();
        }
        for (investigator, _) in unused {
            self.remove(&investigator);
        }
        self.keep_a_lead_playing();
    }

    /// The creator `account` hands the creator's role to the member `to`,
    /// who from then on orders the seating, chooses the lead, presses Start
    /// and may delete the campaign. `account` stays a member.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of
    /// [`CampaignPageCommand::HandOverCreator`].
    pub fn hand_over_creator(
        &mut self,
        account: AccountId,
        to: AccountId,
    ) -> Result<(), CampaignPageRefusal> {
        self.allow(account, CampaignPageCommand::HandOverCreator(to))?;
        self.membership.creator = to;
        Ok(())
    }

    /// `account` answers the offer at position `offer` among the last
    /// scenario's offers with `answer`, in place of any answer it had: Start
    /// applies it ([`record_at_start`](Self::record_at_start)), and until
    /// then it can change. An offer naming an investigator is their holder's
    /// to answer; one naming nobody is the creator's, who names a living
    /// investigator of the campaign or declines. Removing the investigator
    /// named resets the answer.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of
    /// [`CampaignPageCommand::AnswerOffer`].
    ///
    /// # Panics
    ///
    /// Never: [`permission::check`] refuses an offer the page doesn't ask.
    pub fn answer_offer(
        &mut self,
        account: AccountId,
        offer: usize,
        answer: OfferAnswer,
    ) -> Result<(), CampaignPageRefusal> {
        self.allow(
            account,
            CampaignPageCommand::AnswerOffer {
                offer,
                answer: &answer,
            },
        )?;
        self.offers
            .iter_mut()
            .find(|asked| asked.offer == offer)
            .expect("answer_offer: the check found the offer")
            .answer = Some(answer);
        Ok(())
    }

    /// The holder or the creator, `account`, sits the used, living
    /// `investigator` out of the next scenario. Sitting out takes their
    /// ready mark back, and if they led, the first investigator playing
    /// leads.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`CampaignPageCommand::SitOut`].
    ///
    /// # Panics
    ///
    /// Never: [`permission::check`] refuses an investigator the page doesn't
    /// seat.
    pub fn sit_out(
        &mut self,
        account: AccountId,
        investigator: &CardCode,
    ) -> Result<(), CampaignPageRefusal> {
        self.allow(account, CampaignPageCommand::SitOut(investigator))?;
        self.investigator_mut(investigator)
            .expect("sit_out: the check found the row")
            .sit_out();
        self.keep_a_lead_playing();
        Ok(())
    }

    /// The holder or the creator, `account`, brings `investigator` back from
    /// sitting out, unready, in their place in the seating. With nobody else
    /// playing, they lead.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of
    /// [`CampaignPageCommand::ReturnToPlay`].
    ///
    /// # Panics
    ///
    /// Never: [`permission::check`] refuses an investigator the page doesn't
    /// seat.
    pub fn return_to_play(
        &mut self,
        account: AccountId,
        investigator: &CardCode,
    ) -> Result<(), CampaignPageRefusal> {
        self.allow(account, CampaignPageCommand::ReturnToPlay(investigator))?;
        let seated = self
            .investigator_mut(investigator)
            .expect("return_to_play: the check found the row");
        seated.sitting_out = false;
        seated.ready = false;
        self.keep_a_lead_playing();
        Ok(())
    }

    /// The creator `account` ends the campaign at `at` (unix millis), which
    /// their confirmation asked: every command is refused from then on.
    /// Nothing else is kept of how it ended.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`CampaignPageCommand::EndCampaign`],
    /// which waits for the first Start.
    pub fn end_campaign(&mut self, account: AccountId, at: i64) -> Result<(), CampaignPageRefusal> {
        self.allow(account, CampaignPageCommand::EndCampaign)?;
        self.ended_by_players = Some(at);
        Ok(())
    }

    /// `account` starts the next scenario: what it starts from. The
    /// investigators playing, in seating order, become the roster, each with its
    /// imported decklist ([`Decklist::seated`]) and what the campaign record
    /// keeps for them: the basic weakness Begin campaign dealt, so every Start
    /// seats the same one, and the cards they have earned, a card accepted
    /// from the last scenario's offers among them
    /// ([`record_at_start`](Self::record_at_start)). The lead is the lead's
    /// position among them; and each investigator's holder holds them in the
    /// game. Those sitting out, killed or insane keep their places on the
    /// page and aren't seated.
    /// The page itself is unchanged: the room replaces it with the game once
    /// the game is stored.
    ///
    /// # Errors
    ///
    /// [`permission::check`]'s refusal of [`CampaignPageCommand::Start`],
    /// which waits for someone to be playing, everyone playing to be ready,
    /// every offer to be answered and the scenario to be built.
    ///
    /// # Panics
    ///
    /// If the lead is none of the investigators playing: the page keeps the
    /// lead on one of them while anyone plays, and Start is refused while
    /// nobody does. If the campaign has ended: Start is refused then too.
    pub fn start(&self, account: AccountId) -> Result<Start, CampaignPageRefusal> {
        self.allow(account, CampaignPageCommand::Start)?;
        let (record_at_start, _) = self.record_at_start();
        let playing: Vec<&CampaignInvestigator> = self
            .investigators
            .iter()
            .filter(|seated| seated.is_playing())
            .collect();
        let roster = playing
            .iter()
            .map(|seated| {
                let record = record_at_start.investigator_entry(&seated.investigator);
                seated.decklist.seated(&record)
            })
            .collect();
        let lead = playing
            .iter()
            .position(|seated| Some(&seated.investigator) == self.lead.as_ref())
            .expect("start: the lead is one of the investigators playing");
        Ok(Start {
            scenario_id: self
                .next()
                .expect("start: a campaign that hasn't ended has a next scenario")
                .scenario,
            roster,
            lead,
            assignment: Assignment::in_seating_order(playing.iter().map(|seated| seated.holder)),
        })
    }

    /// The campaign so far, as every member is sent it with the page. For the
    /// page a stored game was started from, it is
    /// [`so_far_at_start`](Self::so_far_at_start)'s of that Start, which stored
    /// what it changed.
    #[must_use]
    pub fn so_far(&self) -> CampaignSoFar {
        self.so_far_with(&self.record, None)
    }

    /// The campaign so far once Start has started the next scenario, as every
    /// member is sent it with the game: with [`record_at_start`]'s record, and
    /// everyone playing seated.
    ///
    /// [`record_at_start`]: Self::record_at_start
    #[must_use]
    pub fn so_far_at_start(&self) -> CampaignSoFar {
        let (record, _) = self.record_at_start();
        let next = self.next().map(|next| next.scenario);
        self.so_far_with(&record, next.as_ref())
    }

    /// The campaign so far with `record` as its record, and everyone playing
    /// who isn't used yet first seated for `starting`.
    fn so_far_with(&self, record: &CampaignRecord, starting: Option<&ScenarioId>) -> CampaignSoFar {
        CampaignSoFar {
            campaign: self.campaign.clone(),
            finished: self
                .finished
                .iter()
                .map(FinishedScenario::what_happened)
                .collect(),
            investigators: self
                .investigators
                .iter()
                .map(|seated| InvestigatorSoFar {
                    investigator: seated.investigator.clone(),
                    record: record.investigator_entry(&seated.investigator),
                    first_seated_for: seated
                        .first_seated_for
                        .as_ref()
                        .or(starting.filter(|_| seated.is_playing()))
                        .cloned(),
                })
                .collect(),
        }
    }

    /// What every member is sent of the page.
    #[must_use]
    pub fn view(&self) -> CampaignPageView {
        CampaignPageView {
            so_far: self.so_far(),
            created_at: self.created_at,
            log: self.record.log().clone(),
            ahead: self.ahead(),
            membership: self.membership.clone(),
            investigators: self.investigators.clone(),
            lead: self.lead.clone(),
            offers: self.offers.clone(),
            unresumable: self.unresumable.clone(),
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

/// One of a campaign's investigators, from Begin campaign or added on the
/// campaign page.
///
/// Who holds them, the deck imported for them last, whether they are ready,
/// whether they sit the next scenario out, the scenario they were first seated
/// for and their fate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignInvestigator {
    /// The investigator's card code.
    pub investigator: CardCode,
    /// The member who answers for them.
    pub holder: AccountId,
    /// The deck imported for them last: by their pick or the add box, then by
    /// each update.
    pub decklist: Decklist,
    /// The arkham.build link that deck was fetched from, which an update
    /// checks unless another is pasted, or `None` for pasted JSON.
    pub link: Option<String>,
    /// Whether their holder has marked them ready: their deck is settled for
    /// the next scenario. A finished scenario takes every mark back.
    pub ready: bool,
    /// Whether they sit the next scenario out (GLOSSARY **Sitting out**):
    /// Start skips them, and they keep their place in the seating.
    pub sitting_out: bool,
    /// The scenario the first Start that seated them played, or `None` until
    /// one has. Set is what **used** means (GLOSSARY **Used investigator**),
    /// and nothing unsets it.
    pub first_seated_for: Option<ScenarioId>,
    /// Whether their holder has confirmed an update of their deck since the
    /// last finished scenario, one with the same cards included. A finished
    /// scenario takes it back. The reminder on their row reads it, through
    /// [`CampaignPageView::not_updated_since`].
    pub deck_updated: bool,
    /// Their fate, as the campaign record keeps it: a killed or insane
    /// investigator stays a row and never plays again.
    /// [`CampaignPage::new`] reads it from the record.
    pub fate: InvestigatorFate,
}

impl CampaignInvestigator {
    /// Whether a Start has seated them: see
    /// [`first_seated_for`](Self::first_seated_for).
    #[must_use]
    pub fn is_used(&self) -> bool {
        self.first_seated_for.is_some()
    }

    /// Whether they play the next scenario: they are alive and not sitting
    /// out. Start seats only those playing.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        !self.sitting_out && self.fate == InvestigatorFate::Alive
    }

    /// Sit them out of the next scenario, which takes their ready mark back.
    fn sit_out(&mut self) {
        self.sitting_out = true;
        self.ready = false;
    }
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
    /// The command is the investigator's holder's alone, marking them ready,
    /// updating their deck and answering an offer naming them, or their holder's and the
    /// creator's, sitting them out, returning them and handing them over.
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
    /// Start waits for every offer of the last scenario to be answered, and
    /// this one isn't.
    OfferUnanswered {
        /// The card offered.
        card: CardCode,
        /// The investigator it is offered to, whose holder answers, or `None`
        /// when the creator chooses.
        investigator: Option<CardCode>,
    },
    /// The page asks no offer at this position: the last scenario made none
    /// there, it names an investigator killed or insane, or a Start applied
    /// its answers.
    NoSuchOffer {
        /// The position named.
        offer: usize,
    },
    /// The offer names another investigator, so can't be accepted for this
    /// one.
    NotOffered {
        /// The investigator the answer named.
        investigator: CardCode,
    },
    /// Start waits for the next scenario to be built: this build has no
    /// module for it.
    NotBuilt,
    /// Start waits for someone to play: every investigator sits out, or was
    /// killed or driven insane.
    NobodyPlaying,
    /// The campaign has ended (GLOSSARY **Ended campaign**). It takes no
    /// command.
    Ended,
    /// End campaign waits for the first Start.
    NotStartedYet,
    /// Only an investigator a Start has seated sits out (GLOSSARY **Used
    /// investigator**).
    NotUsed {
        /// The investigator named.
        investigator: CardCode,
    },
    /// The investigator was killed, so plays no more of the campaign: they
    /// can't sit out, return, lead or be marked ready.
    Killed {
        /// The investigator named.
        investigator: CardCode,
    },
    /// The investigator was driven insane, which ends their campaign as
    /// [`Killed`](Self::Killed) does.
    Insane {
        /// The investigator named.
        investigator: CardCode,
    },
    /// The investigator sits the next scenario out: they can't sit out
    /// again, lead or be marked ready until they return.
    SittingOut {
        /// The investigator named.
        investigator: CardCode,
    },
    /// The investigator is playing already, so has nothing to return from.
    AlreadyPlaying {
        /// The investigator named.
        investigator: CardCode,
    },
    /// The investigator's holder is no longer a member: they return once
    /// handed to a member.
    HolderLeft {
        /// The investigator named.
        investigator: CardCode,
    },
    /// Four investigators are playing, the most a scenario seats, so no other
    /// can return or be added.
    Full,
    /// A Start has seated the investigator (GLOSSARY **Used investigator**),
    /// so they can't be added again or removed:
    /// `glossary/Campaign_Play.md`, *"he or she must choose an investigator
    /// not previously used during this campaign."*
    Used {
        /// The investigator named.
        investigator: CardCode,
    },
    /// The deck's investigator is in the campaign already, not yet used, held
    /// by `by`.
    Taken {
        /// The deck's investigator.
        investigator: CardCode,
        /// Who holds them.
        by: AccountId,
    },
    /// The deck pasted into the add box, or checked for an update, couldn't be
    /// read or imported, or is for another investigator than the one updated.
    DeckRefused(DeckRefusal),
    /// The confirmed deck isn't one to apply: the connection keeps no checked
    /// deck of that number for the investigator, or their deck has changed
    /// since the check. The holder checks again.
    CheckAgain,
    /// Marking a late joiner ready draws their random basic weakness, and the
    /// pool less the copies investigators still alive hold has none left.
    WeaknessPoolShortfall(PoolShortfall),
    /// The creator never leaves and is never removed: they hand the role to
    /// another member first, so a campaign never loses its creator.
    CreatorStays,
    /// The account named isn't a member of the campaign, so can't be removed,
    /// hold an investigator or be its creator.
    NotAMember,
    /// The member an investigator would be handed to holds them already.
    AlreadyHolds {
        /// The investigator named.
        investigator: CardCode,
    },
    /// The member the creator's role would be handed to is the creator
    /// already.
    AlreadyCreator,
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
    /// The game has started, or is the campaign's current one and this build
    /// can't resume it.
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
            Self::NotCreator
            | Self::NotHolder { .. }
            | Self::SenderNotAMember
            | Self::CreatorStays => RefusalKind::NotYours,
            Self::NotReady { .. }
            | Self::OfferUnanswered { .. }
            | Self::NoSuchOffer { .. }
            | Self::NotOffered { .. }
            | Self::NotBuilt
            | Self::NobodyPlaying
            | Self::Ended
            | Self::NotStartedYet
            | Self::NotUsed { .. }
            | Self::Killed { .. }
            | Self::Insane { .. }
            | Self::SittingOut { .. }
            | Self::AlreadyPlaying { .. }
            | Self::HolderLeft { .. }
            | Self::Full
            | Self::Used { .. }
            | Self::Taken { .. }
            | Self::DeckRefused(_)
            | Self::CheckAgain
            | Self::WeaknessPoolShortfall(_)
            | Self::NotAMember
            | Self::AlreadyHolds { .. }
            | Self::AlreadyCreator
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
    /// The campaign so far: which it is, what happened in each scenario it
    /// has finished, and each investigator's entry in the campaign record,
    /// their trauma among it. Their fate is the same entry's, and so is the
    /// scenario they were first seated for, but a row reads both from its
    /// [`CampaignInvestigator`], which the permission check reads too.
    pub so_far: CampaignSoFar,
    /// When the campaign was created, in unix millis.
    pub created_at: i64,
    /// The campaign log, as the campaign record holds it.
    pub log: CampaignLog,
    /// The scenario Start plays next, or how and when the campaign ended.
    pub ahead: Ahead,
    /// The campaign's creator and members.
    #[serde(flatten)]
    pub membership: Membership,
    /// The investigators, in seating order: the first sits in position 1,
    /// whether they play or not.
    pub investigators: Vec<CampaignInvestigator>,
    /// The lead investigator's card code: one of those playing, or `None`
    /// while nobody plays.
    pub lead: Option<CardCode>,
    /// The last scenario's offers the page asks, with their answers so far:
    /// none before the first Start, or once a Start has applied them.
    pub offers: Vec<AskedOffer>,
    /// Where the campaign's current game stopped and why, when this build
    /// can't resume it: the page then takes no command but the creator's
    /// abandon. The listing's entry carries the same value. `None` with no
    /// current game.
    pub unresumable: Option<UnresumableSummary>,
}

impl CampaignPageView {
    /// What the permission check reads of the page this view shows.
    #[must_use]
    pub fn standing(&self) -> Standing<'_> {
        Standing {
            membership: &self.membership,
            stage: match &self.ahead {
                _ if self.unresumable.is_some() => Stage::Unresumable,
                Ahead::Next(next) => Stage::CampaignPage {
                    investigators: &self.investigators,
                    offers: &self.offers,
                    scenario_built: next.built,
                },
                Ahead::Ended(_) => Stage::Ended,
            },
        }
    }

    /// The scenario Start plays next, or `None` once the campaign has ended.
    #[must_use]
    pub fn next(&self) -> Option<&NextScenario> {
        self.ahead.next()
    }

    /// How and when the campaign ended, or `None` while it hasn't.
    #[must_use]
    pub fn ended(&self) -> Option<&Ended> {
        match &self.ahead {
            Ahead::Next(_) => None,
            Ahead::Ended(ended) => Some(ended),
        }
    }

    /// The row of the investigator `code`, or `None` if the page has none.
    #[must_use]
    pub fn investigator(&self, code: &CardCode) -> Option<&CampaignInvestigator> {
        self.investigators
            .iter()
            .find(|seated| seated.investigator == *code)
    }

    /// The last finished scenario, if the deck of `seated` hasn't been
    /// updated since and they have experience from it to spend: what their
    /// row reminds every member of. It blocks nothing, since their holder may
    /// be saving the experience. `None` for one killed or insane, who never
    /// plays again.
    #[must_use]
    pub fn not_updated_since(&self, seated: &CampaignInvestigator) -> Option<&ScenarioId> {
        if seated.deck_updated || seated.fate != InvestigatorFate::Alive {
            return None;
        }
        let happened = self.so_far.last_finished()?;
        happened
            .investigators
            .iter()
            .filter(|played| played.investigator == seated.investigator)
            .filter_map(|played| played.experience.as_ref())
            .any(|experience| experience.total >= 1)
            .then_some(&happened.scenario)
    }
}

#[cfg(test)]
mod tests;
