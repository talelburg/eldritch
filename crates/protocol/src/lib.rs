//! The client/server contract: the JSON messages exchanged between a client
//! and the server, and the pure live game both sides drive.
//!
//! The server is authoritative; clients submit [`PlayerAction`]s and render the
//! state the server broadcasts. [`live::LiveGame`] decides each submission,
//! and [`logged_answer`] is the form the action log records it in. Both are
//! I/O-free, so the web crate's tests run the server's exact submit path.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;
use std::{fmt, iter};

use card_dsl::card_data::CardCode;
use game_core::action::PlayerAction;
use game_core::engine;
use game_core::engine::EngineOutcome;
use game_core::event::Event;
use game_core::scenario::ScenarioId;
use game_core::state::investigator::InvestigatorId;
use game_core::state::GameState;
use serde::{Deserialize, Serialize};

pub mod campaign_page;
pub mod campaign_so_far;
pub mod card_area;
pub mod deck_json;
pub mod deck_update;
pub mod event_log;
#[cfg(test)]
mod fixtures;
pub mod live;
pub mod lobby;
pub mod logged_answer;
pub mod membership;
pub mod offer;
pub mod permission;
pub mod scenario_result;

use crate::campaign_page::{CampaignPageRefusal, CampaignPageView};
use crate::campaign_so_far::HelloCampaign;
use crate::deck_update::{CheckNumber, UpdateAnswer};
use crate::event_log::{Answered, LogBatch};
use crate::live::{LiveGame, LiveSummary};
use crate::lobby::{Direction, LobbyRefusal, LobbyView, Member};
use crate::logged_answer::{LoggedResponse, ReplayFailure};
use crate::membership::Membership;
use crate::offer::OfferAnswer;
use crate::permission::RefusalKind;

/// The id of the build this crate was compiled into: the `ELDRITCH_BUILD`
/// environment variable at compile time, or `"dev"` when it was unset.
///
/// `server` logs it at startup. `web` depends on `protocol` too, so a client
/// reading it here gets the id its bundle was compiled with, from the same
/// definition. The release build sets it to the commit sha.
#[must_use]
pub fn build_id() -> &'static str {
    option_env!("ELDRITCH_BUILD").unwrap_or("dev")
}

/// A message sent from a client to the server.
///
/// Externally tagged (`{"submit": {...}}`) rather than internally
/// tagged: the `Hello` baseline carries a [`GameState`] whose
/// integer-keyed maps round-trip through `serde_json` only when the
/// value is deserialized directly, not buffered through an
/// internally-tagged `Content`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientMessage {
    /// Submit a player action for validation and application.
    Submit {
        /// The log position of the prompt this answers, as the last
        /// [`ServerMessage::Hello`] or [`Applied`] named it. Any other
        /// position is refused as [`Refusal::StalePrompt`].
        prompt: LogPosition,
        /// The action to apply.
        action: PlayerAction,
    },
    /// Ask the server for a [`ServerMessage::Pong`], proving the connection
    /// is alive. Sent every [`PING_INTERVAL`], and at once when the tab comes
    /// back to the front.
    Ping,
    /// Give up one of the sender's picks in the lobby:
    /// [`Lobby::give_up`](lobby::Lobby::give_up).
    GiveUp {
        /// The picked investigator's card code.
        investigator: CardCode,
    },
    /// Import a deck in the lobby: what a member pasted, read by the server
    /// as an arkham.build link or the JSON the site exports, then
    /// [`Lobby::import`](lobby::Lobby::import). The server fetches a link's
    /// deck before the lobby sees it.
    Import {
        /// The link or JSON, as pasted. The client trims JSON to the fields
        /// the server reads, so the message stays under the socket's size
        /// cap.
        pasted: String,
        /// The sender's pick whose deck it replaces, or `None` to pick the
        /// deck's investigator.
        replaces: Option<CardCode>,
    },
    /// The holder of an investigator marks them ready, or takes the mark back:
    /// [`Lobby::set_ready`](lobby::Lobby::set_ready) in the lobby, and
    /// [`CampaignPage::set_ready`](campaign_page::CampaignPage::set_ready) on
    /// the campaign page.
    SetReady {
        /// The investigator's card code.
        investigator: CardCode,
        /// Whether they are marked ready.
        ready: bool,
    },
    /// The creator begins the campaign in its lobby:
    /// [`Lobby::begin`](lobby::Lobby::begin). Every connected member is then
    /// sent the [`ServerMessage::CampaignPage`].
    BeginCampaign,
    /// The creator moves an investigator one position along the campaign
    /// page's seating:
    /// [`CampaignPage::move_in_seating`](campaign_page::CampaignPage::move_in_seating).
    MoveInSeating {
        /// The investigator's card code.
        investigator: CardCode,
        /// Which way they move.
        direction: Direction,
    },
    /// The creator makes an investigator the lead on the campaign page:
    /// [`CampaignPage::set_lead`](campaign_page::CampaignPage::set_lead).
    SetLead {
        /// The investigator's card code.
        investigator: CardCode,
    },
    /// The holder or the creator sits an investigator out of the next
    /// scenario:
    /// [`CampaignPage::sit_out`](campaign_page::CampaignPage::sit_out).
    SitOut {
        /// The investigator's card code.
        investigator: CardCode,
    },
    /// The holder or the creator brings an investigator back from sitting
    /// out:
    /// [`CampaignPage::return_to_play`](campaign_page::CampaignPage::return_to_play).
    ReturnToPlay {
        /// The investigator's card code.
        investigator: CardCode,
    },
    /// Import the deck `pasted` names on the campaign page, adding its
    /// investigator, held by the sender:
    /// [`CampaignPage::add_investigator`](campaign_page::CampaignPage::add_investigator).
    /// `pasted` is read as the lobby's [`Import`](Self::Import) reads it.
    AddInvestigator {
        /// What was pasted into the add box: an arkham.build deck's link, or
        /// its exported JSON.
        pasted: String,
    },
    /// The holder checks a deck against the one their investigator has:
    /// [`CampaignPage::check_update`](campaign_page::CampaignPage::check_update).
    /// Answered with [`ServerMessage::DeckUpdate`]. The server keeps the deck
    /// with this connection, in place of the one it checked before, for a
    /// [`ConfirmDeckUpdate`](Self::ConfirmDeckUpdate), and stores nothing.
    CheckDeckUpdate {
        /// The number the answer, and a confirm of this check, name.
        check: CheckNumber,
        /// The investigator's card code.
        investigator: CardCode,
        /// What was pasted, read as the lobby's [`Import`](Self::Import)
        /// reads it, or `None` for the link the campaign keeps for them.
        pasted: Option<String>,
    },
    /// The holder gives their investigator the deck this connection checked
    /// last, which must be the one numbered `check`:
    /// [`CampaignPage::update_deck`](campaign_page::CampaignPage::update_deck).
    /// Answered with [`ServerMessage::DeckUpdate`].
    ConfirmDeckUpdate {
        /// The check that showed the deck.
        check: CheckNumber,
        /// The investigator's card code.
        investigator: CardCode,
    },
    /// The holder or the creator removes an investigator not yet used from
    /// the campaign:
    /// [`CampaignPage::remove_investigator`](campaign_page::CampaignPage::remove_investigator).
    RemoveInvestigator {
        /// The investigator's card code.
        investigator: CardCode,
    },
    /// Answer an offer of the last finished scenario, or change the answer:
    /// [`CampaignPage::answer_offer`](campaign_page::CampaignPage::answer_offer).
    AnswerOffer {
        /// The offer's position among the result's offers
        /// ([`AskedOffer::offer`](offer::AskedOffer::offer)).
        offer: usize,
        /// The answer.
        answer: OfferAnswer,
    },
    /// The holder or the creator hands an investigator to another member on
    /// the campaign page:
    /// [`CampaignPage::hand_over`](campaign_page::CampaignPage::hand_over).
    HandOver {
        /// The investigator's card code.
        investigator: CardCode,
        /// The member who holds them from now on.
        to: AccountId,
    },
    /// Leave the campaign from its page:
    /// [`CampaignPage::leave`](campaign_page::CampaignPage::leave). Every
    /// socket of the sender's to the campaign is then closed with
    /// [`CLOSE_NO_LONGER_A_MEMBER`].
    LeaveCampaign,
    /// The creator removes a member from the campaign on its page:
    /// [`CampaignPage::remove_member`](campaign_page::CampaignPage::remove_member).
    /// Every socket of the removed account's to the campaign is then closed
    /// with [`CLOSE_NO_LONGER_A_MEMBER`].
    RemoveMember {
        /// The member removed.
        member: AccountId,
    },
    /// The creator hands the creator's role to another member on the
    /// campaign page:
    /// [`CampaignPage::hand_over_creator`](campaign_page::CampaignPage::hand_over_creator).
    HandOverCreator {
        /// The member who is the creator from now on.
        to: AccountId,
    },
    /// Start the next scenario from the campaign page:
    /// [`CampaignPage::start`](campaign_page::CampaignPage::start). Every
    /// connected member is then sent a `Hello`.
    Start,
    /// The creator ends the campaign, which they confirmed:
    /// [`CampaignPage::end_campaign`](campaign_page::CampaignPage::end_campaign).
    /// Every connected member is then sent the ended page.
    EndCampaign,
    /// Leave the lobby: [`Lobby::leave`](lobby::Lobby::leave). Every socket
    /// of the sender's to the game is then closed with
    /// [`CLOSE_NO_LONGER_A_MEMBER`].
    Leave,
    /// The creator removes a member from the lobby:
    /// [`Lobby::remove`](lobby::Lobby::remove). Every socket of the removed
    /// account's to the game is then closed with
    /// [`CLOSE_NO_LONGER_A_MEMBER`].
    Remove {
        /// The member removed.
        member: AccountId,
    },
    /// Reassign an investigator in a started game:
    /// [`LiveGame::reassign`](live::LiveGame::reassign). Every connection is
    /// then sent [`ServerMessage::Assigned`].
    Reassign {
        /// The investigator who changes hands.
        investigator: InvestigatorId,
        /// The member who holds them from now on.
        to: AccountId,
    },
    /// The creator abandons the campaign's unfinished game, which they
    /// confirmed, whether or not the server's build can resume it: the game
    /// is deleted and the campaign goes back to its campaign page. Every
    /// connection is then sent [`ServerMessage::GameAbandoned`] and the
    /// [`ServerMessage::CampaignPage`].
    AbandonGame,
}

