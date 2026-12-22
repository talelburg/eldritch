//! `GameSession`: the host wrapper pairing a [`LiveGame`] with the `SQLite`
//! action log.
//!
//! A **stored game** is its [creation inputs](CreationInputs), stored as one
//! JSON value, plus an ordered log of its answers (ADR 0022), under its
//! campaign, whose creator and members are the game's (ADR 0026). Its
//! assignment, which account holds each investigator, is built from its
//! campaign's investigators, the one place a holder is stored (ADR 0026). No
//! engine state is stored. The session keeps the live game in memory and appends each answer it accepts to the log as a
//! [`LoggedAnswer`] with the RNG checkpoint after it, before committing it. It
//! also stores the **setup fingerprint**, what Start decided with the game and
//! what the scenario's setup decided with the answer that finishes it. [`GameSession::load`] starts the game again from
//! the inputs and replays the log through [`LiveGame::replay`], the live
//! game's own fold, which checks each answer; it checks both
//! [parts](FingerprintPart) of the fingerprint itself, reproducing state
//! bit-for-bit. A stored game that fails a check is an **unresumable game**:
//! the load fails with [`SessionError::Unresumable`] and its rows are kept.
//!
//! The answer that finishes the game also stores, in its transaction, what
//! the finished scenario leaves: its result, the campaign record merged with
//! the one the game left, and no current game for the campaign (ADR 0027). A
//! game is created with only its players' part of the campaign's record.

use card_dsl::card_data::CardCode;
use cards::weakness_pool;
use game_core::action::PlayerAction;
use game_core::creation::{CreationInputs, StartRefusal};
use game_core::engine::{self, ApplyResult, Registries};
use game_core::scenario::ScenarioId;
use game_core::state::{CampaignRecord, InvestigatorId};
use protocol::campaign_page::{CampaignInvestigator, Start};
use protocol::event_log::LogBatch;
use protocol::live::{catch_panic, Accepted, Committed, LiveGame, Refused};
use protocol::lobby::Member;
use protocol::logged_answer::{LoggedAnswer, ReplayFailure};
use protocol::membership::Membership;
use protocol::{
    AccountId, Assignment, CampaignId, GameId, LogPosition, ReassignRefusal, ServerMessage,
    UnresumableCause, UnresumableSummary,
};
use sqlx::{SqliteConnection, SqlitePool};

use crate::fingerprint::{FingerprintMismatch, FingerprintPart};
use crate::store::{self, ActionRow, GameRow, LoadedGame};
use crate::{campaign, db, id, scenario_result};

/// The version of the stored shape: the creation inputs and a log entry.
///
/// Bumped whenever either changes; a game stored under any other version is
/// unresumable ([`UnresumableReason::Version`]). Adding a form of answer to
/// `protocol::logged_answer::LoggedResponse` is not a change of shape: every
/// stored entry still reads as it did.
pub const FORMAT_VERSION: i64 = 4;

/// Errors from [`GameSession`] persistence operations.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// A database / persistence failure.
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    /// (De)serializing a stored column or an action's JSON failed.
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    /// No scenario module is registered for the requested id.
    #[error("unknown scenario: {}", .0.as_str())]
    UnknownScenario(ScenarioId),
    /// The picks can't be seated at creation: the engine refused the roster
    /// ([`StartRefusal::Seating`]).
    #[error("seating rejected: {0}")]
    Seating(String),
    /// Seating the roster panicked: a bug in this build, not something the
    /// creator can change. Carries the panic's message. The scenario's setup
    /// runs later, in an answer, so a panic in it is never this.
    #[error("seating panicked: {0}")]
    SeatingPanicked(String),
    /// A stored game seats an investigator, by this card code, that its
    /// campaign stores no holder for: the rows disagree. Read like a row that
    /// doesn't parse: the load fails, and the next one tries again.
    #[error("the campaign stores no holder for the seated investigator {}", .0.as_str())]
    NoHolder(CardCode),
    /// The assignment a game was to be created with doesn't hold exactly the
    /// investigators seating seated: one would have no holder, so nobody could
    /// answer its prompts, or a holder would hold an investigator not in the
    /// game.
    #[error("the assignment covers {assigned:?}, but seating seated {seated:?}")]
    AssignmentMismatch {
        /// The investigators seating seated, in id order.
        seated: Vec<InvestigatorId>,
        /// The investigators the assignment gives a holder, in id order.
        assigned: Vec<InvestigatorId>,
    },
    /// A stored game exists but this build can't rebuild it as it was played.
    ///
    /// Failing is deliberate: a partially or differently reconstructed session
    /// is a silently wrong board. The game's rows are left as they are, so
    /// rolling the deploy back recovers it.
    #[error("game {} is unresumable: {reason}", .game_id.as_str())]
    Unresumable {
        /// The game that failed to load.
        game_id: GameId,
        /// Why it can't be resumed. Boxed: the reason is the largest payload
        /// by far, and every other variant would otherwise carry its size.
        reason: Box<UnresumableReason>,
    },
}

