//! The playout driver: a game played to its end by seeded uniform answers,
//! with the engine's standing promises checked along the way.
//!
//! [`play`] starts a game (or takes one already seated), then answers every
//! [`InputRequest`] it is asked with a uniformly random answer built from the
//! request alone. It knows no rules: an answer that conforms to the request
//! but is `Rejected` is a finding against the request, not something to retry
//! around. After every apply it checks the per-apply invariants; once the game
//! has resolved, it checks that the log replays, across a serde round-trip at
//! a seeded step, to the same state.
//!
//! The driver keeps its own rng, apart from `state.rng`, so its answers never
//! shift the game's own shuffles and draws. A [`Playout`] hands back the start,
//! the log and how the game ended, which reproduces the run exactly.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};
use std::panic::{self, AssertUnwindSafe};

use card_dsl::card_data::CardCode;
use card_dsl::dsl::HarmKind;

use crate::action::{Action, AssignedShare, InputResponse, PlayerAction};
use crate::creation::CreationInputs;
use crate::engine::{
    self, board, ApplyResult, EngineOutcome, HarmAmount, InputKind, InputRequest, Registries,
    Responder,
};
use crate::event::Event;
use crate::rng::RngState;
use crate::scenario::ScenarioEnding;
use crate::state::{GameState, GameStateBuilder, InvestigatorId, Status};

/// Where a playout starts.
#[derive(Debug, Clone)]
pub enum PlayoutStart {
    /// A game already seated. The driver settles it to where the engine would
    /// rest and plays from there.
    Seated(Box<GameState>),
    /// A game to start from its creation inputs through
    /// [`engine::start_game`], as a host does.
    Inputs(CreationInputs),
}

/// How a playout is run.
#[derive(Debug, Clone, Copy)]
pub struct PlayoutConfig {
    /// The registries every apply runs against.
    pub registries: Registries,
    /// The seed of the driver's own rng, which picks every answer and the
    /// round-trip step.
    pub choice_seed: u64,
    /// The most answers a playout may send. Reaching it is a failure: a
    /// probable loop.
    pub step_cap: usize,
    /// A serialize-then-deserialize of a state, in the host's stored format.
    /// The caller supplies it so game-core keeps no serializer of its own.
    pub round_trip: fn(&GameState) -> GameState,
}

/// One promise the engine makes, which a playout checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invariant {
    /// The start stands: creation inputs are not refused, and a seated game
    /// settles without a rejection.
    Started,
    /// Every request can be answered from what it carries: an option to pick,
    /// a count the options can meet, room for the whole deal.
    Answerable,
    /// An answer that conforms to its request is never `Rejected`.
    Accepted,
    /// An apply never panics.
    NoPanic,
    /// An apply that returns `Done` leaves the continuation stack empty.
    StackDiscipline,
    /// A `Done` comes with or after `ScenarioResolved`: the game stopped only
    /// because it ended.
    Resolved,
    /// No apply creates or destroys a card: the codes across every zone,
    /// counted with their copies, are the ones on the table once setup has
    /// finished, which brings the encounter cards out. The apply that
    /// announces the scenario's ending is exempt, and any after it, since the
    /// ending copies victory-point locations into the victory display and
    /// leaves them in play.
    Conservation,
    /// The game ends within the step cap.
    StepCap,
    /// The log replays from the start, rejecting nothing, to an equal state.
    Replay,
    /// The state at a seeded step survives the round-trip unchanged.
    RoundTrip,
}

/// The first broken promise of a playout.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    /// The 1-based number of the answer that broke it: the log's length plus
    /// one for an answer that was not logged, and 0 for the start itself.
    pub step: usize,
    /// Which promise broke.
    pub invariant: Invariant,
    /// The request being answered, when one was.
    pub request: Option<InputRequest>,
    /// The answer sent, when one was.
    pub action: Option<Action>,
    /// What went wrong, in the engine's or the check's words.
    pub detail: String,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "step {}: {:?} broken: {}",
            self.step, self.invariant, self.detail
        )?;
        if let Some(request) = &self.request {
            write!(f, "\n  asked: {:?} ({:?})", request.prompt, request.kind)?;
            for option in &request.options {
                write!(f, "\n    {}: {}", option.id.0, option.label)?;
            }
        }
        if let Some(action) = &self.action {
            write!(f, "\n  answered: {}", wire(action))?;
        }
        Ok(())
    }
}

/// How far a game got: read off its last state, as information, never as a
/// grade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reach {
    /// The act deck's cursor at the end.
    pub act_index: usize,
    /// The agenda deck's cursor at the end.
    pub agenda_index: usize,
    /// How many investigators were defeated.
    pub defeated: usize,
}