/// A message sent from the server to a client. Externally tagged for
/// the same reason as [`ClientMessage`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerMessage {
    /// The full render baseline, sent on connect/reconnect. Carries the
    /// current state and the outcome of the most recent apply (including
    /// any pending [`AwaitingInput`](EngineOutcome::AwaitingInput)).
    Hello {
        /// The server's [`build_id`]. A client compiled from another build
        /// reads this field alone, before parsing anything else, and shows the
        /// version-mismatch overlay instead: the rest of the frame may not
        /// deserialize for it. So the `"hello"` tag and this `"build"` key
        /// keep their names in every build.
        build: String,
        /// The account this connection is signed in as.
        you: AccountId,
        /// The account that created the game.
        creator: AccountId,
        /// Every member of the game, with the name it is shown by, in the
        /// order they joined. [`ServerMessage::Members`] replaces it.
        members: Vec<Member>,
        /// Which account holds each investigator: the client offers a prompt,
        /// and a Pass, only for the investigators `you` holds.
        assigned: Assignment,
        /// The accounts with a live connection to the game when this was
        /// sent, `you` included. [`ServerMessage::Presence`] replaces it.
        online: BTreeSet<AccountId>,
        /// The log position of the prompt the game awaits: what a submit
        /// answering it sends back.
        prompt: LogPosition,
        /// Current derived game state. Boxed to keep the enum (and the
        /// per-game broadcast ring buffer) small — `GameState` dwarfs
        /// the other variants.
        state: Box<GameState>,
        /// Outcome of the most recent apply.
        outcome: EngineOutcome,
        /// The whole **event log**: Start's batch (the opening draws,
        /// shuffles and weakness set-aside), then one batch per applied
        /// answer, each under its header. The client installs it in place of
        /// the log it held, so a reconnect, a reload or a second tab shows
        /// the log a connection that saw every `Applied` shows.
        log: Vec<LogBatch>,
        /// The campaign the game is played in, as Start left it: what the
        /// campaign log drawer shows beside the game's own campaign record.
        /// It doesn't change while the game is played, so no later message of
        /// the game's carries it.
        campaign: HelloCampaign,
    },
    /// The whole lobby: the first message on a socket to a campaign still in
    /// its lobby, and sent again to every connection after each change to it.
    Lobby {
        /// The server's [`build_id`], read first as `Hello`'s is: the
        /// `"lobby"` tag and this `"build"` key keep their names in every
        /// build.
        build: String,
        /// The account this connection is signed in as.
        you: AccountId,
        /// The lobby as every member sees it.
        view: LobbyView,
        /// Whether opening this connection is what made `you` a member. Set
        /// only on the first `Lobby` sent to that connection.
        joined: bool,
    },
    /// Sent only to the connection whose lobby command was refused, never
    /// broadcast to the room. The lobby is unchanged.
    LobbyRefused {
        /// Why it was refused.
        reason: LobbyRefusal,
    },
    /// The whole campaign page: the first message on a socket to a campaign
    /// between Begin campaign and Start, or whose current game this build
    /// can't resume, and sent again to every connection on Begin campaign,
    /// after each change to the page, once a game is abandoned, and straight
    /// after the final board once one finishes.
    CampaignPage {
        /// The server's [`build_id`], read first as `Hello`'s is: the
        /// `"campaign_page"` tag and this `"build"` key keep their names in
        /// every build.
        build: String,
        /// The account this connection is signed in as.
        you: AccountId,
        /// The page as every member sees it.
        view: CampaignPageView,
        /// Whether opening this connection is what made `you` a member. Set
        /// only on the first `CampaignPage` sent to that connection.
        joined: bool,
    },
    /// Sent only to the connection whose campaign page command was refused,
    /// never broadcast to the room. The page is unchanged.
    CampaignPageRefused {
        /// Why it was refused.
        reason: CampaignPageRefusal,
    },
    /// The answer to a [`ClientMessage::CheckDeckUpdate`] or a
    /// [`ClientMessage::ConfirmDeckUpdate`], sent only to the connection that
    /// sent it, their refusals included.
    DeckUpdate {
        /// The check answered, or whose confirm is.
        check: CheckNumber,
        /// What it came to.
        answer: UpdateAnswer,
    },
    /// Broadcast to every connection of a game after an accepted action.
    Applied(Applied),
    /// Broadcast to every connection of a started game when an account opens
    /// its link for the first time: every member, in the order they joined,
    /// the newcomer last. It replaces the members the `Hello` named.
    Members(Vec<Member>),
    /// Broadcast to every connection of a started game after a reassignment:
    /// who did it, which investigator changed hands, and the whole assignment
    /// it left, which replaces the one the client had.
    Assigned {
        /// The account that reassigned the investigator.
        by: AccountId,
        /// The investigator who changed hands.
        investigator: InvestigatorId,
        /// Which account holds each investigator now.
        assigned: Assignment,
    },
    /// Broadcast to every connection of a started game when an account comes
    /// online or goes offline: every account with a live connection to the
    /// game. It replaces the set the client had.
    Presence(BTreeSet<AccountId>),
    /// Broadcast to every connection of a campaign when its creator abandons
    /// its unfinished game, before the [`ServerMessage::CampaignPage`] it is
    /// back on.
    GameAbandoned {
        /// The account that abandoned it.
        by: AccountId,
        /// The scenario the game played, which the campaign plays next.
        scenario_id: ScenarioId,
    },
    /// Sent only to the connection whose [`ClientMessage::AbandonGame`] was
    /// refused, never broadcast to the room. The game is unchanged.
    AbandonRefused {
        /// Why it was refused.
        reason: AbandonRefusal,
    },
    /// Sent only to the submitting client when its submit, or its
    /// reassignment, is refused.
    Rejected(Refusal),
    /// Sent only to the client whose [`ClientMessage::Ping`] it answers, never
    /// broadcast to the room.
    Pong,
}

