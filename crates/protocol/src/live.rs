//! The **live game**: a game as it is being played, and the decisions of
//! whether a submitted answer, or a **reassignment**, is accepted.
//!
//! [`LiveGame`] holds the current state, its place in the action log, the
//! [`Assignment`] of investigators to accounts and the registries every apply
//! runs against. [`LiveGame::submit`] decides an answer without changing
//! anything, and [`LiveGame::commit`] advances the game by an answer it
//! accepted. It persists nothing and sends nothing: a host stores the
//! [`Accepted`] answer's logged form, then commits it and sends each
//! connection the [`Committed::applied_for`] its account.
//! [`LiveGame::reassign`] decides a reassignment the same way, and
//! [`LiveGame::commit_reassignment`] makes it.
//!
//! Every answer names the [`LogPosition`] of the prompt it answers, and
//! [`LiveGame::submit`] refuses any position but the current one before the
//! engine runs: an answer from a stale tab, a double-click, or a submit queued
//! while disconnected never resolves a prompt its sender didn't see. It then
//! refuses an account answering for an investigator it doesn't hold, which is
//! the only place accounts meet the game: the engine never sees one.
//!
//! Every message for an account is built from the state `view_for` that
//! account, which clears the RNG state, so no client can predict the chaos
//! bag or a shuffle.

use std::collections::BTreeSet;
use std::panic::{self, AssertUnwindSafe};

use card_dsl::card_data::CardCode;
use game_core::action::{Action, PlayerAction};
use game_core::engine::{self, EngineOutcome, InputRequest, Registries, Responder};
use game_core::event::Event;
use game_core::rng::RngState;
use game_core::scenario::ScenarioEnding;
use game_core::state::investigator::InvestigatorId;
use game_core::state::{GameState, Phase};
use serde::{Deserialize, Serialize};

use crate::event_log::{Answered, LogBatch};
use crate::lobby::Member;
use crate::logged_answer::{self, LoggedAnswer, Unrecordable};
use crate::{AccountId, Applied, Assignment, LogPosition, ReassignRefusal, Refusal, ServerMessage};

/// A game as it is being played: its current state, its place in the log, who
/// answers for each investigator, and the registries it applies against.
#[derive(Debug, Clone)]
pub struct LiveGame {
    state: GameState,
    /// The outcome of the last apply, or Start's for a game with no answers
    /// yet: the prompt the game awaits, if any.
    outcome: EngineOutcome,
    /// The **event log**: Start's batch, then one batch per applied answer,
    /// carried whole in every `Hello`.
    log: Vec<LogBatch>,
    /// The log position of the prompt the game awaits: the number of answers
    /// in the log, which is where the next one is stored.
    prompt: LogPosition,
    /// The account answering for each investigator.
    assignment: Assignment,
    /// The account that created the game.
    creator: AccountId,
    /// Every member, in the order they joined.
    members: Vec<Member>,
    registries: Registries,
}

/// An answer [`LiveGame::submit`] accepted: what a host persists, and what
/// [`LiveGame::commit`] advances the game to.
#[derive(Debug)]
#[must_use = "an accepted answer changes nothing until it is committed"]
pub struct Accepted {
    answer: LoggedAnswer,
    draws: u64,
    /// The game after the answer applied, which the commit installs and
    /// sends.
    state: GameState,
    events: Vec<Event>,
    outcome: EngineOutcome,
}

impl Accepted {
    /// The answer as the action log records it.
    #[must_use]
    pub fn answer(&self) -> &LoggedAnswer {
        &self.answer
    }

    /// `RngState::draws` after the answer applied: the checkpoint the log
    /// stores beside it.
    #[must_use]
    pub fn draws(&self) -> u64 {
        self.draws
    }

    /// The game after the answer applied.
    #[must_use]
    pub fn state(&self) -> &GameState {
        &self.state
    }
}

