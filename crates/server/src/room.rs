//! A campaign's room: the one place its connections meet.
//!
//! Behind one mutex, so changes to it apply one at a time, it holds the
//! campaign's lobby, its campaign page or its current game, and how many live
//! connections each account has attached, which is who is online. It also
//! holds the broadcast channel every connection to it subscribes to.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use card_dsl::card_data::CardCode;
use cards::decklist;
use game_core::action::PlayerAction;
use game_core::engine::Registries;
use game_core::scenario::ScenarioId;
use game_core::state::investigator::InvestigatorId;
use game_core::state::CampaignRecord;
use protocol::campaign_page::{CampaignPage, CampaignPageRefusal, CampaignPageView};
use protocol::campaign_so_far::HelloCampaign;
use protocol::deck_update::DeckUpdate;
use protocol::live::{Committed, LiveGame, Refused};
use protocol::lobby::{DeckRefusal, ImportedDeck, Lobby, LobbyRefusal, LobbyView, Member};
use protocol::offer::OfferAnswers;
use protocol::permission::{self, Command, Standing};
use protocol::{
    AbandonRefusal, AccountId, CampaignId, GameId, LogPosition, Refusal, ServerMessage,
    UnresumableCause, CLOSE_CAMPAIGN_DELETED, CLOSE_NO_LONGER_A_MEMBER, CLOSE_UNRESUMABLE,
};
use scenarios::campaign::Campaign;
use sqlx::SqlitePool;
use tokio::sync::broadcast::{self, Receiver, Sender};
use tokio::sync::Mutex;

use crate::arkham_build::{ArkhamBuild, FetchedDeck};
use crate::session::{
    ApplyError, GameSession, NewGame, ReassignError, SessionError, UnresumableReason,
};
use crate::{campaign, db, id};

/// Per-campaign broadcast buffer depth. Generous for the low message rate
/// of a single scenario. A slow connection that overruns it gets a
/// `Lagged` rather than blocking the game, and [`CampaignRoom::resync`]s:
/// it is sent a fresh first message and continues on a new
/// subscription from there, or is closed as it would have been by the
/// events it missed.
pub(crate) const BROADCAST_CAPACITY: usize = 256;

/// The deck a campaign page change stores with the page.
#[derive(Clone, Copy)]
enum DeckWrite<'a> {
    /// The deck of the investigator the change added, stored with their row.
    Added(&'a ImportedDeck),
    /// The deck an investigator on the page is updated to.
    Updated(&'a ImportedDeck),
}

/// A loaded campaign's room.
pub(crate) struct CampaignRoom {
    campaign_id: CampaignId,
    /// Which campaign is played: what Begin campaign takes the campaign
    /// record from. `None` for one this build doesn't know, whose room holds
    /// [`RoomStage::Unreadable`].
    campaign: Option<Campaign>,
    /// The lobby, the campaign page or the current game, and who is
    /// connected to it, behind a mutex so changes serialize across
    /// connections.
    state: Mutex<RoomState>,
    /// What the room broadcasts. Each event is sent once, shared: every
    /// connection builds the message for its own account from it.
    tx: Sender<RoomEvent>,
    /// Where memberships, the lobby, the campaign page and the started game
    /// are stored.
    db: SqlitePool,
    /// What Start seats the game against.
    registries: Registries,
}

/// What the room's lock guards: the campaign's stage, and the connections
/// attached to it.
pub(crate) struct RoomState {
    /// The stage the campaign is at.
    pub(crate) stage: RoomStage,
    /// The campaign's creator: the one account that may delete it, whatever
    /// the stage. Kept here, under the lock, since the campaign page hands
    /// the role on.
    creator: AccountId,
    /// How many live connections each account has attached, holding only
    /// accounts with at least one: the accounts **online**. Session state,
    /// never stored, so a room loaded afresh starts with nobody online.
    connections: BTreeMap<AccountId, usize>,
}

impl RoomState {
    /// A room's state holding `stage` of a campaign `creator` created, with
    /// nobody connected.
    fn new(stage: RoomStage, creator: AccountId) -> Self {
        Self {
            stage,
            creator,
            connections: BTreeMap::new(),
        }
    }

    /// The accounts with a live connection.
    fn online(&self) -> BTreeSet<AccountId> {
        self.connections.keys().copied().collect()
    }

    /// Count one more connection of `account`'s. Whether that brought it
    /// online.
    fn connect(&mut self, account: AccountId) -> bool {
        let count = self.connections.entry(account).or_default();
        *count += 1;
        *count == 1
    }

    /// Count one connection of `account`'s fewer. Whether that took it
    /// offline.
    fn disconnect(&mut self, account: AccountId) -> bool {
        match self.connections.get_mut(&account) {
            Some(count) if *count > 1 => {
                *count -= 1;
                false
            }
            Some(_) => {
                self.connections.remove(&account);
                true
            }
            None => false,
        }
    }
}

/// The stage a room's campaign is at, holding what the room keeps of it.
pub(crate) enum RoomStage {
    /// The campaign's lobby.
    Lobby(Lobby),
    /// Its campaign page, between Begin campaign and Start, or in place of a
    /// current game this build can't resume, which the page then says
    /// ([`CampaignPage::unresumable`]). Boxed: the campaign record dwarfs a
    /// lobby.
    CampaignPage(Box<CampaignPage>),
    /// Its current game.
    Live {
        /// The game. Boxed: a live game dwarfs a lobby.
        session: Box<GameSession>,
        /// The campaign as Start left it, which the game itself doesn't know
        /// and every `Hello` says.
        campaign: Arc<HelloCampaign>,
    },
    /// A campaign this build can't read. It is still listed and can be
    /// deleted, but no connection attaches to it.
    Unreadable {
        /// Its current game, if it has one that this build can't resume
        /// either, and why not.
        game: Option<(GameId, Box<UnresumableReason>)>,
        /// Why the campaign can't be read.
        reason: Box<UnresumableReason>,
    },
    /// Deleted by its creator, its rows gone. A connection that got the room
    /// before the delete evicted it is refused, as one to a campaign that
    /// doesn't exist.
    Deleted,
}

impl RoomStage {
    /// What [`permission::check`] reads of the campaign the room holds:
    /// `None` once it is deleted, or if this build can't read it.
    fn standing(&self) -> Option<Standing<'_>> {
        match self {
            Self::Lobby(lobby) => Some(lobby.standing()),
            Self::CampaignPage(page) => Some(page.standing()),
            Self::Live { session, .. } => Some(session.live().standing()),
            Self::Unreadable { .. } | Self::Deleted => None,
        }
    }

    /// The refusal of a lobby command `sender` sent to a room past its lobby,
    /// as [`permission::lobby_gate`] gives it for the stage the room is at:
    /// not the sender's for a non-member, and begun for a member.
    ///
    /// A deleted or unreadable room refuses it as begun. A deleted room's
    /// connections never see it: the socket forwards the room's events
    /// before a reply, and the queued `Deleted` closes it first.
    fn refuse_lobby(&self, sender: AccountId) -> LobbyRefusal {
        self.standing().map_or(LobbyRefusal::Begun, |standing| {
            permission::lobby_gate(standing, sender)
                .expect_err("refuse_lobby: a room past its lobby refuses every lobby command")
        })
    }

    /// Whether `sender` may abandon the current game, as
    /// [`permission::check`] says of the stage the room is at. A deleted or
    /// unreadable room has none to abandon, unseen, as
    /// [`refuse_lobby`](Self::refuse_lobby) says.
    fn check_abandon(&self, sender: AccountId) -> Result<(), AbandonRefusal> {
        let standing = self.standing().ok_or(AbandonRefusal::NoUnfinishedGame)?;
        permission::check(standing, sender, Command::Abandon).map_err(|refused| match refused {
            permission::Refused::Abandon(refusal) => refusal,
            other => unreachable!("check_abandon: an abandon's refusal is its own, not {other:?}"),
        })
    }

    /// The refusal of a campaign page command `sender` sent to a room not on
    /// its campaign page, as [`permission::campaign_page_gate`] gives it for
    /// the stage the room is at. A deleted or unreadable room refuses it as
    /// started, unseen, as [`refuse_lobby`](Self::refuse_lobby) says.
    fn refuse_page(&self, sender: AccountId) -> CampaignPageRefusal {
        self.standing()
            .map_or(CampaignPageRefusal::Started, |standing| {
                permission::campaign_page_gate(standing, sender).expect_err(
                    "refuse_page: a room off its campaign page refuses every page command",
                )
            })
    }

    /// The refusal of `by`'s reassignment of `investigator` to `to`, sent to
    /// a room with no game being played, as [`permission::check`] gives it
    /// for the stage the room is at. A deleted or unreadable room refuses it
    /// as not started, unseen, as [`refuse_lobby`](Self::refuse_lobby) says.
    fn refuse_reassign(
        &self,
        by: AccountId,
        investigator: InvestigatorId,
        to: AccountId,
    ) -> Refusal {
        let checked = self.standing().map(|standing| {
            permission::check(standing, by, Command::Reassign { investigator, to })
        });
        match checked {
            Some(Err(permission::Refused::Reassign(refusal))) => Refusal::Reassign(refusal),
            Some(Err(permission::Refused::NotStarted)) | None => Refusal::NotStarted,
            other => unreachable!(
                "refuse_reassign: a room with no game being played refuses a reassignment as not started or not a member's, not {other:?}"
            ),
        }
    }
}

