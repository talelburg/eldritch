//! Started-game persistence: thin CRUD over the `games` and `actions` tables.
//! JSON (de)serialization lives in [`crate::session`]; this layer only moves
//! strings and integers in and out of `SQLite`.

use protocol::{CampaignId, GameId};
use sqlx::{Error, SqliteConnection, SqlitePool};

/// What a `games` row holds to rebuild its game: the creation inputs as
/// one JSON value and the two parts of the record of what was decided from
/// them. No serialized engine state (ADR 0022), and neither who holds each
/// investigator nor its creator: both are its campaign's (ADR 0026). The
/// row's `created_build` and `created_at` are written beside it.
/// [`load_game`] and [`started_game`] read `created_build` back, as the build an
/// unresumable game started on, and
/// [`campaign::all_of`](crate::campaign::all_of) `created_at`, as a game's last
/// activity before any answer is logged.
pub(crate) struct GameRow {
    /// The stored shape's version; only the current one loads.
    pub(crate) format_version: i64,
    /// JSON of the creation inputs.
    pub(crate) inputs: String,
    /// JSON of the setup fingerprint's first part, what Start decided.
    pub(crate) start_fingerprint: String,
    /// JSON of its second part, what the scenario's setup decided: `None`
    /// until an answer finishes setup.
    pub(crate) setup_fingerprint: Option<String>,
}

/// Insert a new game's row under the campaign `campaign_id`, created by build
/// `created_build` at `created_at` (unix millis).
pub(crate) async fn insert_game(
    db: &mut SqliteConnection,
    game_id: &GameId,
    campaign_id: &CampaignId,
    row: &GameRow,
    created_build: &str,
    created_at: i64,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO games (game_id, campaign_id, format_version, created_build, inputs, \
         start_fingerprint, setup_fingerprint, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(game_id.as_str())
    .bind(campaign_id.as_str())
    .bind(row.format_version)
    .bind(created_build)
    .bind(&row.inputs)
    .bind(&row.start_fingerprint)
    .bind(&row.setup_fingerprint)
    .bind(created_at)
    .execute(db)
    .await?;
    Ok(())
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

/// What "Your campaigns" lists of a stored game this build can't resume.
pub(crate) struct StartedGame {
    /// The build that created it.
    pub(crate) created_build: String,
    /// Its creation inputs as stored, which may be in another shape for a
    /// game of another format version.
    pub(crate) inputs: String,
    /// How many answers its log holds.
    pub(crate) logged_answers: u32,
}

/// The stored game `game_id`, or `None` if there is none.
pub(crate) async fn started_game(
    db: &SqlitePool,
    game_id: &GameId,
) -> Result<Option<StartedGame>, Error> {
    let row: Option<(String, String, i64)> = sqlx::query_as(
        "SELECT g.created_build, g.inputs, \
         (SELECT COUNT(*) FROM actions a WHERE a.game_id = g.game_id) \
         FROM games g WHERE g.game_id = ?",
    )
    .bind(game_id.as_str())
    .fetch_optional(db)
    .await?;
    row.map(|(created_build, inputs, logged_answers)| {
        Ok(StartedGame {
            created_build,
            inputs,
            logged_answers: u32::try_from(logged_answers)
                .map_err(|err| Error::Decode(Box::new(err)))?,
        })
    })
    .transpose()
}

/// The columns [`load_game`] selects, in order.
type GameColumns = (String, String, i64, String, String, Option<String>);

/// A game's row as [`load_game`] reads it back.
pub(crate) struct LoadedGame {
    /// The game's campaign.
    pub(crate) campaign_id: CampaignId,
    /// The build that created it.
    pub(crate) created_build: String,
    /// What it stores.
    pub(crate) row: GameRow,
}

/// Fetch a game's row, or `None`.
pub(crate) async fn load_game(
    db: &SqlitePool,
    game_id: &GameId,
) -> Result<Option<LoadedGame>, Error> {
    let row: Option<GameColumns> = sqlx::query_as(
        "SELECT campaign_id, created_build, format_version, inputs, start_fingerprint, setup_fingerprint \
         FROM games WHERE game_id = ?",
    )
    .bind(game_id.as_str())
    .fetch_optional(db)
    .await?;
    Ok(row.map(
        |(
            campaign_id,
            created_build,
            format_version,
            inputs,
            start_fingerprint,
            setup_fingerprint,
        )| {
            let row = GameRow {
                format_version,
                inputs,
                start_fingerprint,
                setup_fingerprint,
            };
            LoadedGame {
                campaign_id: CampaignId::new(campaign_id),
                created_build,
                row,
            }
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