/// A place in a game's action log: the position the next answer will occupy,
/// which names the prompt the game is waiting on.
///
/// Every prompt a client is shown carries one, and a submit sends it back, so
/// an answer meant for an earlier prompt is refused rather than resolving the
/// current one. Transparent over the log's `i64` row position, so it
/// serialises as a bare JSON number. The default is the first position, the
/// one a game with no answers awaits.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct LogPosition(pub i64);

impl LogPosition {
    /// The position after this one: where the answer after an answer at this
    /// position goes.
    #[must_use]
    pub fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

impl fmt::Display for LogPosition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// The body of [`ServerMessage::Applied`]: one accepted answer, and the game
/// it left.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Applied {
    /// The log position the answer occupies.
    pub answered: LogPosition,
    /// The investigator who answered.
    pub by: InvestigatorId,
    /// What they answered, as the action log recorded it: each picked
    /// option's label, target and investigator, so every connection can say
    /// what was decided rather than what it last clicked.
    pub response: LoggedResponse,
    /// What they answered, as the event log heads the batch: decided on the
    /// server from the state and prompt before the answer, which a client
    /// need not hold ([`Answered::of`]).
    pub what: Answered,
    /// The log position of the prompt the game now awaits, the one after
    /// [`answered`](Self::answered).
    pub prompt: LogPosition,
    /// The authoritative game state after the action resolved.
    /// Boxed for the same reason as [`Hello`](ServerMessage::Hello)'s
    /// `state`: `GameState` dwarfs the other variants. The client
    /// renders this snapshot directly (events are for log/animation,
    /// not state reconstruction). Events are notifications, not a
    /// complete delta, so a client can't fold them into the state:
    /// [`Event::CardsDrawn`] says how many cards were drawn, not which.
    pub state: Box<GameState>,
    /// Events emitted by the action's resolution.
    pub events: Vec<Event>,
    /// Outcome of the apply.
    pub outcome: EngineOutcome,
}

/// Why a submit was refused: the body of [`ServerMessage::Rejected`]. Each
/// variant tells a client how to react.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// It answered an earlier log position than the prompt the game awaits.
    /// The client stays quiet: it already has the newer state, or it is on
    /// its way.
    StalePrompt,
    /// It answered for an investigator the submitting account doesn't hold.
    /// A client offers only its own investigators' prompts, so this is a
    /// client bug.
    NotYours,
    /// The engine rejected the answer, for this reason, which the client
    /// shows the player.
    Engine(String),
    /// The frame didn't parse as a [`ClientMessage`]: a client bug.
    Malformed,
    /// No game is being played, so there is no prompt to answer: the answer
    /// crossed the abandon of its game, or else a client bug.
    NotStarted,
    /// The engine accepted the answer, or the reassignment was allowed, but
    /// the store couldn't save it. Nothing changed, and the player may try
    /// again. The server logs the cause; none of it crosses the wire.
    Failed,
    /// The engine accepted the answer but the action log can't record it.
    /// Nothing changed. It is a bug, not a transient failure: retrying fails
    /// the same way.
    Unrecordable,
    /// The engine panicked applying the answer. Nothing changed. It is a bug,
    /// not a transient failure: retrying the same answer panics the same way.
    /// The server logs the panic's message; none of it crosses the wire.
    Panicked,
    /// A [`ClientMessage::Reassign`] was refused, for this reason. A client
    /// offers only the reassignments its account may make, so this is a
    /// client bug.
    Reassign(ReassignRefusal),
}

