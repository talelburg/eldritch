//! `connect_pool` opens a pool and creates the database file if it does
//! not already exist (so first boot on a clean host just works).

use server::db;

use crate::common::TempDb;

#[tokio::test]
async fn connect_pool_creates_database_file_if_missing() {
    let db_file = TempDb::new("connect-pool");
    assert!(
        !db_file.path().exists(),
        "precondition: db file must not pre-exist"
    );

    let pool = db::connect_pool(&db_file.url())
        .await
        .expect("connect_pool should open (and create) the database");

    assert!(
        db_file.path().exists(),
        "connect_pool should have created the file"
    );

    // The returned pool is usable.
    let (one,): (i64,) = sqlx::query_as("SELECT 1")
        .fetch_one(&pool)
        .await
        .expect("trivial query on the new pool");
    assert_eq!(one, 1);

    pool.close().await;
}

#[tokio::test]
async fn connect_pool_pins_wal_full_sync_and_a_five_second_lock_wait() {
    let db_file = TempDb::new("connect-pool-pragmas");
    let pool = db::connect_pool(&db_file.url())
        .await
        .expect("connect_pool should open the database");

    let (journal_mode,): (String,) = sqlx::query_as("PRAGMA journal_mode")
        .fetch_one(&pool)
        .await
        .expect("read journal_mode");
    let (synchronous,): (i64,) = sqlx::query_as("PRAGMA synchronous")
        .fetch_one(&pool)
        .await
        .expect("read synchronous");
    let (busy_timeout,): (i64,) = sqlx::query_as("PRAGMA busy_timeout")
        .fetch_one(&pool)
        .await
        .expect("read busy_timeout");

    assert_eq!(journal_mode, "wal");
    assert_eq!(synchronous, 2, "2 is FULL");
    assert_eq!(busy_timeout, 5000);

    pool.close().await;
}
