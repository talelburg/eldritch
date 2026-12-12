//! Reactive client store: `ClientState` + the pure `ServerMessage` reducer.

use std::collections::BTreeSet;

use game_core::action::{InputResponse, PlayerAction};
use game_core::card_registry::CardRegistry;
use game_core::engine::{EngineOutcome, InputRequest, Responder};
use game_core::event::Event;
use game_core::state::investigator::InvestigatorId;
use game_core::state::{ChaosToken, GameState, TokenResolution};
use leptos::prelude::*;
use protocol::event_log::{Answered, BatchHeader, LogBatch, MultiPick};
use protocol::lobby::{LobbyRefusal, LobbyView, Member, MAX_PICKS};
use protocol::{
    AccountId, Applied, Assignment, GameEntry, GameId, LogPosition, Refusal, ServerMessage,
    SignInMethod, SignedIn,
};

use crate::names;
use crate::skill_test_panel;
use crate::socket_ending::SocketEnding;

/// Connection lifecycle, set by the transport (not by `reduce`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ConnStatus {
    #[default]
    Connecting,
    Connected,
    Reconnecting,
    /// The server closed the socket for a restart. Held through the reconnect
    /// attempts that follow, however they fail, until the next `Hello`.
    Restarting,
    Failed,
    /// The page's address names no game: render the home page, "Your
    /// games", with its New game button.
    Home,
    /// The game is in its lobby: render the lobby. Set by each `Lobby` frame.
    InLobby,
    /// The server's `Hello` named another build, or a server frame failed to
    /// deserialize: the client and server binaries disagree on the wire
    /// format. Terminal: nothing more is sent, and the player reloads.
    VersionMismatch,
    /// Not signed in: render the sign-in screen, offering these methods.
    SignedOut(Vec<SignInMethod>),
    /// The server can't rebuild this game on its current build: an
    /// unresumable game. Terminal: the transport stops retrying. The game's
    /// link still names it, so a rollback to an earlier build can resume it.
    Unresumable,
}

impl ConnStatus {
    /// Whether the board and its in-game modals refuse input: at every status
    /// but `Connected`, so a status added later is locked unless it says
    /// otherwise. Between a socket opening and its `Hello` the status isn't
    /// `Connected` yet, so a board still showing pre-drop state stays locked.
    #[must_use]
    pub fn locks_board(&self) -> bool {
        *self != ConnStatus::Connected
    }

    /// Whether the transport is between attempts to get a lost connection
    /// back: the statuses a connect attempt keeps rather than overwriting with
    /// `Connecting`.
    #[must_use]
    pub fn is_retrying(&self) -> bool {
        matches!(self, ConnStatus::Reconnecting | ConnStatus::Restarting)
    }

    /// The banner that says why the board is locked, at the statuses that have
    /// one. The home page, the lobby and the terminal screens cover the board
    /// and explain themselves, and the first connect has nothing to explain
    /// yet.
    #[must_use]
    pub fn lock_banner(&self) -> Option<&'static str> {
        match self {
            ConnStatus::Reconnecting => Some("Reconnecting…"),
            ConnStatus::Restarting => Some("Server restarting…"),
            _ => None,
        }
    }

    /// The status to wait at before the next connect attempt, after a socket
    /// ended `ending` at this status. A restart says so until the next
    /// `Hello`: the refused connects while the server is down are plain
    /// disconnects, and mustn't turn it into `Reconnecting`.
    #[must_use]
    pub fn retrying_after(&self, ending: SocketEnding) -> ConnStatus {
        if ending == SocketEnding::Restarting || *self == ConnStatus::Restarting {
            ConnStatus::Restarting
        } else {
            ConnStatus::Reconnecting
        }
    }
}

/// What the status bar says for a [`Refusal::Failed`]: the answer didn't take
/// effect, and trying again may work.
const SAVE_ERROR: &str = "Couldn't save, try again.";

/// What the status bar says for a refusal that means this client has a bug
/// ([`Refusal::Malformed`], [`Refusal::NotYours`]), or that the server has
/// one ([`Refusal::Unrecordable`]). The detail goes to the
/// console.
const CLIENT_BUG: &str = "Something went wrong. Reload if it keeps happening.";

/// The chaos token a reveal drew, with how it resolved — the pair
/// `Event::ChaosTokenRevealed` carries, latched for the result panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RevealedToken {
    /// The token drawn from the bag.
    pub token: ChaosToken,
    /// How that token resolved for this test.
    pub resolution: TokenResolution,
}

