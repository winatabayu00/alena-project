//! SQLite ownership: pool, migrations, consistent backup and restore (docs/04 §4.5–4.6).

use alena_domain::{AppError, Code, Result};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{ConnectOptions, Connection, Row, SqlitePool};
use std::path::{Path, PathBuf};
use std::time::Duration;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");

pub fn db_err(e: sqlx::Error) -> AppError {
    let msg = e.to_string();
    if let sqlx::Error::Database(d) = &e {
        if d.is_unique_violation() {
            return AppError::new(Code::InvalidTransition, "Conflicts with an existing record");
        }
        if d.is_check_violation() || d.is_foreign_key_violation() {
            return AppError::bad("Value rejected by database constraint");
        }
    }
    tracing::error!(error = %msg, "database error");
    AppError::new(
        Code::DbUnavailable,
        "Database operation failed; nothing was saved",
    )
}

fn options(path: &Path) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Full)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5))
        .log_statements(tracing::log::LevelFilter::Trace)
}

#[derive(Clone)]
pub struct Db {
    pub pool: SqlitePool,
    pub path: PathBuf,
}

impl Db {
    /// Opens, backs up before pending migrations, then migrates. Never drops data.
    pub async fn open(path: &Path) -> Result<Db> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io_err)?;
        }
        let existed = path.exists();
        // Created private before SQLite opens it; the WAL files inherit this mode.
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(io_err)?;
        restrict(path)?;
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options(path))
            .await
            .map_err(db_err)?;
        let db = Db {
            pool,
            path: path.to_path_buf(),
        };
        if existed && db.pending_migrations().await? {
            let target = path.with_extension("pre-migration.db");
            let _ = std::fs::remove_file(&target);
            db.backup_to(&target).await?;
        }
        MIGRATOR.run(&db.pool).await.map_err(|e| {
            tracing::error!(error = %e, "migration failed");
            AppError::new(
                Code::DbUnavailable,
                "Migration failed; the previous database is preserved",
            )
        })?;
        Ok(db)
    }

    async fn pending_migrations(&self) -> Result<bool> {
        let applied: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
            .fetch_one(&self.pool)
            .await
            .unwrap_or(0);
        Ok((applied as usize) < MIGRATOR.iter().count())
    }

    /// Consistent online copy (never a raw file copy of a live database).
    pub async fn backup_to(&self, target: &Path) -> Result<()> {
        if target.exists() {
            return Err(AppError::bad("Backup target already exists"));
        }
        let t = target
            .to_str()
            .ok_or_else(|| AppError::bad("Backup path is not UTF-8"))?;
        sqlx::query("VACUUM INTO ?")
            .bind(t)
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        restrict(target)?;
        Ok(())
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }
}

/// Read-only integrity and content summary of a candidate restore file.
pub async fn inspect(path: &Path) -> Result<(bool, i64, i64, i64)> {
    if !path.is_file() {
        return Err(AppError::not_found("backup file"));
    }
    let bad = |_| AppError::bad("File is not a readable Alena backup");
    let mut c = options(path)
        .create_if_missing(false)
        .read_only(true)
        .journal_mode(SqliteJournalMode::Delete)
        .connect()
        .await
        .map_err(bad)?;
    let check: String = sqlx::query("PRAGMA integrity_check")
        .fetch_one(&mut c)
        .await
        .map_err(bad)?
        .get(0);
    let workspaces: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM workspaces")
        .fetch_one(&mut c)
        .await
        .map_err(bad)?;
    let tasks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tasks")
        .fetch_one(&mut c)
        .await
        .map_err(bad)?;
    let version: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations")
        .fetch_one(&mut c)
        .await
        .map_err(bad)?;
    let _ = c.close().await;
    Ok((check == "ok", workspaces, tasks, version))
}

pub fn supported_version() -> i64 {
    MIGRATOR.iter().map(|m| m.version).max().unwrap_or(0)
}

/// Swap in a validated backup. The caller must have closed the live pool.
/// The previous database is kept beside the live file.
pub fn swap_in(live: &Path, candidate: &Path, stamp: &str) -> Result<PathBuf> {
    let staged = live.with_extension("restore-staged.db");
    std::fs::copy(candidate, &staged).map_err(io_err)?;
    restrict(&staged)?;
    let kept = live.with_extension(format!("before-restore-{stamp}.db"));
    if live.exists() {
        std::fs::rename(live, &kept).map_err(io_err)?;
    }
    for suffix in ["-wal", "-shm"] {
        let mut side = live.as_os_str().to_owned();
        side.push(suffix);
        let mut saved = kept.as_os_str().to_owned();
        saved.push(suffix);
        let _ = std::fs::rename(side, saved);
    }
    std::fs::rename(&staged, live).map_err(io_err)?;
    Ok(kept)
}

pub fn restrict(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(io_err)
}

pub fn io_err(e: std::io::Error) -> AppError {
    tracing::error!(error = %e, "filesystem error");
    AppError::new(Code::DbUnavailable, "Filesystem operation failed")
}