impl Reach {
    fn of(state: &GameState) -> Self {
        Self {
            act_index: state.act_index,
            agenda_index: state.agenda_index,
            defeated: state
                .investigators
                .values()
                .filter(|investigator| investigator.status == Status::Defeated)
                .count(),
        }
    }
}

/// A played game: everything needed to reproduce it, and how it ended.
#[derive(Debug, Clone)]
pub struct Playout {
    /// The creation inputs, when the driver started the game.
    pub inputs: Option<CreationInputs>,
    /// The state the log replays from: seated and settled, before any answer.
    /// An empty board when the start was refused or panicked, since no game
    /// exists then.
    pub start: GameState,
    /// Every answer the engine accepted, in order.
    pub log: Vec<Action>,
    /// The prompt each logged answer answered, beside it.
    pub asked: Vec<String>,
    /// The state after the last accepted answer.
    pub end_state: GameState,
    /// How far the game got.
    pub reach: Reach,
    /// The scenario's ending, or the first broken promise.
    pub ending: Result<ScenarioEnding, Failure>,
}

impl Playout {
    /// Replay the log from [`start`](Self::start) against `config`'s
    /// registries, rejecting nothing, putting the state through its
    /// [`round_trip`](PlayoutConfig::round_trip) before answer `split + 1` and
    /// replaying the rest from the copy, and compare the end with
    /// [`end_state`](Self::end_state).
    ///
    /// # Errors
    ///
    /// A [`Replay`](Invariant::Replay) failure when an answer is rejected or
    /// panics on the way, or the end differs; a
    /// [`RoundTrip`](Invariant::RoundTrip) failure when the copy differs from
    /// the state it was made from.
    pub fn check_replay(&self, config: &PlayoutConfig, split: usize) -> Result<(), Box<Failure>> {
        let check_round_trip = |state: GameState, step: usize| {
            let copy = (config.round_trip)(&state);
            if copy == state {
                Ok(copy)
            } else {
                Err(Box::new(Failure {
                    step,
                    invariant: Invariant::RoundTrip,
                    request: None,
                    action: None,
                    detail: format!("the state after step {step} changed across the round-trip"),
                }))
            }
        };
        let mut state = self.start.clone();
        for (i, action) in self.log.iter().enumerate() {
            if i == split {
                state = check_round_trip(state, i)?;
            }
            let replay_failure = |detail: String| {
                Box::new(Failure {
                    step: i + 1,
                    invariant: Invariant::Replay,
                    request: None,
                    action: Some(action.clone()),
                    detail,
                })
            };
            state = match applied(state, action, config.registries) {
                Ok(ApplyResult {
                    outcome: EngineOutcome::Rejected { reason },
                    ..
                }) => return Err(replay_failure(format!("the replay rejected it: {reason}"))),
                Ok(result) => result.state,
                Err(panicked) => {
                    return Err(replay_failure(format!("the replay panicked: {panicked}")))
                }
            };
        }
        if split >= self.log.len() {
            state = check_round_trip(state, self.log.len())?;
        }
        if state != self.end_state {
            return Err(Box::new(Failure {
                step: self.log.len(),
                invariant: Invariant::Replay,
                request: None,
                action: None,
                detail: "the replayed log ends in a different state".to_owned(),
            }));
        }
        Ok(())
    }

    /// The failure, if any, then the log, one answer to a line.
    #[must_use]
    pub fn report(&self) -> String {
        let mut out = match &self.ending {
            Ok(ending) => format!("resolved: {ending:?}"),
            Err(failure) => failure.to_string(),
        };
        write!(out, "\nlog ({} answers):", self.log.len()).expect("writing to a String");
        for (i, (action, asked)) in self.log.iter().zip(&self.asked).enumerate() {
            write!(out, "\n  {}: {asked:?} <- {}", i + 1, wire(action))
                .expect("writing to a String");
        }
        out
    }

    /// A playout that never got past its start.
    fn unstarted(inputs: Option<CreationInputs>, start: GameState, failure: Failure) -> Self {
        Self {
            inputs,
            reach: Reach::of(&start),
            end_state: start.clone(),
            start,
            log: Vec::new(),
            asked: Vec::new(),
            ending: Err(failure),
        }
    }
}

/// `k` distinct indices into `0..n`, chosen uniformly by `seed`, in the order
/// drawn. For a caller that picks a table from a seed (which seats, in which
/// order) without reaching the engine's rng.
///
/// # Panics
///
/// If `k > n`.
#[must_use]
pub fn pick_distinct(seed: u64, k: usize, n: usize) -> Vec<usize> {
    assert!(k <= n, "pick_distinct: {k} distinct of only {n}");
    draw_distinct(&mut RngState::new(seed), k, n)
}

