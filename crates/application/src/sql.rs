//! Tiny JSON <-> SQLite helpers so services stay short.

use alena_domain::{AppError, Result};
use alena_storage::db_err;
use serde_json::{Map, Value};
use sqlx::sqlite::{SqliteArguments, SqliteRow};
use sqlx::{
    query::Query, AssertSqlSafe, Column, Row, Sqlite, SqliteConnection, TypeInfo, ValueRef,
};

// SQL text is assembled only from constants; every value is bound.
fn bind(sql: &str, args: &[Value]) -> Query<'static, Sqlite, SqliteArguments> {
    let mut q = sqlx::query(AssertSqlSafe(sql.to_string()));
    for a in args {
        q = match a {
            Value::Null => q.bind(None::<String>),
            Value::Bool(b) => q.bind(*b),
            Value::Number(n) => match n.as_i64() {
                Some(i) => q.bind(i),
                None => q.bind(n.as_f64()),
            },
            Value::String(s) => q.bind(s.clone()),
            other => q.bind(other.to_string()),
        };
    }
    q
}

fn to_json(row: &SqliteRow) -> Value {
    let mut out = Map::new();
    for (i, col) in row.columns().iter().enumerate() {
        let value = match row.try_get_raw(i) {
            Ok(raw) if !raw.is_null() => match raw.type_info().name() {
                "INTEGER" | "BOOLEAN" => row.try_get_unchecked::<i64, _>(i).map(Value::from).ok(),
                "REAL" => row.try_get_unchecked::<f64, _>(i).map(Value::from).ok(),
                _ => row.try_get_unchecked::<String, _>(i).map(Value::from).ok(),
            },
            _ => None,
        };
        let name = col.name();
        let value = value.unwrap_or(Value::Null);
        // Columns named `*_json` hold structured data; expose them parsed.
        match (name.strip_suffix("_json"), value) {
            (Some(short), Value::String(s)) => {
                out.insert(
                    short.into(),
                    serde_json::from_str(&s).unwrap_or(Value::Null),
                );
            }
            (_, v) => {
                out.insert(name.into(), v);
            }
        }
    }
    Value::Object(out)
}

pub async fn all(c: &mut SqliteConnection, sql: &str, args: &[Value]) -> Result<Vec<Value>> {
    let rows = bind(sql, args).fetch_all(c).await.map_err(db_err)?;
    Ok(rows.iter().map(to_json).collect())
}

pub async fn opt(c: &mut SqliteConnection, sql: &str, args: &[Value]) -> Result<Option<Value>> {
    let row = bind(sql, args).fetch_optional(c).await.map_err(db_err)?;
    Ok(row.as_ref().map(to_json))
}

pub async fn one(c: &mut SqliteConnection, what: &str, sql: &str, args: &[Value]) -> Result<Value> {
    opt(c, sql, args)
        .await?
        .ok_or_else(|| AppError::not_found(what))
}

pub async fn exec(c: &mut SqliteConnection, sql: &str, args: &[Value]) -> Result<u64> {
    Ok(bind(sql, args)
        .execute(c)
        .await
        .map_err(db_err)?
        .rows_affected())
}

pub async fn count(c: &mut SqliteConnection, sql: &str, args: &[Value]) -> Result<i64> {
    let row = bind(sql, args).fetch_one(c).await.map_err(db_err)?;
    row.try_get::<i64, _>(0).map_err(db_err)
}

/// Field access on rows returned above.
pub trait Get {
    fn s(&self, key: &str) -> &str;
    fn so(&self, key: &str) -> Option<&str>;
    fn i(&self, key: &str) -> i64;
}

impl Get for Value {
    fn s(&self, key: &str) -> &str {
        self.so(key).unwrap_or_default()
    }
    fn so(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Value::as_str)
    }
    fn i(&self, key: &str) -> i64 {
        self.get(key).and_then(Value::as_i64).unwrap_or_default()
    }
}
