//! Started-game persistence: thin CRUD over the `games`, `game_assignments`
//! and `actions` tables, plus the reads and the delete that span a game's
//! lobby rows too ([`creator_of`], [`delete_game`]). JSON (de)serialization
//! lives in [`crate::session`]; this layer only moves strings and integers in
//! and out of `SQLite`.

use game_core::state::InvestigatorId;
use protocol::{AccountId, Assignment, GameId};
use sqlx::{Error, SqliteConnection, SqlitePool};

/// What a `games` row holds to rebuild its game: the creation inputs as
/// one JSON value, the two parts of the record of what was decided from them,
/// and the account that created it. No serialized engine state (ADR 0022), and
/// not who holds each investigator, which is stored beside it (ADR 0024). The
/// row's `created_build` and `created_at` are written beside it, and
/// [`started_games_of`] reads both back: `created_at` as a game's last activity
/// before any answer is logged, and `created_build` as the build an unresumable
/// game started on.
pub(crate) struct GameRow {
    /// The stored shape's version; only the current one loads.
    pub(crate) format_version: i64,
    /// The creating account.
    pub(crate) creator: AccountId,
    /// JSON of the creation inputs.
    pub(crate) inputs: String,
    /// JSON of the setup fingerprint's first part, what Start decided.
    pub(crate) start_fingerprint: String,
    /// JSON of its second part, what the scenario's setup decided: `None`
    /// until an answer finishes setup.
    pub(crate) setup_fingerprint: Option<String>,
}

/// Insert a new game's row, created by build `created_build` at `created_at`
/// (unix millis).
pub(crate) async fn insert_game(
    db: &mut SqliteConnection,
    game_id: &GameId,
    row: &GameRow,
    created_build: &str,
    created_at: i64,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO games (game_id, format_version, created_build, creator, inputs, \
         start_fingerprint, setup_fingerprint, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(game_id.as_str())
    .bind(row.format_version)
    .bind(created_build)
    .bind(row.creator.0)
    .bind(&row.inputs)
    .bind(&row.start_fingerprint)
    .bind(&row.setup_fingerprint)
    .bind(created_at)
    .execute(db)
    .await?;
    Ok(())
}

/// Insert a game's assignment, one row per investigator. The game's row must
/// already be inserted.
pub(crate) async fn insert_assignment(
    db: &mut SqliteConnection,
    game_id: &GameId,
    assignment: &Assignment,
) -> Result<(), Error> {
    for (investigator, account) in assignment.iter() {
        sqlx::query(
            "INSERT INTO game_assignments (game_id, investigator, account_id) VALUES (?, ?, ?)",
        )
        .bind(game_id.as_str())
        .bind(investigator.0)
        .bind(account.0)
        .execute(&mut *db)
        .await?;
    }
    Ok(())
}

/// Store `account` as the holder of `investigator` in the game `game_id`,
/// whose assignment row for them must already be inserted.
pub(crate) async fn update_holder(
    db: &SqlitePool,
    game_id: &GameId,
    investigator: InvestigatorId,
    account: AccountId,
) -> Result<(), Error> {
    let updated = sqlx::query(
        "UPDATE game_assignments SET account_id = ? WHERE game_id = ? AND investigator = ?",
    )
    .bind(account.0)
    .bind(game_id.as_str())
    .bind(investigator.0)
    .execute(db)
    .await?;
    if updated.rows_affected() == 1 {
        Ok(())
    } else {
        Err(Error::RowNotFound)
    }
}

/// The creator of the game `game_id`, read from its stored game's row or its
/// lobby's; `None` if neither has this id.
///
/// # Errors
///
/// The database failed.
pub(crate) async fn creator_of(
    db: &SqlitePool,
    game_id: &GameId,
) -> Result<Option<AccountId>, Error> {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT creator FROM games WHERE game_id = ? \
         UNION ALL SELECT creator FROM lobbies WHERE game_id = ?",
    )
    .bind(game_id.as_str())
    .bind(game_id.as_str())
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(creator,)| AccountId(creator)))
}

/// Delete every row stored under `game_id`, in one transaction: the stored
/// game, its actions and its assignment, the lobby and its picks, and its
/// members. Each table's rows go before the rows they reference, since the
/// foreign keys are enforced.
///
/// # Errors
///
/// The database failed, and nothing was deleted.
pub(crate) async fn delete_game(db: &SqlitePool, game_id: &GameId) -> Result<(), Error> {
    let mut tx = db.begin().await?;
    for delete in [
        "DELETE FROM actions WHERE game_id = ?",
        "DELETE FROM game_assignments WHERE game_id = ?",
        "DELETE FROM games WHERE game_id = ?",
        "DELETE FROM lobby_picks WHERE game_id = ?",
        "DELETE FROM lobbies WHERE game_id = ?",
        "DELETE FROM game_members WHERE game_id = ?",
    ] {
        sqlx::query(delete)
            .bind(game_id.as_str())
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

/// Fetch a game's assignment: empty if it has no assignment rows.
pub(crate) async fn load_assignment(
    db: &SqlitePool,
    game_id: &GameId,
) -> Result<Assignment, Error> {
    let rows: Vec<(u32, i64)> =
        sqlx::query_as("SELECT investigator, account_id FROM game_assignments WHERE game_id = ?")
            .bind(game_id.as_str())
            .fetch_all(db)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(investigator, account)| (InvestigatorId(investigator), AccountId(account)))
        .collect())
}