/// Everything the UI renders. `game`/`outcome`/`last_rejection` come
/// from `reduce`; `status` is driven by the transport, and by [`receive`] as a
/// frame arrives.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClientState {
    /// The game the page's address names, which its invite link sends. Set by
    /// the transport, not by `reduce`.
    pub game_id: Option<GameId>,
    /// The "Your games" listing `GET /games` returned, once the home page
    /// fetched it. Set by the transport, not by `reduce`.
    pub games: Option<Vec<GameEntry>>,
    /// The game a Delete entry asked to delete, while its confirmation is
    /// open. Set by the entry and cleared by the confirmation, not by
    /// `reduce`.
    pub delete_asked: Option<GameId>,
    /// The game's lobby, from the last `Lobby`, while it is in one. Cleared
    /// by `Hello`.
    pub lobby: Option<LobbyView>,
    /// Whether opening this page is what made this account a member of the
    /// game, which the lobby's banner says. Set by the `Lobby` that says so,
    /// and kept through the `Lobby`s after it, which don't.
    pub joined: bool,
    /// What the toast says: why the last lobby command this client sent was
    /// refused, who reassigned an investigator to whom, or that a delete or a
    /// New game didn't go through. Set by `LobbyRefused` and `Assigned`, by
    /// [`Self::delete_answered`] and [`Self::create_failed`], cleared by
    /// `Hello`, and dismissed by the toast itself after a while.
    pub toast: Option<String>,
    /// The roster Start froze, for the one-off strip on the board: set by the
    /// `Hello` that ends the lobby this client was showing, and so absent on a
    /// connection that opened straight onto a started game. Replaced by every
    /// `Hello`, so a reconnect clears it, and dismissed by the strip itself.
    pub start_strip: Option<Vec<StripEntry>>,
    pub game: Option<GameState>,
    pub outcome: Option<EngineOutcome>,
    /// The log position of the prompt `outcome` holds, which every submit
    /// sends back. From `Hello`, then each `Applied`; the start of the log
    /// before the first `Hello`, while the board is still locked.
    pub prompt: LogPosition,
    pub status: ConnStatus,
    /// The account this client is signed in as, once the server has said.
    /// Set by the transport, not by `reduce`.
    pub account: Option<SignedIn>,
    /// The account this connection answers as, from `Hello`. `None` before
    /// the first `Hello`, when the client answers for nobody.
    pub you: Option<AccountId>,
    /// Which account holds each investigator, from `Hello`. The client offers
    /// a prompt, and a Pass, only for the investigators [`you`](Self::you)
    /// hold.
    pub assigned: Assignment,
    /// The account that created the started game, from `Hello`. `None` before
    /// the first `Hello`.
    pub creator: Option<AccountId>,
    /// Every member of the started game, in the order they joined: from
    /// `Hello`, then replaced by each `Members`.
    pub members: Vec<Member>,
    /// The accounts with a live connection to the started game: from
    /// `Hello`, then replaced by each `Presence`. An account not in it is
    /// offline.
    pub online: BTreeSet<AccountId>,
    /// The investigator the last answer this client sent answered for. Set by
    /// the submit itself, and cleared by `Hello`. A `NotYours` for it once a
    /// reassignment took them from this account lost a race, not a bug.
    pub last_submit: Option<InvestigatorId>,
    pub last_rejection: Option<String>,
    /// Difficulty of the most recently *started* skill test, captured from
    /// `Event::SkillTestStarted`. The skill-test panel's header and pill show
    /// it, from before there is a result. The result shows the difficulty its
    /// own outcome event carries, which can differ: an automatic success
    /// compares against 0.
    /// Rebuilt by `Hello` from its log.
    pub last_skill_test_difficulty: Option<i8>,
    /// The chaos token drawn by the most recent reveal, captured from
    /// `Event::ChaosTokenRevealed` with how it resolved. Latched because a
    /// symbol token whose ST.4 effect suspends for input puts the reveal in an
    /// earlier batch than the outcome.
    /// Cleared by a new test's `SkillTestStarted`, and rebuilt by `Hello`
    /// from its log.
    pub last_revealed_token: Option<RevealedToken>,
    /// The most recent skill test's resolution — the `SkillTestSucceeded` or
    /// `SkillTestFailed` event itself — held from the batch that determined it
    /// until the batch that tears the test down. Latched for the same reason as
    /// the token, and for a sharper case: a reaction on `SkillTestResolved`
    /// suspends in the *same* batch as the outcome, so by the time the acknowledge
    /// pause arrives the live batch is empty, and the skill-test panel's result
    /// would have nothing to render from it. Lita Chantler 01117 fires from that condition's `when` cell, before
    /// its resolve step logs the result, and Dr. Milan 01033 from its
    /// `after` cell, after it; both cells are walked before `AcknowledgeOutcome`,
    /// so either splits the batch. A prompt in the `when` cell therefore has no
    /// result latched yet: the skill-test panel shows
    /// [`provisional_verdict`](crate::skill_test_panel::provisional_verdict)
    /// there instead.
    /// Cleared by `SkillTestEnded` and by a new test's `SkillTestStarted`, and
    /// rebuilt by `Hello` from its log.
    pub last_skill_test_result: Option<Event>,
    /// The **event log**: setup's batch, then one batch per applied answer,
    /// oldest first. Replaced by `Hello`'s, then extended by each `Applied`.
    /// The event-log panel renders this.
    pub log: Vec<LogBatch>,
    /// Which of the logs this client has held [`log`](Self::log) is: bumped
    /// by each `Hello`, which replaces the log, and kept by `Applied`, which
    /// extends it. The event log keys its rows by it with their index, so a
    /// row is rebuilt only when the log it belongs to is replaced.
    pub log_epoch: u64,
}