/// Why [`LiveGame::reassign`](live::LiveGame::reassign) refused a
/// reassignment: the body of a [`Refusal::Reassign`]. The assignment is
/// unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum ReassignRefusal {
    /// The account asking isn't a member of the campaign: most likely it was
    /// removed while its reassignment waited.
    #[error("only a member of this campaign may reassign its investigators")]
    SenderNotAMember,
    /// The game has no prompt waiting, as a finished game hasn't.
    #[error("the game has no prompt waiting")]
    NoPrompt,
    /// No investigator with that id is seated.
    #[error("no such investigator is seated")]
    UnknownInvestigator,
    /// The account is neither the creator nor the investigator's holder.
    #[error("only the creator or the investigator's holder may reassign them")]
    NotHolder,
    /// The account it would go to isn't a member of the game.
    #[error("that account isn't a member of this game")]
    NotAMember,
    /// The account it would go to holds the investigator already.
    #[error("that account holds the investigator already")]
    AlreadyHolds,
}

impl ReassignRefusal {
    /// Which kind of refusal this is: a finished game's reassignment is
    /// nobody's, as is one by an account that neither created the campaign
    /// nor holds the investigator.
    #[must_use]
    pub fn kind(&self) -> RefusalKind {
        match self {
            Self::SenderNotAMember | Self::NoPrompt | Self::NotHolder => RefusalKind::NotYours,
            Self::UnknownInvestigator | Self::NotAMember | Self::AlreadyHolds => {
                RefusalKind::NotNow
            }
        }
    }
}

/// Why a [`ClientMessage::AbandonGame`] was refused: the body of
/// [`ServerMessage::AbandonRefused`]. Nothing was deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AbandonRefusal {
    /// The account asking isn't a member of the campaign.
    SenderNotAMember,
    /// Only the campaign's creator abandons its game.
    NotCreator,
    /// The campaign has no unfinished game: it finished, or was abandoned
    /// already, or none has started.
    NoUnfinishedGame,
    /// The server's build can't read the campaign page the campaign would go
    /// back to, so abandoning would delete the game and leave the campaign
    /// stuck.
    CampaignUnreadable,
    /// It couldn't be stored. The creator may try again. The server logs the
    /// cause; none of it crosses the wire.
    Failed,
}

impl AbandonRefusal {
    /// Which kind of refusal this is: abandoning is only the creator's, and
    /// the rest turns on how the campaign stands.
    #[must_use]
    pub fn kind(self) -> RefusalKind {
        match self {
            Self::SenderNotAMember | Self::NotCreator => RefusalKind::NotYours,
            Self::NoUnfinishedGame | Self::CampaignUnreadable | Self::Failed => RefusalKind::NotNow,
        }
    }
}

/// Stable identifier for a persisted game: one play of one scenario, made at
/// Start under its campaign.
///
/// Lives here (not in `game-core`) because it is a host/transport concept, not
/// a kernel domain id like `ScenarioId`. Transparent over `String` —
/// serializes as a bare JSON string and binds to a `SQLite` TEXT column. Id
/// *minting* (`random_game_id`) lives server-side to keep `uuid` out of this
/// wasm-safe crate.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GameId(String);

impl GameId {
    /// Wrap an existing id string.
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }
    /// Borrow the underlying string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for GameId {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

/// Stable identifier for a campaign, which its link names.
///
/// Part of the client/server contract: returned by `POST /campaigns`, and used
/// in the campaign's page `/campaigns/{campaign_id}` and its WebSocket path
/// `/ws/{campaign_id}`. A type of its own, not a [`GameId`]: a campaign's
/// games each have their own id, made at Start. Transparent over `String`, as
/// [`GameId`] is, and minted server-side for the same reason.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CampaignId(String);

impl CampaignId {
    /// Wrap an existing id string.
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }
    /// Borrow the underlying string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for CampaignId {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

/// An account's stable id: its allowlist entry's primary key, never reused.
///
/// Part of the client/server contract: `GET /auth/me` reports it, and the dev
/// picker's form posts it. Transparent over `i64`, so it serialises as a bare
/// JSON number. Lives here rather than in `server` for the same reason as
/// [`CampaignId`]: the client reads it too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AccountId(pub i64);

impl fmt::Display for AccountId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Which account holds each investigator in a game: the account that answers
/// for them.
///
/// A live game is built with one, and refuses an answer from any account but
/// the investigator's holder, so an account holding no investigator is a
/// viewer. It is not stored: it is built from the game's campaign, whose
/// investigators each store their holder (ADR 0026). Serialises as a JSON object from investigator id to account id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Assignment(BTreeMap<InvestigatorId, AccountId>);

impl Assignment {
    /// Every investigator in `investigators` held by `account`.
    pub fn all_to(
        account: AccountId,
        investigators: impl IntoIterator<Item = InvestigatorId>,
    ) -> Self {
        investigators
            .into_iter()
            .map(|investigator| (investigator, account))
            .collect()
    }

    /// Each seated investigator held by the account at its roster position in
    /// `accounts`. Seating gives the roster's first entry `InvestigatorId(1)`,
    /// its second `InvestigatorId(2)`, and so on, so `accounts` lists each
    /// roster entry's holder in roster order.
    #[must_use]
    pub fn in_seating_order(accounts: impl IntoIterator<Item = AccountId>) -> Self {
        (1..)
            .zip(accounts)
            .map(|(id, account)| (InvestigatorId(id), account))
            .collect()
    }

    /// Each investigator with the account holding it, in investigator order.
    pub fn iter(&self) -> impl Iterator<Item = (InvestigatorId, AccountId)> + '_ {
        self.0
            .iter()
            .map(|(investigator, account)| (*investigator, *account))
    }

    /// Whether no investigator has a holder.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The account holding `investigator`, if any does.
    #[must_use]
    pub fn holder(&self, investigator: InvestigatorId) -> Option<AccountId> {
        self.0.get(&investigator).copied()
    }

    /// Whether `account` holds `investigator`.
    #[must_use]
    pub fn holds(&self, account: AccountId, investigator: InvestigatorId) -> bool {
        self.holder(investigator) == Some(account)
    }
}