/// Why [`GameSession::apply`] didn't apply an action. The socket sends the
/// submitting client the wire [`Refusal`](protocol::Refusal) it maps to.
#[derive(Debug, thiserror::Error)]
pub enum ApplyError {
    /// The live game refused it. Nothing was stored.
    #[error(transparent)]
    Refused(#[from] Refused),
    /// The live game accepted it, but storing it failed. Nothing was
    /// committed.
    #[error(transparent)]
    Session(#[from] SessionError),
}

/// Why [`GameSession::reassign`] didn't reassign an investigator. A host
/// sends the account that asked the wire [`Refusal`](protocol::Refusal) it
/// maps to.
#[derive(Debug, thiserror::Error)]
pub enum ReassignError {
    /// The live game refused it. Nothing was stored.
    #[error(transparent)]
    Refused(#[from] ReassignRefusal),
    /// The live game accepted it, but storing it failed. Nothing was
    /// committed.
    #[error(transparent)]
    Session(#[from] SessionError),
}

/// Why a stored campaign, or its current game, is unresumable.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UnresumableReason {
    /// The campaign plays one this build doesn't know, by this id.
    #[error("the campaign plays {0}, which this build doesn't know")]
    UnknownCampaign(String),
    /// The campaign record Begin campaign stored is in this format version,
    /// which this build doesn't read
    /// ([`RECORD_FORMAT_VERSION`](crate::campaign::RECORD_FORMAT_VERSION)).
    #[error("campaign record stored in format version {found}, and this build reads only version {RECORD_FORMAT_VERSION}", RECORD_FORMAT_VERSION = campaign::RECORD_FORMAT_VERSION)]
    RecordVersion {
        /// The version the record was stored in.
        found: i64,
    },
    /// The campaign record Begin campaign stored doesn't parse, for this
    /// reason.
    #[error("the campaign record doesn't parse: {0}")]
    Record(String),
    /// The answers the campaign stores to its last scenario's offers don't
    /// parse, for this reason.
    #[error("the answers to the last scenario's offers don't parse: {0}")]
    OfferAnswers(String),
    /// A scenario result the campaign stores is in this format version, which
    /// this build doesn't read
    /// ([`RECORD_FORMAT_VERSION`](crate::campaign::RECORD_FORMAT_VERSION)).
    #[error("a scenario result stored in format version {found}, and this build reads only version {RECORD_FORMAT_VERSION}", RECORD_FORMAT_VERSION = campaign::RECORD_FORMAT_VERSION)]
    ResultVersion {
        /// The version the result was stored in.
        found: i64,
    },
    /// The stored result of `scenario` doesn't parse, for `reason`.
    #[error("the result of {} doesn't parse: {reason}", scenario.as_str())]
    Result {
        /// The scenario the result is stored for.
        scenario: ScenarioId,
        /// What doesn't parse, and why.
        reason: String,
    },
    /// The campaign's sequence names no scenario to play next, after the
    /// scenarios it has played. TODO(#1671): a finished campaign's page.
    #[error("the campaign names no scenario to play after the {played} it has played")]
    NoNextScenario {
        /// How many scenarios it has played.
        played: usize,
    },
    /// The game was stored in a format version this build doesn't load.
    #[error(
        "stored in format version {found}, and this build loads only version {FORMAT_VERSION}"
    )]
    Version {
        /// The version the game was stored in.
        found: i64,
    },
    /// The game no longer starts from the stored inputs: the scenario is no
    /// longer registered, the engine now rejects the roster, or seating now
    /// panics. The scenario's setup runs in a logged answer, so one that now
    /// panics is a [`Replay`](Self::Replay) failure.
    #[error("the game no longer starts from the stored inputs: {0}")]
    Start(String),
    /// Start or the scenario's setup runs, but now decides something different
    /// from what it decided when the game was played.
    #[error("Start or setup now decides differently: {0}")]
    Fingerprint(FingerprintMismatch),
    /// The scenario's setup had finished, and its log now ends before it does:
    /// setup now waits for an answer it didn't ask for.
    #[error("setup now decides differently: it had finished, and now waits for another answer")]
    SetupUnfinished,
    /// A logged answer fails a replay check.
    #[error("action {seq} no longer replays: {reason}")]
    Replay {
        /// Zero-based position of the offending action in the log.
        seq: u32,
        /// The check it fails.
        reason: ReplayFailure,
    },
}

impl UnresumableReason {
    /// The reason as "Your campaigns" lists it.
    #[must_use]
    pub fn cause(&self) -> UnresumableCause {
        match self {
            // A campaign this build can't read was stored by one that
            // could, as a game of another format was.
            Self::UnknownCampaign(_)
            | Self::RecordVersion { .. }
            | Self::Record(_)
            | Self::OfferAnswers(_)
            | Self::ResultVersion { .. }
            | Self::Result { .. }
            | Self::Version { .. } => UnresumableCause::Version,
            Self::Start(message) => UnresumableCause::Start(message.clone()),
            // TODO(#1671): a finished campaign's page.
            Self::NoNextScenario { .. } => UnresumableCause::Start(self.to_string()),
            Self::Fingerprint(_) | Self::SetupUnfinished => UnresumableCause::Fingerprint,
            Self::Replay { seq, reason } => UnresumableCause::Replay {
                seq: *seq,
                cause: reason.into(),
            },
        }
    }
}

/// A loaded game: its live game and its connection to the action log.
pub struct GameSession {
    /// Stable identifier for this game (primary key in `games`).
    pub game_id: GameId,
    /// The game's campaign, whose investigators store their holders.
    campaign_id: CampaignId,
    /// The game as it is being played.
    live: LiveGame,
    /// The campaign record the game was created with, which its result is
    /// stored beside when it finishes.
    record_at_start: CampaignRecord,
    /// Connection pool for persistence.
    db: SqlitePool,
}

/// A new game [`GameSession::set_up`] seated and checked, not yet stored:
/// [store](Self::store) it, then [open its session](Self::into_session).
pub struct NewGame {
    game_id: GameId,
    row: GameRow,
    /// The game at its first mulligan, with the events Start emitted.
    opened: ApplyResult,
    assignment: Assignment,
    /// The campaign record the game is created with.
    record_at_start: CampaignRecord,
    registries: Registries,
}

impl NewGame {
    /// The game's id, made at Start.
    #[must_use]
    pub fn game_id(&self) -> &GameId {
        &self.game_id
    }

