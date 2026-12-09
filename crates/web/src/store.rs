//! Reactive client store: `ClientState` + the pure `ServerMessage` reducer.

use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::{EngineOutcome, InputRequest, OptionTarget, Responder};
use game_core::event::Event;
use game_core::state::investigator::InvestigatorId;
use game_core::state::{ChaosToken, Continuation, GameState, TokenResolution};
use leptos::prelude::*;
use protocol::lobby::{LobbyRefusal, LobbyView, Member, MAX_PICKS};
use protocol::logged_answer::LoggedResponse;
use protocol::{
    AccountId, Applied, Assignment, GameEntry, GameId, LogPosition, Refusal, ServerMessage,
    SignInMethod, SignedIn,
};

use crate::card_modal::CardArea;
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
/// ([`Refusal::Malformed`], [`Refusal::NotYours`]). The detail goes to the
/// console.
const CLIENT_BUG: &str = "Something went wrong. Reload if it keeps happening.";

/// One applied submit's worth of events, for the event-log view.
///
/// It keeps what caused it rather than a rendered header, so the log decides
/// what to print when it draws the batch: a card only the investigator who
/// looked may see is named only to the account holding them *then*
/// ([`ClientState::log_header`], [`ClientState::log_line`]).
#[derive(Debug, Clone, PartialEq)]
pub struct LogBatch {
    /// What caused the batch.
    pub header: BatchHeader,
    /// The events emitted by that submit, in order.
    pub events: Vec<Event>,
}

/// What caused a [`LogBatch`]: setup, or an answer.
#[derive(Debug, Clone, PartialEq)]
pub enum BatchHeader {
    /// The batch a `Hello` carries: scenario setup's events.
    Setup,
    /// An answer `by` gave to a prompt.
    Answer {
        /// The investigator who answered.
        by: InvestigatorId,
        /// What they answered.
        what: Answered,
    },
}