/// A source of indices for a caller outside the engine that draws at random:
/// each call with `n` draws an index into `0..n` from one stream seeded by
/// `seed`. It panics if `n` is 0.
pub fn index_source(seed: u64) -> impl FnMut(usize) -> usize {
    let mut rng = RngState::new(seed);
    move |n| rng.next_index(n)
}

/// `k` distinct indices into `0..n`, drawn uniformly from `rng` in order;
/// `k` is at most `n`.
fn draw_distinct(rng: &mut RngState, k: usize, n: usize) -> Vec<usize> {
    let mut pool: Vec<usize> = (0..n).collect();
    (0..k)
        .map(|_| pool.swap_remove(rng.next_index(pool.len())))
        .collect()
}

/// Play a game from `start` to its end, answering every request uniformly at
/// random from the request alone, and check the engine's promises.
///
/// After every apply: an answer is never `Rejected`, never panics, conserves
/// the cards setup left until the ending is announced, and a `Done` leaves the
/// stack empty and resolves the scenario. The playout ends at a `Done` with
/// `ScenarioResolved` among the game's events, which is an earlier apply's when
/// the scenario's resolution paused, or at the first broken promise. A resolved playout then checks
/// [`check_replay`](Playout::check_replay), round-tripping at a step its rng
/// picks.
#[must_use]
pub fn play(start: PlayoutStart, config: &PlayoutConfig) -> Playout {
    let mut driver = Driver {
        rng: RngState::new(config.choice_seed),
    };
    let (inputs, opened) = match start {
        PlayoutStart::Seated(state) => {
            let state = *state;
            let settled = match settle(state.clone(), config.registries) {
                Ok(ApplyResult {
                    outcome: EngineOutcome::Rejected { reason },
                    ..
                }) => Err((state, Invariant::Started, reason.to_string())),
                Ok(opened) => Ok(opened),
                Err(panicked) => Err((state, Invariant::NoPanic, panicked)),
            };
            (None, settled)
        }
        PlayoutStart::Inputs(inputs) => {
            let no_game = || GameStateBuilder::new().build();
            let started = match guarded(|| engine::start_game(&inputs, config.registries)) {
                Ok(Ok(opened)) => Ok(opened),
                Ok(Err(refusal)) => Err((no_game(), Invariant::Started, refusal.to_string())),
                Err(panicked) => Err((no_game(), Invariant::NoPanic, panicked)),
            };
            (Some(inputs), started)
        }
    };
    let opened = match opened {
        Ok(opened) => opened,
        Err((given, invariant, detail)) => {
            return Playout::unstarted(inputs, given, start_failure(invariant, detail))
        }
    };

    let start = opened.state.clone();
    let table = inputs.is_none().then(|| cards_of(&opened.state));
    let run = driver.run(opened, table, config);
    let mut playout = Playout {
        inputs,
        start,
        log: run.log,
        asked: run.asked,
        reach: Reach::of(&run.state),
        end_state: run.state,
        ending: run.ending,
    };
    if playout.ending.is_ok() {
        let split = driver.rng.next_index(playout.log.len() + 1);
        if let Err(failure) = playout.check_replay(config, split) {
            playout.ending = Err(*failure);
        }
    }
    playout
}

/// Where the answering loop left a game.
struct Run {
    log: Vec<Action>,
    asked: Vec<String>,
    state: GameState,
    ending: Result<ScenarioEnding, Failure>,
}

fn start_failure(invariant: Invariant, detail: String) -> Failure {
    Failure {
        step: 0,
        invariant,
        request: None,
        action: None,
        detail,
    }
}

/// Every card across every zone, each code counted with its copies.
type Cards = BTreeMap<CardCode, usize>;

fn cards_of(state: &GameState) -> Cards {
    let mut cards = Cards::new();
    for (code, _) in board::every_card(state) {
        *cards.entry(code.clone()).or_default() += 1;
    }
    cards
}

/// How `now` differs from `then`: the codes gained and lost, with how many.
fn conservation_breach(then: &Cards, now: &Cards) -> Option<String> {
    let changed = |from: &Cards, to: &Cards| {
        to.iter()
            .filter_map(|(code, &count)| {
                let before = from.get(code).copied().unwrap_or(0);
                (count > before).then(|| format!("{} x{}", code.as_str(), count - before))
            })
            .collect::<Vec<_>>()
    };
    let gained = changed(then, now);
    let lost = changed(now, then);
    if gained.is_empty() && lost.is_empty() {
        return None;
    }
    Some(format!(
        "the cards across every zone changed: gained [{}], lost [{}]",
        gained.join(", "),
        lost.join(", ")
    ))
}