    /// Store the game's row under the campaign `campaign_id` on `db`,
    /// normally a transaction the caller commits. Its assignment isn't
    /// stored: it is the campaign's investigators' holders (ADR 0026).
    ///
    /// # Errors
    ///
    /// [`SessionError::Db`] if a write fails, or no campaign `campaign_id` is
    /// stored.
    pub async fn store(
        &self,
        db: &mut SqliteConnection,
        campaign_id: &CampaignId,
    ) -> Result<(), SessionError> {
        store::insert_game(
            db,
            &self.game_id,
            campaign_id,
            &self.row,
            protocol::build_id(),
            db::unix_millis(),
        )
        .await?;
        Ok(())
    }

    /// The live session of the game, at the mulligan prompt, once it is
    /// [stored](Self::store) under the campaign `campaign_id`, with that
    /// campaign's `membership`, writing its later answers and reassignments
    /// to `db`.
    #[must_use]
    pub fn into_session(
        self,
        db: SqlitePool,
        campaign_id: CampaignId,
        membership: Membership,
    ) -> GameSession {
        let log = vec![LogBatch::start(self.opened.events)];
        GameSession {
            game_id: self.game_id,
            campaign_id,
            live: LiveGame::new(
                self.opened.state,
                self.opened.outcome,
                log,
                LogPosition::default(),
                self.assignment,
                membership,
                self.registries,
            ),
            record_at_start: self.record_at_start,
            db,
        }
    }
}

/// A stored game's rows as [`GameSession::read`] fetched them, before any
/// check: its `games` row, the build that created it, its campaign's id, its
/// campaign's investigators with their holders, its campaign's creator and
/// members in the order they joined, and its action rows in `seq` order.
pub(crate) struct StoredGame {
    game_id: GameId,
    row: GameRow,
    created_build: String,
    campaign_id: CampaignId,
    investigators: Vec<CampaignInvestigator>,
    membership: Membership,
    actions: Vec<ActionRow>,
}

impl StoredGame {
    /// The build that created the game.
    pub(crate) fn created_build(&self) -> &str {
        &self.created_build
    }

