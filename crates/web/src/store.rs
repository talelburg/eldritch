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
    /// `Event::SkillTestStarted` (which arrives in an earlier batch than the
    /// resolution). The skill-test panel's header shows it, and its result
    /// pairs it with the latched `SkillTestSucceeded`/`Failed` margin to show
    /// total-vs-difficulty.
    /// Rebuilt by `Hello` from its log.
    pub last_skill_test_difficulty: Option<i8>,
    /// The chaos token drawn by the most recent reveal, captured from
    /// `Event::ChaosTokenRevealed` with how it resolved. Latched for the same
    /// reason as the difficulty: a symbol token whose ST.4 effect suspends for
    /// input puts the reveal in an earlier batch than the outcome.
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
            // The difficulty announced at ST.1. Exact in current scope:
            // the difficulty is a live query rather than a
            // stored number, so this is the difficulty *at ST.1* and the
            // margin is computed against the ST.6 re-read — but no
            // in-corpus card changes an investigated location's shroud or
            // an attacked enemy's fight or evade mid-test, so the two
            // agree. The alternative is reading the modified difficulty
            // off the still-live in-flight frame; that would be immune to
            // the first card that does move it mid-test. Revisit when one
            // lands. A reconnect mid-pause is not a reason to switch:
            // `Hello` rebuilds this latch from its log.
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

    /// `event` as this account's event log prints it: its `Debug` form, with
    /// the code of a card searched into the hand of an investigator this
    /// account doesn't hold masked as `<hidden>`, and so too a weakness set
    /// aside from such an investigator's opening hand, which goes back into
    /// their deck unseen.
    #[must_use]
    pub fn log_line(&self, event: &Event) -> String {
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
mod tests {
    use card_dsl::card_data::SkillKind;
    use game_core::engine::{ChoiceOption, OptionId};
    use game_core::event::FailureReason;
    use game_core::scenario::ScenarioId;
    use game_core::state::{CardCode, GameStateBuilder};
    use game_core::test_support;
    use protocol::lobby::{Lobby, Member};
    use protocol::logged_answer::LoggedResponse;

    use super::*;

    /// An `Applied` frame answering the prompt at log position `answered`,
    /// carrying `events` and nothing else of interest: seat 1 confirmed.
    fn applied_at(answered: i64, events: Vec<Event>) -> ServerMessage {
        ServerMessage::Applied(Applied {
            answered: LogPosition(answered),
            by: InvestigatorId(1),
            response: LoggedResponse::Confirm,
            what: Answered::Confirm,
            prompt: LogPosition(answered + 1),
            state: Box::new(sample_state()),
            events,
            outcome: EngineOutcome::Done,
        })
    }

    /// An `Applied` for the prompt at log position 0, on the [`two_seats`]
    /// board, answered by `by` and headed `what`, with no events. Its logged
    /// response is a `Confirm` whatever `what` says: the log prints the
    /// header the server decided, and never reads the response.
    fn applied(by: u32, what: Answered) -> Applied {
        Applied {
            answered: LogPosition(0),
            by: InvestigatorId(by),
            response: LoggedResponse::Confirm,
            what,
            prompt: LogPosition(1),
            state: Box::new(two_seats()),
            events: Vec::new(),
            outcome: EngineOutcome::Done,
        }
    }

    /// [`applied`], as the frame it arrives in.
    fn applied_by(by: u32, what: Answered) -> ServerMessage {
        ServerMessage::Applied(applied(by, what))
    }

    /// Two stock seats, named "Test Investigator 1" and "Test Investigator 2".
    fn two_seats() -> GameState {
        GameStateBuilder::new()
            .with_seat(test_support::seat(1))
            .with_seat(test_support::seat(2))
            .build()
    }

    /// The account holding seat 1.
    const ACCOUNT_1: AccountId = AccountId(7);
    /// The account holding seat 2.
    const ACCOUNT_2: AccountId = AccountId(8);

    /// The client's state with `outcome` as the prompt it holds.
    fn holding(outcome: EngineOutcome) -> ClientState {
        ClientState {
            game: Some(two_seats()),
            outcome: Some(outcome),
            ..Default::default()
        }
    }

    /// The client's state on the [`two_seats`] board, holding no prompt and
    /// no investigator.
    fn watching() -> ClientState {
        ClientState {
            game: Some(two_seats()),
            ..Default::default()
        }
    }

    /// [`watching`], signed in as `you`, with seat 1 held by [`ACCOUNT_1`] and
    /// seat 2 by [`ACCOUNT_2`].
    fn signed_in(you: AccountId) -> ClientState {
        ClientState {
            you: Some(you),
            assigned: Assignment::from_iter([
                (InvestigatorId(1), ACCOUNT_1),
                (InvestigatorId(2), ACCOUNT_2),
            ]),
            ..watching()
        }
    }

    /// [`signed_in`] as `you`, holding `outcome` as its prompt.
    fn signed_in_holding(you: AccountId, outcome: EngineOutcome) -> ClientState {
        ClientState {
            outcome: Some(outcome),
            ..signed_in(you)
        }
    }

    /// A window several answer offering each seat one reaction, and a third
    /// option offered to no one in particular.
    fn offered_to_both_seats() -> EngineOutcome {
        test_support::awaiting_request(
            InputRequest::pick_single(
                "You may trigger",
                vec![
                    ChoiceOption::new(OptionId(0), "Seat 1's reaction")
                        .offered_to(InvestigatorId(1)),
                    ChoiceOption::new(OptionId(1), "Seat 2's reaction")
                        .offered_to(InvestigatorId(2)),
                    ChoiceOption::new(OptionId(2), "Anyone's"),
                ],
            )
            .skippable()
            .answered_by(Responder::Several),
        )
    }

    fn answering_as(action: Option<PlayerAction>) -> Option<InvestigatorId> {
        match action? {
            PlayerAction::ResolveInput { investigator, .. } => Some(investigator),
            other => panic!("expected ResolveInput, got {other:?}"),
        }
    }

    #[test]
    fn hello_names_this_account_and_who_holds_each_investigator() {
        let mut s = ClientState::default();
        reduce(&mut s, hello_at(0, Vec::new()));
        assert_eq!(s.you, Some(ACCOUNT_1));
        assert_eq!(s.assigned.holder(InvestigatorId(1)), Some(ACCOUNT_1));
        assert!(s.holds(InvestigatorId(1)));
    }

    #[test]
    fn hello_says_which_accounts_are_online() {
        let mut s = ClientState::default();
        reduce(&mut s, hello_at(0, Vec::new()));
        assert!(s.is_online(ACCOUNT_1));
        assert!(!s.is_online(ACCOUNT_2));
    }

    #[test]
    fn presence_replaces_the_accounts_online() {
        let mut s = ClientState::default();
        reduce(&mut s, hello_at(0, Vec::new()));
        reduce(&mut s, ServerMessage::Presence(BTreeSet::from([ACCOUNT_2])));
        assert!(!s.is_online(ACCOUNT_1));
        assert!(s.is_online(ACCOUNT_2));
    }

    #[test]
    fn a_not_yours_refusal_shows_a_generic_error() {
        let mut s = ClientState::default();
        reduce(&mut s, ServerMessage::Rejected(Refusal::NotYours));
        assert_eq!(
            s.last_rejection.as_deref(),
            Some("Something went wrong. Reload if it keeps happening.")
        );
    }

    /// Seat 1's skill test asks seat 1: the account holding it answers, and
    /// the other account is offered nothing.
    #[test]
    fn only_the_account_holding_the_responder_answers_its_prompt() {
        let outcome = test_support::awaiting_confirm_input("Acknowledge");

        let holds_seat_1 = signed_in_holding(ACCOUNT_1, outcome.clone());
        assert_eq!(
            answering_as(holds_seat_1.answer(InputResponse::Confirm)),
            Some(InvestigatorId(1))
        );
        assert!(holds_seat_1.answerable_request().is_some());

        let holds_seat_2 = signed_in_holding(ACCOUNT_2, outcome);
        assert_eq!(holds_seat_2.answer(InputResponse::Confirm), None);
        assert_eq!(holds_seat_2.answerable_request(), None);
    }

    #[test]
    fn a_client_before_its_hello_answers_for_nobody() {
        let s = holding(test_support::awaiting_confirm_input("Acknowledge"));
        assert_eq!(s.answer(InputResponse::Confirm), None);
        assert_eq!(s.answerable_request(), None);
    }

    /// In a window both seats answer, the account holding seat 2 is offered
    /// seat 2's reaction and the option offered to no one, and its pass is
    /// seat 2's.
    #[test]
    fn in_a_window_several_answer_an_account_is_offered_only_its_own_options() {
        let holds_seat_2 = signed_in_holding(ACCOUNT_2, offered_to_both_seats());

        let offered: Vec<OptionId> = holds_seat_2
            .answerable_request()
            .expect("the account holds an answerer")
            .options
            .iter()
            .map(|option| option.id)
            .collect();
        assert_eq!(offered, [OptionId(1), OptionId(2)]);
        assert_eq!(
            answering_as(holds_seat_2.answer(InputResponse::Skip)),
            Some(InvestigatorId(2))
        );
        assert_eq!(
            answering_as(holds_seat_2.answer(InputResponse::PickSingle(OptionId(2)))),
            Some(InvestigatorId(2))
        );
        assert_eq!(
            holds_seat_2.answer(InputResponse::PickSingle(OptionId(0))),
            None
        );
    }

    /// The header of the one batch an `Applied` logged, as the log prints
    /// it.
    fn only_header(s: &ClientState) -> String {
        assert_eq!(s.log.len(), 1, "one batch logged");
        s.log_header(&s.log[0].header)
    }

    /// A batch an answer caused, carrying `events`: seat 1 confirmed.
    fn answered_batch(events: Vec<Event>) -> LogBatch {
        LogBatch {
            header: BatchHeader::Answer {
                by: InvestigatorId(1),
                what: Answered::Confirm,
            },
            events,
        }
    }

    /// A `Hello` naming the prompt at log position `prompt`, carrying the
    /// event log `log`.
    fn hello_at(prompt: i64, log: Vec<LogBatch>) -> ServerMessage {
        ServerMessage::Hello {
            build: protocol::build_id().to_string(),
            you: ACCOUNT_1,
            creator: ACCOUNT_1,
            members: Vec::new(),
            assigned: Assignment::all_to(ACCOUNT_1, [InvestigatorId(1)]),
            online: BTreeSet::from([ACCOUNT_1]),
            prompt: LogPosition(prompt),
            state: Box::new(sample_state()),
            outcome: EngineOutcome::Done,
            log,
        }
    }

    fn started(difficulty: i8) -> Event {
        Event::SkillTestStarted {
            investigator: InvestigatorId(1),
            skill: SkillKind::Willpower,
            difficulty,
        }
    }

    fn succeeded(margin: i8) -> Event {
        Event::SkillTestSucceeded {
            investigator: InvestigatorId(1),
            skill: SkillKind::Willpower,
            margin,
        }
    }

    fn sample_state() -> GameState {
        GameStateBuilder::new()
            .with_investigator(test_support::test_investigator(1))
            .build()
    }

    #[test]
    fn hello_sets_game_and_clears_rejection() {
        let mut s = ClientState {
            last_rejection: Some("stale".into()),
            ..Default::default()
        };
        reduce(&mut s, hello_at(0, Vec::new()));
        assert!(s.game.is_some());
        assert_eq!(s.outcome, Some(EngineOutcome::Done));
        assert_eq!(s.last_rejection, None);
    }

    /// The JSON frame of a `Hello` from build `build`, carrying the event log
    /// `log`.
    fn hello_frame(build: &str, log: Vec<LogBatch>) -> String {
        hello_frame_of(build, sample_state(), log)
    }

    /// The JSON frame of a `Hello` from build `build`, carrying `state` and
    /// the event log `log`.
    fn hello_frame_of(build: &str, state: GameState, log: Vec<LogBatch>) -> String {
        serde_json::to_string(&ServerMessage::Hello {
            build: build.to_string(),
            you: ACCOUNT_1,
            creator: ACCOUNT_1,
            members: Vec::new(),
            assigned: Assignment::all_to(ACCOUNT_1, [InvestigatorId(1)]),
            online: BTreeSet::from([ACCOUNT_1]),
            prompt: LogPosition(0),
            state: Box::new(state),
            outcome: EngineOutcome::Done,
            log,
        })
        .expect("a Hello serializes")
    }

    /// A build id that is not this client's.
    fn another_build() -> String {
        format!("not-{}", protocol::build_id())
    }

    #[test]
    fn a_hello_from_this_build_connects_with_its_state() {
        let mut s = ClientState::default();
        let received = receive(
            &mut s,
            &cards::TEST_REGISTRY,
            &hello_frame(
                protocol::build_id(),
                vec![LogBatch::setup(vec![Event::ScenarioStarted])],
            ),
        );
        assert_eq!(received, Received::Hello);
        assert_eq!(s.status, ConnStatus::Connected);
        assert!(s.game.is_some(), "the Hello's state is reduced in");
        assert_eq!(s.log.len(), 1, "setup's events are logged");
    }

    /// The JSON frame of a `Hello` from this build seating one investigator
    /// whose investigator card has the code `code`.
    fn hello_frame_seating(code: &str) -> String {
        let mut investigator = test_support::test_investigator(1);
        investigator.investigator_card.code = CardCode::new(code);
        hello_frame_of(
            protocol::build_id(),
            GameStateBuilder::new()
                .with_investigator(investigator)
                .build(),
            vec![LogBatch::setup(vec![Event::ScenarioStarted])],
        )
    }

    /// Assert `frame` is refused as a version mismatch, taking nothing in.
    fn assert_refused_as_skew(frame: &str) {
        let mut s = ClientState::default();
        let received = receive(&mut s, &cards::TEST_REGISTRY, frame);
        assert_eq!(received, Received::VersionMismatch);
        assert_eq!(s.status, ConnStatus::VersionMismatch);
        assert_eq!(s.game, None, "a skewed Hello's state is not taken");
        assert!(s.log.is_empty(), "a skewed Hello's events are not logged");
    }

    #[test]
    fn a_hello_seating_an_investigator_this_corpus_lacks_is_a_version_mismatch() {
        // A dev server whose corpus gained an investigator this bundle's
        // doesn't have: the build ids agree ("dev"), the state deserializes,
        // and the board's capacity lookup would panic on the seat. The code
        // is ArkhamDB-shaped on purpose, standing in for a card from a newer
        // corpus than the test registry's.
        assert_refused_as_skew(&hello_frame_seating("99999"));
    }

    #[test]
    fn a_hello_seating_a_card_that_is_not_an_investigator_is_a_version_mismatch() {
        // The code resolves, but to an asset (Machete 01020): the capacity
        // lookup panics on this too.
        assert_refused_as_skew(&hello_frame_seating("01020"));
    }

    /// The JSON frame of a `Lobby` from build `build`, created by account 1
    /// with account 2 a member too, and `joined` as given.
    fn lobby_frame(build: &str, joined: bool) -> String {
        let mut lobby = Lobby::new(
            ScenarioId::new("the-gathering"),
            ACCOUNT_1,
            vec![Member {
                account: ACCOUNT_1,
                display_name: "Tal".to_string(),
            }],
        );
        lobby.join(Member {
            account: AccountId(2),
            display_name: "Sam".to_string(),
        });
        serde_json::to_string(&ServerMessage::Lobby {
            build: build.to_string(),
            you: AccountId(2),
            view: lobby.view(),
            joined,
        })
        .expect("a Lobby serializes")
    }

    #[test]
    fn a_lobby_from_this_build_shows_the_lobby() {
        let mut s = ClientState::default();
        let received = receive(
            &mut s,
            &cards::TEST_REGISTRY,
            &lobby_frame(protocol::build_id(), true),
        );
        assert_eq!(received, Received::Lobby);
        assert_eq!(s.status, ConnStatus::InLobby);
        assert_eq!(s.you, Some(AccountId(2)));
        assert_eq!(s.lobby.map(|lobby| lobby.members.len()), Some(2));
        assert!(s.joined);
    }

    #[test]
    fn a_lobby_from_another_build_is_a_version_mismatch_that_reduces_nothing() {
        let mut s = ClientState::default();
        let received = receive(
            &mut s,
            &cards::TEST_REGISTRY,
            &lobby_frame(&another_build(), true),
        );
        assert_eq!(received, Received::VersionMismatch);
        assert_eq!(s.status, ConnStatus::VersionMismatch);
        assert_eq!(s.lobby, None);
    }

    #[test]
    fn the_joined_banner_outlasts_the_lobbies_after_it() {
        let mut s = ClientState::default();
        receive(
            &mut s,
            &cards::TEST_REGISTRY,
            &lobby_frame(protocol::build_id(), true),
        );
        receive(
            &mut s,
            &cards::TEST_REGISTRY,
            &lobby_frame(protocol::build_id(), false),
        );
        assert!(s.joined, "a later Lobby is someone else's change");
    }

    #[test]
    fn a_hello_ends_the_lobby() {
        let mut s = ClientState::default();
        receive(
            &mut s,
            &cards::TEST_REGISTRY,
            &lobby_frame(protocol::build_id(), false),
        );
        receive(
            &mut s,
            &cards::TEST_REGISTRY,
            &hello_frame(protocol::build_id(), Vec::new()),
        );
        assert_eq!(s.status, ConnStatus::Connected);
        assert_eq!(s.lobby, None);
    }

    #[test]
    fn a_hello_from_another_build_is_a_version_mismatch_that_reduces_nothing() {
        let mut s = ClientState::default();
        let received = receive(
            &mut s,
            &cards::TEST_REGISTRY,
            &hello_frame(
                &another_build(),
                vec![LogBatch::setup(vec![Event::ScenarioStarted])],
            ),
        );
        assert_eq!(received, Received::VersionMismatch);
        assert_eq!(s.status, ConnStatus::VersionMismatch);
        assert_eq!(s.game, None, "a mismatched Hello's state is not taken");
        assert!(
            s.log.is_empty(),
            "a mismatched Hello's events are not logged"
        );
    }

    #[test]
    fn a_hello_from_another_build_is_a_version_mismatch_even_when_the_rest_does_not_parse() {
        // Another build's `state` may be any shape; only `build` is read.
        let frame = format!(
            r#"{{"hello":{{"build":"{}","prompt":"seven","state":[1,2],"novel":{{}}}}}}"#,
            another_build()
        );
        let mut s = ClientState::default();
        assert_eq!(
            receive(&mut s, &cards::TEST_REGISTRY, &frame),
            Received::VersionMismatch
        );
        assert_eq!(s.status, ConnStatus::VersionMismatch);
    }

    #[test]
    fn a_frame_that_does_not_parse_is_a_version_mismatch() {
        let mut s = ClientState::default();
        assert_eq!(
            receive(&mut s, &cards::TEST_REGISTRY, r#"{"novel":{}}"#),
            Received::VersionMismatch
        );
        assert_eq!(s.status, ConnStatus::VersionMismatch);
    }

    #[test]
    fn an_applied_frame_is_reduced_without_touching_the_status() {
        let mut s = ClientState {
            status: ConnStatus::Connected,
            ..ClientState::default()
        };
        let frame = serde_json::to_string(&applied_at(0, vec![Event::ScenarioStarted]))
            .expect("an Applied serializes");
        assert_eq!(
            receive(&mut s, &cards::TEST_REGISTRY, &frame),
            Received::Message
        );
        assert_eq!(s.status, ConnStatus::Connected);
        assert_eq!(s.log.len(), 1, "the Applied's batch is logged");
    }

    #[test]
    fn applied_updates_game_and_outcome() {
        // Seed a pending rejection to prove Applied leaves it untouched
        // (only Hello clears it).
        let mut s = ClientState {
            last_rejection: Some("stale".into()),
            ..Default::default()
        };
        reduce(&mut s, applied_at(0, Vec::new()));
        assert!(s.game.is_some());
        assert_eq!(s.outcome, Some(EngineOutcome::Done));
        assert_eq!(s.last_rejection.as_deref(), Some("stale"));
    }

    #[test]
    fn applied_logs_the_batch_and_captures_difficulty() {
        let mut s = ClientState::default();
        reduce(
            &mut s,
            applied_at(
                0,
                vec![Event::SkillTestStarted {
                    investigator: InvestigatorId(1),
                    skill: SkillKind::Willpower,
                    difficulty: 3,
                }],
            ),
        );
        assert_eq!(s.last_skill_test_difficulty, Some(3));
        assert_eq!(s.log.len(), 1, "the batch is logged");
    }

    /// Regression for #787: the reveal and the outcome can land in different
    /// batches when an ST.4 effect suspends for input, and the latch carries the
    /// token over.
    #[test]
    fn applied_latches_the_revealed_token_across_batches() {
        let mut s = ClientState::default();
        reduce(
            &mut s,
            applied_at(
                0,
                vec![Event::ChaosTokenRevealed {
                    token: ChaosToken::Tablet,
                    resolution: TokenResolution::Modifier(-2),
                }],
            ),
        );
        assert_eq!(
            s.last_revealed_token,
            Some(RevealedToken {
                token: ChaosToken::Tablet,
                resolution: TokenResolution::Modifier(-2),
            })
        );
        // The next batch carries the outcome and no reveal; the latch survives.
        reduce(
            &mut s,
            applied_at(
                1,
                vec![Event::SkillTestFailed {
                    investigator: InvestigatorId(1),
                    skill: SkillKind::Combat,
                    reason: FailureReason::Total,
                    by: 1,
                }],
            ),
        );
        assert_eq!(
            s.last_revealed_token,
            Some(RevealedToken {
                token: ChaosToken::Tablet,
                resolution: TokenResolution::Modifier(-2),
            }),
            "a batch without a reveal leaves the latch alone"
        );
    }

    /// A test whose determination is already known draws no token at all, so the
    /// previous test's token must not survive into it.
    #[test]
    fn a_new_test_clears_the_previous_tests_token() {
        let mut s = ClientState {
            last_revealed_token: Some(RevealedToken {
                token: ChaosToken::Tablet,
                resolution: TokenResolution::Modifier(-2),
            }),
            ..Default::default()
        };
        reduce(
            &mut s,
            applied_at(
                0,
                vec![Event::SkillTestStarted {
                    investigator: InvestigatorId(1),
                    skill: SkillKind::Willpower,
                    difficulty: 3,
                }],
            ),
        );
        assert_eq!(
            s.last_revealed_token, None,
            "a started test clears the token the previous one drew"
        );
    }

    /// A batch carrying the start *and* the reveal — the common, non-suspending
    /// case — still ends with the token latched.
    #[test]
    fn a_start_and_reveal_in_one_batch_latches_the_token() {
        let mut s = ClientState::default();
        reduce(
            &mut s,
            applied_at(
                0,
                vec![
                    Event::SkillTestStarted {
                        investigator: InvestigatorId(1),
                        skill: SkillKind::Willpower,
                        difficulty: 3,
                    },
                    Event::ChaosTokenRevealed {
                        token: ChaosToken::Numeric(1),
                        resolution: TokenResolution::Modifier(1),
                    },
                ],
            ),
        );
        assert_eq!(
            s.last_revealed_token,
            Some(RevealedToken {
                token: ChaosToken::Numeric(1),
                resolution: TokenResolution::Modifier(1),
            })
        );
    }

    /// The latches a client held before, from another test.
    fn holding_stale_latches() -> ClientState {
        ClientState {
            last_skill_test_difficulty: Some(3),
            last_revealed_token: Some(RevealedToken {
                token: ChaosToken::Tablet,
                resolution: TokenResolution::Modifier(-2),
            }),
            last_skill_test_result: Some(succeeded(1)),
            ..Default::default()
        }
    }

    /// A reconnect at the acknowledge pause: the test started in one batch,
    /// and its token and result arrived in the next.
    #[test]
    fn hello_rebuilds_the_latches_from_its_log() {
        let mut s = holding_stale_latches();
        let revealed = Event::ChaosTokenRevealed {
            token: ChaosToken::Numeric(-1),
            resolution: TokenResolution::Modifier(-1),
        };
        reduce(
            &mut s,
            hello_at(
                2,
                vec![
                    LogBatch::setup(vec![Event::ScenarioStarted]),
                    answered_batch(vec![started(4)]),
                    answered_batch(vec![revealed, succeeded(2)]),
                ],
            ),
        );
        assert_eq!(s.last_skill_test_difficulty, Some(4));
        assert_eq!(
            s.last_revealed_token,
            Some(RevealedToken {
                token: ChaosToken::Numeric(-1),
                resolution: TokenResolution::Modifier(-1),
            })
        );
        assert_eq!(s.last_skill_test_result, Some(succeeded(2)));
    }

    /// A reconnect after a test ended: its result is in the log, but so is the
    /// teardown, so no result shows.
    #[test]
    fn hello_whose_log_ends_a_test_shows_no_result() {
        let mut s = holding_stale_latches();
        reduce(
            &mut s,
            hello_at(
                2,
                vec![
                    LogBatch::setup(vec![Event::ScenarioStarted]),
                    answered_batch(vec![started(4), succeeded(2)]),
                    answered_batch(vec![Event::SkillTestEnded {
                        investigator: InvestigatorId(1),
                    }]),
                ],
            ),
        );
        assert_eq!(s.last_skill_test_result, None);
    }

    /// A reconnect mid-test, before the token is revealed: the difficulty
    /// shows, and no token does.
    #[test]
    fn hello_whose_log_stops_before_the_token_shows_the_difficulty_and_no_token() {
        let mut s = holding_stale_latches();
        reduce(
            &mut s,
            hello_at(
                1,
                vec![
                    LogBatch::setup(vec![Event::ScenarioStarted]),
                    answered_batch(vec![started(4)]),
                ],
            ),
        );
        assert_eq!(s.last_skill_test_difficulty, Some(4));
        assert_eq!(s.last_revealed_token, None);
        assert_eq!(s.last_skill_test_result, None);
    }

    #[test]
    fn hello_with_no_skill_test_in_its_log_clears_the_retained_latches() {
        let mut s = holding_stale_latches();
        reduce(
            &mut s,
            hello_at(0, vec![LogBatch::setup(vec![Event::ScenarioStarted])]),
        );
        assert_eq!(
            s.last_skill_test_difficulty, None,
            "Hello clears the retained difficulty"
        );
        assert_eq!(
            s.last_revealed_token, None,
            "Hello clears the retained token, so a reconnect shows no stale draw"
        );
        assert_eq!(
            s.last_skill_test_result, None,
            "and the retained result, for the same reason"
        );
    }

    /// Regression for #853: the resolution outlives the batch that determined it, because a
    /// reaction on `SkillTestResolved` puts the acknowledge pause in a batch of
    /// its own — an *empty* one, on the board that found this.
    #[test]
    fn applied_latches_the_resolution_across_batches() {
        let mut s = ClientState::default();
        reduce(&mut s, applied_at(0, vec![started(3), succeeded(0)]));
        assert_eq!(s.last_skill_test_result, Some(succeeded(0)));
        reduce(&mut s, applied_at(1, Vec::new()));
        assert_eq!(
            s.last_skill_test_result,
            Some(succeeded(0)),
            "the acknowledge pause's empty batch leaves the latch alone"
        );
    }

    /// ST.8 teardown releases it: past the end of its own test the result is no
    /// longer the one the panel would render, and the modal's other guard — an
    /// un-anchored `Confirm` (ADR 0011) — should not be all that stands between
    /// a stale result and the next acknowledge-shaped pause.
    #[test]
    fn the_end_of_a_test_clears_its_result() {
        let mut s = ClientState::default();
        reduce(&mut s, applied_at(0, vec![started(3), succeeded(0)]));
        reduce(
            &mut s,
            applied_at(
                1,
                vec![Event::SkillTestEnded {
                    investigator: InvestigatorId(1),
                }],
            ),
        );
        assert_eq!(s.last_skill_test_result, None);
    }

    /// A new test clears the previous one's result, as it clears its token: the
    /// panel must never pair this test's difficulty with the last one's outcome.
    #[test]
    fn a_new_test_clears_the_previous_tests_result() {
        let mut s = ClientState {
            last_skill_test_result: Some(succeeded(4)),
            ..Default::default()
        };
        reduce(&mut s, applied_at(0, vec![started(2)]));
        assert_eq!(s.last_skill_test_result, None);
    }

    /// The batch walk is ordered, which is what lets one batch carry the end of
    /// one test and the start of the next: the teardown clears, and then the new
    /// test's difficulty lands rather than being wiped by an earlier-in-batch
    /// event processed later.
    #[test]
    fn one_batch_can_end_a_test_and_start_the_next() {
        let mut s = ClientState::default();
        reduce(&mut s, applied_at(0, vec![started(3), succeeded(0)]));
        reduce(
            &mut s,
            applied_at(
                1,
                vec![
                    Event::SkillTestEnded {
                        investigator: InvestigatorId(1),
                    },
                    started(5),
                ],
            ),
        );
        assert_eq!(
            s.last_skill_test_result, None,
            "the first test's result is gone"
        );
        assert_eq!(
            s.last_skill_test_difficulty,
            Some(5),
            "and the second test's difficulty is the live one"
        );
    }

    #[test]
    fn an_engine_refusal_shows_its_reason_without_touching_game() {
        let mut s = ClientState {
            game: Some(sample_state()),
            outcome: Some(EngineOutcome::Done),
            ..Default::default()
        };
        let before = s.game.clone();
        reduce(
            &mut s,
            ServerMessage::Rejected(Refusal::Engine("not your turn".into())),
        );
        assert_eq!(s.last_rejection.as_deref(), Some("not your turn"));
        assert_eq!(s.game, before);
        assert_eq!(s.outcome, Some(EngineOutcome::Done));
    }

    #[test]
    fn a_stale_prompt_refusal_pushes_nothing() {
        let mut s = ClientState::default();
        reduce(
            &mut s,
            hello_at(4, vec![LogBatch::setup(vec![Event::ScenarioStarted])]),
        );
        let before = s.clone();

        reduce(&mut s, ServerMessage::Rejected(Refusal::StalePrompt));

        assert_eq!(s, before, "the newer state is already on its way");
    }

    #[test]
    fn a_failed_refusal_shows_a_save_error() {
        let mut s = ClientState::default();
        reduce(&mut s, ServerMessage::Rejected(Refusal::Failed));
        assert_eq!(
            s.last_rejection.as_deref(),
            Some("Couldn't save, try again.")
        );
    }

    #[test]
    fn an_unrecordable_refusal_shows_a_generic_error_not_a_retry() {
        let mut s = ClientState::default();
        reduce(&mut s, ServerMessage::Rejected(Refusal::Unrecordable));
        assert_eq!(
            s.last_rejection.as_deref(),
            Some("Something went wrong. Reload if it keeps happening.")
        );
    }

    #[test]
    fn a_failed_lobby_refusal_shows_a_save_error() {
        let mut s = ClientState::default();
        reduce(
            &mut s,
            ServerMessage::LobbyRefused {
                reason: LobbyRefusal::Failed,
            },
        );
        assert_eq!(s.toast.as_deref(), Some("Couldn't save, try again."));
    }

    #[test]
    fn a_malformed_refusal_shows_a_generic_error() {
        let mut s = ClientState::default();
        reduce(&mut s, ServerMessage::Rejected(Refusal::Malformed));
        assert_eq!(
            s.last_rejection.as_deref(),
            Some("Something went wrong. Reload if it keeps happening.")
        );
    }

    #[test]
    fn hello_names_the_prompt_every_submit_answers() {
        let mut s = ClientState::default();
        reduce(&mut s, hello_at(7, Vec::new()));
        assert_eq!(s.prompt, LogPosition(7));
    }

    #[test]
    fn an_applied_moves_the_prompt_on() {
        let mut s = ClientState::default();
        reduce(&mut s, hello_at(7, Vec::new()));
        reduce(&mut s, applied_at(7, Vec::new()));
        assert_eq!(s.prompt, LogPosition(8));
    }

    /// The attach race: a socket can be sent an `Applied` its `Hello` already
    /// includes.
    #[test]
    fn an_applied_the_hello_already_included_is_not_logged_twice() {
        let mut s = ClientState::default();
        reduce(
            &mut s,
            hello_at(3, vec![LogBatch::setup(vec![Event::ScenarioStarted])]),
        );
        let before = s.clone();

        reduce(&mut s, applied_at(2, vec![Event::ScenarioStarted]));

        assert_eq!(s, before, "the Applied for position 2 is dropped");
    }

    /// Seat 2 picked "Fight: Ghoul Priest". An account holding nobody reads
    /// the pick under seat 2's name.
    #[test]
    fn another_investigators_pick_is_logged_under_their_name_and_label() {
        let mut s = watching();
        reduce(
            &mut s,
            applied_by(
                2,
                Answered::Pick {
                    label: "Fight: Ghoul Priest".into(),
                    hidden: false,
                },
            ),
        );
        assert_eq!(only_header(&s), "Test Investigator 2: Fight: Ghoul Priest");
    }

    #[test]
    fn a_commit_is_logged_with_the_cards_it_committed() {
        let mut s = watching();
        reduce(
            &mut s,
            applied_by(
                1,
                Answered::PickMultiple {
                    picking: MultiPick::Commit,
                    labels: vec!["Guts".into(), "Overpower".into()],
                    hidden: false,
                },
            ),
        );
        assert_eq!(
            only_header(&s),
            "Test Investigator 1: Commit Guts, Overpower"
        );
    }

    /// The account holding seat 1 reads which cards it mulliganed.
    #[test]
    fn a_mulligan_is_logged_with_the_cards_it_redrew() {
        let mut s = watching().you_hold_every_investigator();
        reduce(
            &mut s,
            applied_by(
                1,
                Answered::PickMultiple {
                    picking: MultiPick::Mulligan,
                    labels: vec!["Guts".into(), "Overpower".into()],
                    hidden: true,
                },
            ),
        );
        assert_eq!(
            only_header(&s),
            "Test Investigator 1: Mulligan Guts, Overpower"
        );
    }

    /// An account not holding seat 1 reads how many cards it mulliganed, in
    /// the singular for one.
    #[test]
    fn another_accounts_mulligan_of_one_card_is_logged_as_a_count() {
        let mut s = watching();
        reduce(
            &mut s,
            applied_by(
                1,
                Answered::PickMultiple {
                    picking: MultiPick::Mulligan,
                    labels: vec!["Guts".into()],
                    hidden: true,
                },
            ),
        );
        assert_eq!(only_header(&s), "Test Investigator 1: Mulligan 1 card");
    }

    /// The engine sets aside a weakness drawn into a mulligan's redraw, so
    /// `WeaknessSetAside` also arrives in an answer's batch, not only in
    /// setup's: it is masked there too, for an account not holding seat 1.
    #[test]
    fn a_weakness_set_aside_in_a_mulligan_batch_is_masked_for_another_account() {
        let weakness = Event::WeaknessSetAside {
            investigator: InvestigatorId(1),
            // Cover Up, a weakness.
            code: CardCode::new("01007"),
        };
        for (you, line) in [
            (
                ACCOUNT_1,
                "WeaknessSetAside { investigator: InvestigatorId(1), code: CardCode(\"01007\") }",
            ),
            (
                ACCOUNT_2,
                "WeaknessSetAside { investigator: InvestigatorId(1), code: <hidden> }",
            ),
        ] {
            let mut s = signed_in(you);
            reduce(
                &mut s,
                ServerMessage::Applied(Applied {
                    events: vec![weakness.clone()],
                    ..applied(
                        1,
                        Answered::PickMultiple {
                            picking: MultiPick::Mulligan,
                            labels: vec!["Guts".into()],
                            hidden: true,
                        },
                    )
                }),
            );
            assert_eq!(s.log.len(), 1, "one batch logged");
            assert_eq!(s.log_line(&s.log[0].events[0]), line, "as {you:?}");
        }
    }

    #[test]
    fn a_hand_size_discard_is_logged_with_the_cards_it_discarded() {
        let mut s = watching();
        reduce(
            &mut s,
            applied_by(
                1,
                Answered::PickMultiple {
                    picking: MultiPick::HandSizeDiscard,
                    labels: vec!["Guts".into()],
                    hidden: false,
                },
            ),
        );
        assert_eq!(only_header(&s), "Test Investigator 1: Discard Guts");
    }

    #[test]
    fn an_empty_commit_is_logged_as_committing_nothing() {
        let mut s = watching();
        reduce(
            &mut s,
            applied_by(
                1,
                Answered::PickMultiple {
                    picking: MultiPick::Commit,
                    labels: Vec::new(),
                    hidden: false,
                },
            ),
        );
        assert_eq!(only_header(&s), "Test Investigator 1: Commit no cards");
    }

    /// A multi-pick on a frame that takes none says only what was picked.
    #[test]
    fn a_multi_pick_on_an_unrecognised_frame_is_logged_as_a_pick() {
        let mut s = watching();
        reduce(
            &mut s,
            applied_by(
                1,
                Answered::PickMultiple {
                    picking: MultiPick::Unrecognised,
                    labels: vec!["Guts".into()],
                    hidden: false,
                },
            ),
        );
        assert_eq!(only_header(&s), "Test Investigator 1: Pick Guts");
    }

    #[test]
    fn an_empty_mulligan_is_logged_as_keeping_the_opening_hand() {
        let mut s = watching();
        reduce(
            &mut s,
            applied_by(
                1,
                Answered::PickMultiple {
                    picking: MultiPick::Mulligan,
                    labels: Vec::new(),
                    hidden: true,
                },
            ),
        );
        assert_eq!(only_header(&s), "Test Investigator 1: Keep opening hand");
    }

    #[test]
    fn a_pass_is_logged() {
        let mut s = watching();
        reduce(&mut s, applied_by(2, Answered::Pass));
        assert_eq!(only_header(&s), "Test Investigator 2: Pass");
    }

    #[test]
    fn a_confirm_is_logged() {
        let mut s = watching();
        reduce(&mut s, applied_by(1, Answered::Confirm));
        assert_eq!(only_header(&s), "Test Investigator 1: Confirm");
    }

    #[test]
    fn a_confirm_of_the_encounter_draw_is_logged_as_the_draw() {
        let mut s = watching();
        reduce(&mut s, applied_by(1, Answered::DrawEncounterCard));
        assert_eq!(only_header(&s), "Test Investigator 1: Draw encounter card");
    }

    #[test]
    fn applied_logs_its_events_under_the_header() {
        let mut s = ClientState::default();
        reduce(&mut s, applied_at(0, vec![Event::ScenarioStarted]));
        assert_eq!(s.log.len(), 1);
        assert_eq!(s.log[0].events, vec![Event::ScenarioStarted]);
    }

    #[test]
    fn consecutive_applied_accumulate_in_order() {
        let mut s = ClientState::default();
        reduce(&mut s, applied_at(0, vec![Event::ScenarioStarted]));
        reduce(&mut s, applied_at(1, Vec::new()));
        let events: Vec<usize> = s.log.iter().map(|b| b.events.len()).collect();
        assert_eq!(events, vec![1, 0]);
    }

    #[test]
    fn rejected_pushes_no_batch() {
        let mut s = ClientState::default();
        reduce(
            &mut s,
            ServerMessage::Rejected(Refusal::Engine("nope".into())),
        );
        assert!(s.log.is_empty(), "rejection pushes no batch");
    }

    #[test]
    fn hello_with_an_empty_log_clears_the_held_log() {
        let mut s = ClientState::default();
        s.log.push(answered_batch(Vec::new()));
        reduce(&mut s, hello_at(0, Vec::new()));
        assert!(s.log.is_empty());
    }

    #[test]
    fn hello_installs_its_log_setups_batch_first() {
        let mut s = ClientState::default();
        let log = vec![
            LogBatch::setup(vec![Event::ScenarioStarted]),
            answered_batch(vec![started(2)]),
        ];
        reduce(&mut s, hello_at(1, log.clone()));
        assert_eq!(s.log, log);
    }

    /// The client installs the log as sent: an empty setup batch stays, as
    /// the server sent it.
    #[test]
    fn hello_with_an_empty_setup_batch_installs_it_as_sent() {
        let mut s = ClientState::default();
        reduce(&mut s, hello_at(0, vec![LogBatch::setup(Vec::new())]));
        assert_eq!(s.log, vec![LogBatch::setup(Vec::new())]);
    }

    #[test]
    fn hello_replaces_the_held_log_rather_than_appending_to_it() {
        let mut s = ClientState::default();
        // Seed a prior action batch.
        s.log.push(answered_batch(vec![started(5)]));
        reduce(
            &mut s,
            hello_at(0, vec![LogBatch::setup(vec![Event::ScenarioStarted])]),
        );
        assert_eq!(s.log, vec![LogBatch::setup(vec![Event::ScenarioStarted])]);
    }

    /// A `Hello` of the same length as the log held is still another log, so
    /// its rows are told apart from the held ones by the epoch.
    #[test]
    fn hello_starts_a_new_log_epoch_even_at_the_held_length() {
        let mut s = ClientState::default();
        s.log.push(answered_batch(vec![started(5)]));
        let before = s.log_epoch;
        reduce(&mut s, hello_at(0, vec![answered_batch(vec![started(2)])]));
        assert_ne!(s.log_epoch, before);
    }

    #[test]
    fn applied_extends_the_log_within_its_epoch() {
        let mut s = ClientState::default();
        reduce(&mut s, hello_at(0, Vec::new()));
        let epoch = s.log_epoch;
        reduce(&mut s, applied_at(0, vec![Event::ScenarioStarted]));
        assert_eq!(s.log_epoch, epoch);
    }

    #[test]
    fn a_restart_close_waits_as_restarting() {
        for current in [ConnStatus::Connected, ConnStatus::Reconnecting] {
            assert_eq!(
                current.retrying_after(SocketEnding::Restarting),
                ConnStatus::Restarting,
                "from {current:?}"
            );
        }
    }

    #[test]
    fn a_drop_while_restarting_stays_restarting() {
        // While the server is down its connects are refused, which the browser
        // reports as 1006: a disconnect, which mustn't flicker the banner to
        // "Reconnecting…".
        assert_eq!(
            ConnStatus::Restarting.retrying_after(SocketEnding::Disconnected),
            ConnStatus::Restarting
        );
    }

    #[test]
    fn a_drop_otherwise_waits_as_reconnecting() {
        for current in [
            ConnStatus::Connecting,
            ConnStatus::Connected,
            ConnStatus::Reconnecting,
            ConnStatus::Home,
            ConnStatus::InLobby,
        ] {
            assert_eq!(
                current.retrying_after(SocketEnding::Disconnected),
                ConnStatus::Reconnecting,
                "from {current:?}"
            );
        }
    }

    #[test]
    fn a_created_game_with_its_id_is_created() {
        let game_id = GameId::new("0b6f3f9e-2d1c-4e7a-9c3b-5a8d7e6f1a2b");
        assert_eq!(
            CreateAnswer::from_response(Some(201), Some(game_id.clone())),
            CreateAnswer::Created(game_id)
        );
    }

    #[test]
    fn a_401_is_unauthorized() {
        assert_eq!(
            CreateAnswer::from_response(Some(401), None),
            CreateAnswer::Unauthorized
        );
    }

    #[test]
    fn another_status_is_failed_whatever_its_body() {
        let game_id = GameId::new("0b6f3f9e-2d1c-4e7a-9c3b-5a8d7e6f1a2b");
        for status in [500, 503, 404, 302] {
            assert_eq!(
                CreateAnswer::from_response(Some(status), Some(game_id.clone())),
                CreateAnswer::Failed,
                "status {status}"
            );
            assert_eq!(
                CreateAnswer::from_response(Some(status), None),
                CreateAnswer::Failed,
                "status {status}"
            );
        }
    }

    #[test]
    fn a_success_whose_body_does_not_decode_is_failed() {
        assert_eq!(
            CreateAnswer::from_response(Some(201), None),
            CreateAnswer::Failed
        );
    }

    #[test]
    fn no_response_is_failed() {
        assert_eq!(
            CreateAnswer::from_response(None, None),
            CreateAnswer::Failed
        );
    }

    #[test]
    fn a_204_to_a_delete_is_deleted() {
        assert_eq!(DeleteAnswer::from_status(Some(204)), DeleteAnswer::Deleted);
    }

    #[test]
    fn a_404_to_a_delete_is_not_found() {
        assert_eq!(DeleteAnswer::from_status(Some(404)), DeleteAnswer::NotFound);
    }

    #[test]
    fn a_401_to_a_delete_is_unauthorized() {
        assert_eq!(
            DeleteAnswer::from_status(Some(401)),
            DeleteAnswer::Unauthorized
        );
    }

    #[test]
    fn another_status_to_a_delete_is_failed() {
        for status in [200, 403, 500, 503] {
            assert_eq!(
                DeleteAnswer::from_status(Some(status)),
                DeleteAnswer::Failed,
                "status {status}"
            );
        }
    }

    #[test]
    fn no_response_to_a_delete_is_failed() {
        assert_eq!(DeleteAnswer::from_status(None), DeleteAnswer::Failed);
    }

    #[test]
    fn a_failed_create_on_your_games_says_so_and_keeps_the_page() {
        let mut state = ClientState {
            status: ConnStatus::Home,
            ..ClientState::default()
        };
        state.create_failed();
        assert_eq!(
            state.toast.as_deref(),
            Some("Couldn't create a game, try again.")
        );
        assert_eq!(state.status, ConnStatus::Home);
    }
}