impl FromIterator<(InvestigatorId, AccountId)> for Assignment {
    fn from_iter<I: IntoIterator<Item = (InvestigatorId, AccountId)>>(iter: I) -> Self {
        Self(iter.into_iter().collect())
    }
}

/// Body of `POST /campaigns`: the campaign is created in its lobby, with
/// nothing seated until Start.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateCampaignRequest {
    /// Which campaign to play: the id of one of the campaigns the server
    /// knows, such as `"night-of-the-zealot"`.
    pub campaign: String,
}

/// Response to a successful `POST /campaigns`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateCampaignResponse {
    /// The newly created campaign's id.
    pub campaign_id: CampaignId,
}

/// One campaign in the body of `GET /campaigns`, the "Your campaigns" listing.
///
/// A campaign the signed-in account is a member of, as its lobby or its
/// current game. It is structured, with no prose: the client words and
/// groups it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignEntry {
    /// The campaign's id, which its link names.
    pub campaign_id: CampaignId,
    /// The scenario it plays, or plays next.
    pub scenario_id: ScenarioId,
    /// The account that created it.
    pub creator: AccountId,
    /// Its investigators in seating order, each with its holder: in a lobby,
    /// its picks in the order they were taken.
    pub investigators: Vec<EntryInvestigator>,
    /// The display name of every account the entry mentions: its creator and
    /// each investigator's holder, once each.
    pub names: Vec<Member>,
    /// When the game last moved, in unix millis.
    pub last_activity: i64,
    /// Where the game stands.
    pub state: CampaignEntryState,
}

impl CampaignEntry {
    /// The entry for the lobby `view` of the campaign `campaign_id`, created
    /// at `created_at` (unix millis): its picks are its investigators, none
    /// leading yet, and nothing has happened in it since it was created.
    #[must_use]
    pub fn of_lobby(campaign_id: CampaignId, view: &LobbyView, created_at: i64) -> Self {
        let investigators: Vec<EntryInvestigator> = view
            .picks
            .iter()
            .map(|pick| EntryInvestigator {
                investigator: pick.investigator.clone(),
                holder: Some(pick.account),
                lead: false,
            })
            .collect();
        let names = mentioned_names(&view.membership, &investigators, &[]);
        Self {
            campaign_id,
            scenario_id: view.scenario_id.clone(),
            creator: view.membership.creator,
            investigators,
            names,
            last_activity: created_at,
            state: CampaignEntryState::Lobby,
        }
    }

    /// The entry for the campaign page `view` of the campaign `campaign_id`,
    /// created at `created_at` (unix millis): its investigators in seating
    /// order, and its next scenario, or that it has ended. No game has moved
    /// since it was created.
    #[must_use]
    pub fn of_campaign_page(
        campaign_id: CampaignId,
        view: &CampaignPageView,
        created_at: i64,
    ) -> Self {
        let investigators: Vec<EntryInvestigator> = view
            .investigators
            .iter()
            .map(|seated| EntryInvestigator {
                investigator: seated.investigator.clone(),
                holder: Some(seated.holder),
                lead: view.lead.as_ref() == Some(&seated.investigator),
            })
            .collect();
        let names = mentioned_names(&view.membership, &investigators, &[]);
        Self {
            campaign_id,
            scenario_id: view.scenario_id.clone(),
            creator: view.membership.creator,
            investigators,
            names,
            last_activity: created_at,
            state: if view.ended {
                CampaignEntryState::Ended
            } else {
                CampaignEntryState::CampaignPage
            },
        }
    }

    /// The entry `account` is shown for the started game `listed`, loaded as
    /// `live`: its seated investigators in seating order, and its
    /// [`LiveSummary`] for `account`.
    #[must_use]
    pub fn of_live(listed: ListedCampaign, live: &LiveGame, account: AccountId) -> Self {
        let state = live.state();
        let lead = engine::the_lead_or_last(state);
        let investigators: Vec<EntryInvestigator> = state
            .seating
            .iter()
            .filter_map(|id| {
                let investigator = state.investigators.get(id)?;
                Some(EntryInvestigator {
                    investigator: investigator.investigator_card.code.clone(),
                    // Start gives every seat a holder.
                    holder: live.assignment().holder(*id),
                    lead: lead == Some(*id),
                })
            })
            .collect();
        let summary = live.summary_for(account);
        let names = mentioned_names(&listed.membership, &investigators, &summary.waiting_for());
        Self {
            campaign_id: listed.campaign_id,
            scenario_id: listed.scenario_id,
            creator: listed.membership.creator,
            investigators,
            names,
            last_activity: listed.last_activity,
            state: CampaignEntryState::Live(summary),
        }
    }

    /// The entry for the started game `listed`, which this build can't
    /// replay, with its `investigators` as its stored rows give them and why
    /// it stopped.
    #[must_use]
    pub fn of_unresumable(
        listed: ListedCampaign,
        investigators: Vec<EntryInvestigator>,
        summary: UnresumableSummary,
    ) -> Self {
        let names = mentioned_names(&listed.membership, &investigators, &[]);
        Self {
            campaign_id: listed.campaign_id,
            scenario_id: listed.scenario_id,
            creator: listed.membership.creator,
            investigators,
            names,
            last_activity: listed.last_activity,
            state: CampaignEntryState::Unresumable(summary),
        }
    }

    /// The display name of `account`, if the entry mentions it.
    #[must_use]
    pub fn name(&self, account: AccountId) -> Option<&str> {
        self.names
            .iter()
            .find(|member| member.account == account)
            .map(|member| member.display_name.as_str())
    }
}

/// A campaign whose game has started, as "Your campaigns" reads it from its
/// stored rows before loading the game: what its [`CampaignEntry`] carries
/// whether the game loads or is unresumable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedCampaign {
    /// The id of the game's campaign, which its link names.
    pub campaign_id: CampaignId,
    /// The scenario it plays.
    pub scenario_id: ScenarioId,
    /// Its campaign's creator and members, each with its display name.
    pub membership: Membership,
    /// When the game last moved, in unix millis.
    pub last_activity: i64,
}