impl ClientState {
    /// Whether this connection's account holds `investigator`, so answers
    /// for them.
    #[must_use]
    pub fn holds(&self, investigator: InvestigatorId) -> bool {
        self.you
            .is_some_and(|you| self.assigned.holds(you, investigator))
    }

    /// The action answering the live prompt with `response`, named for the
    /// investigator who answers it: the responder's, or in a window several
    /// answer, the picked option's. A pass there, or a pick of an option
    /// offered to no one in particular, names the first investigator holding
    /// an option whom this account holds.
    ///
    /// `None` when no prompt is live, or when the investigator answering is
    /// not one this account holds: the client answers only for its own
    /// investigators.
    #[must_use]
    pub fn answer(&self, response: InputResponse) -> Option<PlayerAction> {
        let Some(EngineOutcome::AwaitingInput { request, .. }) = &self.outcome else {
            return None;
        };
        let investigator = match request.responder {
            Responder::Several => match request.picked_investigator(&response) {
                Some(investigator) => investigator,
                None => request
                    .holders()
                    .into_iter()
                    .find(|holder| self.holds(*holder))?,
            },
            _ => request.answerer(&response)?,
        };
        self.holds(investigator)
            .then_some(PlayerAction::ResolveInput {
                investigator,
                response,
            })
    }

    /// The live prompt as this account may answer it: its options cut to
    /// those [`answer`](Self::answer) would send. `None` when no prompt is
    /// live or this account answers none of it: a viewer, or an account
    /// none of whose investigators the prompt asks. Every surface that offers
    /// an answer reads the prompt through here.
    #[must_use]
    pub fn answerable_request(&self) -> Option<InputRequest> {
        let Some(EngineOutcome::AwaitingInput { request, .. }) = &self.outcome else {
            return None;
        };
        self.answer(InputResponse::Confirm)?;
        let mut own = request.clone();
        own.options
            .retain(|option| self.answer(InputResponse::PickSingle(option.id)).is_some());
        Some(own)
    }

    /// The display name of the member `account`, or [`SOMEONE`] for an
    /// account this client doesn't know as one.
    fn member_name(&self, account: AccountId) -> &str {
        self.members
            .iter()
            .find(|member| member.account == account)
            .map_or(SOMEONE, |member| member.display_name.as_str())
    }

    /// The display name of `holder`, the account holding an investigator, or
    /// "someone" when no account holds them or this client doesn't know the
    /// one that does.
    #[must_use]
    pub fn holder_name(&self, holder: Option<AccountId>) -> &str {
        holder.map_or(SOMEONE, |account| self.member_name(account))
    }

    /// Whether `account` has a live connection to the started game, as the
    /// last `Hello` or `Presence` said.
    #[must_use]
    pub fn is_online(&self, account: AccountId) -> bool {
        self.online.contains(&account)
    }

    /// Whether the account holding `investigator` is offline. An
    /// investigator nobody holds has nobody to be offline.
    #[must_use]
    pub fn holder_offline(&self, investigator: InvestigatorId) -> bool {
        self.assigned
            .holder(investigator)
            .is_some_and(|account| !self.is_online(account))
    }

    /// Whether this client's account is `creator`, the account that created
    /// a game: the account it answers as on a game's page, or the one it is
    /// signed in as on any other. `false` for no creator.
    #[must_use]
    pub fn is_creator(&self, creator: Option<AccountId>) -> bool {
        let yours = self
            .you
            .or_else(|| self.account.as_ref().map(|account| account.account_id));
        creator.is_some() && yours == creator
    }

    /// Fold the server's `answer` to this client's delete of `game_id` into
    /// the state: a game deleted, or already gone, leaves the "Your games"
    /// listing, and a toast says why a delete didn't go through. An
    /// [`DeleteAnswer::Unauthorized`] changes nothing: the sign-in screen
    /// stands in for the page instead.
    pub fn delete_answered(&mut self, game_id: &GameId, answer: DeleteAnswer) {
        let (gone, toast) = match answer {
            DeleteAnswer::Deleted => (true, None),
            DeleteAnswer::NotFound => (true, Some("This game was already deleted")),
            DeleteAnswer::Failed => (false, Some("Couldn't delete the game, try again.")),
            DeleteAnswer::Unauthorized => (false, None),
        };
        if gone {
            if let Some(games) = &mut self.games {
                games.retain(|entry| entry.game_id != *game_id);
            }
        }
        if let Some(toast) = toast {
            self.toast = Some(toast.to_owned());
        }
    }

    /// Fold a failed create of this client's ([`CreateAnswer::Failed`]) into
    /// the state: a toast says so, and the status stays what it was, so
    /// "Your games" stays up and a board stays unlocked.
    pub fn create_failed(&mut self) {
        self.toast = Some("Couldn't create a game, try again.".to_owned());
    }