/// A **reassignment** [`LiveGame::reassign`] accepted: what a host stores,
/// and what [`LiveGame::commit_reassignment`] installs.
#[derive(Debug)]
#[must_use = "an accepted reassignment changes nothing until it is committed"]
pub struct Reassigned {
    by: AccountId,
    investigator: InvestigatorId,
    to: AccountId,
    /// The whole assignment it leaves.
    assignment: Assignment,
}

impl Reassigned {
    /// The investigator who changes hands.
    #[must_use]
    pub fn investigator(&self) -> InvestigatorId {
        self.investigator
    }

    /// The account who holds them from now on.
    #[must_use]
    pub fn to(&self) -> AccountId {
        self.to
    }
}

/// Why [`LiveGame::submit`] refused an answer. A host sends it to the client
/// as the wire [`Refusal`] its `From` impl maps it to.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Refused {
    /// It answered another log position than the prompt the game awaits.
    #[error("the answer is for an earlier prompt")]
    StalePrompt,
    /// It answered for an investigator the submitting account doesn't hold.
    #[error("the answer is for an investigator this account doesn't hold")]
    NotYours,
    /// The engine rejected it, for this reason.
    #[error("{0}")]
    Engine(String),
    /// The engine accepted it, but the action log can't record it, and a game
    /// never holds a move its log can't replay.
    #[error("the action log can't record this: {0}")]
    Unrecordable(Unrecordable),
    /// The engine panicked applying it, with this message. The game answers
    /// on a copy of its state, so the panic left it unchanged.
    #[error("the engine panicked: {0}")]
    Panicked(String),
}

impl From<Refused> for Refusal {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::StalePrompt => Self::StalePrompt,
            Refused::NotYours => Self::NotYours,
            Refused::Engine(reason) => Self::Engine(reason),
            Refused::Unrecordable(_) => Self::Unrecordable,
            Refused::Panicked(_) => Self::Panicked,
        }
    }
}

/// The message [`catch_panic`] gives a panic whose payload isn't a string.
const NO_MESSAGE: &str = "a panic with no message";

/// Run `f`, a call into the engine, catching a panic as its message.
///
/// The message is the payload's string when it is a `&str` or a `String`,
/// otherwise a fixed placeholder.
///
/// A host calls the engine through this wherever a stored or submitted input
/// runs, so an input this build's engine panics on is a failure it reports
/// rather than a dead task. The catch asserts `f` is unwind safe, so `f` must
/// own whatever it mutates: nothing it leaves half-changed may be seen once
/// it has panicked. The process's panic hook still prints the panic.
///
/// # Errors
///
/// The panic's message, if `f` panics.
pub fn catch_panic<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    panic::catch_unwind(AssertUnwindSafe(f)).map_err(|payload| {
        payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| NO_MESSAGE.to_owned())
    })
}

impl LiveGame {
    /// The live game `creator` created, at `state`, whose last apply (or
    /// Start) left `outcome`, awaiting the answer at log position `prompt`,
    /// and each investigator answered for by the account `assignment` gives
    /// them to. `log` is its **event log** so far: Start's batch first, then
    /// one batch per answer already applied. It has no members until
    /// [`with_members`](Self::with_members) gives it them.
    #[must_use]
    pub fn new(
        state: GameState,
        outcome: EngineOutcome,
        log: Vec<LogBatch>,
        prompt: LogPosition,
        assignment: Assignment,
        creator: AccountId,
        registries: Registries,
    ) -> Self {
        Self {
            state,
            outcome,
            log,
            prompt,
            assignment,
            creator,
            members: Vec::new(),
            registries,
        }
    }

    /// This live game with `members`, in the order they joined, as they are
    /// stored.
    #[must_use]
    pub fn with_members(mut self, members: Vec<Member>) -> Self {
        self.members = members;
        self
    }

    /// The account that created the game.
    #[must_use]
    pub fn creator(&self) -> AccountId {
        self.creator
    }

    /// Every member, in the order they joined.
    #[must_use]
    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// Add `member` at the end of the members, unless their account is one
    /// already. Returns whether it was added.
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