/// One investigator of a [`CampaignEntry`]: in a lobby, a pick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryInvestigator {
    /// The investigator's card code.
    pub investigator: CardCode,
    /// The account holding it: in a lobby, the member who picked it. `None`
    /// for an investigator an unresumable game's stored roster seats that its
    /// campaign has none of.
    pub holder: Option<AccountId>,
    /// Whether it leads, or led last once nobody is left in the game.
    pub lead: bool,
}

/// Where a [`CampaignEntry`]'s game stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CampaignEntryState {
    /// In its lobby, waiting for its creator to press Begin campaign.
    Lobby,
    /// On its campaign page, between Begin campaign and Start: its next
    /// scenario is the entry's.
    CampaignPage,
    /// Ended, by its players or because nobody at all can play it: it takes
    /// no command.
    Ended,
    /// Started, and loaded by this build: who it waits on, summarised for the
    /// account listing it.
    Live(LiveSummary),
    /// Started, and this build can't replay it: an unresumable game.
    Unresumable(UnresumableSummary),
}

/// Where an unresumable game stopped and why, and the two builds involved: a
/// rollback to the build it started on resumes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnresumableSummary {
    /// Why it no longer loads.
    pub reason: UnresumableCause,
    /// How many answers its log holds.
    pub logged_answers: u32,
    /// The build the game was created on, or `None` for a campaign this
    /// build can't read, which stores no build.
    pub created_build: Option<String>,
    /// The build the server runs now.
    pub server_build: String,
}

/// Why an unresumable game no longer loads: one variant for each of the
/// server's checks, in the order they run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnresumableCause {
    /// It was stored in a format version this build doesn't load.
    Version,
    /// It no longer starts from its stored inputs, for this reason.
    Start(String),
    /// Start or the scenario's setup runs, but now decides something different
    /// from what it decided when the game was played.
    Fingerprint,
    /// A logged answer no longer replays.
    Replay {
        /// Zero-based position of that answer in the log.
        seq: u32,
        /// The check it fails.
        cause: ReplayCause,
    },
}

/// Which replay check a logged answer fails: the wire form of a
/// [`ReplayFailure`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplayCause {
    /// The engine now asks a different prompt, or none.
    PromptChanged,
    /// The logged pick, labelled `label`, matches `matches` of the prompt's
    /// options where it matched one.
    OptionNotFound {
        /// The logged option's label.
        label: String,
        /// How many of the prompt's options it matches: none, or several.
        matches: usize,
    },
    /// The engine rejects the answer.
    Rejected,
    /// The engine panics applying the answer: this build crashes on it. The
    /// panic's message stays in the server log.
    Panicked,
    /// The answer drew from the RNG a different number of times.
    Draws,
}

impl From<&ReplayFailure> for ReplayCause {
    fn from(failure: &ReplayFailure) -> Self {
        match failure {
            ReplayFailure::PromptChanged { .. } => Self::PromptChanged,
            ReplayFailure::OptionNotFound { option, matches } => Self::OptionNotFound {
                label: option.label.clone(),
                matches: *matches,
            },
            ReplayFailure::Rejected(_) => Self::Rejected,
            ReplayFailure::Panicked(_) => Self::Panicked,
            ReplayFailure::Draws { .. } => Self::Draws,
        }
    }
}

/// The display name of every account an entry mentions, each once, from
/// `members`: its creator, each investigator's holder, then each account
/// in `also`.
fn mentioned_names(
    membership: &Membership,
    investigators: &[EntryInvestigator],
    also: &[AccountId],
) -> Vec<Member> {
    let mut mentioned = Vec::new();
    let holders = investigators
        .iter()
        .filter_map(|investigator| investigator.holder);
    for account in iter::once(membership.creator)
        .chain(holders)
        .chain(also.iter().copied())
    {
        if !mentioned.contains(&account) {
            mentioned.push(account);
        }
    }
    mentioned
        .into_iter()
        .filter_map(|account| {
            membership
                .members
                .iter()
                .find(|member| member.account == account)
        })
        .cloned()
        .collect()
}

/// The close code ending a game's WebSocket whose upgrade had no valid session.
///
/// It is from the private range: RFC 6455 §7.4.2, *"Status codes in the
/// range 4000-4999 are reserved for private use."* The server upgrades and
/// then closes, rather than refusing the upgrade, because a refused upgrade
/// reaches script only as close code 1006 (WHATWG `WebSockets`: *"the
/// WebSocket connection close code would be 1006"*), which a client can't
/// tell from a network drop.
pub const CLOSE_UNAUTHENTICATED: u16 = 4401;

/// The close code ending a game's WebSocket when the server has no game with
/// that id.
///
/// This is the only ending that means a dead link: a client leaves the game's
/// address on this code and on no other. Every other close, before or after
/// `Hello`, may be a server restarting or a network drop, and is retried.
pub const CLOSE_GAME_NOT_FOUND: u16 = 4404;

/// The close code ending a campaign's WebSocket when this server's build can't
/// read the campaign, whether or not it could resume its game.
///
/// It fails the same way on every attempt until the build changes, so a
/// client stops retrying. The campaign's link still names it, and a rollback
/// can bring it back. A campaign that reads, but whose game can't be resumed,
/// isn't closed: its page carries
/// [`unresumable`](campaign_page::CampaignPageView::unresumable).
pub const CLOSE_UNRESUMABLE: u16 = 4410;

/// The close code ending every WebSocket an account has open to a game it is no
/// longer a member of: it left the lobby, or the creator removed it.
///
/// It is not retried: a reconnect would make the account a member again,
/// since opening a campaign's link is what makes one. A client goes to "Your
/// campaigns" instead, saying why.
pub const CLOSE_NO_LONGER_A_MEMBER: u16 = 4403;

/// The close code ending every WebSocket open to a campaign its creator
/// deleted.
///
/// It is not retried: the campaign is gone, and a reconnect would be closed with
/// [`CLOSE_GAME_NOT_FOUND`]. A client goes to "Your campaigns" instead, saying
/// why.
pub const CLOSE_CAMPAIGN_DELETED: u16 = 4411;

/// The close code every open WebSocket gets when the server shuts down for a
/// restart: 1012, the standard "Service Restart" code.
///
/// The server is expected back, so a client stays on the game and retries
/// with backoff, saying the server is restarting until the next `Hello` or
/// `Lobby`.
pub const CLOSE_SERVER_RESTARTING: u16 = 1012;