    /// Each investigator this account may **reassign**, with the members they
    /// may go to: every investigator for the creator, and their own for a
    /// holder, each offered to every member but its current holder. Nothing
    /// while the game has no prompt waiting, as a finished game hasn't, since
    /// the server refuses a reassignment then.
    #[must_use]
    pub fn reassignments(&self) -> Vec<(InvestigatorId, Vec<&Member>)> {
        let Some(you) = self.you else {
            return Vec::new();
        };
        if !matches!(self.outcome, Some(EngineOutcome::AwaitingInput { .. })) {
            return Vec::new();
        }
        self.assigned
            .iter()
            .filter(|(_, holder)| self.creator == Some(you) || *holder == you)
            .map(|(investigator, holder)| {
                let to = self
                    .members
                    .iter()
                    .filter(|member| member.account != holder)
                    .collect();
                (investigator, to)
            })
            .collect()
    }

    /// An investigator's name, or their seat's id if no game holding them is
    /// loaded.
    #[must_use]
    pub fn investigator_name(&self, id: InvestigatorId) -> String {
        self.game
            .as_ref()
            .and_then(|game| game.investigators.get(&id))
            .map_or_else(|| format!("Investigator {}", id.0), |inv| inv.name.clone())
    }
}

/// What the server answered a delete of a game with, as
/// [`ClientState::delete_answered`] folds it in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteAnswer {
    /// The game was deleted.
    Deleted,
    /// The server has no such game: it was deleted already, from another tab
    /// or by another device.
    NotFound,
    /// The request wasn't signed in: the session ended since boot. The
    /// transport shows the sign-in screen rather than folding this in.
    Unauthorized,
    /// Anything else: no response, refused, or the server failed.
    Failed,
}

impl DeleteAnswer {
    /// Sort the answer to a `DELETE /games/{id}` from the `status`, if a
    /// response arrived at all.
    #[must_use]
    pub fn from_status(status: Option<u16>) -> Self {
        match status {
            Some(NO_CONTENT) => Self::Deleted,
            Some(NOT_FOUND) => Self::NotFound,
            Some(UNAUTHORIZED) => Self::Unauthorized,
            _ => Self::Failed,
        }
    }
}

/// What came of this client's `POST /games`, sorted from what arrived by
/// [`CreateAnswer::from_response`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateAnswer {
    /// The game was created, with this id.
    Created(GameId),
    /// The request wasn't signed in: the session ended since boot.
    Unauthorized,
    /// Anything else: no response, a status other than success, or a body
    /// that didn't decode.
    Failed,
}

/// HTTP 401, which the server answers when the request isn't signed in.
pub(crate) const UNAUTHORIZED: u16 = 401;
/// HTTP 204, which the server answers a delete it carried out with.
const NO_CONTENT: u16 = 204;
/// HTTP 404, which the server answers a delete of a game it has no row of with.
const NOT_FOUND: u16 = 404;

impl CreateAnswer {
    /// Sort the answer to a `POST /games` from the `status`, if a response
    /// arrived at all, and the `game_id` its body decoded to, if it did.
    #[must_use]
    pub fn from_response(status: Option<u16>, game_id: Option<GameId>) -> Self {
        match (status, game_id) {
            (Some(UNAUTHORIZED), _) => Self::Unauthorized,
            (Some(200..=299), Some(game_id)) => Self::Created(game_id),
            _ => Self::Failed,
        }
    }
}

/// What the client calls an account it doesn't know as a member.
const SOMEONE: &str = "someone";

#[cfg(test)]
impl ClientState {
    /// The account a unit test that never sends a `Hello` answers as.
    pub(crate) const TEST_ACCOUNT: AccountId = AccountId(1);

    /// This state, signed in as [`Self::TEST_ACCOUNT`] and holding every
    /// investigator its game seats or its prompt names: what a `Hello` would
    /// have seeded, for a unit test that sets the prompt directly.
    #[must_use]
    pub(crate) fn you_hold_every_investigator(mut self) -> Self {
        let mut investigators: Vec<InvestigatorId> = self
            .game
            .iter()
            .flat_map(|game| game.investigators.keys().copied())
            .collect();
        if let Some(EngineOutcome::AwaitingInput { request, .. }) = &self.outcome {
            if let Responder::Investigator(investigator) | Responder::Lead(investigator) =
                request.responder
            {
                investigators.push(investigator);
            }
            investigators.extend(request.holders());
        }
        self.you = Some(Self::TEST_ACCOUNT);
        self.assigned = Assignment::all_to(Self::TEST_ACCOUNT, investigators);
        self
    }
}

/// One investigator on the start strip, in seating order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripEntry {
    /// The investigator's name.
    pub investigator: String,
    /// The display name of the member holding them, from the lobby.
    pub member: String,
    /// Whether they are the lead investigator.
    pub lead: bool,
}