    /// The current state.
    #[must_use]
    pub fn state(&self) -> &GameState {
        &self.state
    }

    /// The outcome of the last apply: the prompt the game awaits, if any.
    #[must_use]
    pub fn outcome(&self) -> &EngineOutcome {
        &self.outcome
    }

    /// The **event log**: Start's batch, then one batch per applied answer,
    /// in order.
    #[must_use]
    pub fn log(&self) -> &[LogBatch] {
        &self.log
    }

    /// The log position of the prompt the game awaits: the one a submit must
    /// name, and where the next accepted answer is stored.
    #[must_use]
    pub fn prompt(&self) -> LogPosition {
        self.prompt
    }

    /// The account answering for each investigator.
    #[must_use]
    pub fn assignment(&self) -> &Assignment {
        &self.assignment
    }

    /// The render baseline a connection signed in as `account` is sent when
    /// it attaches, saying the accounts in `online` have a live connection to
    /// the game: the live game itself doesn't know who is connected.
    #[must_use]
    pub fn hello_for(&self, account: AccountId, online: BTreeSet<AccountId>) -> ServerMessage {
        ServerMessage::Hello {
            build: crate::build_id().to_string(),
            you: account,
            creator: self.creator,
            members: self.members.clone(),
            assigned: self.assignment.clone(),
            online,
            prompt: self.prompt(),
            state: Box::new(view_for(account, self.state.clone())),
            outcome: self.outcome.clone(),
            log: self.log.clone(),
        }
    }

    /// Where the game stands, as `account` sees it on "Your campaigns": the round
    /// and phase, and each investigator the live prompt waits on, with its
    /// holder and whether that is `account`. Nothing is waited on with no
    /// prompt live. A game whose last apply came back `Done` with the ending
    /// latched is finished, and carries that ending.
    #[must_use]
    pub fn summary_for(&self, account: AccountId) -> LiveSummary {
        let waited = match &self.outcome {
            EngineOutcome::AwaitingInput { request } => waited_on(request),
            _ => Vec::new(),
        };
        let waiting_on = waited
            .into_iter()
            .filter_map(|investigator| {
                let card = self.state.investigators.get(&investigator)?;
                let holder = self.assignment.holder(investigator);
                Some(WaitedOn {
                    investigator,
                    card: card.investigator_card.code.clone(),
                    holder,
                    yours: holder == Some(account),
                })
            })
            .collect();
        let finished = match self.outcome {
            EngineOutcome::Done => self.state.ending,
            _ => None,
        };
        LiveSummary {
            round: self.state.round,
            phase: self.state.phase,
            waiting_on,
            finished,
        }
    }

    /// Decide `action`, `account`'s answer to the prompt at `prompt`: check it
    /// answers the prompt the game awaits, check `account` holds the
    /// investigator it answers for, run the engine on a copy of the state,
    /// then log it. Changes nothing; an accepted answer takes effect only
    /// through [`commit`](Self::commit).
    ///
    /// # Errors
    ///
    /// In the order they are checked: [`Refused::StalePrompt`] if `prompt`
    /// isn't the position the game awaits; [`Refused::NotYours`] if `account`
    /// doesn't hold the investigator the action answers for;
    /// [`Refused::Panicked`] if the engine panics on the action;
    /// [`Refused::Engine`] if the engine rejects it; or
    /// [`Refused::Unrecordable`] if it accepts one the log can't record.
    pub fn submit(
        &self,
        account: AccountId,
        prompt: LogPosition,
        action: PlayerAction,
    ) -> Result<Accepted, Refused> {
        if prompt != self.prompt() {
            return Err(Refused::StalePrompt);
        }
        if !self.assignment.holds(account, answering(&action)) {
            return Err(Refused::NotYours);
        }
        let answer = self.record(&action);
        let state = self.state.clone();
        let registries = self.registries;
        let result = catch_panic(|| engine::apply(state, Action::Player(action), registries))
            .map_err(Refused::Panicked)?;
        if let EngineOutcome::Rejected { reason } = result.outcome {
            return Err(Refused::Engine(reason.into_owned()));
        }
        let answer = answer.map_err(Refused::Unrecordable)?;
        Ok(Accepted {
            answer,
            draws: result.state.rng.draws,
            state: result.state,
            events: result.events,
            outcome: result.outcome,
        })
    }