    /// How many answers its log holds, at most [`u32::MAX`]: a longer log
    /// can't be replayed.
    pub(crate) fn logged_answers(&self) -> u32 {
        u32::try_from(self.actions.len()).unwrap_or(u32::MAX)
    }
}

/// What a client is told of a game, or a campaign, this build can't resume
/// for `reason`: a game with `logged_answers` that `created_build` created, or
/// a campaign with no game, which has neither.
pub(crate) fn unresumable_summary(
    reason: UnresumableCause,
    logged_answers: u32,
    created_build: Option<String>,
) -> UnresumableSummary {
    UnresumableSummary {
        reason,
        logged_answers,
        created_build,
        server_build: protocol::build_id().to_owned(),
    }
}

/// Why no game started from its creation inputs.
enum OpenFailure {
    /// The engine refused them.
    Refused(StartRefusal),
    /// Seating panicked, with the panic's message.
    Panicked(String),
}

/// Start a game from its creation inputs. `set_up` and `load` both go through
/// here, so a reload re-runs exactly what creation ran. A panic in
/// seating is caught and reported as a failure, so that neither a Start nor a
/// reload dies with it.
fn open(registries: Registries, inputs: &CreationInputs) -> Result<ApplyResult, OpenFailure> {
    catch_panic(|| engine::start_game(inputs, registries))
        .map_err(OpenFailure::Panicked)?
        .map_err(OpenFailure::Refused)
}

impl GameSession {
    /// Set up a new game under `game_id`: start its scenario with `start`'s
    /// roster in the campaign `campaign_record` records, the campaign's whole
    /// stored record, of which the game is given only the seated
    /// investigators' entries, with the log, the bag and the difficulty. Its
    /// weakness pool is the registry's less the basic weaknesses every living
    /// investigator in the whole record holds
    /// ([`weakness_pool::remaining_pool`]). Then check that
    /// `start`'s assignment holds exactly the seated
    /// investigators, storing nothing. The returned [`NewGame`] carries the
    /// game's creation inputs, Start's part of its setup fingerprint and the
    /// assignment. The caller [stores](NewGame::store) it under its campaign
    /// inside a transaction of its own, so it can write other rows in the same
    /// one, as the campaign page's Start makes it the campaign's current game; then
    /// [`NewGame::into_session`] gives the live session at the mulligan prompt.
    ///
    /// Looks the scenario module up in `registries`, and seats and later
    /// applies against them.
    ///
    /// # Errors
    ///
    /// - [`SessionError::UnknownScenario`] if no module is registered for
    ///   `start`'s scenario.
    /// - [`SessionError::Seating`] if the engine refuses the roster
    ///   ([`StartRefusal::Seating`]).
    /// - [`SessionError::SeatingPanicked`] if seating panics.
    /// - [`SessionError::AssignmentMismatch`] if the assignment doesn't give
    ///   exactly the seated investigators a holder.
    /// - [`SessionError::Serde`] if the creation inputs or the setup
    ///   fingerprint fail to serialize.
    pub fn set_up(
        registries: Registries,
        game_id: GameId,
        start: Start,
        campaign_record: CampaignRecord,
    ) -> Result<NewGame, SessionError> {
        let Start {
            scenario_id,
            roster,
            lead,
            assignment,
        } = start;
        // The pool is the whole campaign's: a basic weakness an investigator
        // sitting this scenario out holds is no more in it than a player's.
        let remaining_weakness_pool =
            weakness_pool::remaining_pool(registries.cards.weakness_pool(), &campaign_record);
        // The game holds only the records of the investigators it seats, with
        // the log, the bag and the difficulty (ADR 0027); the finish merges
        // them back into the campaign's.
        let playing: Vec<CardCode> = roster
            .iter()
            .map(|entry| entry.investigator.clone())
            .collect();
        let campaign_record = campaign_record.only_investigators(&playing);
        let inputs = CreationInputs {
            scenario_id,
            roster,
            lead,
            seed: id::random_seed(),
            // Human play waits for the player to acknowledge a skill-test
            // result, a lone forced ability and a drawn encounter card; the
            // engine gates those pauses on this flag (default off for tests
            // and non-interactive consumers).
            interactive_acknowledge: true,
            campaign_record,
            remaining_weakness_pool,
        };
        let opened = open(registries, &inputs).map_err(|failure| match failure {
            OpenFailure::Refused(StartRefusal::UnknownScenario(id)) => {
                SessionError::UnknownScenario(id)
            }
            OpenFailure::Refused(StartRefusal::Seating(reason)) => SessionError::Seating(reason),
            OpenFailure::Panicked(message) => SessionError::SeatingPanicked(message),
        })?;
        let seated: Vec<InvestigatorId> = opened.state.investigators.keys().copied().collect();
        let assigned: Vec<InvestigatorId> = assignment
            .iter()
            .map(|(investigator, _)| investigator)
            .collect();
        if assigned != seated {
            return Err(SessionError::AssignmentMismatch { seated, assigned });
        }
        let row = GameRow {
            format_version: FORMAT_VERSION,
            inputs: serde_json::to_string(&inputs)?,
            start_fingerprint: serde_json::to_string(&FingerprintPart::start(&opened.state))?,
            setup_fingerprint: None,
        };
        Ok(NewGame {
            game_id,
            row,
            opened,
            assignment,
            record_at_start: inputs.campaign_record,
            registries,
        })
    }