/// The start strip for `game`, the game a `Hello` seated with `assigned`,
/// naming each holder from `lobby`, the lobby it started from.
fn start_strip(lobby: &LobbyView, game: &GameState, assigned: &Assignment) -> Vec<StripEntry> {
    game.seating
        .iter()
        .map(|id| StripEntry {
            investigator: game
                .investigators
                .get(id)
                .map_or_else(|| format!("Investigator {}", id.0), |inv| inv.name.clone()),
            member: assigned
                .holder(*id)
                .and_then(|account| lobby.member_name(account))
                .unwrap_or_default()
                .to_string(),
            lead: game.lead == Some(*id),
        })
        .collect()
}

/// What [`receive`] made of one server frame, for the transport to act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Received {
    /// A `Hello` from this client's build: the board is `Connected`.
    Hello,
    /// A `Lobby` from this client's build: the status is `InLobby`.
    Lobby,
    /// Any other frame, reduced in.
    Message,
    /// A `Hello` from another build or seating an investigator this client's
    /// cards don't know, or a frame that didn't parse: the status is
    /// `VersionMismatch`, nothing was reduced, and the transport stops.
    VersionMismatch,
}

/// The one field of a `{"hello": {...}}` or `{"lobby": {...}}` frame read
/// before the rest: every other field is skipped unparsed, so it reads either
/// frame of any shape. Any other frame reads with neither.
#[derive(serde::Deserialize)]
struct FirstFrameBuild {
    hello: Option<BuildOnly>,
    lobby: Option<BuildOnly>,
}

#[derive(serde::Deserialize)]
struct BuildOnly {
    build: String,
}

/// Take one text frame from the server: the transport's whole decode.
///
/// A `Hello` or a `Lobby`, the frames a socket opens with, is checked for its
/// build before anything else is parsed, since the rest of it from another
/// build may not deserialize here; a mismatch sets
/// [`ConnStatus::VersionMismatch`] and reduces nothing. Any other frame, or
/// one from this build, is parsed in full and [`reduce`]d. A `Hello` also sets
/// the status `Connected`, and a `Lobby` sets it `InLobby`, in the same update
/// as what they carry. A frame that doesn't parse is a wire-format skew too,
/// and so is a `Hello` seating an investigator whose card `cards` doesn't
/// resolve to an investigator: the server's corpus isn't this client's.
pub fn receive(state: &mut ClientState, cards: &CardRegistry, frame: &str) -> Received {
    if let Ok(FirstFrameBuild { hello, lobby }) = serde_json::from_str(frame) {
        if hello
            .or(lobby)
            .is_some_and(|first| first.build != protocol::build_id())
        {
            state.status = ConnStatus::VersionMismatch;
            return Received::VersionMismatch;
        }
    }
    let Ok(msg) = serde_json::from_str::<ServerMessage>(frame) else {
        state.status = ConnStatus::VersionMismatch;
        return Received::VersionMismatch;
    };
    if let ServerMessage::Hello { state: game, .. } = &msg {
        if !seats_only_known_investigators(game, cards) {
            state.status = ConnStatus::VersionMismatch;
            return Received::VersionMismatch;
        }
    }
    let received = match msg {
        ServerMessage::Hello { .. } => Received::Hello,
        ServerMessage::Lobby { .. } => Received::Lobby,
        _ => Received::Message,
    };
    reduce(state, msg);
    match received {
        Received::Hello => state.status = ConnStatus::Connected,
        Received::Lobby => state.status = ConnStatus::InLobby,
        Received::Message | Received::VersionMismatch => {}
    }
    received
}

/// Whether every investigator `game` seats has a capacity `cards` resolves.
/// One that doesn't is corpus skew: a server whose corpus has a card this
/// client's lacks, which the build id can't see when both say `"dev"`. The
/// board's `max_health` / `max_sanity` panic on such a seat, so the `Hello`
/// carrying it is refused rather than rendered.
///
/// This guard *is* the engine's capacity lookup, [`Investigator::capacity`],
/// not a copy of it: a new way for that lookup to fail refuses the `Hello`
/// here too.
///
/// [`Investigator::capacity`]: game_core::state::Investigator::capacity
fn seats_only_known_investigators(game: &GameState, cards: &CardRegistry) -> bool {
    game.investigators
        .values()
        .all(|investigator| investigator.capacity(cards).is_some())
}

