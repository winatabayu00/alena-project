//! Migrations, upgrade safety and write failures (docs/11 §11.1, QA31, QA43).

use alena_storage::{inspect, supported_version, Db};
use sqlx::sqlite::SqlitePoolOptions;
use std::path::Path;

async fn exec(db: &Db, sql: &'static str) -> Result<(), sqlx::Error> {
    sqlx::query(sql).execute(&db.pool).await.map(drop)
}

async fn count(path: &Path, sql: &'static str) -> i64 {
    let pool = SqlitePoolOptions::new()
        .connect(&format!("sqlite://{}", path.display()))
        .await
        .unwrap();
    sqlx::query_scalar(sql).fetch_one(&pool).await.unwrap()
}

#[tokio::test]
async fn upgrading_an_old_database_keeps_data_and_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("alena.db");
    // Build a database that stopped at the first migration.
    let migrations = dir.path().join("first");
    std::fs::create_dir(&migrations).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    let first = std::fs::read_dir(&source)
        .unwrap()
        .map(|e| e.unwrap().path())
        .min()
        .unwrap();
    std::fs::copy(&first, migrations.join(first.file_name().unwrap())).unwrap();
    let pool = SqlitePoolOptions::new()
        .connect(&format!("sqlite://{}?mode=rwc", path.display()))
        .await
        .unwrap();
    sqlx::migrate::Migrator::new(migrations.as_path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO workspaces(id,name,mode,timezone,color,local_path,created_at,updated_at) VALUES('w','Old','project','UTC','','','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z')")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let db = Db::open(&path).await.unwrap();
    let upgraded = dir.path().join("upgraded.db");
    db.backup_to(&upgraded).await.unwrap();
    db.close().await;
    assert_eq!(count(&path, "SELECT COUNT(*) FROM workspaces").await, 1);
    let copy = dir.path().join("alena.pre-migration.db");
    assert_eq!(
        count(&copy, "SELECT COUNT(*) FROM _sqlx_migrations").await,
        1
    );
    let (ok, _, _, version) = inspect(&upgraded).await.unwrap();
    assert!(ok);
    assert_eq!(version, supported_version());
}

#[tokio::test]
async fn a_full_disk_reports_an_error_and_keeps_old_data() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("alena.db")).await.unwrap();
    exec(&db, "CREATE TABLE filler(x BLOB)").await.unwrap();
    exec(&db, "INSERT INTO filler VALUES(zeroblob(10))")
        .await
        .unwrap();
    let mut c = db.pool.acquire().await.unwrap();
    // The page limit makes SQLite report SQLITE_FULL exactly as a full disk would.
    let pages: i64 = sqlx::query_scalar("PRAGMA page_count")
        .fetch_one(&mut *c)
        .await
        .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "PRAGMA max_page_count={pages}"
    )))
    .execute(&mut *c)
    .await
    .unwrap();
    assert!(sqlx::query("INSERT INTO filler VALUES(zeroblob(10000000))")
        .execute(&mut *c)
        .await
        .is_err());
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM filler")
        .fetch_one(&mut *c)
        .await
        .unwrap();
    assert_eq!(rows, 1);
}

#[tokio::test]
async fn foreign_keys_are_enforced_and_backups_never_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("alena.db")).await.unwrap();
    assert!(exec(&db, "INSERT INTO subtasks(id,task_id,title,position,created_at,updated_at) VALUES('s','missing','t',0,'x','x')").await.is_err());
    let copy = dir.path().join("copy.db");
    db.backup_to(&copy).await.unwrap();
    assert!(db.backup_to(&copy).await.is_err());
    assert!(inspect(&copy).await.unwrap().0);
}