// Liveness. Any frame proves a connection is alive, in both directions: every
// inbound frame resets the receiving end's silence timer, not only a `Pong` or
// a `Ping`, so a busy connection is never mistaken for a dead one.

/// How often a client sends [`ClientMessage::Ping`].
pub const PING_INTERVAL: Duration = Duration::from_secs(10);

/// How long a client waits with no frame from the server before it drops the
/// socket and reconnects: two missed [`PING_INTERVAL`]s.
pub const CLIENT_SILENCE_TIMEOUT: Duration = Duration::from_secs(20);

/// How long the server waits with no frame from a client before it closes the
/// socket with 1001 (Going Away): three missed [`PING_INTERVAL`]s.
pub const SERVER_SILENCE_TIMEOUT: Duration = Duration::from_secs(30);

/// The query parameter on a [`SignInMethod`]'s link naming the page, path
/// and query, to go to once the sign-in succeeds. The server lands on `/`
/// for anything that isn't a path on its own site.
pub const RETURN_TO_PARAM: &str = "return_to";

/// Body of `GET /auth/me`'s `200`: the account the request's session signs
/// in as.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedIn {
    /// The account's stable id.
    pub account_id: AccountId,
    /// The name the host set for it, shown at the table.
    pub display_name: String,
}

/// Body of `GET /auth/me`'s `401`: the ways to sign in that this server
/// offers. Empty when it offers none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInRequired {
    /// Each available sign-in method.
    pub methods: Vec<SignInMethod>,
}

/// One way to sign in: the label a sign-in screen shows, and the URL it
/// sends the browser to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInMethod {
    /// What the sign-in screen calls it.
    pub label: String,
    /// Where the browser goes to sign in this way, a same-origin path.
    pub url: String,
}

#[cfg(test)]
mod id_tests {
    use super::*;

    #[test]
    fn serializes_as_a_bare_string() {
        let id = GameId::new("abc");
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"abc\"");
        let back: GameId = serde_json::from_str("\"abc\"").unwrap();
        assert_eq!(back, id);
    }

    #[test]
    fn a_campaign_id_serializes_as_a_bare_string() {
        let id = CampaignId::new("abc");
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"abc\"");
        let back: CampaignId = serde_json::from_str("\"abc\"").unwrap();
        assert_eq!(back, id);
    }

    #[test]
    fn an_account_id_serializes_as_a_bare_number() {
        let id = AccountId(7);
        assert_eq!(serde_json::to_string(&id).unwrap(), "7");
        let back: AccountId = serde_json::from_str("7").unwrap();
        assert_eq!(back, id);
    }
}

#[cfg(test)]
mod tests {
    use cards::impls::{lita_chantler, roland_banks};
    use cards::night_of_the_zealot_log::GHOUL_PRIEST_ALIVE;
    use game_core::scenario::ScenarioEnding;
    use game_core::state::{CampaignLog, GameStateBuilder, InvestigatorFate, InvestigatorRecord};
    use game_core::test_support;

    use super::*;
    use crate::campaign_so_far::{CampaignSoFar, InvestigatorSoFar};
    use crate::event_log::{BatchHeader, MultiPick};
    use crate::fixtures;

    #[test]
    fn hello_round_trips_through_json() {
        let state = GameStateBuilder::new()
            .with_seat(test_support::seat(1))
            .build();
        let log = vec![
            LogBatch {
                header: BatchHeader::Start,
                events: vec![Event::ScenarioStarted],
            },
            LogBatch {
                header: BatchHeader::Answer {
                    by: InvestigatorId(1),
                    what: Answered::Confirm,
                },
                events: Vec::new(),
            },
        ];
        let assigned = Assignment::all_to(AccountId(7), [InvestigatorId(1)]);
        let members = vec![
            Member {
                account: AccountId(7),
                display_name: "Tal".to_string(),
            },
            Member {
                account: AccountId(8),
                display_name: "Sam".to_string(),
            },
        ];
        let campaign = HelloCampaign::Unreadable {
            campaign: fixtures::CAMPAIGN.to_string(),
        };
        let msg = ServerMessage::Hello {
            build: "a1b2c3".to_string(),
            you: AccountId(8),
            creator: AccountId(7),
            members: members.clone(),
            assigned: assigned.clone(),
            online: BTreeSet::from([AccountId(7)]),
            prompt: LogPosition(0),
            state: Box::new(state.clone()),
            outcome: EngineOutcome::Done,
            log: log.clone(),
            campaign: campaign.clone(),
        };

        let json = serde_json::to_string(&msg).expect("serialize");
        let back: ServerMessage = serde_json::from_str(&json).expect("deserialize");

        match back {
            ServerMessage::Hello {
                build,
                you,
                creator,
                members: m,
                assigned: a,
                online,
                state: s,
                log: l,
                campaign: back_campaign,
                ..
            } => {
                assert_eq!(build, "a1b2c3");
                assert_eq!(you, AccountId(8));
                assert_eq!(creator, AccountId(7));
                assert_eq!(m, members, "the members round-trip through JSON");
                assert_eq!(a, assigned, "the assignment round-trips through JSON");
                assert_eq!(
                    online,
                    BTreeSet::from([AccountId(7)]),
                    "the online set round-trips through JSON"
                );
                assert_eq!(*s, state);
                assert_eq!(l, log, "the event log round-trips through JSON");
                assert_eq!(
                    back_campaign, campaign,
                    "the campaign round-trips through JSON"
                );
            }
            other => panic!("expected Hello, got {other:?}"),
        }
    }

    #[test]
    fn applied_round_trips_through_json() {
        let state = GameStateBuilder::new()
            .with_seat(test_support::seat(1))
            .build();
        let mulligan = Answered::PickMultiple {
            picking: MultiPick::Mulligan,
            labels: vec!["Guts".into()],
            hidden: true,
        };
        let msg = ServerMessage::Applied(Applied {
            answered: LogPosition(0),
            by: InvestigatorId(1),
            response: LoggedResponse::Confirm,
            what: mulligan.clone(),
            prompt: LogPosition(1),
            state: Box::new(state.clone()),
            events: Vec::new(),
            outcome: EngineOutcome::Done,
        });

        let json = serde_json::to_string(&msg).expect("serialize");
        let back: ServerMessage = serde_json::from_str(&json).expect("deserialize");

        match back {
            ServerMessage::Applied(Applied {
                by,
                response,
                what,
                state: s,
                ..
            }) => {
                assert_eq!(*s, state);
                assert_eq!(by, InvestigatorId(1));
                assert_eq!(response, LoggedResponse::Confirm);
                assert_eq!(what, mulligan, "the header round-trips through JSON");
            }
            other => panic!("expected Applied, got {other:?}"),
        }
    }