/// Fold one server message into the client state. Data only — never
/// touches `status`. Mirrors the server: a `Rejected` leaves
/// `game`/`outcome` unchanged (the rejection was sender-only).
pub fn reduce(state: &mut ClientState, msg: ServerMessage) {
    match msg {
        ServerMessage::Hello {
            build: _,
            you,
            creator,
            members,
            assigned,
            online,
            prompt,
            state: s,
            outcome,
            log,
        } => {
            state.start_strip = state
                .lobby
                .take()
                .map(|lobby| start_strip(&lobby, &s, &assigned));
            state.you = Some(you);
            state.creator = Some(creator);
            state.members = members;
            state.assigned = assigned;
            state.online = online;
            state.last_submit = None;
            state.toast = None;
            state.game = Some(*s);
            state.outcome = Some(outcome);
            state.prompt = prompt;
            state.last_rejection = None;
            // The latches are rebuilt from the log rather than kept: they
            // belong to the game the log records, which may have moved on
            // while this client was away.
            state.last_skill_test_difficulty = None;
            state.last_revealed_token = None;
            state.last_skill_test_result = None;
            for batch in &log {
                latch_skill_test(state, &batch.events);
            }
            state.log = log;
            state.log_epoch += 1;
        }
        ServerMessage::Lobby {
            build: _,
            you,
            view,
            joined,
        } => {
            state.you = Some(you);
            state.lobby = Some(view);
            state.joined |= joined;
        }
        ServerMessage::LobbyRefused { reason } => {
            state.toast = Some(lobby_refusal_text(state.lobby.as_ref(), reason));
        }
        // An answer to a position before the current one is already in this
        // state: a socket attaching can be sent an `Applied` its `Hello`
        // already includes.
        ServerMessage::Applied(Applied { answered, .. }) if answered < state.prompt => {}
        ServerMessage::Applied(Applied {
            by,
            what,
            prompt,
            state: s,
            events,
            outcome,
            ..
        }) => {
            state.outcome = Some(outcome);
            state.game = Some(*s);
            state.prompt = prompt;
            latch_skill_test(state, &events);
            let header = BatchHeader::Answer { by, what };
            state.log.push(LogBatch { header, events });
        }
        ServerMessage::Members(members) => state.members = members,
        ServerMessage::Presence(online) => state.online = online,
        ServerMessage::Assigned {
            by,
            investigator,
            assigned,
        } => reduce_assigned(state, by, investigator, assigned),
        ServerMessage::Rejected(refusal) => reduce_refusal(state, refusal),
        // Proof of life only, which the transport counts before reducing.
        ServerMessage::Pong => {}
    }
}

/// Walk one batch's `events` in order, latching what the skill-test panel
/// renders from. `Applied` walks its batch; `Hello` walks every batch of the
/// log it installs, so a reconnect rebuilds the latches a client that saw
/// every batch holds.
///
/// Order matters within a batch as much as across batches:
/// `SkillTestStarted` clears the *previous* test's token and result, and a
/// batch may legitimately carry the end of one test and the start of the
/// next.
///
/// Why latch at all: a resolution can span several apply batches, so the
/// batch holding the outcome need not be the one holding the reveal, nor the
/// one the acknowledge pause arrives on. Two known splitters — an ST.4 effect
/// that suspends for input, The Gathering's Tablet dealing damage with a soak
/// target in play, and a reaction on `SkillTestResolved`, which fires in the
/// same apply as the outcome and pushes the acknowledge into a batch of its
/// own.
fn latch_skill_test(state: &mut ClientState, events: &[Event]) {
    for event in events {
        match event {
            // The difficulty announced at ST.1, for the panel's header and
            // pill. The result never reads it: the outcome event carries the
            // difficulty ST.6 compared against.
            Event::SkillTestStarted { difficulty, .. } => {
                state.last_skill_test_difficulty = Some(*difficulty);
                // A new test invalidates the previous test's token and
                // result. The difficulty needs no such clear — every test
                // re-announces its own — but a test whose determination is
                // already known draws no token at all (ST.3 and ST.4 do
                // not happen), so without this the panel would name the
                // *previous* test's token instead of the em dash.
                state.last_revealed_token = None;
                state.last_skill_test_result = None;
            }
            Event::ChaosTokenRevealed { token, resolution } => {
                state.last_revealed_token = Some(RevealedToken {
                    token: *token,
                    resolution: *resolution,
                });
            }
            Event::SkillTestSucceeded { .. } | Event::SkillTestFailed { .. } => {
                state.last_skill_test_result = Some(event.clone());
            }
            // ST.8 teardown: the test is over, so its result stops being
            // the one the panel would render. Without this the modal's
            // other guard — an un-anchored `Confirm` (ADR 0011) — would be
            // all that stands between a stale result and the next
            // acknowledge-shaped pause.
            Event::SkillTestEnded { .. } => {
                state.last_skill_test_result = None;
            }
            _ => {}
        }
    }
}

/// Fold an `Assigned` into the client state: `by` reassigned `investigator`,
/// leaving `assigned`, which replaces the assignment, and the toast says so.
fn reduce_assigned(
    state: &mut ClientState,
    by: AccountId,
    investigator: InvestigatorId,
    assigned: Assignment,
) {
    let holder = assigned.holder(investigator);
    state.assigned = assigned;
    state.toast = Some(format!(
        "{} gave {} to {}",
        state.member_name(by),
        state.investigator_name(investigator),
        state.holder_name(holder),
    ));
}