/// The outcome of the last apply and the ending announced by then, which say
/// what comes next.
struct Step {
    outcome: EngineOutcome,
    /// The scenario's ending, once an apply has announced it. A resolution can
    /// pause, so the game may go on from there.
    announced: Option<ScenarioEnding>,
}

enum Verdict {
    Asks(InputRequest),
    Resolved(ScenarioEnding),
    Broken(Invariant, String),
}

impl Step {
    /// The step an apply came to, after the ending `announced` before it.
    fn after(announced: Option<ScenarioEnding>, outcome: EngineOutcome, events: &[Event]) -> Self {
        let announced_now = events.iter().find_map(|event| match event {
            Event::ScenarioResolved { ending } => Some(*ending),
            _ => None,
        });
        Self {
            outcome,
            announced: announced.or(announced_now),
        }
    }

    /// The per-apply checks, read off the apply's result: a new check is one
    /// more clause here. `table` is the cards the game is played with, or
    /// `None` while setup has yet to finish.
    fn verdict(&self, state: &GameState, table: Option<&Cards>) -> Verdict {
        if let (None, Some(table)) = (self.announced, table) {
            if let Some(breach) = conservation_breach(table, &cards_of(state)) {
                return Verdict::Broken(Invariant::Conservation, breach);
            }
        }
        match &self.outcome {
            EngineOutcome::AwaitingInput { request } => Verdict::Asks(request.clone()),
            EngineOutcome::Rejected { .. } => {
                unreachable!("Step::verdict: a rejected apply is never kept as a step")
            }
            EngineOutcome::Done => {
                if let Some(top) = state.continuations.top() {
                    return Verdict::Broken(
                        Invariant::StackDiscipline,
                        format!("`Done` with {top:?} on top of the continuation stack"),
                    );
                }
                match self.announced {
                    Some(ending) => Verdict::Resolved(ending),
                    None => Verdict::Broken(
                        Invariant::Resolved,
                        "`Done` without `ScenarioResolved`: the game stopped unresolved".to_owned(),
                    ),
                }
            }
        }
    }
}

/// Settle a seated state to where the engine would rest, through the
/// production `apply` scaffolding, as a host's load does.
fn settle(state: GameState, registries: Registries) -> Result<ApplyResult, String> {
    guarded(|| {
        engine::apply_via(state, registries, |cx| {
            engine::drive(cx, EngineOutcome::Done)
        })
    })
}

/// Apply `action`, catching a panic as its message.
fn applied(
    state: GameState,
    action: &Action,
    registries: Registries,
) -> Result<ApplyResult, String> {
    guarded(|| engine::apply(state, action.clone(), registries))
}

/// Run `f`, catching a panic as its message.
fn guarded<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    panic::catch_unwind(AssertUnwindSafe(f)).map_err(|payload| {
        payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| "a panic with no message".to_owned())
    })
}

/// An answer, as it would read on the wire, compactly.
fn wire(action: &Action) -> String {
    let Action::Player(PlayerAction::ResolveInput {
        investigator,
        response,
    }) = action;
    format!("{investigator:?} {response:?}")
}

/// The answer policy: uniform over what the request offers, knowing no rules.
struct Driver {
    rng: RngState,
}

impl Driver {
    /// Answer from `opened` until the game resolves or a promise breaks.
    /// `table` is the cards the game is played with, or `None` for a game whose
    /// setup has yet to finish, where they are counted once it has.
    fn run(
        &mut self,
        opened: ApplyResult,
        mut table: Option<Cards>,
        config: &PlayoutConfig,
    ) -> Run {
        let mut log = Vec::new();
        let mut asked = Vec::new();
        let mut state = opened.state;
        let mut last = Step::after(None, opened.outcome, &opened.events);
        let ending = loop {
            if table.is_none() && state.setup_has_finished() {
                table = Some(cards_of(&state));
            }
            let request = match last.verdict(&state, table.as_ref()) {
                Verdict::Resolved(ending) => break Ok(ending),
                Verdict::Broken(invariant, detail) => {
                    break Err(Failure {
                        step: log.len(),
                        invariant,
                        request: None,
                        action: log.last().cloned(),
                        detail,
                    })
                }
                Verdict::Asks(request) => request,
            };
            let step = log.len() + 1;
            let failure = |invariant, action: Option<Action>, detail: String| Failure {
                step,
                invariant,
                request: Some(request.clone()),
                action,
                detail,
            };
            if log.len() >= config.step_cap {
                break Err(failure(
                    Invariant::StepCap,
                    None,
                    format!("still playing after {} answers", config.step_cap),
                ));
            }
            let action = match self.answer(&request) {
                Ok(action) => action,
                Err(detail) => break Err(failure(Invariant::Answerable, None, detail)),
            };
            match applied(state.clone(), &action, config.registries) {
                Err(panicked) => break Err(failure(Invariant::NoPanic, Some(action), panicked)),
                Ok(ApplyResult {
                    outcome: EngineOutcome::Rejected { reason },
                    ..
                }) => {
                    break Err(failure(
                        Invariant::Accepted,
                        Some(action),
                        format!("Rejected: {reason}"),
                    ))
                }
                Ok(result) => {
                    log.push(action);
                    asked.push(request.prompt.clone());
                    state = result.state;
                    last = Step::after(last.announced, result.outcome, &result.events);
                }
            }
        };
        Run {
            log,
            asked,
            state,
            ending,
        }
    }

