//! What a finished scenario stores (ADR 0027): its **scenario result**, the
//! campaign record as it stood at the game's Start and the record the game
//! left, and that record merged back into the campaign's, written in the
//! transaction of the answer that finished it.
//!
//! The records and the result are stored in the engine's serde forms, under
//! the campaign record's format version ([`RECORD_FORMAT_VERSION`]). The
//! engine keys the result by investigator id, a seat that means nothing
//! outside its game, so the stored result
//! ([`StoredResult`](protocol::scenario_result::StoredResult)) keys it by
//! investigator card code, as the record is keyed.
//!
//! The results are read back as the **scenarios played**, in the order they
//! finished, which the campaign's sequence names the next scenario from, or
//! says it is over, and each of which the campaign page
//! carries what happened in. A result row this build can't read makes its campaign
//! unresumable, as an unreadable record does.

use game_core::scenario::{ScenarioEnding, ScenarioId};
use game_core::state::{CampaignRecord, GameState};
use protocol::scenario_result::{FinishedScenario, StoredResult};
use protocol::{CampaignId, GameId};
use scenarios::campaign::PlayedScenario;
use sqlx::{SqliteConnection, SqlitePool};

use crate::campaign::{self, RECORD_FORMAT_VERSION};
use crate::db;
use crate::session::{SessionError, UnresumableReason};

/// Store what the game `game_id` of the campaign `campaign_id` leaves on
/// finishing at `state` with `ending`, on `db`, the transaction storing the
/// answer that finished it: its result row, with `record_at_start`, the
/// record the game was created with, the campaign's record merged with the
/// one the game left, and no current game for the campaign (ADR 0026).
///
/// # Errors
///
/// [`SessionError::Db`] if a read or a write fails, or the campaign's stored
/// record doesn't read; [`SessionError::Serde`] if a column fails to
/// serialize.
///
/// # Panics
///
/// If `state` names no scenario: a game started from its inputs always does.
pub(crate) async fn store(
    db: &mut SqliteConnection,
    game_id: &GameId,
    campaign_id: &CampaignId,
    ending: ScenarioEnding,
    record_at_start: &CampaignRecord,
    state: &GameState,
) -> Result<(), SessionError> {
    let scenario = state
        .scenario_id
        .clone()
        .expect("store: a game started from its inputs has a scenario");
    let finished = FinishedScenario {
        game: game_id.clone(),
        scenario,
        ending,
        finished_at: db::unix_millis(),
        record_at_start: Some(record_at_start.clone()),
        record: state.campaign_record().clone(),
        result: StoredResult::of(state),
    };
    insert(&mut *db, campaign_id, &finished).await?;
    let stored = campaign::record_in(&mut *db, campaign_id).await?;
    campaign::finish(db, campaign_id, &finished.record.merge_back(&stored)).await
}

/// Insert `finished` as the campaign `campaign_id`'s next result row, on `db`.
/// Its game must be stored, and have no result yet.
///
/// # Errors
///
/// [`SessionError::Db`] if the write fails, and [`SessionError::Serde`] if a
/// column fails to serialize.
pub(crate) async fn insert(
    db: &mut SqliteConnection,
    campaign_id: &CampaignId,
    finished: &FinishedScenario,
) -> Result<(), SessionError> {
    let record_at_start = finished
        .record_at_start
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    sqlx::query(
        "INSERT INTO scenario_results \
         (game_id, campaign_id, scenario, ending, record_at_start, record, result, \
         format_version, finished_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(finished.game.as_str())
    .bind(campaign_id.as_str())
    .bind(finished.scenario.as_str())
    .bind(serde_json::to_string(&finished.ending)?)
    .bind(record_at_start)
    .bind(serde_json::to_string(&finished.record)?)
    .bind(serde_json::to_string(&finished.result)?)
    .bind(RECORD_FORMAT_VERSION)
    .bind(finished.finished_at)
    .execute(db)
    .await?;
    Ok(())
}

/// A campaign's `scenario_results` rows, in the order they finished, as
/// [`stored_results`] reads them: not yet read.
pub(crate) struct StoredResults(Vec<ResultColumns>);

/// A `scenario_results` row's columns as [`stored_results`] selects them.
#[derive(sqlx::FromRow)]
struct ResultColumns {
    /// The game it was played in.
    game_id: String,
    /// The scenario finished.
    scenario: String,
    /// Its ending's JSON.
    ending: String,
    /// The JSON of the campaign record its game was created with, or `None`
    /// for a row stored before it was kept and for a dev campaign's.
    record_at_start: Option<String>,
    /// The JSON of the campaign record its game left.
    record: String,
    /// The JSON of its [`StoredResult`].
    result: String,
    /// The [`RECORD_FORMAT_VERSION`] it was written in.
    format_version: i64,
    /// When its game finished, in unix millis.
    finished_at: i64,
}

impl StoredResults {
    /// The scenarios the campaign has finished, in the order they finished.
    ///
    /// # Errors
    ///
    /// [`UnresumableReason::ResultVersion`] if a row was written in a format
    /// this build doesn't read, and [`UnresumableReason::Result`] if its
    /// ending, either record or its result doesn't parse: the campaign is
    /// unresumable, and stays listed and deletable.
    pub(crate) fn read(&self) -> Result<Vec<FinishedScenario>, UnresumableReason> {
        self.0
            .iter()
            .map(|row| {
                if row.format_version != RECORD_FORMAT_VERSION {
                    return Err(UnresumableReason::ResultVersion {
                        found: row.format_version,
                    });
                }
                let scenario = ScenarioId::new(row.scenario.clone());
                let unparsed = |column: &str, error: serde_json::Error| UnresumableReason::Result {
                    scenario: scenario.clone(),
                    reason: format!("{column}: {error}"),
                };
                let ending: ScenarioEnding =
                    serde_json::from_str(&row.ending).map_err(|error| unparsed("ending", error))?;
                let record_at_start = row
                    .record_at_start
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()
                    .map_err(|error| unparsed("record_at_start", error))?;
                let record =
                    serde_json::from_str(&row.record).map_err(|error| unparsed("record", error))?;
                let result =
                    serde_json::from_str(&row.result).map_err(|error| unparsed("result", error))?;
                Ok(FinishedScenario {
                    game: GameId::new(row.game_id.clone()),
                    scenario: scenario.clone(),
                    ending,
                    finished_at: row.finished_at,
                    record_at_start,
                    record,
                    result,
                })
            })
            .collect()
    }
}

/// The scenarios `finished` names, each with how it ended, in their order:
/// what the campaign's sequence reads.
pub(crate) fn played(finished: &[FinishedScenario]) -> Vec<PlayedScenario> {
    finished
        .iter()
        .map(|finished| PlayedScenario {
            scenario: finished.scenario.clone(),
            ending: finished.ending,
        })
        .collect()
}

/// The campaign `campaign_id`'s stored results, in the order they finished.
///
/// # Errors
///
/// The database failed.
pub(crate) async fn stored_results(
    db: &SqlitePool,
    campaign_id: &CampaignId,
) -> Result<StoredResults, sqlx::Error> {
    let rows = sqlx::query_as(
        "SELECT game_id, scenario, ending, record_at_start, record, result, format_version, \
         finished_at FROM scenario_results WHERE campaign_id = ? ORDER BY result_id",
    )
    .bind(campaign_id.as_str())
    .fetch_all(db)
    .await?;
    Ok(StoredResults(rows))
}