/// Fold a `Rejected` into the client state: what the status bar says of it.
fn reduce_refusal(state: &mut ClientState, refusal: Refusal) {
    match refusal {
        // The newer state is already here, or on its way.
        Refusal::StalePrompt => {}
        Refusal::Engine(reason) => state.last_rejection = Some(reason),
        Refusal::Failed => {
            leptos::logging::warn!("the server couldn't save an answer");
            state.last_rejection = Some(SAVE_ERROR.into());
        }
        Refusal::Unrecordable => {
            leptos::logging::error!("the server couldn't record an answer it accepted");
            state.last_rejection = Some(CLIENT_BUG.into());
        }
        Refusal::Malformed => {
            leptos::logging::error!("the server couldn't parse a frame this client sent");
            state.last_rejection = Some(CLIENT_BUG.into());
        }
        Refusal::NotStarted => {
            leptos::logging::error!("this client answered a game still in its lobby");
            state.last_rejection = Some(CLIENT_BUG.into());
        }
        // A reassignment took the investigator this answer was for: its
        // `Assigned` arrived first, so the prompt has already moved on.
        Refusal::NotYours
            if state
                .last_submit
                .is_some_and(|investigator| !state.holds(investigator)) => {}
        Refusal::NotYours => {
            leptos::logging::error!(
                "this client answered for an investigator its account doesn't hold"
            );
            state.last_rejection = Some(CLIENT_BUG.into());
        }
        // The board offers only the reassignments this account may make.
        Refusal::Reassign(reason) => {
            leptos::logging::error!("this client sent a reassignment the server refused: {reason}");
            state.last_rejection = Some(CLIENT_BUG.into());
        }
    }
}

/// What the toast says of a `LobbyRefused` for `reason`, naming members from
/// `lobby`, the lobby the refused command was sent to.
fn lobby_refusal_text(lobby: Option<&LobbyView>, reason: LobbyRefusal) -> String {
    match reason {
        LobbyRefusal::Taken { investigator, by } => {
            let holder = lobby
                .and_then(|lobby| lobby.member_name(by))
                .unwrap_or("another member");
            format!(
                "{} was just taken by {holder}.",
                names::card_name(&cards::REGISTRY, &investigator)
            )
        }
        LobbyRefusal::LobbyFull => {
            format!("The lobby is full: {MAX_PICKS} investigators are picked.")
        }
        LobbyRefusal::Started => "The game has started, so its roster can't change.".into(),
        // A move or ★ that crossed a member's give-up, or another move.
        LobbyRefusal::NotPicked { investigator } => {
            format!(
                "{} is no longer picked.",
                names::card_name(&cards::REGISTRY, &investigator)
            )
        }
        LobbyRefusal::NoNeighbour { investigator } => format!(
            "{} is already at that end of the seating.",
            names::card_name(&cards::REGISTRY, &investigator)
        ),
        LobbyRefusal::Seating(reason) => format!("The game couldn't start: {reason}"),
        // The lobby offers the seating controls and Start to the creator
        // alone, and Start only once there is a pick.
        LobbyRefusal::NotCreator => {
            leptos::logging::error!("this client sent a command only the creator may send");
            CLIENT_BUG.into()
        }
        // The lobby offers Leave to every member but the creator, and Remove
        // to the creator alone, for each other member.
        LobbyRefusal::CreatorStays => {
            leptos::logging::error!("this client sent the creator's own Leave or Remove");
            CLIENT_BUG.into()
        }
        // A Remove that crossed the member's own Leave.
        LobbyRefusal::NotAMember => "That member has already left.".into(),
        LobbyRefusal::NoPicks => {
            leptos::logging::error!("this client started a lobby with no picks");
            CLIENT_BUG.into()
        }
        LobbyRefusal::Failed => {
            leptos::logging::warn!("the server couldn't save a lobby change");
            SAVE_ERROR.into()
        }
        // The lobby offers only the pool's investigators, and only your own
        // picks to give up or set the weakness of.
        LobbyRefusal::NotInPool { investigator } => {
            leptos::logging::error!("this client took {investigator}, which isn't in the pool");
            CLIENT_BUG.into()
        }
        LobbyRefusal::NotYourPick { investigator } => {
            leptos::logging::error!(
                "this client changed the pick of {investigator}, which it doesn't hold"
            );
            CLIENT_BUG.into()
        }
    }
}

/// `what` as the log prints it to a reader who `sees_hidden` cards or
/// doesn't. Unseen, a hidden pick reads "a card", and a hidden multi-pick
/// counts its cards, e.g. "Mulligan 2 cards".
fn printed(what: &Answered, sees_hidden: bool) -> String {
    match what {
        Answered::Pick { hidden: true, .. } if !sees_hidden => "a card".into(),
        Answered::Pick { label, .. } => label.clone(),
        Answered::PickMultiple {
            picking,
            labels,
            hidden,
        } => {
            let names = if *hidden && !sees_hidden {
                match labels.len() {
                    1 => "1 card".into(),
                    n => format!("{n} cards"),
                }
            } else {
                labels.join(", ")
            };
            match (picking, labels.is_empty()) {
                (MultiPick::Commit, true) => "Commit no cards".into(),
                (MultiPick::Mulligan, true) => "Keep opening hand".into(),
                (MultiPick::Commit, false) => format!("Commit {names}"),
                (MultiPick::Mulligan, false) => format!("Mulligan {names}"),
                // Never empty: the engine asks for exactly the excess,
                // which is at least one card.
                (MultiPick::HandSizeDiscard, _) => format!("Discard {names}"),
                (MultiPick::Unrecognised, true) => "Pick no cards".into(),
                (MultiPick::Unrecognised, false) => format!("Pick {names}"),
            }
        }
        Answered::Pass => "Pass".into(),
        Answered::DrawEncounterCard => "Draw encounter card".into(),
        Answered::Confirm => "Confirm".into(),
    }
}