    /// Advance the game by an answer [`submit`](Self::submit) accepted, and
    /// hand back the [`Committed`] answer, from which each connection is sent
    /// the [`Applied`] for its account. A host that persists the log commits
    /// only once the answer is stored.
    ///
    /// `accepted` must come from `submit` on this game in its current state:
    /// the type can't tie the two together, so committing a stale answer
    /// installs that answer's state.
    pub fn commit(&mut self, accepted: Accepted) -> Committed {
        // Decided before the state and outcome move on: the header reads the
        // game and the prompt the answer was given to.
        let what = Answered::of(&self.state, &self.outcome, &accepted.answer.response);
        let answered = self.prompt;
        self.prompt = answered.next();
        self.state = accepted.state.clone();
        self.outcome = accepted.outcome.clone();
        self.log.push(LogBatch::answer(
            accepted.answer.investigator,
            what.clone(),
            accepted.events.clone(),
        ));
        Committed(Applied {
            answered,
            by: accepted.answer.investigator,
            response: accepted.answer.response,
            what,
            prompt: self.prompt,
            state: Box::new(accepted.state),
            events: accepted.events,
            outcome: accepted.outcome,
        })
    }

    /// Decide `by`'s **reassignment** of `investigator` to the member `to`:
    /// the creator may reassign any investigator, and a holder only their
    /// own. Changes nothing; it takes effect only through
    /// [`commit_reassignment`](Self::commit_reassignment), and then at once,
    /// so the new holder answers the prompt already waiting. The log position
    /// doesn't move, and the engine never sees it.
    ///
    /// # Errors
    ///
    /// In the order they are checked: [`ReassignRefusal::NoPrompt`] if the
    /// game has no prompt waiting, as a finished game hasn't;
    /// [`ReassignRefusal::UnknownInvestigator`] if `investigator` isn't
    /// seated; [`ReassignRefusal::NotHolder`] if `by` is neither the creator
    /// nor `investigator`'s holder; [`ReassignRefusal::NotAMember`] if `to`
    /// isn't a member; and [`ReassignRefusal::AlreadyHolds`] if `to` holds
    /// `investigator` already.
    pub fn reassign(
        &self,
        by: AccountId,
        investigator: InvestigatorId,
        to: AccountId,
    ) -> Result<Reassigned, ReassignRefusal> {
        if !matches!(self.outcome, EngineOutcome::AwaitingInput { .. }) {
            return Err(ReassignRefusal::NoPrompt);
        }
        let Some(holder) = self.assignment.holder(investigator) else {
            return Err(ReassignRefusal::UnknownInvestigator);
        };
        if by != self.creator && by != holder {
            return Err(ReassignRefusal::NotHolder);
        }
        if !self.is_member(to) {
            return Err(ReassignRefusal::NotAMember);
        }
        if to == holder {
            return Err(ReassignRefusal::AlreadyHolds);
        }
        let assignment = self
            .assignment
            .iter()
            .map(|(seated, account)| (seated, if seated == investigator { to } else { account }))
            .collect();
        Ok(Reassigned {
            by,
            investigator,
            to,
            assignment,
        })
    }

    /// Install a reassignment [`reassign`](Self::reassign) accepted, and hand
    /// back the [`ServerMessage::Assigned`] every connection is sent. A host
    /// that stores the assignment commits only once it is stored.
    pub fn commit_reassignment(&mut self, reassigned: Reassigned) -> ServerMessage {
        self.assignment = reassigned.assignment.clone();
        ServerMessage::Assigned {
            by: reassigned.by,
            investigator: reassigned.investigator,
            assigned: reassigned.assignment,
        }
    }

