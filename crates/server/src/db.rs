//! `SQLite` persistence: the connection pool, the schema migrations, and the
//! clock stored times are read from.

use std::str::FromStr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Error, SqlitePool};

/// Open a connection pool to `database_url`, creating the database file
/// if it does not yet exist.
///
/// `database_url` is a standard `SQLite` URL, e.g. `sqlite:eldritch.db` or
/// `sqlite::memory:`. Migrations are applied separately via
/// [`MIGRATOR`]; this only establishes the pool.
///
/// Every connection pins its options rather than riding on sqlx's defaults:
///
/// - **WAL journaling**, so a read such as listing a player's games proceeds
///   while another game commits.
/// - **`synchronous = FULL`**, so a committed answer survives a power loss.
///   The server writes a few times a minute, so the fsync cost doesn't matter.
/// - **A 5 s lock wait.** That is sqlx's default too, but
///   `deploy/eldritch-backup.sh` sizes its own wait on it, so it is set here
///   where an upgrade can't silently change it.
///
/// # Errors
///
/// Returns [`sqlx::Error`] if `database_url` is not a valid `SQLite` URL or the
/// pool cannot open a connection (e.g. the file's directory is not writable).
pub async fn connect_pool(database_url: &str) -> Result<SqlitePool, Error> {
    let options = SqliteConnectOptions::from_str(database_url)?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Full)
        .busy_timeout(BUSY_TIMEOUT);
    SqlitePoolOptions::new().connect_with(options).await
}

/// How long a connection waits on another's lock before failing, which
/// `deploy/eldritch-backup.sh`'s own wait is sized against.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Embedded SQL migrations, applied in order at startup.
///
/// The migration files live in `crates/server/migrations/` and are
/// baked into the binary at compile time, so a deployed server needs no
/// external migration files to bring a fresh database up to schema.
///
/// A migration that has landed is never edited, not even a comment in it:
/// sqlx checksums each file's whole text, and refuses to start against a
/// database that applied a different version of it. A schema change is a new
/// migration.
pub static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// The time now in unix milliseconds, as the database stores times.
///
/// # Panics
///
/// The system clock reads before the epoch. Any stand-in time would be wrong:
/// at `0`, every expired sign-in session would read as live.
pub(crate) fn unix_millis() -> i64 {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is past the epoch");
    i64::try_from(since_epoch.as_millis()).expect("milliseconds fit in i64")
}