/// One change a room broadcasts to its connections.
#[derive(Debug, Clone)]
pub(crate) enum RoomEvent {
    /// The lobby changed, and now reads like this.
    Lobby(Arc<LobbyView>),
    /// The campaign began, its game finished, or its page changed, and the page
    /// now reads like this: each connection is sent the `CampaignPage` for its
    /// account.
    CampaignPage(Arc<CampaignPageView>),
    /// The live game committed an answer.
    Applied(Arc<Committed>),
    /// The campaign page started, and is now this live game: each connection
    /// is sent
    /// the `Hello` for its account built from it, so an answer committed
    /// after Start reaches it once, as an `Applied`.
    Started {
        /// The game the campaign page started.
        live: Arc<LiveGame>,
        /// The accounts online as it started, which every `Hello` names.
        online: Arc<BTreeSet<AccountId>>,
        /// The campaign as Start left it, which every `Hello` says.
        campaign: Arc<HelloCampaign>,
    },
    /// An account opened the started game's link for the first time, and the
    /// members now read like this.
    Members(Arc<Vec<Member>>),
    /// An investigator was reassigned: the [`ServerMessage::Assigned`] every
    /// connection is sent, the same for each account.
    Assigned(Arc<ServerMessage>),
    /// An account of the started game came online or went offline, and these
    /// are the accounts online now.
    Presence(Arc<BTreeSet<AccountId>>),
    /// `account` left the lobby or the campaign page, or was removed from
    /// it, and `left` is what is left. Every connection of `account`'s
    /// closes, and every other one is sent `left`, a [`RoomEvent::Lobby`] or
    /// a [`RoomEvent::CampaignPage`].
    Departed {
        /// The account that is no longer a member.
        account: AccountId,
        /// The lobby or the page without it.
        left: Box<RoomEvent>,
    },
    /// `by` abandoned the unfinished game of `scenario_id`. The page the
    /// campaign is back on follows, as a [`RoomEvent::CampaignPage`].
    Abandoned {
        by: AccountId,
        scenario_id: ScenarioId,
    },
    /// The creator deleted the campaign. Every connection closes.
    Deleted,
}

impl RoomEvent {
    /// This event, as [`RoomEvent::Departed`] if `departing` is an account
    /// that is no longer a member.
    fn departing(self, departing: Option<AccountId>) -> Self {
        match departing {
            Some(account) => Self::Departed {
                account,
                left: Box::new(self),
            },
            None => self,
        }
    }
}

/// Why [`CampaignRoom::attach`] attached no connection.
#[derive(Debug)]
pub(crate) enum AttachError {
    /// The campaign was deleted while the connection was getting its room.
    Deleted,
    /// This build can't read the campaign. Nothing is stored, so opening its
    /// link makes nobody a member.
    Unreadable {
        /// Its current game, if it has one, which can't be resumed either.
        game_id: Option<GameId>,
        /// Why not, in words, for the log.
        reason: String,
    },
    /// Storing the membership failed.
    Db(sqlx::Error),
}

/// Why [`CampaignRoom::delete`] deleted nothing.
#[derive(Debug)]
pub(crate) enum DeleteError {
    /// The account asking isn't the campaign's creator.
    NotCreator,
    /// The campaign was already deleted.
    Deleted,
    /// Deleting its rows failed.
    Db(sqlx::Error),
}

/// What a connection gets on attaching to a room: its subscription and the
/// first message it is sent.
pub(crate) struct Attached {
    /// Every event broadcast after the first message was built.
    pub(crate) rx: Receiver<RoomEvent>,
    /// The connection's first message: a `Hello`, a `Lobby` or a
    /// `CampaignPage`.
    pub(crate) first: ServerMessage,
}

/// What [`CampaignRoom::resync`] gives a connection whose subscription lagged.
pub(crate) enum Resync {
    /// Carry on with a new subscription, sent this first message first. Boxed:
    /// a first message is as large as a `Hello`.
    Attached(Box<Attached>),
    /// Close with this, sending nothing more: what the missed events would
    /// have done.
    Close(Close),
}

/// How a room closes a connection: the close code and the close frame's
/// reason. A connection closed for the same cause gets the same pair, whether
/// the event that closes it arrives or it [`CampaignRoom::resync`]s past it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Close {
    /// The close code.
    pub(crate) code: u16,
    /// The close frame's reason.
    pub(crate) reason: &'static str,
}

impl Close {
    /// The campaign was deleted: what [`RoomEvent::Deleted`] closes with.
    pub(crate) const CAMPAIGN_DELETED: Self = Self {
        code: CLOSE_CAMPAIGN_DELETED,
        reason: "campaign deleted",
    };

    /// The connection's account is no longer a member of the campaign: what
    /// [`RoomEvent::Departed`] closes the departed account's connections with.
    pub(crate) const NO_LONGER_A_MEMBER: Self = Self {
        code: CLOSE_NO_LONGER_A_MEMBER,
        reason: "no longer a member",
    };

    /// This build can't read the campaign: what an attach to it is refused
    /// with.
    pub(crate) const UNRESUMABLE: Self = Self {
        code: CLOSE_UNRESUMABLE,
        reason: "unresumable game",
    };
}

impl CampaignRoom {
    /// Log that the room refuses `command`, and why, with the `error` behind
    /// it, then return `refusal`: a command the room failed to carry out,
    /// with nothing changed.
    fn failed<R>(
        &self,
        refusal: R,
        game_id: Option<&GameId>,
        command: &str,
        why: &str,
        error: &dyn std::fmt::Display,
    ) -> R {
        tracing::error!(
            campaign_id = self.campaign_id.as_str(),
            game_id = game_id.map(GameId::as_str),
            %error,
            "refusing {command}: {why}",
        );
        refusal
    }

    /// A room for the campaign `campaign_id`, a campaign of `campaign` (or of
    /// one this build doesn't know, with `None`) created by `creator`, at
    /// `stage`, storing in `db`, which starts a
    /// lobby against `registries` and holds up to `capacity` broadcast events
    /// a connection hasn't received yet ([`BROADCAST_CAPACITY`] in
    /// production).
    pub(crate) fn new(
        campaign_id: CampaignId,
        campaign: Option<Campaign>,
        creator: AccountId,
        stage: RoomStage,
        db: SqlitePool,
        registries: Registries,
        capacity: usize,
    ) -> Self {
        let (tx, _rx) = broadcast::channel(capacity);
        Self {
            campaign_id,
            campaign,
            state: Mutex::new(RoomState::new(stage, creator)),
            tx,
            db,
            registries,
        }
    }