    /// Log `action` as the answer to the prompt the game awaits.
    fn record(&self, action: &PlayerAction) -> Result<LoggedAnswer, Unrecordable> {
        let PlayerAction::ResolveInput {
            investigator,
            response,
        } = action;
        let EngineOutcome::AwaitingInput { request, .. } = &self.outcome else {
            return Err(Unrecordable::NoPrompt);
        };
        logged_answer::record(request, *investigator, response)
    }
}

/// An answer [`LiveGame::commit`] installed, the same for every account: a host
/// shares one among its connections, and each sends
/// [`applied_for`](Self::applied_for) its own account.
///
/// It holds the [`Applied`] before any account's view is cut from its state.
#[derive(Debug)]
pub struct Committed(Applied);

impl Committed {
    /// The [`Applied`] a connection signed in as `account` is sent.
    #[must_use]
    pub fn applied_for(&self, account: AccountId) -> Applied {
        let mut applied = self.0.clone();
        applied.state = Box::new(view_for(account, *applied.state));
        applied
    }
}

/// A live game's place summarised for one account: what "Your campaigns" shows
/// of a started game. Read off the game each time it is asked for, never
/// stored (ADR 0022).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveSummary {
    /// The round, from 1.
    pub round: u32,
    /// The phase.
    pub phase: Phase,
    /// Each investigator the live prompt waits on, in the order the prompt
    /// names them; empty with no prompt live.
    pub waiting_on: Vec<WaitedOn>,
    /// The ending a **finished game** reached, "no resolution" included. A
    /// game is finished once its scenario ending latched and finished
    /// resolving, so nothing is left on the stack; `None` for a game still
    /// being played or still resolving its ending.
    pub finished: Option<ScenarioEnding>,
}

impl LiveSummary {
    /// Whether the prompt waits on an investigator the account holds.
    #[must_use]
    pub fn needs_you(&self) -> bool {
        self.waiting_on.iter().any(|waited| waited.yours)
    }

    /// The waited-on investigators the account holds.
    pub fn yours(&self) -> impl Iterator<Item = &WaitedOn> {
        self.waiting_on.iter().filter(|waited| waited.yours)
    }

    /// The accounts holding a waited-on investigator, each once, in the
    /// order their investigators are waited on.
    #[must_use]
    pub fn waiting_for(&self) -> Vec<AccountId> {
        let mut accounts = Vec::new();
        for holder in self.waiting_on.iter().filter_map(|waited| waited.holder) {
            if !accounts.contains(&holder) {
                accounts.push(holder);
            }
        }
        accounts
    }
}

/// One investigator a live prompt waits on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitedOn {
    /// The investigator.
    pub investigator: InvestigatorId,
    /// Its investigator card, which names it.
    pub card: CardCode,
    /// The account holding it, if one does.
    pub holder: Option<AccountId>,
    /// Whether the account the summary is for holds it.
    pub yours: bool,
}

/// Who `request` waits on, read off its [`Responder`] as the board's status
/// bar reads it: the one investigator a prompt for an investigator or for the
/// lead names, or in a window several answer, each investigator holding an
/// option.
fn waited_on(request: &InputRequest) -> Vec<InvestigatorId> {
    match request.responder {
        Responder::Investigator(id) | Responder::Lead(id) => vec![id],
        Responder::Several => request.holders(),
    }
}

/// The investigator `action` answers for.
fn answering(action: &PlayerAction) -> InvestigatorId {
    let PlayerAction::ResolveInput { investigator, .. } = action;
    *investigator
}

/// `state` as `account` may see it: the one place a message for an account
/// is cut down from the game, so hidden information has one place to change.
///
/// Today it clears the RNG state, which would let a client predict every
/// chaos-token pull and shuffle, and nothing else, so every account sees the
/// same state.
fn view_for(_account: AccountId, mut state: GameState) -> GameState {
    state.rng = RngState::new(0);
    state
}