/// What an `actions` row holds for replay: the logged answer and the RNG
/// checkpoint after it.
pub(crate) struct ActionRow {
    /// JSON of the logged answer.
    pub(crate) answer: String,
    /// `RngState::draws` after the action applied, its `u64` bits as
    /// `SQLite`'s signed 64-bit integer.
    pub(crate) draws: i64,
}

/// Append one action row at `seq` for a game, applied at `at` (unix millis).
pub(crate) async fn insert_action(
    db: &mut SqliteConnection,
    game_id: &GameId,
    seq: i64,
    row: &ActionRow,
    at: i64,
) -> Result<(), Error> {
    sqlx::query("INSERT INTO actions (game_id, seq, answer, draws, at) VALUES (?, ?, ?, ?, ?)")
        .bind(game_id.as_str())
        .bind(seq)
        .bind(&row.answer)
        .bind(row.draws)
        .bind(at)
        .execute(db)
        .await?;
    Ok(())
}

/// Store `fingerprint`, JSON of what the scenario's setup decided, on the row
/// of the game `game_id`, which must already be inserted.
pub(crate) async fn store_setup_fingerprint(
    db: &mut SqliteConnection,
    game_id: &GameId,
    fingerprint: &str,
) -> Result<(), Error> {
    let updated = sqlx::query("UPDATE games SET setup_fingerprint = ? WHERE game_id = ?")
        .bind(fingerprint)
        .bind(game_id.as_str())
        .execute(db)
        .await?;
    if updated.rows_affected() == 1 {
        Ok(())
    } else {
        Err(Error::RowNotFound)
    }
}

/// A started game an account is a member of, as "Your games" lists it.
pub(crate) struct StartedGame {
    pub(crate) game_id: GameId,
    /// The creating account.
    pub(crate) creator: AccountId,
    /// When the game last moved, in unix millis: its last logged answer's
    /// `at`, or its `created_at` with none logged.
    pub(crate) last_activity: i64,
    /// The build that created it.
    pub(crate) created_build: String,
    /// Its creation inputs as stored, which may be in another shape for a
    /// game of another format version.
    pub(crate) inputs: String,
    /// How many answers its log holds.
    pub(crate) logged_answers: u32,
}

/// The columns [`started_games_of`] selects, in order.
type StartedColumns = (String, i64, i64, String, String, i64);

/// Every started game `account` is a member of: each with a `games` row.
pub(crate) async fn started_games_of(
    db: &SqlitePool,
    account: AccountId,
) -> Result<Vec<StartedGame>, Error> {
    let rows: Vec<StartedColumns> = sqlx::query_as(
        "SELECT g.game_id, g.creator, \
         COALESCE((SELECT MAX(a.at) FROM actions a WHERE a.game_id = g.game_id), g.created_at), \
         g.created_build, g.inputs, \
         (SELECT COUNT(*) FROM actions a WHERE a.game_id = g.game_id) \
         FROM game_members m JOIN games g ON g.game_id = m.game_id WHERE m.account_id = ?",
    )
    .bind(account.0)
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(
            |(game_id, creator, last_activity, created_build, inputs, logged_answers)| {
                Ok(StartedGame {
                    game_id: GameId::new(game_id),
                    creator: AccountId(creator),
                    last_activity,
                    created_build,
                    inputs,
                    logged_answers: u32::try_from(logged_answers)
                        .map_err(|err| Error::Decode(Box::new(err)))?,
                })
            },
        )
        .collect()
}

/// The columns [`load_game`] selects, in order.
type GameColumns = (i64, i64, String, String, Option<String>);

/// Fetch a game's row, or `None`.
pub(crate) async fn load_game(db: &SqlitePool, game_id: &GameId) -> Result<Option<GameRow>, Error> {
    let row: Option<GameColumns> = sqlx::query_as(
        "SELECT format_version, creator, inputs, start_fingerprint, setup_fingerprint \
         FROM games WHERE game_id = ?",
    )
    .bind(game_id.as_str())
    .fetch_optional(db)
    .await?;
    Ok(row.map(
        |(format_version, creator, inputs, start_fingerprint, setup_fingerprint)| GameRow {
            format_version,
            creator: AccountId(creator),
            inputs,
            start_fingerprint,
            setup_fingerprint,
        },
    ))
}

/// Fetch a game's action rows in `seq` order.
pub(crate) async fn load_actions(
    db: &SqlitePool,
    game_id: &GameId,
) -> Result<Vec<ActionRow>, Error> {
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT answer, draws FROM actions WHERE game_id = ? ORDER BY seq")
            .bind(game_id.as_str())
            .fetch_all(db)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(answer, draws)| ActionRow { answer, draws })
        .collect())
}