    /// Attach a connection signed in as `member`: make it a member of the
    /// campaign if it isn't one, subscribe it, and build its first message.
    ///
    /// All of it happens under the room's lock, which every change also
    /// broadcasts under, so every event the subscription receives is one the
    /// first message doesn't already include. A lobby that this attach joins
    /// is broadcast before the subscription, so the joining connection is sent
    /// the lobby once, with its `joined` flag set, and so is a campaign page.
    /// So are a started game's members, which the joining connection is sent
    /// only in its `Hello`.
    ///
    /// The connection counts towards its account being online from here until
    /// it [`detach`](Self::detach)es. In a started game, an account this
    /// brings online is broadcast after the members and before the
    /// subscription, so the attaching connection learns it only from its
    /// `Hello`, which names it online. A lobby's and a campaign page's
    /// connections are counted, so Start's `Hello`s are right, but nothing is
    /// broadcast for them.
    ///
    /// # Errors
    ///
    /// [`AttachError::Deleted`] in a deleted room and
    /// [`AttachError::Unreadable`] in one this build can't read, both
    /// storing nothing; [`AttachError::Db`] if storing the membership failed.
    pub(crate) async fn attach(&self, member: Member) -> Result<Attached, AttachError> {
        let account = member.account;
        let mut state = self.state.lock().await;
        match &state.stage {
            RoomStage::Deleted => return Err(AttachError::Deleted),
            RoomStage::Unreadable { game, reason } => {
                return Err(AttachError::Unreadable {
                    game_id: game.as_ref().map(|(game_id, _)| game_id.clone()),
                    reason: reason.to_string(),
                })
            }
            RoomStage::Lobby(_) | RoomStage::CampaignPage(_) | RoomStage::Live { .. } => {}
        }
        let joined = campaign::add_member(&self.db, &self.campaign_id, account)
            .await
            .map_err(AttachError::Db)?;
        let came_online = state.connect(account);
        let online = state.online();
        let first = match &mut state.stage {
            RoomStage::Live { session, campaign } => {
                // As the lobby's below: nobody else to tell if a send fails.
                if joined && session.join(member) {
                    let members = session.live().membership().members.clone();
                    let _ = self.tx.send(RoomEvent::Members(Arc::new(members)));
                }
                if came_online {
                    let _ = self.tx.send(RoomEvent::Presence(Arc::new(online.clone())));
                }
                session
                    .live()
                    .hello_for(account, online, HelloCampaign::clone(campaign))
            }
            RoomStage::Lobby(lobby) => {
                if joined && lobby.join(member) {
                    // A broadcast send fails only when no connection is
                    // subscribed, and then nobody else is there to tell.
                    let _ = self.tx.send(RoomEvent::Lobby(Arc::new(lobby.view())));
                }
                lobby_message(account, lobby.view(), joined)
            }
            RoomStage::CampaignPage(page) => {
                if joined && page.join(member) {
                    // As the lobby's above.
                    let _ = self.tx.send(RoomEvent::CampaignPage(Arc::new(page.view())));
                }
                page_message(account, page.view(), joined)
            }
            RoomStage::Unreadable { .. } | RoomStage::Deleted => {
                unreachable!("an unreadable or deleted room is refused above")
            }
        };
        Ok(Attached {
            rx: self.tx.subscribe(),
            first,
        })
    }

    /// Resync a connection signed in as `account` whose subscription lagged:
    /// subscribe it again and build its first message, as
    /// [`attach`](Self::attach) does, under the room's lock, so the new
    /// subscription receives only events that first message doesn't include.
    ///
    /// Unlike `attach`, it stores no membership and broadcasts nothing: the
    /// account was a member already, so nobody is told it joined, and nothing
    /// can fail on the database. A started game's connection is sent the
    /// account's `Hello`, a lobby's its `Lobby` and a campaign page's its
    /// `CampaignPage`, with `joined` unset.
    ///
    /// A connection whose missed events would have closed it is closed the
    /// same way instead: [`Close::CAMPAIGN_DELETED`] in a deleted room, and
    /// [`Close::NO_LONGER_A_MEMBER`] if `account` is no longer a member.
    /// A room of a campaign this build can't read attaches no connection, so
    /// none resyncs to it; one that did would be closed as `attach` refuses it,
    /// with [`Close::UNRESUMABLE`].
    pub(crate) async fn resync(&self, account: AccountId) -> Resync {
        let state = self.state.lock().await;
        let first = match &state.stage {
            RoomStage::Live { session, campaign }
                if session.live().membership().is_member(account) =>
            {
                session
                    .live()
                    .hello_for(account, state.online(), HelloCampaign::clone(campaign))
            }
            RoomStage::Lobby(lobby) if lobby.membership().is_member(account) => {
                lobby_message(account, lobby.view(), false)
            }
            RoomStage::CampaignPage(page) if page.membership().is_member(account) => {
                page_message(account, page.view(), false)
            }
            RoomStage::Live { .. } | RoomStage::Lobby(_) | RoomStage::CampaignPage(_) => {
                return Resync::Close(Close::NO_LONGER_A_MEMBER)
            }
            RoomStage::Unreadable { .. } => return Resync::Close(Close::UNRESUMABLE),
            RoomStage::Deleted => return Resync::Close(Close::CAMPAIGN_DELETED),
        };
        Resync::Attached(Box::new(Attached {
            rx: self.tx.subscribe(),
            first,
        }))
    }

    /// Detach a connection signed in as `account` that
    /// [`attach`](Self::attach) attached, once it has ended, however it
    /// ended. In a started game, an account this takes offline is broadcast to
    /// every other connection.
    pub(crate) async fn detach(&self, account: AccountId) {
        let mut state = self.state.lock().await;
        let went_offline = state.disconnect(account);
        if went_offline && matches!(state.stage, RoomStage::Live { .. }) {
            // Sent under the room's lock, as every change is. A send fails
            // only when no connection is subscribed, and then nobody is there
            // to tell.
            let _ = self.tx.send(RoomEvent::Presence(Arc::new(state.online())));
        }
    }

    /// Apply one lobby command, `command`, to the room's lobby: store what it
    /// changed and broadcast the lobby to every connection. One command at a
    /// time per room, so of two racing Takes the second is refused.
    ///
    /// `command` runs on a copy, which replaces the lobby only once it is
    /// stored: a refused command, or one that couldn't be saved, changes
    /// nothing. Each [`Lobby`] command refuses by
    /// [`permission::check`], here on the lobby as it stands under the
    /// lock, so a command whose sender was removed while it waited is
    /// refused.
    ///
    /// # Errors
    ///
    /// The command's own refusal; once the campaign has begun,
    /// [`RoomStage::refuse_lobby`]'s for `sender`; [`LobbyRefusal::Failed`] if
    /// it couldn't be stored.
    pub(crate) async fn change_lobby(
        &self,
        sender: AccountId,
        command: impl FnOnce(&mut Lobby) -> Result<(), LobbyRefusal>,
    ) -> Result<(), LobbyRefusal> {
        self.apply_to_lobby(sender, None, command).await
    }

    /// Whether the room's campaign is in its lobby now: where a command both
    /// the lobby and the campaign page take goes. Begin campaign may land
    /// before the command does, which the lobby then refuses as begun.
    pub(crate) async fn in_lobby(&self) -> bool {
        matches!(self.state.lock().await.stage, RoomStage::Lobby(_))
    }

    /// Import the deck `pasted` names as `sender` asks, in place of the deck
    /// of their pick of `replaces`, or picking its investigator: read it
    /// through `arkham_build` ([`ArkhamBuild::read`]), map and check it
    /// against the room's card registry ([`decklist::import`]), then apply
    /// [`Lobby::import`] as [`change_lobby`](Self::change_lobby) applies a
    /// command.
    ///
    /// The read, which may fetch, runs outside the room's lock, so a slow
    /// arkham.build holds up only the sender. Before it, the lobby's gate
    /// ([`permission::lobby_gate`]) is checked under a brief lock, so a
    /// non-member, or anyone once the campaign has begun, makes no fetch;
    /// `change_lobby` checks it again, since the lobby may change while the
    /// fetch runs.
    ///
    /// # Errors
    ///
    /// The gate's refusal; [`LobbyRefusal::DeckRefused`] for a deck that
    /// couldn't be read or imported; and otherwise as
    /// [`change_lobby`](Self::change_lobby).
    pub(crate) async fn import(
        &self,
        arkham_build: &ArkhamBuild,
        sender: AccountId,
        replaces: Option<CardCode>,
        pasted: &str,
    ) -> Result<(), LobbyRefusal> {
        self.lobby_gate(sender).await?;
        let refused = |reason: DeckRefusal| LobbyRefusal::DeckRefused {
            replaces: replaces.clone(),
            reason,
        };
        let deck = self
            .read_deck(arkham_build, pasted)
            .await
            .map_err(refused)?;
        self.change_lobby(sender, |lobby| {
            lobby.import(sender, replaces.as_ref(), deck)
        })
        .await
    }

    /// The deck `pasted` names, read through `arkham_build`
    /// ([`ArkhamBuild::read`]), then imported
    /// ([`import_fetched`](Self::import_fetched)).
    async fn read_deck(
        &self,
        arkham_build: &ArkhamBuild,
        pasted: &str,
    ) -> Result<ImportedDeck, DeckRefusal> {
        self.import_fetched(arkham_build.read(pasted).await?)
    }

    /// `fetched` mapped and checked against the room's card registry
    /// ([`decklist::import`]).
    fn import_fetched(&self, fetched: FetchedDeck) -> Result<ImportedDeck, DeckRefusal> {
        let FetchedDeck {
            deck, name, link, ..
        } = fetched;
        let decklist =
            decklist::import(&deck, self.registries.cards).map_err(DeckRefusal::Import)?;
        Ok(ImportedDeck {
            name,
            link,
            decklist,
        })
    }