/// What an answer in the log answered, decided when its batch arrives from
/// the prompt it answered.
#[derive(Debug, Clone, PartialEq)]
pub enum Answered {
    /// One option picked, by its label.
    Pick {
        /// The picked option's label.
        label: String,
        /// Whether the option is a card in an area only the investigator
        /// answering looks at: a searched or looked-at deck
        /// ([`CardArea::is_hidden`]).
        hidden: bool,
    },
    /// Several options picked at once, by their labels, under what the pick
    /// did.
    PickMultiple {
        /// What the pick did.
        picking: MultiPick,
        /// Each picked option's label, in order.
        labels: Vec<String>,
        /// Whether the picked cards are seen only by the investigator
        /// answering: a mulligan's, from a hand the others see face down.
        hidden: bool,
    },
    /// A pass.
    Pass,
    /// The Mythos draw: the `Confirm` anchored to the encounter deck
    /// (ADR 0011).
    DrawEncounterCard,
    /// Any other `Confirm`.
    Confirm,
}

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
    /// refused, or who reassigned an investigator to whom. Set by
    /// `LobbyRefused` and `Assigned`, cleared by `Hello`, and dismissed by the
    /// toast itself after a while.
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
    /// Cleared by `Hello`.
    pub last_skill_test_difficulty: Option<i8>,
    /// The chaos token drawn by the most recent reveal, captured from
    /// `Event::ChaosTokenRevealed` with how it resolved. Latched for the same
    /// reason as the difficulty: a symbol token whose ST.4 effect suspends for
    /// input puts the reveal in an earlier batch than the outcome.
    /// Cleared by a new test's `SkillTestStarted` and by `Hello`.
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
    /// Cleared by `SkillTestEnded`, by a new test's `SkillTestStarted`, and by
    /// `Hello`.
    pub last_skill_test_result: Option<Event>,
    /// Full accumulated event history, grouped per applied submit, oldest
    /// first. Cleared by `Hello`. The event-log panel renders this.
    pub log: Vec<LogBatch>,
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
    /// listing, and a toast says why a delete didn't go through.
    pub fn delete_answered(&mut self, game_id: &GameId, answer: DeleteAnswer) {
        let toast = match answer {
            DeleteAnswer::Deleted => None,
            DeleteAnswer::NotFound => Some("This game was already deleted"),
            DeleteAnswer::Failed => Some("Couldn't delete the game, try again."),
        };
        if answer != DeleteAnswer::Failed {
            if let Some(games) = &mut self.games {
                games.retain(|entry| entry.game_id != *game_id);
            }
        }
        if let Some(toast) = toast {
            self.toast = Some(toast.to_owned());
        }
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
    /// Anything else: refused, or the server failed.
    Failed,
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
    /// A `Hello` from another build, or a frame that didn't parse: the status
    /// is `VersionMismatch`, nothing was reduced, and the transport stops.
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
/// as what they carry. A frame that doesn't parse is a wire-format skew too.
pub fn receive(state: &mut ClientState, frame: &str) -> Received {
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
            prompt,
            state: s,
            outcome,
            events,
        } => {
            state.start_strip = state
                .lobby
                .take()
                .map(|lobby| start_strip(&lobby, &s, &assigned));
            state.you = Some(you);
            state.creator = Some(creator);
            state.members = members;
            state.assigned = assigned;
            state.last_submit = None;
            state.toast = None;
            state.game = Some(*s);
            state.outcome = Some(outcome);
            state.prompt = prompt;
            state.last_rejection = None;
            state.last_skill_test_difficulty = None;
            state.last_revealed_token = None;
            state.last_skill_test_result = None;
            state.log = Vec::new();
            if !events.is_empty() {
                state.log.push(LogBatch {
                    header: BatchHeader::Setup,
                    events,
                });
            }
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
            response,
            prompt,
            state: s,
            events,
            outcome,
            ..
        }) => {
            // The prompt still held here is the one this answers: an earlier
            // position was dropped above, and the server answers in order.
            let answered = state.outcome.replace(outcome);
            let picking = MultiPick::answered_on(state.game.as_ref());
            state.game = Some(*s);
            state.prompt = prompt;
            let what = Answered::of(answered.as_ref(), picking, &response);
            // Walk the batch in order, latching what the result panel renders
            // from. Order matters within a batch as much as across batches:
            // `SkillTestStarted` clears the *previous* test's token and result,
            // and a batch may legitimately carry the end of one test and the
            // start of the next.
            //
            // Why latch at all: a resolution can span several apply batches, so
            // the batch holding the outcome need not be the one holding the
            // reveal, nor the one the acknowledge pause arrives on. Two known
            // splitters — an ST.4 effect that suspends for input, The
            // Gathering's Tablet dealing damage with a soak target in play,
            // and a reaction on `SkillTestResolved`, which fires in the
            // same apply as the outcome and pushes the acknowledge into a batch
            // of its own.
            for event in &events {
                match event {
                    // The difficulty announced at ST.1. Exact in current scope:
                    // the difficulty is a live query rather than a
                    // stored number, so this is the difficulty *at ST.1* and the
                    // margin is computed against the ST.6 re-read — but no
                    // in-corpus card changes an investigated location's shroud or
                    // an attacked enemy's fight or evade mid-test, so the two
                    // agree. The alternative is reading the modified difficulty
                    // off the still-live in-flight frame; that would be immune to
                    // (a) a reconnect mid-pause (`Hello` clears this cache) and
                    // (b) the first card that does move it mid-test. Revisit when
                    // either lands.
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
            let header = BatchHeader::Answer { by, what };
            state.log.push(LogBatch { header, events });
        }
        ServerMessage::Members(members) => state.members = members,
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
        Refusal::Failed(reason) => {
            leptos::logging::warn!("the server couldn't save an answer: {reason}");
            state.last_rejection = Some(SAVE_ERROR.into());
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
        LobbyRefusal::Failed(reason) => {
            leptos::logging::warn!("the server couldn't save a lobby change: {reason}");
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

/// What a multi-pick answer did, which its wire form doesn't say: a mulligan, a
/// hand-size discard and a commit all arrive as the same
/// [`LoggedResponse::PickMultiple`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MultiPick {
    /// Cards committed to a skill test.
    Commit,
    /// Cards set aside and redrawn in a setup mulligan. Always hidden: they
    /// came from a hand the other accounts see face down, and go back into
    /// the deck unseen.
    Mulligan,
    /// Cards discarded down to the Upkeep hand size.
    HandSizeDiscard,
    /// A multi-pick on any other top frame, or with no game held. No prompt
    /// takes one today, so the header names the cards without saying what
    /// they did rather than guess.
    Unrecognised,
}

impl MultiPick {
    /// What a multi-pick answered on `game` (the game before the answer
    /// applied) does, read off its top frame: a skill test's commit prompt, a
    /// mulligan, or a hand-size discard.
    fn answered_on(game: Option<&GameState>) -> Self {
        match game.and_then(|game| game.continuations.top()) {
            Some(Continuation::SkillTest(_)) => Self::Commit,
            Some(Continuation::Mulligan(_)) => Self::Mulligan,
            Some(Continuation::HandSizeDiscard(_)) => Self::HandSizeDiscard,
            _ => Self::Unrecognised,
        }
    }
}

impl Answered {
    /// What `response` answered to the prompt `answered` (the outcome the
    /// client held before the answer applied).
    ///
    /// A pick is hidden when the prompt chose among the cards of a searched
    /// or looked-at deck, the area the board shows face down to everyone else
    /// ([`CardArea::of`]). A multi-pick is what `picking` says it did, and
    /// hidden when it is a mulligan. A `Confirm` carries nothing, so it is told by the prompt it confirmed:
    /// the Mythos draw is the `Confirm` anchored to the encounter deck
    /// (ADR 0011).
    fn of(answered: Option<&EngineOutcome>, picking: MultiPick, response: &LoggedResponse) -> Self {
        let request = match answered {
            Some(EngineOutcome::AwaitingInput { request, .. }) => Some(request),
            _ => None,
        };
        match response {
            LoggedResponse::PickSingle { option } => Answered::Pick {
                label: option.label.clone(),
                hidden: request
                    .and_then(CardArea::of)
                    .is_some_and(CardArea::is_hidden),
            },
            LoggedResponse::PickMultiple { options } => Answered::PickMultiple {
                picking,
                labels: options.iter().map(|o| o.label.clone()).collect(),
                hidden: picking == MultiPick::Mulligan,
            },
            LoggedResponse::Skip => Answered::Pass,
            LoggedResponse::Confirm => {
                if request.is_some_and(|r| r.target == Some(OptionTarget::EncounterDeck)) {
                    Answered::DrawEncounterCard
                } else {
                    Answered::Confirm
                }
            }
        }
    }

    /// The answer as the log prints it to a reader who `sees_hidden` cards or
    /// doesn't. Unseen, a hidden pick reads "a card", and a hidden multi-pick
    /// counts its cards, e.g. "Mulligan 2 cards".
    fn printed(&self, sees_hidden: bool) -> String {
        match self {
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
                what.printed(self.holds(*by))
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

/// The single reactive store handed through Leptos context.
pub type StoreSignal = RwSignal<ClientState>;

/// Provide a fresh store signal into context and return it.
pub fn provide_store() -> StoreSignal {
    let signal = RwSignal::new(ClientState::default());
    provide_context(signal);
    signal
}

/// Read the store signal from context.
///
/// # Panics
///
/// Panics if no store signal is in context — a programmer error (every view
/// lives under [`provide_store`]).
pub fn use_store() -> StoreSignal {
    use_context::<StoreSignal>().expect("store signal provided at App root")
}

#[cfg(test)]
mod tests {
    use card_dsl::card_data::SkillKind;
    use card_dsl::dsl::SkillTestKind;
    use game_core::engine::{ChoiceOption, OptionId};
    use game_core::event::FailureReason;
    use game_core::scenario::ScenarioId;
    use game_core::state::{CardCode, GameStateBuilder, SkillTestId};
    use game_core::test_support;
    use protocol::lobby::{Lobby, Member};
    use protocol::logged_answer::LoggedOption;

    use super::*;

    /// An `Applied` frame answering the prompt at log position `answered`,
    /// carrying `events` and nothing else of interest: seat 1 confirmed.
    fn applied_at(answered: i64, events: Vec<Event>) -> ServerMessage {
        ServerMessage::Applied(Applied {
            answered: LogPosition(answered),
            by: InvestigatorId(1),
            response: LoggedResponse::Confirm,
            prompt: LogPosition(answered + 1),
            state: Box::new(sample_state()),
            events,
            outcome: EngineOutcome::Done,
        })
    }

    /// An `Applied` frame for the prompt at log position 0, answered by `by`
    /// with `response`, on the [`two_seats`] board.
    fn applied_by(by: u32, response: LoggedResponse) -> ServerMessage {
        ServerMessage::Applied(Applied {
            answered: LogPosition(0),
            by: InvestigatorId(by),
            response,
            prompt: LogPosition(1),
            state: Box::new(two_seats()),
            events: Vec::new(),
            outcome: EngineOutcome::Done,
        })
    }

    /// Two stock seats, named "Test Investigator 1" and "Test Investigator 2".
    fn two_seats() -> GameState {
        GameStateBuilder::new()
            .with_seat(test_support::seat(1))
            .with_seat(test_support::seat(2))
            .build()
    }

    /// A picked option labelled `label`, anchored nowhere.
    fn option(id: u32, label: &str) -> LoggedOption {
        LoggedOption {
            id: OptionId(id),
            label: label.into(),
            target: None,
            investigator: None,
        }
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

    /// [`holding`] `outcome`, signed in as `you`, with seat 1 held by
    /// [`ACCOUNT_1`] and seat 2 by [`ACCOUNT_2`].
    fn signed_in_holding(you: AccountId, outcome: EngineOutcome) -> ClientState {
        ClientState {
            you: Some(you),
            assigned: Assignment::from_iter([
                (InvestigatorId(1), ACCOUNT_1),
                (InvestigatorId(2), ACCOUNT_2),
            ]),
            ..holding(outcome)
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

    /// A `Hello` naming the prompt at log position `prompt`, carrying setup's
    /// `events`.
    fn hello_at(prompt: i64, events: Vec<Event>) -> ServerMessage {
        ServerMessage::Hello {
            build: protocol::build_id().to_string(),
            you: ACCOUNT_1,
            creator: ACCOUNT_1,
            members: Vec::new(),
            assigned: Assignment::all_to(ACCOUNT_1, [InvestigatorId(1)]),
            prompt: LogPosition(prompt),
            state: Box::new(sample_state()),
            outcome: EngineOutcome::Done,
            events,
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

    /// The JSON frame of a `Hello` from build `build`, carrying setup's
    /// `events`.
    fn hello_frame(build: &str, events: Vec<Event>) -> String {
        serde_json::to_string(&ServerMessage::Hello {
            build: build.to_string(),
            you: ACCOUNT_1,
            creator: ACCOUNT_1,
            members: Vec::new(),
            assigned: Assignment::all_to(ACCOUNT_1, [InvestigatorId(1)]),
            prompt: LogPosition(0),
            state: Box::new(sample_state()),
            outcome: EngineOutcome::Done,
            events,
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
            &hello_frame(protocol::build_id(), vec![Event::ScenarioStarted]),
        );
        assert_eq!(received, Received::Hello);
        assert_eq!(s.status, ConnStatus::Connected);
        assert!(s.game.is_some(), "the Hello's state is reduced in");
        assert_eq!(s.log.len(), 1, "setup's events are logged");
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
        let received = receive(&mut s, &lobby_frame(protocol::build_id(), true));
        assert_eq!(received, Received::Lobby);
        assert_eq!(s.status, ConnStatus::InLobby);
        assert_eq!(s.you, Some(AccountId(2)));
        assert_eq!(s.lobby.map(|lobby| lobby.members.len()), Some(2));
        assert!(s.joined);
    }

    #[test]
    fn a_lobby_from_another_build_is_a_version_mismatch_that_reduces_nothing() {
        let mut s = ClientState::default();
        let received = receive(&mut s, &lobby_frame(&another_build(), true));
        assert_eq!(received, Received::VersionMismatch);
        assert_eq!(s.status, ConnStatus::VersionMismatch);
        assert_eq!(s.lobby, None);
    }

    #[test]
    fn the_joined_banner_outlasts_the_lobbies_after_it() {
        let mut s = ClientState::default();
        receive(&mut s, &lobby_frame(protocol::build_id(), true));
        receive(&mut s, &lobby_frame(protocol::build_id(), false));
        assert!(s.joined, "a later Lobby is someone else's change");
    }

    #[test]
    fn a_hello_ends_the_lobby() {
        let mut s = ClientState::default();
        receive(&mut s, &lobby_frame(protocol::build_id(), false));
        receive(&mut s, &hello_frame(protocol::build_id(), Vec::new()));
        assert_eq!(s.status, ConnStatus::Connected);
        assert_eq!(s.lobby, None);
    }

    #[test]
    fn a_hello_from_another_build_is_a_version_mismatch_that_reduces_nothing() {
        let mut s = ClientState::default();
        let received = receive(
            &mut s,
            &hello_frame(&another_build(), vec![Event::ScenarioStarted]),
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
        assert_eq!(receive(&mut s, &frame), Received::VersionMismatch);
        assert_eq!(s.status, ConnStatus::VersionMismatch);
    }

    #[test]
    fn a_frame_that_does_not_parse_is_a_version_mismatch() {
        let mut s = ClientState::default();
        assert_eq!(
            receive(&mut s, r#"{"novel":{}}"#),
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
        assert_eq!(receive(&mut s, &frame), Received::Message);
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

    #[test]
    fn hello_clears_the_retained_latches() {
        let mut s = ClientState {
            last_skill_test_difficulty: Some(3),
            last_revealed_token: Some(RevealedToken {
                token: ChaosToken::Tablet,
                resolution: TokenResolution::Modifier(-2),
            }),
            last_skill_test_result: Some(succeeded(1)),
            ..Default::default()
        };
        reduce(&mut s, hello_at(0, Vec::new()));
        assert_eq!(
            s.last_skill_test_difficulty, None,
            "Hello clears the retained difficulty"
        );
        assert_eq!(
            s.last_revealed_token, None,
            "Hello clears the retained token, so a reconnect mid-pause shows no stale draw"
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
        reduce(&mut s, hello_at(4, vec![Event::ScenarioStarted]));
        let before = s.clone();

        reduce(&mut s, ServerMessage::Rejected(Refusal::StalePrompt));

        assert_eq!(s, before, "the newer state is already on its way");
    }

    #[test]
    fn a_failed_refusal_shows_a_save_error() {
        let mut s = ClientState::default();
        reduce(
            &mut s,
            ServerMessage::Rejected(Refusal::Failed("database is locked".into())),
        );
        assert_eq!(
            s.last_rejection.as_deref(),
            Some("Couldn't save, try again.")
        );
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
        reduce(&mut s, hello_at(3, vec![Event::ScenarioStarted]));
        let before = s.clone();

        reduce(&mut s, applied_at(2, vec![Event::ScenarioStarted]));

        assert_eq!(s, before, "the Applied for position 2 is dropped");
    }

    /// The account holding seat 2 picks "Fight: Ghoul Priest". Another
    /// account's tab, whose own last click was something else, heads the batch
    /// with seat 2's pick.
    #[test]
    fn another_investigators_pick_is_logged_under_their_name_and_label() {
        let mut s = holding(test_support::awaiting_pick_single_input("Choose"));
        reduce(
            &mut s,
            applied_by(
                2,
                LoggedResponse::PickSingle {
                    option: option(3, "Fight: Ghoul Priest"),
                },
            ),
        );
        assert_eq!(only_header(&s), "Test Investigator 2: Fight: Ghoul Priest");
    }

    /// The [`two_seats`] board with seat 1's skill test on top, at its commit
    /// prompt.
    fn committing() -> GameState {
        GameStateBuilder::new()
            .with_seat(test_support::seat(1))
            .with_seat(test_support::seat(2))
            .with_frame(Continuation::SkillTest(test_support::test_skill_test(
                SkillTestId(0),
                InvestigatorId(1),
                SkillKind::Willpower,
                SkillTestKind::Plain,
                3,
            )))
            .build()
    }

    #[test]
    fn a_commit_is_logged_with_the_cards_it_committed() {
        let mut s = picking_over(committing());
        reduce(
            &mut s,
            applied_by(
                1,
                LoggedResponse::PickMultiple {
                    options: vec![option(0, "Guts"), option(1, "Overpower")],
                },
            ),
        );
        assert_eq!(
            only_header(&s),
            "Test Investigator 1: Commit Guts, Overpower"
        );
    }

    /// The [`two_seats`] board with seat 1's setup mulligan on top.
    fn mulliganing() -> GameState {
        GameStateBuilder::new()
            .with_seat(test_support::seat(1))
            .with_seat(test_support::seat(2))
            .with_mulligan_remaining([InvestigatorId(1), InvestigatorId(2)])
            .build()
    }

    /// The client's state on `game`, holding a multi-pick prompt for seat 1.
    fn picking_over(game: GameState) -> ClientState {
        ClientState {
            game: Some(game),
            outcome: Some(test_support::awaiting_commit_input("Pick", &[0, 1])),
            ..Default::default()
        }
    }

    /// The account holding seat 1 reads which cards it mulliganed.
    #[test]
    fn a_mulligan_is_logged_with_the_cards_it_redrew() {
        let mut s = picking_over(mulliganing()).you_hold_every_investigator();
        reduce(
            &mut s,
            applied_by(
                1,
                LoggedResponse::PickMultiple {
                    options: vec![option(0, "Guts"), option(1, "Overpower")],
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
        let mut s = picking_over(mulliganing());
        reduce(
            &mut s,
            applied_by(
                1,
                LoggedResponse::PickMultiple {
                    options: vec![option(0, "Guts")],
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
            let mut s = ClientState {
                game: Some(mulliganing()),
                ..signed_in_holding(you, test_support::awaiting_commit_input("Pick", &[0]))
            };
            reduce(
                &mut s,
                ServerMessage::Applied(Applied {
                    answered: LogPosition(0),
                    by: InvestigatorId(1),
                    response: LoggedResponse::PickMultiple {
                        options: vec![option(0, "Guts")],
                    },
                    prompt: LogPosition(1),
                    state: Box::new(two_seats()),
                    events: vec![weakness.clone()],
                    outcome: EngineOutcome::Done,
                }),
            );
            assert_eq!(s.log.len(), 1, "one batch logged");
            assert_eq!(s.log_line(&s.log[0].events[0]), line, "as {you:?}");
        }
    }

    #[test]
    fn a_hand_size_discard_is_logged_with_the_cards_it_discarded() {
        let game = GameStateBuilder::new()
            .with_seat(test_support::seat(1))
            .with_seat(test_support::seat(2))
            .with_hand_size_discard_pending([InvestigatorId(1)])
            .build();
        let mut s = picking_over(game);
        reduce(
            &mut s,
            applied_by(
                1,
                LoggedResponse::PickMultiple {
                    options: vec![option(0, "Guts")],
                },
            ),
        );
        assert_eq!(only_header(&s), "Test Investigator 1: Discard Guts");
    }

    #[test]
    fn an_empty_commit_is_logged_as_committing_nothing() {
        let mut s = picking_over(committing());
        reduce(
            &mut s,
            applied_by(1, LoggedResponse::PickMultiple { options: vec![] }),
        );
        assert_eq!(only_header(&s), "Test Investigator 1: Commit no cards");
    }

    /// A multi-pick on a frame that takes none says only what was picked.
    #[test]
    fn a_multi_pick_on_an_unrecognised_frame_is_logged_as_a_pick() {
        let mut s = picking_over(two_seats());
        reduce(
            &mut s,
            applied_by(
                1,
                LoggedResponse::PickMultiple {
                    options: vec![option(0, "Guts")],
                },
            ),
        );
        assert_eq!(only_header(&s), "Test Investigator 1: Pick Guts");
    }

    #[test]
    fn an_empty_mulligan_is_logged_as_keeping_the_opening_hand() {
        let mut s = picking_over(mulliganing());
        reduce(
            &mut s,
            applied_by(1, LoggedResponse::PickMultiple { options: vec![] }),
        );
        assert_eq!(only_header(&s), "Test Investigator 1: Keep opening hand");
    }

    #[test]
    fn a_pass_is_logged() {
        let mut s = holding(test_support::awaiting_skippable_pick_single_input("React?"));
        reduce(&mut s, applied_by(2, LoggedResponse::Skip));
        assert_eq!(only_header(&s), "Test Investigator 2: Pass");
    }

    #[test]
    fn a_confirm_is_logged() {
        let mut s = holding(test_support::awaiting_confirm_input("Acknowledge"));
        reduce(&mut s, applied_by(1, LoggedResponse::Confirm));
        assert_eq!(only_header(&s), "Test Investigator 1: Confirm");
    }

    /// The Mythos draw is an option-less `Confirm`: only the prompt the client
    /// held, anchored to the encounter deck, says what was confirmed.
    #[test]
    fn a_confirm_of_the_encounter_draw_is_logged_as_the_draw() {
        let mut outcome = test_support::awaiting_confirm_input("Mythos step 1.4");
        if let EngineOutcome::AwaitingInput { request, .. } = &mut outcome {
            request.target = Some(OptionTarget::EncounterDeck);
        }
        let mut s = holding(outcome);
        reduce(&mut s, applied_by(1, LoggedResponse::Confirm));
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
    fn hello_clears_log() {
        let mut s = ClientState::default();
        s.log.push(answered_batch(Vec::new()));
        reduce(&mut s, hello_at(0, Vec::new()));
        assert!(s.log.is_empty());
    }

    #[test]
    fn hello_with_events_pushes_setup_batch() {
        let mut s = ClientState::default();
        reduce(&mut s, hello_at(0, vec![Event::ScenarioStarted]));
        assert_eq!(s.log.len(), 1, "one Setup batch expected");
        assert_eq!(s.log[0].header, BatchHeader::Setup);
        assert_eq!(s.log[0].events, vec![Event::ScenarioStarted]);
    }

    #[test]
    fn hello_with_empty_events_leaves_log_empty() {
        let mut s = ClientState::default();
        reduce(&mut s, hello_at(0, Vec::new()));
        assert!(s.log.is_empty(), "no setup batch when events is empty");
    }

    #[test]
    fn hello_with_events_clears_prior_batches_first() {
        let mut s = ClientState::default();
        // Seed a prior action batch.
        s.log.push(answered_batch(vec![Event::ScenarioStarted]));
        // Hello with setup events: prior batch gone, Setup batch present.
        reduce(&mut s, hello_at(0, vec![Event::ScenarioStarted]));
        assert_eq!(s.log.len(), 1, "only the Setup batch should remain");
        assert_eq!(s.log[0].header, BatchHeader::Setup);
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
}