    /// A uniformly random answer to `request`, or why it can't be answered.
    fn answer(&mut self, request: &InputRequest) -> Result<Action, String> {
        let response = self.response(request)?;
        let investigator = self.answerer(request, &response)?;
        Ok(Action::Player(PlayerAction::ResolveInput {
            investigator,
            response,
        }))
    }

    fn response(&mut self, request: &InputRequest) -> Result<InputResponse, String> {
        let options = request.options.len();
        let skip = usize::from(request.skippable);
        match request.kind {
            InputKind::Confirm => Ok(InputResponse::Confirm),
            InputKind::PickSingle => {
                if options + skip == 0 {
                    return Err("a PickSingle with no option and no Skip".to_owned());
                }
                let pick = self.rng.next_index(options + skip);
                Ok(if pick == options {
                    InputResponse::Skip
                } else {
                    InputResponse::PickSingle(request.options[pick].id)
                })
            }
            InputKind::PickMultiple(count) => {
                let min = count.min as usize;
                let max = (count.max as usize).min(options);
                if min > max && skip == 0 {
                    return Err(format!(
                        "a PickMultiple of {}..={} over {options} options",
                        count.min, count.max
                    ));
                }
                let sizes = if min > max { 0 } else { max - min + 1 };
                let pick = self.rng.next_index(sizes + skip);
                if pick == sizes {
                    return Ok(InputResponse::Skip);
                }
                let selected = draw_distinct(&mut self.rng, min + pick, options)
                    .into_iter()
                    .map(|i| request.options[i].id)
                    .collect();
                Ok(InputResponse::PickMultiple { selected })
            }
            InputKind::Assign(asked) => self.deal(request, asked),
        }
    }

    /// The whole of `asked` handed out a point at a time to a uniform option
    /// with room under its limit, merged into one share per option.
    fn deal(&mut self, request: &InputRequest, asked: HarmAmount) -> Result<InputResponse, String> {
        let mut dealt = vec![HarmAmount::default(); request.options.len()];
        for kind in [HarmKind::Damage, HarmKind::Horror] {
            for _ in 0..asked.of(kind) {
                let room: Vec<usize> = request
                    .options
                    .iter()
                    .enumerate()
                    .filter(|(i, option)| {
                        option
                            .limit
                            .is_some_and(|limit| dealt[*i].of(kind) < limit.of(kind))
                    })
                    .map(|(i, _)| i)
                    .collect();
                if room.is_empty() {
                    return Err(format!(
                        "no option has room for all of {asked}: {:?}",
                        request.options
                    ));
                }
                let i = room[self.rng.next_index(room.len())];
                *dealt[i].of_mut(kind) += 1;
            }
        }
        let shares = dealt
            .into_iter()
            .enumerate()
            .filter(|(_, amount)| !amount.is_zero())
            .map(|(i, amount)| AssignedShare {
                option: request.options[i].id,
                amount,
            })
            .collect();
        Ok(InputResponse::Assign { shares })
    }

    /// Who sends `response`: [`InputRequest::answerer`], except that a pass,
    /// or a pick no investigator holds, in a window several answer goes to a
    /// uniform holder rather than the first.
    fn answerer(
        &mut self,
        request: &InputRequest,
        response: &InputResponse,
    ) -> Result<InvestigatorId, String> {
        if request.responder == Responder::Several
            && request.picked_investigator(response).is_none()
        {
            let holders = request.holders();
            if holders.is_empty() {
                return Err("a window several answer, offered to no one".to_owned());
            }
            return Ok(holders[self.rng.next_index(holders.len())]);
        }
        request
            .answerer(response)
            .ok_or_else(|| "a window several answer, offered to no one".to_owned())
    }
}