    /// The game as it is being played.
    #[must_use]
    pub fn live(&self) -> &LiveGame {
        &self.live
    }

    /// Add `member` to the live game's members, unless their account is one
    /// already: what a host does once it has stored the membership. Returns
    /// whether it was added.
    pub fn join(&mut self, member: Member) -> bool {
        self.live.join(member)
    }

    /// Submit a player action, `account`'s answer to the prompt at `prompt`,
    /// to the live game, store the answer it accepts, then commit it. Returns
    /// the [`Committed`] answer, from which each connection is sent the
    /// `Applied` for its own account.
    ///
    /// The answer that finishes the scenario's setup also stores what setup
    /// decided, setup's part of the setup fingerprint, in one transaction with
    /// the answer. The answer that finishes the game ([`Committed::finished`])
    /// stores what the finished scenario leaves in that transaction too: its
    /// result, the campaign's record merged with the one the game left, and no
    /// current game for the campaign (ADR 0027).
    ///
    /// A refused action stores nothing and leaves the game unchanged, and so
    /// does a failed write: the live game is committed only once everything is
    /// stored.
    ///
    /// # Errors
    ///
    /// [`ApplyError::Refused`] if the live game refuses the action, or
    /// [`ApplyError::Session`] wrapping [`SessionError::Serde`] if anything it
    /// stores fails to serialize or [`SessionError::Db`] if storing it fails,
    /// a finished game's stored campaign record that doesn't read included.
    pub async fn apply(
        &mut self,
        account: AccountId,
        prompt: LogPosition,
        action: PlayerAction,
    ) -> Result<Committed, ApplyError> {
        let accepted = self.live.submit(account, prompt, action)?;
        let row = ActionRow {
            answer: serde_json::to_string(accepted.answer()).map_err(SessionError::from)?,
            draws: to_sql_integer(accepted.draws()),
        };
        // Setup's part, if this is the answer that finishes setup.
        let setup_fingerprint = if self.live.state().setup_has_finished() {
            None
        } else {
            FingerprintPart::setup(accepted.state())
                .map(|part| serde_json::to_string(&part))
                .transpose()
                .map_err(SessionError::from)?
        };
        self.store_answer(&row, setup_fingerprint.as_deref(), &accepted)
            .await?;
        Ok(self.live.commit(accepted))
    }