impl ClientState {
    /// `header` as this account's event log prints it: "Setup", or who
    /// answered then what they answered, e.g. "Agnes Baker: Fight: Ghoul
    /// Priest".
    ///
    /// A hidden pick names its card, and a mulligan the cards it set aside,
    /// only when this account holds the investigator who answered. Otherwise
    /// a hidden pick reads "a card", and a mulligan counts its cards, e.g.
    /// "Mulligan 2 cards": the other accounts see that hand face down.
    #[must_use]
    pub fn log_header(&self, header: &BatchHeader) -> String {
        match header {
            BatchHeader::Setup => "Setup".into(),
            BatchHeader::Answer { by, what } => format!(
                "{}: {}",
                self.investigator_name(*by),
                printed(what, self.holds(*by))
            ),
        }
    }

    /// `event` as this account's event log prints it. A skill test's outcome
    /// reads, e.g., "Roland Banks — Combat: total 3 vs difficulty 2, succeeded
    /// by 1". Every other event is its `Debug` form, with
    /// the code of a card searched into the hand of an investigator this
    /// account doesn't hold masked as `<hidden>`, and so too a weakness set
    /// aside from such an investigator's opening hand, which goes back into
    /// their deck unseen.
    #[must_use]
    pub fn log_line(&self, event: &Event) -> String {
        if let Some(line) = self.test_outcome_line(event) {
            return line;
        }
        let line = format!("{event:?}");
        match event {
            Event::CardSearchedToHand { investigator, code }
            | Event::WeaknessSetAside { investigator, code }
                if !self.holds(*investigator) =>
            {
                line.replace(&format!("{code:?}"), "<hidden>")
            }
            _ => line,
        }
    }

    /// The event log's line for a skill test's outcome: who performed it, the
    /// skill, the two numbers ST.6 compared and how it came out. `None` for
    /// any other event.
    fn test_outcome_line(&self, event: &Event) -> Option<String> {
        let (Event::SkillTestSucceeded {
            investigator,
            skill,
            total,
            difficulty,
            ..
        }
        | Event::SkillTestFailed {
            investigator,
            skill,
            total,
            difficulty,
            ..
        }) = event
        else {
            return None;
        };
        Some(format!(
            "{} — {}: total {total} vs difficulty {difficulty}, {}",
            self.investigator_name(*investigator),
            names::skill_name(*skill),
            skill_test_panel::outcome_words(event)?
        ))
    }
}

/// The store, as the components read and write it: the context's
/// `RwSignal<ClientState>`, without a whole-state `get`.
///
/// A reader takes what it needs inside [`with`](Self::with), so its cost
/// stays independent of the event log's length, and a `Memo` over that
/// projection keeps it from re-rendering when the value hasn't changed.
#[derive(Debug, Clone, Copy)]
pub struct Store(RwSignal<ClientState>);

impl From<RwSignal<ClientState>> for Store {
    fn from(signal: RwSignal<ClientState>) -> Self {
        Self(signal)
    }
}

impl Store {
    /// Read the state through `f`, tracked.
    pub fn with<U>(self, f: impl FnOnce(&ClientState) -> U) -> U {
        self.0.with(f)
    }

    /// Read the state through `f`, untracked.
    pub fn with_untracked<U>(self, f: impl FnOnce(&ClientState) -> U) -> U {
        self.0.with_untracked(f)
    }

    /// Change the state through `f`, notifying every reader.
    pub fn update(self, f: impl FnOnce(&mut ClientState)) {
        self.0.update(f);
    }

    /// Change the state through `f`, notifying no reader.
    pub fn update_untracked(self, f: impl FnOnce(&mut ClientState)) {
        self.0.update_untracked(f);
    }

    /// [`update`](Self::update), or `None` if the store has been disposed.
    pub fn try_update<U>(self, f: impl FnOnce(&mut ClientState) -> U) -> Option<U> {
        self.0.try_update(f)
    }
}

/// Provide a fresh store signal into context and return the store over it.
pub fn provide_store() -> Store {
    let signal = RwSignal::new(ClientState::default());
    provide_context(signal);
    Store(signal)
}

/// The store over the context's signal.
///
/// # Panics
///
/// Panics if no store signal is in context — a programmer error (every view
/// lives under [`provide_store`]).
pub fn use_store() -> Store {
    Store(use_context::<RwSignal<ClientState>>().expect("store signal provided at App root"))
}

#[cfg(test)]
mod tests;
