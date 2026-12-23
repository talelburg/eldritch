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
//! [`LiveGame::commit_reassignment`] makes it. [`LiveGame::replay`] advances
//! the game by an answer from its action log, as a reload does, running ADR
//! 0022's replay checks and then the fold a commit runs, so a reloaded game
//! can't drift from the one that was played.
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

use crate::campaign_so_far::HelloCampaign;
use crate::event_log::{Answered, LogBatch};
use crate::lobby::Member;
use crate::logged_answer::{self, LoggedAnswer, ReplayFailure, Unrecordable};
use crate::membership::Membership;
use crate::permission::{self, Command, Stage, Standing};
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
    /// The campaign's creator and members.
    membership: Membership,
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
    /// The ending the answer finished the game at, if it is the answer that
    /// finished it.
    finished: Option<ScenarioEnding>,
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

    /// The ending, "no resolution" included, if this is the answer that
    /// finished the game: the game before it wasn't a **finished game**, and
    /// the game after it is. `None` for every other answer, one that leaves
    /// the ending still resolving included. A host that stores what a
    /// finished scenario leaves stores it with this answer.
    #[must_use]
    pub fn finished(&self) -> Option<ScenarioEnding> {
        self.finished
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
    /// The live game of the campaign of `membership`, at `state`, whose last
    /// apply (or Start) left `outcome`, awaiting the answer at log position
    /// `prompt`, and each investigator answered for by the account
    /// `assignment` gives them to. `log` is its **event log** so far: Start's
    /// batch first, then one batch per answer already applied.
    #[must_use]
    pub fn new(
        state: GameState,
        outcome: EngineOutcome,
        log: Vec<LogBatch>,
        prompt: LogPosition,
        assignment: Assignment,
        membership: Membership,
        registries: Registries,
    ) -> Self {
        Self {
            state,
            outcome,
            log,
            prompt,
            assignment,
            membership,
            registries,
        }
    }

    /// The campaign's creator and members.
    #[must_use]
    pub fn membership(&self) -> &Membership {
        &self.membership
    }

    /// Add `member` at the end of the members, unless their account is one
    /// already. Returns whether it was added.
    pub fn join(&mut self, member: Member) -> bool {
        self.membership.join(member)
    }

    /// The current state.
    #[must_use]
    pub fn state(&self) -> &GameState {
        &self.state
    }

    /// The card code of the seated investigator `id`, or `None` if nobody
    /// with that id is seated.
    #[must_use]
    pub fn investigator_code(&self, id: InvestigatorId) -> Option<&CardCode> {
        self.state
            .investigators
            .get(&id)
            .map(|investigator| &investigator.investigator_card.code)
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

    /// Whether the game has a prompt waiting, which a finished game hasn't.
    #[must_use]
    pub fn prompt_waiting(&self) -> bool {
        matches!(self.outcome, EngineOutcome::AwaitingInput { .. })
    }

    /// What the permission check reads of the campaign playing this game.
    #[must_use]
    pub fn standing(&self) -> Standing<'_> {
        Standing {
            membership: &self.membership,
            stage: Stage::Playing {
                assigned: &self.assignment,
                prompt_waiting: self.prompt_waiting(),
            },
        }
    }

    /// The render baseline a connection signed in as `account` is sent when
    /// it attaches, saying the accounts in `online` have a live connection to
    /// the game and that `campaign` is the campaign it is played in: the live
    /// game itself knows neither who is connected nor its campaign's past.
    #[must_use]
    pub fn hello_for(
        &self,
        account: AccountId,
        online: BTreeSet<AccountId>,
        campaign: HelloCampaign,
    ) -> ServerMessage {
        ServerMessage::Hello {
            build: crate::build_id().to_string(),
            you: account,
            creator: self.membership.creator,
            members: self.membership.members.clone(),
            assigned: self.assignment.clone(),
            online,
            prompt: self.prompt(),
            state: Box::new(view_for(account, self.state.clone())),
            outcome: self.outcome.clone(),
            log: self.log.clone(),
            campaign,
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
        LiveSummary {
            round: self.state.round,
            phase: self.state.phase,
            waiting_on,
            finished: self.finished(),
        }
    }

    /// The ending a **finished game** reached, "no resolution" included, or
    /// `None` for a game still being played or still resolving its ending.
    #[must_use]
    pub fn finished(&self) -> Option<ScenarioEnding> {
        finished(&self.state, &self.outcome)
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
        let finished =
            finished(&result.state, &result.outcome).filter(|_| self.finished().is_none());
        Ok(Accepted {
            answer,
            draws: result.state.rng.draws,
            state: result.state,
            events: result.events,
            outcome: result.outcome,
            finished,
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
        let answered = self.prompt;
        // Decided before the state and outcome move on: the header reads the
        // game and the prompt the answer was given to.
        let what = Answered::of(&self.state, &self.outcome, &accepted.answer.response);
        self.state = accepted.state.clone();
        self.advance(
            &accepted.answer,
            what.clone(),
            accepted.outcome.clone(),
            accepted.events.clone(),
        );
        Committed {
            finished: accepted.finished,
            applied: Applied {
                answered,
                by: accepted.answer.investigator,
                response: accepted.answer.response,
                what,
                prompt: self.prompt,
                state: Box::new(accepted.state),
                events: accepted.events,
                outcome: accepted.outcome,
            },
        }
    }

    /// Advance the game by `answer`, an answer from its action log, which left
    /// the RNG at `draws`: what a reload does with each logged answer, in
    /// order, on the game started again from its creation inputs.
    ///
    /// It runs ADR 0022's replay checks in order: the prompt the game awaits
    /// is the one `answer` was logged against, each logged pick finds its
    /// option ([`logged_answer::replay`]), the engine accepts it without
    /// panicking (its responder check against the logged investigator
    /// included), and the RNG stands at `draws` after it. An answer that
    /// passes advances the game exactly as [`commit`](Self::commit) does. No
    /// account is checked: whoever gave the answer held its investigator when
    /// it was accepted.
    ///
    /// The game is consumed, as the engine consumes the state it applies to,
    /// so a reload clones nothing per answer. A game whose log stops
    /// replaying is one its host can't resume.
    ///
    /// # Errors
    ///
    /// The [`ReplayFailure`] of the first check `answer` fails.
    pub fn replay(mut self, answer: &LoggedAnswer, draws: u64) -> Result<Self, ReplayFailure> {
        let EngineOutcome::AwaitingInput { request, .. } = &self.outcome else {
            return Err(ReplayFailure::PromptChanged {
                recorded: answer.prompt.clone(),
                now: None,
            });
        };
        let action = logged_answer::replay(request, answer)?;
        // Decided before the apply consumes the state, as in `commit`.
        let what = Answered::of(&self.state, &self.outcome, &answer.response);
        // Moved into the engine: a panic or a failed check loses it, and the
        // game with it.
        let state = self.state;
        let registries = self.registries;
        let result = catch_panic(|| engine::apply(state, Action::Player(action), registries))
            .map_err(ReplayFailure::Panicked)?;
        if let EngineOutcome::Rejected { reason } = &result.outcome {
            return Err(ReplayFailure::Rejected(reason.to_string()));
        }
        if result.state.rng.draws != draws {
            return Err(ReplayFailure::Draws {
                recorded: draws,
                now: result.state.rng.draws,
            });
        }
        self.state = result.state;
        self.advance(answer, what, result.outcome, result.events);
        Ok(self)
    }

    /// The fold a commit and a replay share, once the state `answer` left is
    /// installed: move to the next prompt, which `outcome` asks, and log
    /// `events` under `what`, the header decided before the answer applied.
    fn advance(
        &mut self,
        answer: &LoggedAnswer,
        what: Answered,
        outcome: EngineOutcome,
        events: Vec<Event>,
    ) {
        self.prompt = self.prompt.next();
        self.outcome = outcome;
        self.log
            .push(LogBatch::answer(answer.investigator, what, events));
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
    /// [`permission::check`]'s refusal of the reassignment.
    pub fn reassign(
        &self,
        by: AccountId,
        investigator: InvestigatorId,
        to: AccountId,
    ) -> Result<Reassigned, ReassignRefusal> {
        permission::check(self.standing(), by, Command::Reassign { investigator, to }).map_err(
            |refused| match refused {
                permission::Refused::Reassign(refusal) => refusal,
                other => unreachable!(
                "reassign: a game being played refuses a reassignment only as one, not {other:?}"
            ),
            },
        )?;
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
pub struct Committed {
    applied: Applied,
    /// [`Accepted::finished`] of the answer committed.
    finished: Option<ScenarioEnding>,
}

impl Committed {
    /// The [`Applied`] a connection signed in as `account` is sent.
    #[must_use]
    pub fn applied_for(&self, account: AccountId) -> Applied {
        let mut applied = self.applied.clone();
        applied.state = Box::new(view_for(account, *applied.state));
        applied
    }

    /// The ending, if this is the answer that finished the game: as
    /// [`Accepted::finished`] reported it. Reported once per game, since a
    /// finished game awaits no answer, and never by a replay, which commits
    /// nothing.
    #[must_use]
    pub fn finished(&self) -> Option<ScenarioEnding> {
        self.finished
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

/// The ending of a game at `state` whose last apply left `outcome`, if it is a
/// **finished game**.
///
/// Its ending latched and finished resolving, so the apply came back `Done`
/// with nothing left to ask. The one definition, which
/// [`LiveGame::finished`], the summary, [`Accepted::finished`] and the client
/// all read.
#[must_use]
pub fn finished(state: &GameState, outcome: &EngineOutcome) -> Option<ScenarioEnding> {
    match outcome {
        EngineOutcome::Done => state.ending,
        _ => None,
    }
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