    /// Append `row`, `accepted`'s logged form, to the action log at the live
    /// prompt, store `setup_fingerprint` if there is one, and if `accepted`
    /// finished the game, what the finished scenario leaves, in one
    /// transaction.
    async fn store_answer(
        &self,
        row: &ActionRow,
        setup_fingerprint: Option<&str>,
        accepted: &Accepted,
    ) -> Result<(), SessionError> {
        let mut tx = self.db.begin().await?;
        let seq = self.live.prompt().0;
        store::insert_action(&mut tx, &self.game_id, seq, row, db::unix_millis()).await?;
        if let Some(fingerprint) = setup_fingerprint {
            store::store_setup_fingerprint(&mut tx, &self.game_id, fingerprint).await?;
        }
        if let Some(ending) = accepted.finished() {
            scenario_result::store(
                &mut tx,
                &self.game_id,
                &self.campaign_id,
                ending,
                &self.record_at_start,
                accepted.state(),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// **Reassign** `investigator` to the member `to`, as `by` asks: the live
    /// game decides it, the new holder is stored on the campaign's
    /// investigator, then the live game commits it. Returns the [`ServerMessage::Assigned`] every connection is sent.
    ///
    /// A refused reassignment stores nothing and leaves the game unchanged,
    /// and so does a failed write. Nothing reaches the action log.
    ///
    /// # Errors
    ///
    /// [`ReassignError::Refused`] if the live game refuses it, or
    /// [`ReassignError::Session`] wrapping [`SessionError::Db`] if storing the
    /// new holder fails.
    ///
    /// # Panics
    ///
    /// If the live game accepts a reassignment of an investigator nobody is
    /// seated as: its assignment holds only seated investigators.
    pub async fn reassign(
        &mut self,
        by: AccountId,
        investigator: InvestigatorId,
        to: AccountId,
    ) -> Result<ServerMessage, ReassignError> {
        let reassigned = self.live.reassign(by, investigator, to)?;
        let code = self
            .live
            .investigator_code(reassigned.investigator())
            .expect("reassign: the live game reassigns only a seated investigator");
        campaign::set_holder(&self.db, &self.campaign_id, code, reassigned.to())
            .await
            .map_err(SessionError::from)?;
        Ok(self.live.commit_reassignment(reassigned))
    }

    /// Rebuild a stored game against `registries`: start it again from its
    /// creation inputs, check what Start decided against its part of the
    /// stored setup fingerprint, and replay its action log through
    /// [`LiveGame::replay`], which runs the replay checks on each logged
    /// answer. The answer that finishes the scenario's
    /// setup has what setup decided checked against the other part. Returns
    /// `None` if no game with `game_id` exists. It is `read` followed by
    /// `rebuild`: every read happens before the game starts, and every check
    /// runs after them.
    ///
    /// Each replayed answer overwrites `outcome`; with an empty log the
    /// session is at Start's outcome, the mulligan prompt. Start is re-run
    /// and every answer replayed, so a reloaded session carries the same
    /// **event log** as when it was played: Start's batch, then each
    /// answer's events under the header decided from the state and outcome
    /// before it. Nothing beyond the action rows is stored for it.
    ///
    /// # Errors
    ///
    /// - [`SessionError::Unresumable`] if the game exists but can't be
    ///   rebuilt as it was played: it was stored in another format version,
    ///   it no longer starts from its inputs, Start
    ///   or setup decides differently, or a logged answer fails a replay check
    ///   ([`ReplayFailure`]). Its rows are left untouched.
    /// - [`SessionError::Db`] if a query fails, or [`SessionError::Serde`] if
    ///   a stored column or a logged answer fails to deserialize, or the game
    ///   is past setup and stores no setup's part.
    /// - [`SessionError::NoHolder`] if the game seats an investigator its
    ///   campaign stores no holder for.
    pub async fn load(
        db: SqlitePool,
        registries: Registries,
        game_id: &GameId,
    ) -> Result<Option<Self>, SessionError> {
        let Some(stored) = Self::read(&db, game_id).await? else {
            return Ok(None);
        };
        Self::rebuild(db, registries, stored).map(Some)
    }

    /// The I/O half of [`GameSession::load`]: fetch a stored game's row, its
    /// campaign's holders, creator and members, and its action
    /// rows, unparsed. Returns `None` if no game with `game_id` exists. Runs
    /// no check, so every failure but a query's is [`GameSession::rebuild`]'s
    /// to report.
    ///
    /// # Errors
    ///
    /// [`SessionError::Db`] if a query fails.
    pub(crate) async fn read(
        db: &SqlitePool,
        game_id: &GameId,
    ) -> Result<Option<StoredGame>, SessionError> {
        let Some(LoadedGame {
            campaign_id,
            created_build,
            row,
        }) = store::load_game(db, game_id).await?
        else {
            return Ok(None);
        };
        // The game's row references its campaign's, so it is there.
        let creator = campaign::creator_of(db, &campaign_id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;
        let investigators = campaign::investigators(db, &campaign_id).await?;
        let membership = Membership::new(creator, campaign::named_members(db, &campaign_id).await?);
        let actions = store::load_actions(db, game_id).await?;
        Ok(Some(StoredGame {
            game_id: game_id.clone(),
            row,
            created_build,
            campaign_id,
            investigators,
            membership,
            actions,
        }))
    }

    /// The CPU half of [`GameSession::load`]: rebuild the live game from the
    /// rows [`GameSession::read`] fetched. It does no I/O and never awaits, so
    /// a caller can run it on a blocking thread; `db` is only kept for the
    /// session's later writes.
    ///
    /// The checks run in this order, and the first to fail is reported:
    /// format version, the deserialization of the stored fingerprint's parts
    /// and of the creation inputs, a holder for each investigator they seat,
    /// Start, the comparison
    /// of its part, then each logged answer's deserialization and replay. The
    /// comparison of setup's part follows the replay checks of the answer that
    /// finishes setup. Last, a game that stores setup's part must have reached
    /// that answer.
    ///
    /// # Errors
    ///
    /// As [`GameSession::load`], except [`SessionError::Db`], which only a
    /// read reports.
    pub(crate) fn rebuild(
        db: SqlitePool,
        registries: Registries,
        stored: StoredGame,
    ) -> Result<Self, SessionError> {
        let StoredGame {
            game_id,
            row,
            created_build: _,
            campaign_id,
            investigators,
            membership,
            actions,
        } = stored;
        let unresumable = |reason| SessionError::Unresumable {
            game_id: game_id.clone(),
            reason: Box::new(reason),
        };
        if row.format_version != FORMAT_VERSION {
            return Err(unresumable(UnresumableReason::Version {
                found: row.format_version,
            }));
        }
        let stored_start: FingerprintPart = serde_json::from_str(&row.start_fingerprint)?;
        let stored_setup: Option<FingerprintPart> = row
            .setup_fingerprint
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?;
        let inputs: CreationInputs = serde_json::from_str(&row.inputs)?;
        let assignment = assignment_of(&inputs, &investigators)?;
        let opened = open(registries, &inputs).map_err(|failure| {
            unresumable(UnresumableReason::Start(match failure {
                OpenFailure::Refused(refusal) => refusal.to_string(),
                OpenFailure::Panicked(message) => format!("seating panicked: {message}"),
            }))
        })?;
        if let Some(mismatch) =
            stored_start.first_difference(&FingerprintPart::start(&opened.state))
        {
            return Err(unresumable(UnresumableReason::Fingerprint(mismatch)));
        }

        // Positions are counted in `u32`, as "Your campaigns" reports them: a
        // log too long for one is refused here, so the count never overflows.
        u32::try_from(actions.len()).map_err(|_| {
            <serde_json::Error as serde::de::Error>::custom(format!(
                "a log of {} answers is too long to replay",
                actions.len()
            ))
        })?;
        let mut live = LiveGame::new(
            opened.state,
            opened.outcome,
            vec![LogBatch::start(opened.events)],
            LogPosition::default(),
            assignment,
            membership,
            registries,
        );
        let mut setup_finished = false;
        for (seq, action) in (0_u32..).zip(actions) {
            let answer: LoggedAnswer = serde_json::from_str(&action.answer)?;
            // A failed check means the log does not reproduce the session it
            // recorded. Stop loudly rather than serving the prefix that did
            // replay.
            live = live
                .replay(&answer, from_sql_integer(action.draws))
                .map_err(|reason| unresumable(UnresumableReason::Replay { seq, reason }))?;
            if setup_finished {
                continue;
            }
            if let Some(now) = FingerprintPart::setup(live.state()) {
                setup_finished = true;
                let stored = stored_setup.as_ref().ok_or_else(|| {
                    <serde_json::Error as serde::de::Error>::custom(
                        "the game is past setup and stores no record of what setup decided",
                    )
                })?;
                if let Some(mismatch) = stored.first_difference(&now) {
                    return Err(unresumable(UnresumableReason::Fingerprint(mismatch)));
                }
            }
        }
        if stored_setup.is_some() && !setup_finished {
            return Err(unresumable(UnresumableReason::SetupUnfinished));
        }

        Ok(Self {
            game_id,
            campaign_id,
            live,
            record_at_start: inputs.campaign_record,
            db,
        })
    }
}

/// The assignment of a game started from `inputs`: each seated investigator
/// held by the holder of the campaign's investigator among `investigators`
/// with its card code ([`campaign::holder_of`]).
///
/// # Errors
///
/// [`SessionError::NoHolder`] for a seated investigator the campaign has
/// none of.
fn assignment_of(
    inputs: &CreationInputs,
    investigators: &[CampaignInvestigator],
) -> Result<Assignment, SessionError> {
    let holders = inputs
        .roster
        .iter()
        .map(|entry| {
            campaign::holder_of(investigators, &entry.investigator)
                .ok_or_else(|| SessionError::NoHolder(entry.investigator.clone()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Assignment::in_seating_order(holders))
}

/// `bits` as `SQLite`'s signed 64-bit integer, for a `u64` column: the same
/// bits, so [`from_sql_integer`] gives `bits` back.
fn to_sql_integer(bits: u64) -> i64 {
    i64::from_ne_bytes(bits.to_ne_bytes())
}

/// The `u64` whose bits [`to_sql_integer`] stored as `integer`.
fn from_sql_integer(integer: i64) -> u64 {
    u64::from_ne_bytes(integer.to_ne_bytes())
}