    #[test]
    fn applied_round_trips_awaiting_input_option_target() {
        let state = GameStateBuilder::new()
            .with_seat(test_support::seat(1))
            .build();
        // The fixture's options are un-anchored; this proves the
        // ChoiceOption.target field survives the ServerMessage envelope
        // (game-core covers an anchored value directly).
        let outcome = test_support::awaiting_pick_single_input("Choose an action");
        let msg = ServerMessage::Applied(Applied {
            answered: LogPosition(0),
            by: InvestigatorId(1),
            response: LoggedResponse::Skip,
            what: Answered::Pass,
            prompt: LogPosition(1),
            state: Box::new(state),
            events: Vec::new(),
            outcome,
        });

        let json = serde_json::to_string(&msg).expect("serialize");
        let back: ServerMessage = serde_json::from_str(&json).expect("deserialize");

        let ServerMessage::Applied(Applied { outcome, .. }) = back else {
            panic!("expected Applied, got {back:?}");
        };
        let EngineOutcome::AwaitingInput { request, .. } = outcome else {
            panic!("expected AwaitingInput outcome");
        };
        assert!(
            request.options.iter().all(|o| o.target.is_none()),
            "option targets survive the envelope"
        );
    }

    #[test]
    fn a_create_request_is_the_campaign_alone() {
        let req = CreateCampaignRequest {
            campaign: fixtures::CAMPAIGN.to_string(),
        };
        let json = serde_json::to_string(&req).expect("serialize");
        assert_eq!(
            json, r#"{"campaign":"night-of-the-zealot"}"#,
            "the campaign is a bare string on the wire"
        );
        let back: CreateCampaignRequest = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.campaign, "night-of-the-zealot");
    }

    #[test]
    fn a_lobby_round_trips_through_json_under_its_stable_tag() {
        let view = lobby::Lobby::new(
            fixtures::CAMPAIGN.to_string(),
            ScenarioId::new("the-gathering"),
            fixtures::membership(AccountId(1), &[(AccountId(1), "Tal")]),
        )
        .view();
        let msg = ServerMessage::Lobby {
            build: "a1b2c3".to_string(),
            you: AccountId(2),
            view: view.clone(),
            joined: true,
        };

        let json = serde_json::to_string(&msg).expect("serialize");
        assert!(
            json.starts_with(r#"{"lobby":{"build":"a1b2c3""#),
            "the tag and the build key a client of any build reads: {json}"
        );
        assert!(
            json.contains(r#""creator":1,"members":[{"account":1,"display_name":"Tal"}]"#),
            "the membership sits flat beside the view's own fields: {json}"
        );
        let back: ServerMessage = serde_json::from_str(&json).expect("deserialize");
        let ServerMessage::Lobby {
            you,
            view: v,
            joined,
            ..
        } = back
        else {
            panic!("expected Lobby, got {back:?}");
        };
        assert_eq!((you, v, joined), (AccountId(2), view, true));
    }

    #[test]
    fn a_campaign_page_round_trips_through_json_under_its_stable_tag() {
        let view = CampaignPageView {
            so_far: CampaignSoFar {
                campaign: fixtures::CAMPAIGN.to_string(),
                finished: vec![scenario_result::WhatHappened {
                    scenario: ScenarioId::new("the-gathering"),
                    ending: ScenarioEnding::NoResolution,
                    notes: Vec::new(),
                    crossed_out: vec![GHOUL_PRIEST_ALIVE],
                    lists: Vec::new(),
                    investigators: vec![scenario_result::WhatHappenedTo {
                        investigator: roland_banks::CODE,
                        physical_trauma: 0,
                        mental_trauma: 1,
                        experience: None,
                        fate: InvestigatorFate::Alive,
                    }],
                }],
                investigators: vec![InvestigatorSoFar {
                    investigator: roland_banks::CODE,
                    record: InvestigatorRecord {
                        mental_trauma: 1,
                        ..InvestigatorRecord::default()
                    },
                    first_seated_for: Some(ScenarioId::new("the-gathering")),
                }],
            },
            log: CampaignLog::default(),
            scenario_id: ScenarioId::new("the-gathering"),
            scenario_built: true,
            membership: fixtures::membership(AccountId(1), &[(AccountId(1), "Tal")]),
            investigators: vec![campaign_page::CampaignInvestigator {
                investigator: roland_banks::CODE,
                holder: AccountId(1),
                decklist: fixtures::decklist(roland_banks::CODE),
                link: Some("https://arkham.build/deck/view/abc".to_string()),
                ready: true,
                sitting_out: false,
                first_seated_for: Some(ScenarioId::new("the-gathering")),
                deck_updated: true,
                fate: InvestigatorFate::Alive,
            }],
            lead: Some(roland_banks::CODE),
            offers: vec![offer::AskedOffer {
                offer: 0,
                card: lita_chantler::CODE,
                investigator: Some(roland_banks::CODE),
                answer: Some(OfferAnswer::Accepted {
                    investigator: roland_banks::CODE,
                }),
            }],
            ended: true,
            unresumable: Some(UnresumableSummary {
                reason: UnresumableCause::Version,
                logged_answers: 3,
                created_build: Some("older".to_string()),
                server_build: "a1b2c3".to_string(),
            }),
        };
        let msg = ServerMessage::CampaignPage {
            build: "a1b2c3".to_string(),
            you: AccountId(2),
            view: view.clone(),
            joined: true,
        };

        let json = serde_json::to_string(&msg).expect("serialize");
        assert!(
            json.starts_with(r#"{"campaign_page":{"build":"a1b2c3""#),
            "the tag and the build key a client of any build reads: {json}"
        );
        let back: ServerMessage = serde_json::from_str(&json).expect("deserialize");
        let ServerMessage::CampaignPage {
            you,
            view: v,
            joined,
            ..
        } = back
        else {
            panic!("expected CampaignPage, got {back:?}");
        };
        assert_eq!((you, v, joined), (AccountId(2), view, true));
    }

    #[test]
    fn an_unstamped_build_reports_dev() {
        // A build stamped at compile time carries its own id instead, which
        // a test can't set.
        if option_env!("ELDRITCH_BUILD").is_none() {
            assert_eq!(build_id(), "dev");
        }
    }
}