    /// Whether `sender` may give a lobby command now, as
    /// [`permission::lobby_gate`] says of the room as it stands: refused as
    /// [`change_lobby`](Self::change_lobby) would refuse any command.
    async fn lobby_gate(&self, sender: AccountId) -> Result<(), LobbyRefusal> {
        let state = self.state.lock().await;
        match &state.stage {
            RoomStage::Lobby(lobby) => permission::lobby_gate(lobby.standing(), sender).map(|_| ()),
            past_its_lobby => Err(past_its_lobby.refuse_lobby(sender)),
        }
    }

    /// Apply `command`, which makes `departing` no longer a member of the
    /// room's lobby, as [`change_lobby`](Self::change_lobby) applies a
    /// command: on a copy, stored before it replaces the lobby. The
    /// membership's row goes in the transaction that stores the picks, and
    /// the room broadcasts [`RoomEvent::Departed`], which closes every
    /// connection of `departing`'s and sends everyone else the new lobby.
    ///
    /// # Errors
    ///
    /// The command's own refusal; once the campaign has begun,
    /// [`RoomStage::refuse_lobby`]'s for `sender`; [`LobbyRefusal::Failed`] if
    /// it couldn't be stored.
    pub(crate) async fn depart(
        &self,
        sender: AccountId,
        departing: AccountId,
        command: impl FnOnce(&mut Lobby) -> Result<(), LobbyRefusal>,
    ) -> Result<(), LobbyRefusal> {
        self.apply_to_lobby(sender, Some(departing), command).await
    }

    /// Apply `command` to a copy of the room's lobby, store it, dropping
    /// `departing`'s membership if there is one, then replace the lobby and
    /// broadcast it: as [`RoomEvent::Departed`] if an account departed, and
    /// as [`RoomEvent::Lobby`] otherwise.
    async fn apply_to_lobby(
        &self,
        sender: AccountId,
        departing: Option<AccountId>,
        command: impl FnOnce(&mut Lobby) -> Result<(), LobbyRefusal>,
    ) -> Result<(), LobbyRefusal> {
        let mut state = self.state.lock().await;
        let RoomStage::Lobby(lobby) = &mut state.stage else {
            return Err(state.stage.refuse_lobby(sender));
        };
        let mut changed = lobby.clone();
        command(&mut changed)?;
        let view = changed.view();
        self.store_lobby(&view, departing).await.map_err(|error| {
            self.failed(
                LobbyRefusal::Failed,
                None,
                "a lobby change",
                "it couldn't be stored",
                &error,
            )
        })?;
        *lobby = changed;
        let event = RoomEvent::Lobby(Arc::new(view)).departing(departing);
        // Sent under the room's lock, which a connection attaching also holds
        // while it subscribes. A send fails only when no connection is
        // subscribed, and the one that sent this command is.
        let _ = self.tx.send(event);
        Ok(())
    }

    /// Store `view`'s picks, and drop `departing`'s membership if there is
    /// one, in one transaction.
    async fn store_lobby(
        &self,
        view: &LobbyView,
        departing: Option<AccountId>,
    ) -> Result<(), sqlx::Error> {
        let mut tx = self.db.begin().await?;
        campaign::save_picks(&mut tx, &self.campaign_id, view).await?;
        if let Some(account) = departing {
            campaign::remove_member(&mut tx, &self.campaign_id, account).await?;
        }
        tx.commit().await
    }

    /// **Begin campaign** as `account` asks: make the room's lobby the
    /// campaign page, with the campaign's record at Standard difficulty and
    /// each investigator's basic weakness dealt from the registry's weakness
    /// pool, store its seating, lead and record in one transaction, then switch the
    /// room to the page in place and broadcast it, so every connection is
    /// sent its `CampaignPage`. A Begin refused, or that couldn't be stored,
    /// changes nothing.
    ///
    /// # Errors
    ///
    /// [`Lobby::begin`]'s refusal; once the campaign has begun,
    /// [`RoomStage::refuse_lobby`]'s for `account`; [`LobbyRefusal::Failed`]
    /// if it couldn't be stored.
    pub(crate) async fn begin(&self, account: AccountId) -> Result<(), LobbyRefusal> {
        let mut state = self.state.lock().await;
        let RoomStage::Lobby(lobby) = &state.stage else {
            return Err(state.stage.refuse_lobby(account));
        };
        let campaign = self
            .campaign
            .expect("begin: a room holding a lobby knows its campaign");
        // TODO(#862): the difficulty the lobby sets.
        // Drawn with randomness of its own, not a game's seed: the stored
        // record holds the result, so no Start or reload draws again.
        let built = campaign::is_built(*self.registries.scenarios, lobby.scenario_id());
        let created_at = campaign::created_at(&self.db, &self.campaign_id)
            .await
            .map_err(|error| {
                self.failed(
                    LobbyRefusal::Failed,
                    None,
                    "Begin campaign",
                    "the campaign couldn't be read",
                    &error,
                )
            })?;
        let page = lobby.begin(
            account,
            created_at,
            built,
            campaign.new_standard_record(),
            self.registries.cards.weakness_pool(),
            id::random_index,
        )?;
        let view = page.view();
        self.store_begin(&view, page.record())
            .await
            .map_err(|error| {
                self.failed(
                    LobbyRefusal::Failed,
                    None,
                    "Begin campaign",
                    "it couldn't be stored",
                    &error,
                )
            })?;
        state.stage = RoomStage::CampaignPage(Box::new(page));
        // Sent under the room's lock, as every change is. A send fails only
        // when no connection is subscribed, and the one that sent Begin is.
        let _ = self.tx.send(RoomEvent::CampaignPage(Arc::new(view)));
        Ok(())
    }

    /// Store what Begin campaign decided, `view`'s seating and lead and
    /// `record`, in one transaction.
    async fn store_begin(
        &self,
        view: &CampaignPageView,
        record: &CampaignRecord,
    ) -> Result<(), SessionError> {
        let mut tx = self.db.begin().await?;
        campaign::begin(&mut tx, &self.campaign_id, view, record).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Apply one campaign page command, `command`, to the room's page: store
    /// the investigators, seating, ready marks and lead it left, and the
    /// record if it changed, and broadcast the page to every connection. As
    /// [`change_lobby`](Self::change_lobby) applies a lobby command: on a copy,
    /// which replaces the page only once it is stored, refused by
    /// [`permission::check`] under the lock.
    ///
    /// # Errors
    ///
    /// The command's own refusal; off the campaign page,
    /// [`RoomStage::refuse_page`]'s for `sender`;
    /// [`CampaignPageRefusal::Failed`] if it couldn't be stored.
    pub(crate) async fn change_page(
        &self,
        sender: AccountId,
        command: impl FnOnce(&mut CampaignPage) -> Result<(), CampaignPageRefusal>,
    ) -> Result<(), CampaignPageRefusal> {
        self.apply_to_page(sender, None, None, command).await
    }

    /// Apply `command`, which makes `departing` no longer a member of the
    /// campaign, to the room's page, as [`change_page`](Self::change_page)
    /// applies a command. The membership's row goes in the transaction that
    /// stores the page, and the room broadcasts [`RoomEvent::Departed`], which
    /// closes every connection of `departing`'s and sends everyone else the
    /// new page.
    ///
    /// # Errors
    ///
    /// As [`change_page`](Self::change_page).
    pub(crate) async fn depart_page(
        &self,
        sender: AccountId,
        departing: AccountId,
        command: impl FnOnce(&mut CampaignPage) -> Result<(), CampaignPageRefusal>,
    ) -> Result<(), CampaignPageRefusal> {
        self.apply_to_page(sender, None, Some(departing), command)
            .await
    }

    /// The holder `sender` marks `investigator` ready on the room's page, or
    /// takes the mark back, as `ready` says, applied as
    /// [`change_page`](Self::change_page) applies a command. A late joiner's
    /// first mark draws their basic weakness from the registry's weakness
    /// pool ([`CampaignPage::set_ready`]), with randomness of its own as
    /// Begin campaign's draw, and the record holding it is stored with the
    /// mark.
    ///
    /// # Errors
    ///
    /// As [`change_page`](Self::change_page).
    pub(crate) async fn set_ready_on_page(
        &self,
        sender: AccountId,
        investigator: &CardCode,
        ready: bool,
    ) -> Result<(), CampaignPageRefusal> {
        let pool = self.registries.cards.weakness_pool();
        self.change_page(sender, |page| {
            page.set_ready(sender, investigator, ready, pool, id::random_index)
        })
        .await
    }

    /// Add the investigator of the deck `pasted` names to the room's page,
    /// held by `sender`: read and import it as [`import`](Self::import) does
    /// for the lobby, outside the room's lock and after a brief check of the
    /// page's gate ([`permission::campaign_page_gate`]), then apply
    /// [`CampaignPage::add_investigator`] as
    /// [`change_page`](Self::change_page) applies a command, storing the
    /// investigator's row with its deck.
    ///
    /// # Errors
    ///
    /// The gate's refusal; [`CampaignPageRefusal::DeckRefused`] for a deck
    /// that couldn't be read or imported; and otherwise as
    /// [`change_page`](Self::change_page).
    pub(crate) async fn add_investigator(
        &self,
        arkham_build: &ArkhamBuild,
        sender: AccountId,
        pasted: &str,
    ) -> Result<(), CampaignPageRefusal> {
        self.page_gate(sender).await?;
        let added = self
            .read_deck(arkham_build, pasted)
            .await
            .map_err(CampaignPageRefusal::DeckRefused)?;
        self.apply_to_page(sender, Some(DeckWrite::Added(&added)), None, |page| {
            page.add_investigator(sender, added.clone())
        })
        .await
    }

    /// Check the deck `pasted` names, or the one at the link the campaign
    /// keeps for `investigator`, as an update of theirs that `sender` asks
    /// for: read and import it as [`add_investigator`](Self::add_investigator)
    /// does, outside the room's lock, then compare it with the deck they have
    /// ([`CampaignPage::check_update`]). Nothing is stored or broadcast.
    ///
    /// Whether `sender` may update them is checked under a brief lock first
    /// ([`CampaignPage::updatable`]), so a sender who may not makes no fetch,
    /// and again after the read, since the page may change while it runs.
    ///
    /// # Errors
    ///
    /// [`CampaignPage::check_update`]'s refusal; off the campaign page,
    /// [`RoomStage::refuse_page`]'s for `sender`; and
    /// [`CampaignPageRefusal::DeckRefused`] for a deck that couldn't be read
    /// or imported, or with nothing pasted for an investigator with no link.
    pub(crate) async fn check_update(
        &self,
        arkham_build: &ArkhamBuild,
        sender: AccountId,
        investigator: &CardCode,
        pasted: Option<String>,
    ) -> Result<DeckUpdate, CampaignPageRefusal> {
        let link = self
            .read_page(sender, |page| {
                Ok(page.updatable(sender, investigator)?.link.clone())
            })
            .await?;
        let pasted = pasted
            .or(link)
            .ok_or(CampaignPageRefusal::DeckRefused(DeckRefusal::NotALink))?;
        let fetched = arkham_build
            .read(&pasted)
            .await
            .map_err(CampaignPageRefusal::DeckRefused)?;
        let fixed_link = fetched.fixed_link;
        let deck = self
            .import_fetched(fetched)
            .map_err(CampaignPageRefusal::DeckRefused)?;
        self.read_page(sender, |page| {
            page.check_update(sender, investigator, deck, fixed_link)
        })
        .await
    }

    /// Give `investigator` the deck of `update`, the one `sender`'s connection
    /// checked last, if it holds one: [`CampaignPage::update_deck`], applied
    /// as [`change_page`](Self::change_page) applies a command, with the deck
    /// stored in the same transaction. It fetches nothing.
    ///
    /// # Errors
    ///
    /// As [`change_page`](Self::change_page).
    pub(crate) async fn confirm_update(
        &self,
        sender: AccountId,
        investigator: &CardCode,
        update: Option<&DeckUpdate>,
    ) -> Result<(), CampaignPageRefusal> {
        let written = update.map(|update| DeckWrite::Updated(&update.deck));
        self.apply_to_page(sender, written, None, |page| {
            page.update_deck(sender, investigator, update)
        })
        .await
    }

    /// Whether `sender` may give a campaign page command now, as
    /// [`permission::campaign_page_gate`] says of the room as it stands:
    /// refused as [`change_page`](Self::change_page) would refuse any
    /// command.
    async fn page_gate(&self, sender: AccountId) -> Result<(), CampaignPageRefusal> {
        self.read_page(sender, |page| {
            permission::campaign_page_gate(page.standing(), sender).map(|_| ())
        })
        .await
    }

    /// What `read` makes of the room's page for `sender`, under a brief lock,
    /// changing nothing; off the campaign page,
    /// [`RoomStage::refuse_page`]'s refusal.
    async fn read_page<T>(
        &self,
        sender: AccountId,
        read: impl FnOnce(&CampaignPage) -> Result<T, CampaignPageRefusal>,
    ) -> Result<T, CampaignPageRefusal> {
        let state = self.state.lock().await;
        match &state.stage {
            RoomStage::CampaignPage(page) => read(page),
            off_its_page => Err(off_its_page.refuse_page(sender)),
        }
    }

    /// Apply `command` to a copy of the room's page, store it, with the deck
    /// `written` if it added an investigator or updated one's, and dropping
    /// `departing`'s membership if there is one, then replace the page and
    /// broadcast it: as [`RoomEvent::Departed`] if an account departed, and as
    /// [`RoomEvent::CampaignPage`] otherwise. The room's creator follows the
    /// page's, which a handover of the role changes.
    async fn apply_to_page(
        &self,
        sender: AccountId,
        written: Option<DeckWrite<'_>>,
        departing: Option<AccountId>,
        command: impl FnOnce(&mut CampaignPage) -> Result<(), CampaignPageRefusal>,
    ) -> Result<(), CampaignPageRefusal> {
        let mut state = self.state.lock().await;
        let RoomStage::CampaignPage(page) = &mut state.stage else {
            return Err(state.stage.refuse_page(sender));
        };
        let mut changed = page.clone();
        command(&mut changed)?;
        let view = changed.view();
        let record = (changed.record() != page.record()).then(|| changed.record());
        let answers = changed
            .offer_answers()
            .filter(|answers| Some(answers) != page.offer_answers().as_ref());
        self.store_page(&view, record, answers.as_ref(), written, departing)
            .await
            .map_err(|error| {
                self.failed(
                    CampaignPageRefusal::Failed,
                    None,
                    "a campaign page change",
                    "it couldn't be stored",
                    &error,
                )
            })?;
        let creator = changed.membership().creator;
        *page = changed;
        state.creator = creator;
        // Sent under the room's lock, as every change is. A send fails only
        // when no connection is subscribed, and the one that sent this
        // command is.
        let _ = self
            .tx
            .send(RoomEvent::CampaignPage(Arc::new(view)).departing(departing));
        Ok(())
    }

    /// **End campaign** as `account` asks, which the creator confirmed: store
    /// when the players ended it, then broadcast the ended page to every
    /// connection. Every page command is refused from then on. A refused End
    /// campaign, or one that couldn't be stored, changes nothing.
    ///
    /// # Errors
    ///
    /// [`CampaignPage::end_campaign`]'s refusal; off the campaign page,
    /// [`RoomStage::refuse_page`]'s for `account`;
    /// [`CampaignPageRefusal::Failed`] if it couldn't be stored.
    pub(crate) async fn end_campaign(&self, account: AccountId) -> Result<(), CampaignPageRefusal> {
        let mut state = self.state.lock().await;
        let RoomStage::CampaignPage(page) = &mut state.stage else {
            return Err(state.stage.refuse_page(account));
        };
        let mut ended = page.clone();
        let now = db::unix_millis();
        ended.end_campaign(account, now)?;
        let view = ended.view();
        campaign::end(&self.db, &self.campaign_id, now)
            .await
            .map_err(|error| {
                self.failed(
                    CampaignPageRefusal::Failed,
                    None,
                    "End campaign",
                    "it couldn't be stored",
                    &error,
                )
            })?;
        *page = ended;
        // Sent under the room's lock, as every change is. A send fails only
        // when no connection is subscribed, and the one that sent this
        // command is.
        let _ = self.tx.send(RoomEvent::CampaignPage(Arc::new(view)));
        Ok(())
    }

    /// Store `view`'s investigators, seating, holders, ready marks, lead and
    /// creator, with the deck `written` if an investigator was added or their
    /// deck updated, `record` if it changed and `answers` to the offers if they
    /// changed, and drop `departing`'s membership if there is one, in one
    /// transaction.
    async fn store_page(
        &self,
        view: &CampaignPageView,
        record: Option<&CampaignRecord>,
        answers: Option<&OfferAnswers>,
        written: Option<DeckWrite<'_>>,
        departing: Option<AccountId>,
    ) -> Result<(), SessionError> {
        let mut tx = self.db.begin().await?;
        match written {
            Some(DeckWrite::Added(deck)) => {
                let (position, seated) = view
                    .investigators
                    .iter()
                    .enumerate()
                    .find(|(_, seated)| seated.investigator == deck.decklist.investigator)
                    .expect("store_page: the page has the investigator it added");
                campaign::add_investigator(
                    &mut tx,
                    &self.campaign_id,
                    position,
                    seated.holder,
                    deck,
                )
                .await?;
            }
            Some(DeckWrite::Updated(deck)) => {
                campaign::update_deck(&mut tx, &self.campaign_id, deck).await?;
            }
            None => {}
        }
        campaign::save_page(&mut tx, &self.campaign_id, view).await?;
        if let Some(record) = record {
            campaign::save_record(&mut tx, &self.campaign_id, record).await?;
        }
        if let Some(answers) = answers {
            campaign::save_offer_answers(&mut tx, &self.campaign_id, answers).await?;
        }
        if let Some(account) = departing {
            campaign::remove_member(&mut tx, &self.campaign_id, account).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Start the next scenario from the room's campaign page as `account`
    /// asks: seat its investigators as a game with an id of its own, which
    /// starts from a copy of the campaign record Begin campaign stored, store
    /// it under the campaign and make it the campaign's current game, in one
    /// transaction, then switch the room to the live game in place and
    /// broadcast it, so every connection is sent its `Hello` (ADR 0026). The
    /// campaign's investigators and members stay.
    ///
    /// A Start refused, by the page or by the engine, or that couldn't be
    /// stored changes nothing: the page stays as it was, in the room and in
    /// the database.
    ///
    /// # Errors
    ///
    /// [`CampaignPage::start`]'s refusal; off the campaign page,
    /// [`RoomStage::refuse_page`]'s for `account`;
    /// [`CampaignPageRefusal::Seating`] if the engine refuses the
    /// seating; and [`CampaignPageRefusal::Failed`] if it couldn't otherwise
    /// be set up, or couldn't be stored.
    pub(crate) async fn start(&self, account: AccountId) -> Result<(), CampaignPageRefusal> {
        let mut state = self.state.lock().await;
        let RoomStage::CampaignPage(page) = &state.stage else {
            return Err(state.stage.refuse_page(account));
        };
        let start = page.start(account)?;
        let seated: Vec<CardCode> = start
            .roster
            .iter()
            .map(|entry| entry.investigator.clone())
            .collect();
        let scenario_id = start.scenario_id.clone();
        let (record, answers) = page.record_at_start();
        let new_game =
            GameSession::set_up(self.registries, id::random_game_id(), start, record.clone())
                .map_err(|error| match error {
                    SessionError::Seating(reason) => CampaignPageRefusal::Seating(reason),
                    error => self.failed(
                        CampaignPageRefusal::Failed,
                        None,
                        "a start",
                        "the game couldn't be set up",
                        &error,
                    ),
                })?;
        self.store_start(&new_game, &seated, &scenario_id, &record, answers.as_ref())
            .await
            .map_err(|error| {
                self.failed(
                    CampaignPageRefusal::Failed,
                    Some(new_game.game_id()),
                    "a start",
                    "the started game couldn't be stored",
                    &error,
                )
            })?;
        let session = new_game.into_session(
            self.db.clone(),
            self.campaign_id.clone(),
            page.membership().clone(),
        );
        let live = Arc::new(session.live().clone());
        let campaign = Arc::new(HelloCampaign::SoFar(page.so_far_at_start()));
        state.stage = RoomStage::Live {
            session: Box::new(session),
            campaign: Arc::clone(&campaign),
        };
        // Every account the page counted online is online in the started
        // game.
        let online = Arc::new(state.online());
        // Sent under the room's lock, as every change is. A send fails only
        // when no connection is subscribed, and the one that sent Start is.
        let _ = self.tx.send(RoomEvent::Started {
            live,
            online,
            campaign,
        });
        Ok(())
    }

    /// Submit `account`'s answer `action` to the prompt at `prompt` in the
    /// room's live game: apply it, store it, then broadcast the commit as
    /// [`RoomEvent::Applied`] to every connection, the sender's included. A
    /// refused answer, or one that couldn't be stored, changes nothing.
    ///
    /// The answer that finishes the game stores what the finished scenario
    /// leaves, and the campaign has no current game from then on, so the room
    /// switches to the campaign page, read from the database with the merged
    /// record, and broadcasts it straight after the `Applied`, as
    /// [`RoomEvent::CampaignPage`]: every connection is sent the final board,
    /// then the page. Nothing follows the board where there is no page to
    /// send: one that can't be read is logged, and the room keeps the finished
    /// game until it is next loaded, from the stored campaign page; and a
    /// sequence that names no next scenario leaves the campaign unresumable.
    ///
    /// # Errors
    ///
    /// [`Refusal::NotStarted`] with no game being played, a deleted room's
    /// included; otherwise the live game's refusal, or [`Refusal::Failed`] if
    /// the answer couldn't be stored. One the engine panicked on, one the
    /// action log can't record, and one that couldn't be stored are each
    /// logged as an error with its full cause, which the refusal doesn't
    /// carry.
    pub(crate) async fn submit(
        &self,
        account: AccountId,
        prompt: LogPosition,
        action: PlayerAction,
    ) -> Result<(), Refusal> {
        let mut state = self.state.lock().await;
        let RoomStage::Live { session, .. } = &mut state.stage else {
            // A deleted room's connection never sees this refusal: it
            // forwards the queued `Deleted`, which closes the socket, before
            // the reply.
            return Err(Refusal::NotStarted);
        };
        let committed = session
            .apply(account, prompt, action)
            .await
            .map_err(|error| {
                let game_id = Some(&session.game_id);
                match error {
                    ApplyError::Refused(panicked @ Refused::Panicked(_)) => self.failed(
                        Refusal::Panicked,
                        game_id,
                        "an answer",
                        "the engine panicked applying it",
                        &panicked,
                    ),
                    ApplyError::Refused(unrecordable @ Refused::Unrecordable(_)) => self.failed(
                        Refusal::Unrecordable,
                        game_id,
                        "an answer",
                        "the engine accepted it but the action log can't record it",
                        &unrecordable,
                    ),
                    ApplyError::Refused(refused) => refused.into(),
                    ApplyError::Session(error) => self.failed(
                        Refusal::Failed,
                        game_id,
                        "an answer",
                        "it couldn't be stored",
                        &error,
                    ),
                }
            })?;
        let finished = committed.finished().is_some();
        // Sent under the room's lock, which a connection attaching also holds
        // while it subscribes and takes its `Hello`. A send fails only when no
        // connection is subscribed, and the one that submitted is; the answer
        // is stored either way.
        let _ = self.tx.send(RoomEvent::Applied(Arc::new(committed)));
        if finished {
            match self.stage_after_a_finish(state.creator).await {
                Ok(after) => {
                    let page = match &after {
                        RoomStage::CampaignPage(page) => Some(page.view()),
                        _ => None,
                    };
                    state.stage = after;
                    if let Some(view) = page {
                        let _ = self.tx.send(RoomEvent::CampaignPage(Arc::new(view)));
                    }
                }
                Err(error) => tracing::error!(
                    campaign_id = self.campaign_id.as_str(),
                    %error,
                    "keeping the finished game: its campaign page couldn't be read",
                ),
            }
        }
        Ok(())
    }

    /// The campaign page the campaign is back on once its game has finished,
    /// read from the database, which the finishing answer's transaction left
    /// holding the merged record, the new result and no current game. What is
    /// ahead of it is what the sequence says after the stored results, with
    /// the merged record's log: the next scenario, or that the campaign has
    /// ended. A record or a result this build can't
    /// read leaves the campaign unresumable instead, as a load would. `creator` is the room's.
    async fn stage_after_a_finish(&self, creator: AccountId) -> Result<RoomStage, SessionError> {
        let campaign = self
            .campaign
            .as_ref()
            .expect("stage_after_a_finish: a room playing a game knows its campaign");
        let stored = campaign::stored_record(&self.db, &self.campaign_id).await?;
        let page = campaign::read_page(
            &self.db,
            &self.campaign_id,
            campaign,
            self.registries,
            creator,
            &stored,
        )
        .await?;
        Ok(match page {
            Ok(page) => RoomStage::CampaignPage(Box::new(page)),
            Err(reason) => RoomStage::Unreadable {
                game: None,
                reason: Box::new(reason),
            },
        })
    }

    /// **Reassign** `investigator` to the member `to` in the room's live game,
    /// as `by` asks: store the new holder, then broadcast the `Assigned` to
    /// every connection. A refused reassignment, or one that couldn't be
    /// stored, changes nothing.
    ///
    /// # Errors
    ///
    /// [`Refusal::Reassign`] with the live game's reason; with no game being
    /// played, [`RoomStage::refuse_reassign`]'s; [`Refusal::Failed`] if it
    /// couldn't be stored.
    pub(crate) async fn reassign(
        &self,
        by: AccountId,
        investigator: InvestigatorId,
        to: AccountId,
    ) -> Result<(), Refusal> {
        let mut state = self.state.lock().await;
        let RoomStage::Live { session, .. } = &mut state.stage else {
            return Err(state.stage.refuse_reassign(by, investigator, to));
        };
        let assigned =
            session
                .reassign(by, investigator, to)
                .await
                .map_err(|error| match error {
                    ReassignError::Refused(reason) => Refusal::Reassign(reason),
                    ReassignError::Session(error) => self.failed(
                        Refusal::Failed,
                        Some(&session.game_id),
                        "a reassignment",
                        "it couldn't be stored",
                        &error,
                    ),
                })?;
        // Sent under the room's lock, as every change is. A send fails only
        // when no connection is subscribed, and the one that asked is.
        let _ = self.tx.send(RoomEvent::Assigned(Arc::new(assigned)));
        Ok(())
    }

    /// What the room holds of its campaign's current game, read under its
    /// lock: `live` of the live game, or why this build can't resume it.
    /// `None` with no current game: a lobby, a campaign page with no
    /// unresumable game, or a deleted campaign.
    pub(crate) async fn current_game<T>(
        &self,
        live: impl FnOnce(&LiveGame) -> T,
    ) -> Option<Result<T, UnresumableCause>> {
        match &self.state.lock().await.stage {
            RoomStage::Live { session, .. } => Some(Ok(live(session.live()))),
            RoomStage::Unreadable { game, reason } => {
                let reason = game.as_ref().map_or(reason, |(_, reason)| reason);
                Some(Err(reason.cause()))
            }
            RoomStage::CampaignPage(page) => page
                .unresumable()
                .map(|summary| Err(summary.reason.clone())),
            RoomStage::Lobby(_) | RoomStage::Deleted => None,
        }
    }

    /// **Abandon** the campaign's unfinished game as `account` asks, whether
    /// this build plays it or can't resume it: read the campaign page the
    /// campaign goes back to, delete the game, then switch the room to the
    /// page and broadcast who abandoned what
    /// ([`RoomEvent::Abandoned`]) and the page. Nothing else the campaign
    /// stores changes, so a Start plays the scenario again. A refused
    /// abandon, or one that couldn't be stored, changes nothing.
    ///
    /// # Errors
    ///
    /// [`RoomStage::check_abandon`]'s refusal for `account`;
    /// [`AbandonRefusal::CampaignUnreadable`] if this build can't read the
    /// page, which would leave the campaign stuck without the game;
    /// [`AbandonRefusal::Failed`] if the database failed.
    pub(crate) async fn abandon(&self, account: AccountId) -> Result<(), AbandonRefusal> {
        let mut state = self.state.lock().await;
        state.stage.check_abandon(account)?;
        let campaign = self
            .campaign
            .as_ref()
            .expect("abandon: a room with a current game to abandon knows its campaign");
        let read = async {
            let row = campaign::read(&self.db, &self.campaign_id)
                .await?
                .ok_or(sqlx::Error::RowNotFound)?;
            let page = campaign::read_row_page(
                &self.db,
                &self.campaign_id,
                campaign,
                self.registries,
                &row,
            )
            .await?;
            let game_id = row.current_game.ok_or(sqlx::Error::RowNotFound)?;
            Ok::<_, sqlx::Error>((game_id, page))
        };
        let failed = |game_id: Option<&GameId>, why: &str, error: &sqlx::Error| {
            self.failed(AbandonRefusal::Failed, game_id, "an abandon", why, error)
        };
        let (game_id, page) = read
            .await
            .map_err(|error| failed(None, "the campaign couldn't be read", &error))?;
        let page = page.map_err(|reason| {
            self.failed(
                AbandonRefusal::CampaignUnreadable,
                Some(&game_id),
                "an abandon",
                "this build can't read the campaign page it would go back to",
                &reason,
            )
        })?;
        campaign::abandon(&self.db, &self.campaign_id, &game_id)
            .await
            .map_err(|error| failed(Some(&game_id), "it couldn't be stored", &error))?;
        let view = page.view();
        state.stage = RoomStage::CampaignPage(Box::new(page));
        // Sent under the room's lock, as every change is. A send fails only
        // when no connection is subscribed, and the one that sent this
        // command is.
        if let Some(next) = view.next() {
            let _ = self.tx.send(RoomEvent::Abandoned {
                by: account,
                scenario_id: next.scenario.clone(),
            });
        }
        let _ = self.tx.send(RoomEvent::CampaignPage(Arc::new(view)));
        Ok(())
    }

    /// Delete the room's campaign, at any stage, its game resumable or not, as
    /// `account` asks: delete every row stored under it in one
    /// transaction, mark the room deleted and broadcast
    /// [`RoomEvent::Deleted`], which closes every connection.
    /// The caller then evicts the room from the registry. Only the creator
    /// may; a refused delete, or one that couldn't be stored, changes
    /// nothing.
    ///
    /// # Errors
    ///
    /// [`DeleteError::NotCreator`] for anyone else; [`DeleteError::Deleted`]
    /// if it already was; [`DeleteError::Db`] if the rows couldn't be
    /// deleted.
    pub(crate) async fn delete(&self, account: AccountId) -> Result<(), DeleteError> {
        let mut state = self.state.lock().await;
        if matches!(state.stage, RoomStage::Deleted) {
            return Err(DeleteError::Deleted);
        }
        if permission::delete(state.creator, account).is_err() {
            return Err(DeleteError::NotCreator);
        }
        campaign::delete(&self.db, &self.campaign_id)
            .await
            .map_err(DeleteError::Db)?;
        state.stage = RoomStage::Deleted;
        // Sent under the room's lock, as every change is. A send fails only
        // when no connection is subscribed, and then there is none to close.
        let _ = self.tx.send(RoomEvent::Deleted);
        Ok(())
    }

    /// Store `new_game` under the campaign, make it the campaign's current
    /// game, record `scenario_id` as the scenario each investigator it
    /// `seated` was first seated for, where none is, and store `record`, the
    /// record it started from, with `answers`, the offers' answers it
    /// applied, if any, in one transaction. The record is stored whole, so an
    /// accepted card stays earned by an investigator the game doesn't seat.
    async fn store_start(
        &self,
        new_game: &NewGame,
        seated: &[CardCode],
        scenario_id: &ScenarioId,
        record: &CampaignRecord,
        answers: Option<&OfferAnswers>,
    ) -> Result<(), SessionError> {
        let mut tx = self.db.begin().await?;
        new_game.store(&mut tx, &self.campaign_id).await?;
        campaign::save_record(&mut tx, &self.campaign_id, record).await?;
        if let Some(answers) = answers {
            campaign::save_offer_answers(&mut tx, &self.campaign_id, answers).await?;
        }
        campaign::set_current_game(&mut tx, &self.campaign_id, new_game.game_id()).await?;
        campaign::mark_used(&mut tx, &self.campaign_id, seated, scenario_id).await?;
        tx.commit().await?;
        Ok(())
    }
}

/// The `Lobby` a connection signed in as `you` is sent of `view`.
pub(crate) fn lobby_message(you: AccountId, view: LobbyView, joined: bool) -> ServerMessage {
    ServerMessage::Lobby {
        build: protocol::build_id().to_string(),
        you,
        view,
        joined,
    }
}

/// The `CampaignPage` a connection signed in as `you` is sent of `view`.
pub(crate) fn page_message(you: AccountId, view: CampaignPageView, joined: bool) -> ServerMessage {
    ServerMessage::CampaignPage {
        build: protocol::build_id().to_string(),
        you,
        view,
        joined,
    }
}

#[cfg(test)]
mod tests {
    use cards::impls::roland_banks;
    use protocol::membership::Membership;
    use protocol::ReassignRefusal;
    use scenarios::night_of_the_zealot;
    use sqlx::sqlite::SqlitePoolOptions;
    use tokio::sync::broadcast::error::{RecvError, TryRecvError};

    use super::*;
    use crate::accounts;
    use crate::db::MIGRATOR;

    /// A migrated single-connection in-memory pool.
    async fn memory_pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("open in-memory sqlite");
        MIGRATOR.run(&pool).await.expect("migrate");
        pool
    }

    /// The member named `name`, added to `db`'s allowlist.
    async fn add_account(db: &SqlitePool, name: &str) -> Member {
        let email = format!("{}@example.com", name.to_lowercase());
        let account = accounts::add(db, name, &[email])
            .await
            .unwrap_or_else(|error| panic!("add the account {name}: {error}"));
        Member {
            account: account.id,
            display_name: name.to_string(),
        }
    }

    /// Tal's lobby of The Gathering, which Sam joined, stored in its database
    /// and held by a room whose broadcast queue holds one event.
    struct TalsLobby {
        room: CampaignRoom,
        tal: AccountId,
        sam: AccountId,
    }

    async fn tals_lobby() -> TalsLobby {
        let db = memory_pool().await;
        let tal = add_account(&db, "Tal").await;
        let sam = add_account(&db, "Sam").await;
        let campaign_id = CampaignId::new("tals-campaign");
        let notz = night_of_the_zealot::CAMPAIGN;
        campaign::create(&db, &campaign_id, &notz, tal.account, 0)
            .await
            .expect("store the campaign");
        campaign::add_member(&db, &campaign_id, sam.account)
            .await
            .expect("store Sam's membership");
        let (tal_id, sam_id) = (tal.account, sam.account);
        let scenario_id = campaign::first_scenario(&notz);
        let membership = Membership::new(tal_id, vec![tal, sam]);
        let stage = RoomStage::Lobby(Lobby::new(notz.id.to_string(), scenario_id, membership));
        TalsLobby {
            room: CampaignRoom::new(
                campaign_id,
                Some(notz),
                tal_id,
                stage,
                db,
                crate::REGISTRIES,
                1,
            ),
            tal: tal_id,
            sam: sam_id,
        }
    }

    #[tokio::test]
    async fn the_rooms_capacity_bounds_its_broadcast_channel() {
        let TalsLobby { room, tal, .. } = tals_lobby().await;
        let mut rx = room.tx.subscribe();

        room.change_lobby(tal, |_| Ok(()))
            .await
            .expect("first change");
        room.change_lobby(tal, |_| Ok(()))
            .await
            .expect("second change");

        assert!(matches!(rx.recv().await, Err(RecvError::Lagged(1))));
    }

    /// `message` as JSON, for comparing: a `ServerMessage` isn't `PartialEq`.
    fn json(message: &ServerMessage) -> serde_json::Value {
        serde_json::to_value(message).expect("a server message serializes")
    }

    /// The new subscription and first message `resync` attached, failing on a
    /// close.
    fn attached(resync: Resync) -> Attached {
        match resync {
            Resync::Attached(attached) => *attached,
            Resync::Close(Close { code, reason }) => panic!("closed with {code} ({reason})"),
        }
    }

    #[tokio::test]
    async fn a_lobby_resyncs_to_the_lobby_not_joined_and_announces_nothing() {
        let TalsLobby { room, tal, sam } = tals_lobby().await;
        let mut others = room.tx.subscribe();

        let Attached { first, .. } = attached(room.resync(sam).await);

        let view = match &room.state.lock().await.stage {
            RoomStage::Lobby(lobby) => lobby.view(),
            _ => panic!("the room is still a lobby"),
        };
        let expected = ServerMessage::Lobby {
            build: protocol::build_id().to_string(),
            you: sam,
            view,
            joined: false,
        };
        assert_eq!(json(&first), json(&expected));
        assert!(matches!(others.try_recv(), Err(TryRecvError::Empty)));
        // Sam's row was stored before the resync, so this shows only that no
        // row is added. That the resync stores nothing is guaranteed by
        // `resync` never touching the database.
        let stored = campaign::members_of(&room.db, &room.campaign_id)
            .await
            .expect("read the members");
        assert_eq!(stored, vec![tal, sam]);
    }

    #[tokio::test]
    async fn a_started_game_resyncs_to_the_accounts_hello_on_an_empty_subscription() {
        let TalsLobby { room, tal, sam } = tals_lobby().await;
        import_roland(&room, tal)
            .await
            .expect("Tal imports Roland's deck");
        ready_roland(&room, tal).await;
        room.begin(tal).await.expect("Tal begins the campaign");
        room.start(tal).await.expect("Tal starts the game");

        let Attached { mut rx, first } = attached(room.resync(sam).await);

        // Nobody attached, so the Hello names nobody online.
        let expected = match &room.state.lock().await.stage {
            RoomStage::Live { session, campaign } => {
                session
                    .live()
                    .hello_for(sam, BTreeSet::new(), HelloCampaign::clone(campaign))
            }
            _ => panic!("the room is started"),
        };
        assert_eq!(json(&first), json(&expected));
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
    }

    #[tokio::test]
    async fn a_deleted_campaign_resyncs_to_the_deleted_close() {
        let TalsLobby { room, tal, sam } = tals_lobby().await;
        room.delete(tal).await.expect("Tal deletes the game");

        assert!(matches!(
            room.resync(sam).await,
            Resync::Close(Close::CAMPAIGN_DELETED)
        ));
    }

    #[tokio::test]
    async fn an_account_removed_from_the_lobby_resyncs_to_the_no_longer_a_member_close() {
        let TalsLobby { room, tal, sam } = tals_lobby().await;
        room.depart(tal, sam, |lobby| lobby.remove(tal, sam))
            .await
            .expect("Tal removes Sam");

        assert!(matches!(
            room.resync(sam).await,
            Resync::Close(Close::NO_LONGER_A_MEMBER)
        ));
    }

    /// Roland Banks' starter deck as arkham.build exports it, pasted.
    const ROLAND_STARTER_JSON: &str = include_str!("../tests/fixtures/arkham_build/2624931.json");

    /// `account` pastes Roland's starter deck into the box that picks a new
    /// investigator.
    async fn import_roland(room: &CampaignRoom, account: AccountId) -> Result<(), LobbyRefusal> {
        room.import(&ArkhamBuild::default(), account, None, ROLAND_STARTER_JSON)
            .await
    }

    /// `account` marks its pick of Roland ready.
    async fn ready_roland(room: &CampaignRoom, account: AccountId) {
        room.change_lobby(account, |lobby| {
            lobby.set_ready(account, &roland_banks::CODE, true)
        })
        .await
        .expect("Roland's holder marks him ready");
    }

    /// Sam's import, waiting on the room's lock while Tal removes Sam, applies
    /// after the removal: it is refused, and Sam holds nothing.
    #[tokio::test]
    async fn an_import_applied_after_its_sender_was_removed_is_refused() {
        let TalsLobby { room, tal, sam } = tals_lobby().await;
        room.depart(tal, sam, |lobby| lobby.remove(tal, sam))
            .await
            .expect("Tal removes Sam");

        assert_eq!(
            import_roland(&room, sam).await,
            Err(LobbyRefusal::SenderNotAMember)
        );
        let Attached { first, .. } = attached(room.resync(tal).await);
        let ServerMessage::Lobby { view, .. } = first else {
            panic!("Tal is sent the lobby, got {first:?}");
        };
        assert!(view.picks.is_empty());
    }

    /// Jo never opened the link: each command Jo sends to a stage the
    /// campaign isn't at is refused as not Jo's, where a member's is refused
    /// as not possible now.
    #[tokio::test]
    async fn a_non_members_command_for_another_stage_is_not_theirs() {
        let TalsLobby { room, tal, .. } = tals_lobby().await;
        let jo = add_account(&room.db, "Jo").await.account;
        import_roland(&room, tal)
            .await
            .expect("Tal imports Roland's deck");
        ready_roland(&room, tal).await;

        assert_eq!(
            room.start(jo).await,
            Err(CampaignPageRefusal::SenderNotAMember)
        );
        assert_eq!(room.start(tal).await, Err(CampaignPageRefusal::NotBegun));
        assert_eq!(
            room.reassign(jo, InvestigatorId(1), tal).await,
            Err(Refusal::Reassign(ReassignRefusal::SenderNotAMember))
        );
        assert_eq!(
            room.reassign(tal, InvestigatorId(1), tal).await,
            Err(Refusal::NotStarted)
        );

        room.begin(tal).await.expect("Tal begins the campaign");
        assert_eq!(room.begin(jo).await, Err(LobbyRefusal::SenderNotAMember));
        assert_eq!(room.begin(tal).await, Err(LobbyRefusal::Begun));
        assert_eq!(
            room.change_lobby(jo, |lobby| lobby.leave(jo)).await,
            Err(LobbyRefusal::SenderNotAMember)
        );
        assert_eq!(
            room.depart(jo, jo, |lobby| lobby.leave(jo)).await,
            Err(LobbyRefusal::SenderNotAMember)
        );

        room.start(tal).await.expect("Tal starts the game");
        assert_eq!(
            room.change_page(jo, |page| page.set_lead(jo, &roland_banks::CODE))
                .await,
            Err(CampaignPageRefusal::SenderNotAMember)
        );
        assert_eq!(
            room.change_page(tal, |page| page.set_lead(tal, &roland_banks::CODE))
                .await,
            Err(CampaignPageRefusal::Started)
        );
    }
}
