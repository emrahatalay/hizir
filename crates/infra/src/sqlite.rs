//! SQLite persistence on a dedicated thread.
//!
//! `rusqlite` is synchronous and fast; all writes are batched and rare, so one connection on
//! one thread, fed through a channel, is simpler than an async driver and never blocks Tokio.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread,
};

use async_trait::async_trait;
use hizir_core::{
    domain::{
        ByteRange, Checkpoint, DownloadId, DownloadRecord, DownloadState, DownloadView, MediaJob,
        Settings, StoreError, Validator,
    },
    ports::{MediaJobStore, StateStore},
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Serialize, de::DeserializeOwned};
use tokio::sync::oneshot;

type Job = Box<dyn FnOnce(&mut Connection) + Send>;

/// Schema migrations, applied in order; `PRAGMA user_version` stores how many ran.
const MIGRATIONS: &[&str] = &[
    "
    CREATE TABLE downloads (
        id             INTEGER PRIMARY KEY,
        sources        TEXT    NOT NULL,
        headers        TEXT    NOT NULL,
        directory      TEXT    NOT NULL,
        file_name      TEXT,
        state          TEXT    NOT NULL,
        error          TEXT,
        size           INTEGER,
        accepts_ranges INTEGER NOT NULL,
        etag           TEXT,
        last_modified  TEXT,
        downloaded     INTEGER NOT NULL,
        connections    TEXT,
        speed_limit    INTEGER,
        checksum       TEXT,
        created_at     INTEGER NOT NULL,
        finished_at    INTEGER
    );
    CREATE INDEX downloads_state ON downloads(state);
    CREATE TABLE segments (
        download_id INTEGER NOT NULL REFERENCES downloads(id) ON DELETE CASCADE,
        start       INTEGER NOT NULL,
        end         INTEGER NOT NULL
    );
    CREATE INDEX segments_download ON segments(download_id);
    CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
",
    "
    CREATE TABLE media_jobs (
        id          INTEGER PRIMARY KEY,
        parts       TEXT NOT NULL,
        directory   TEXT NOT NULL,
        output_name TEXT NOT NULL
    );
",
    "ALTER TABLE downloads ADD COLUMN download_group TEXT;",
    "ALTER TABLE downloads ADD COLUMN queue INTEGER NOT NULL DEFAULT 0;",
    "ALTER TABLE media_jobs ADD COLUMN error TEXT;",
];

const RECORD_COLUMNS: &str = "id, sources, headers, directory, file_name, state, error, size, \
    accepts_ranges, etag, last_modified, downloaded, connections, speed_limit, checksum, \
    created_at, finished_at, download_group, queue";

#[derive(Debug, Clone)]
pub struct SqliteStore {
    inner: Arc<SqliteInner>,
}

#[derive(Debug)]
struct SqliteInner {
    jobs: Mutex<Option<mpsc::Sender<Job>>>,
    worker: Mutex<Option<thread::JoinHandle<()>>>,
}

impl SqliteStore {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(backend)?;
        }
        Self::start(Connection::open(path).map_err(backend)?)
    }

    pub fn in_memory() -> Result<Self, StoreError> {
        Self::start(Connection::open_in_memory().map_err(backend)?)
    }

    fn start(mut connection: Connection) -> Result<Self, StoreError> {
        connection
            .execute_batch(
                "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;",
            )
            .map_err(backend)?;
        migrate(&mut connection).map_err(backend)?;
        let (jobs, receiver) = mpsc::channel::<Job>();
        let worker = thread::Builder::new()
            .name("hizir-sqlite".into())
            .spawn(move || {
                for job in receiver {
                    job(&mut connection);
                }
                let _ =
                    connection.execute_batch("PRAGMA optimize; PRAGMA wal_checkpoint(PASSIVE);");
            })
            .map_err(backend)?;
        Ok(Self {
            inner: Arc::new(SqliteInner {
                jobs: Mutex::new(Some(jobs)),
                worker: Mutex::new(Some(worker)),
            }),
        })
    }

    async fn call<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> Result<T, StoreError> {
        let sender = self
            .inner
            .jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or_else(|| StoreError::Backend("database is closed".into()))?;
        let (reply, result) = oneshot::channel();
        sender
            .send(Box::new(move |connection| {
                let _ = reply.send(work(connection));
            }))
            .map_err(|_| StoreError::Backend("database thread stopped".into()))?;
        let result = result
            .await
            .map_err(|_| StoreError::Backend("database thread stopped".into()))?;
        result.map_err(|error| {
            tracing::error!(%error, "sqlite");
            backend(error)
        })
    }
}

fn migrate(connection: &mut Connection) -> rusqlite::Result<()> {
    let applied: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let applied = usize::try_from(applied).unwrap_or(0);
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(applied) {
        let transaction = connection.transaction()?;
        transaction.execute_batch(sql)?;
        transaction.pragma_update(
            None,
            "user_version",
            i64::try_from(index + 1).unwrap_or(i64::MAX),
        )?;
        transaction.commit()?;
    }
    Ok(())
}

#[async_trait]
impl StateStore for SqliteStore {
    async fn insert(&self, record: &DownloadRecord) -> Result<DownloadId, StoreError> {
        let record = record.clone();
        self.call(move |connection| {
            let transaction = connection.transaction()?;
            transaction.execute(
                &format!("INSERT INTO downloads ({RECORD_COLUMNS}) VALUES (NULL, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)"),
                RecordValues::from(&record).as_params().as_slice(),
            )?;
            let id = DownloadId(transaction.last_insert_rowid());
            write_segments(&transaction, id, &record.remaining)?;
            transaction.commit()?;
            Ok(id)
        })
        .await
    }

    async fn update(&self, record: &DownloadRecord) -> Result<(), StoreError> {
        let record = record.clone();
        self.call(move |connection| {
            let transaction = connection.transaction()?;
            let row = RecordValues::from(&record);
            let id = record.id.0;
            let mut values = row.as_params();
            values.push(&id);
            transaction.execute(
                "UPDATE downloads SET sources = ?1, headers = ?2, directory = ?3, file_name = ?4, \
                 state = ?5, error = ?6, size = ?7, accepts_ranges = ?8, etag = ?9, \
                 last_modified = ?10, downloaded = ?11, connections = ?12, speed_limit = ?13, \
                 checksum = ?14, created_at = ?15, finished_at = ?16, download_group = ?17, \
                 queue = ?18 WHERE id = ?19",
                values.as_slice(),
            )?;
            write_segments(&transaction, record.id, &record.remaining)?;
            transaction.commit()
        })
        .await
    }

    async fn checkpoint(&self, batch: &[Checkpoint]) -> Result<(), StoreError> {
        let batch = batch.to_vec();
        self.call(move |connection| {
            let transaction = connection.transaction()?;
            {
                let mut update = transaction
                    .prepare_cached("UPDATE downloads SET downloaded = ?1 WHERE id = ?2")?;
                for checkpoint in &batch {
                    update.execute(params![to_sql(checkpoint.downloaded), checkpoint.id.0])?;
                    write_segments(&transaction, checkpoint.id, &checkpoint.remaining)?;
                }
            }
            transaction.commit()
        })
        .await
    }

    async fn delete(&self, id: DownloadId) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection
                .execute("DELETE FROM downloads WHERE id = ?1", [id.0])
                .map(drop)
        })
        .await
    }

    async fn load(&self, id: DownloadId) -> Result<Option<DownloadRecord>, StoreError> {
        self.call(move |connection| {
            let sql = format!("SELECT {RECORD_COLUMNS} FROM downloads WHERE id = ?1");
            let Some(mut record) = connection.query_row(&sql, [id.0], read_record).optional()?
            else {
                return Ok(None);
            };
            record.remaining = read_segments(connection, id)?;
            Ok(Some(record))
        })
        .await
    }

    async fn load_unfinished(&self) -> Result<Vec<DownloadRecord>, StoreError> {
        self.call(|connection| {
            let sql = format!(
                "SELECT {RECORD_COLUMNS} FROM downloads \
                 WHERE state NOT IN ('completed', 'cancelled') ORDER BY id"
            );
            let mut records: Vec<DownloadRecord> = connection
                .prepare(&sql)?
                .query_map([], read_record)?
                .collect::<rusqlite::Result<_>>()?;
            if records.is_empty() {
                return Ok(records);
            }
            let mut segments_by_id: HashMap<DownloadId, Vec<ByteRange>> = HashMap::new();
            let mut statement = connection.prepare_cached(
                "SELECT s.download_id, s.start, s.end \
                 FROM segments s \
                 JOIN downloads d ON d.id = s.download_id \
                 WHERE d.state NOT IN ('completed', 'cancelled') \
                 ORDER BY s.download_id, s.start",
            )?;
            let rows = statement.query_map([], |row| {
                Ok((
                    DownloadId(row.get(0)?),
                    ByteRange::new(from_sql(row.get(1)?), from_sql(row.get(2)?)),
                ))
            })?;
            for row in rows {
                let (id, range) = row?;
                segments_by_id.entry(id).or_default().push(range);
            }
            for record in &mut records {
                if let Some(remaining) = segments_by_id.remove(&record.id) {
                    record.remaining = remaining;
                }
            }
            Ok(records)
        })
        .await
    }

    async fn page_finished(
        &self,
        before: Option<DownloadId>,
        limit: u32,
    ) -> Result<Vec<DownloadView>, StoreError> {
        let before = before.map_or(i64::MAX, |id| id.0);
        self.call(move |connection| {
            let sql = format!(
                "SELECT {RECORD_COLUMNS} FROM downloads \
                 WHERE state IN ('completed', 'cancelled') AND id < ?1 ORDER BY id DESC LIMIT ?2"
            );
            connection
                .prepare_cached(&sql)?
                .query_map(params![before, limit], |row| {
                    read_record(row).map(|record| record.view())
                })?
                .collect()
        })
        .await
    }

    async fn load_settings(&self) -> Result<Option<Settings>, StoreError> {
        self.call(|connection| {
            let value: Option<String> = connection
                .query_row(
                    "SELECT value FROM settings WHERE key = 'settings'",
                    [],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(json) = value else {
                return Ok(None);
            };
            // Broken settings are backed up and logged instead of silently disappearing.
            match serde_json::from_str::<Settings>(&json) {
                Ok(settings) => Ok(Some(settings)),
                Err(error) => {
                    tracing::warn!(%error, "invalid settings JSON in sqlite; backed up to settings_corrupt");
                    let _ = connection.execute(
                        "INSERT INTO settings (key, value) VALUES ('settings_corrupt', ?1) \
                         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                        [json],
                    );
                    Ok(None)
                }
            }
        })
        .await
    }

    async fn save_settings(&self, settings: &Settings) -> Result<(), StoreError> {
        let json = serde_json::to_string(settings).map_err(backend)?;
        self.call(move |connection| {
            connection
                .execute(
                    "INSERT INTO settings (key, value) VALUES ('settings', ?1) \
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    [json],
                )
                .map(drop)
        })
        .await
    }

    async fn load_flag(&self, key: &str) -> Result<bool, StoreError> {
        let key = format!("flag:{key}");
        self.call(move |connection| {
            connection
                .query_row("SELECT 1 FROM settings WHERE key = ?1", [key], |_| Ok(()))
                .optional()
                .map(|found| found.is_some())
        })
        .await
    }

    async fn save_flag(&self, key: &str) -> Result<(), StoreError> {
        let key = format!("flag:{key}");
        self.call(move |connection| {
            connection
                .execute(
                    "INSERT INTO settings (key, value) VALUES (?1, '1') \
                     ON CONFLICT(key) DO NOTHING",
                    [key],
                )
                .map(drop)
        })
        .await
    }

    async fn close(&self) {
        let sender = self
            .inner
            .jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(sender);
        let worker = self
            .inner
            .worker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(worker) = worker {
            let _ = tokio::task::spawn_blocking(move || {
                let _ = worker.join();
            })
            .await;
        }
    }
}

#[async_trait]
impl MediaJobStore for SqliteStore {
    async fn insert_job(&self, job: &MediaJob) -> Result<i64, StoreError> {
        let parts: Vec<i64> = job.parts.iter().map(|id| id.0).collect();
        let parts = serde_json::to_string(&parts).map_err(backend)?;
        let directory = job.directory.to_string_lossy().into_owned();
        let output_name = job.output_name.clone();
        let error = job.error.clone();
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO media_jobs (parts, directory, output_name, error) VALUES (?1, ?2, ?3, ?4)",
                params![parts, directory, output_name, error],
            )?;
            Ok(connection.last_insert_rowid())
        })
        .await
    }

    async fn set_job_error(&self, id: i64, error: Option<&str>) -> Result<(), StoreError> {
        let error = error.map(str::to_owned);
        self.call(move |connection| {
            connection
                .execute(
                    "UPDATE media_jobs SET error = ?1 WHERE id = ?2",
                    params![error, id],
                )
                .map(drop)
        })
        .await
    }

    async fn delete_job(&self, id: i64) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection
                .execute("DELETE FROM media_jobs WHERE id = ?1", [id])
                .map(drop)
        })
        .await
    }

    async fn load_jobs(&self) -> Result<Vec<MediaJob>, StoreError> {
        let rows = self
            .call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT id, parts, directory, output_name, error FROM media_jobs ORDER BY id",
                )?;
                let rows = statement
                    .query_map([], |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                            row.get::<_, Option<String>>(4)?,
                        ))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows)
            })
            .await?;
        // A row that no longer parses is skipped rather than blocking every other job.
        Ok(rows
            .into_iter()
            .filter_map(|(id, parts, directory, output_name, error)| {
                let parts: Vec<i64> = serde_json::from_str(&parts).ok()?;
                Some(MediaJob {
                    id,
                    parts: parts.into_iter().map(DownloadId).collect(),
                    directory: PathBuf::from(directory),
                    output_name,
                    error,
                })
            })
            .collect())
    }
}

fn write_segments(
    transaction: &Transaction<'_>,
    id: DownloadId,
    ranges: &[ByteRange],
) -> rusqlite::Result<()> {
    transaction
        .prepare_cached("DELETE FROM segments WHERE download_id = ?1")?
        .execute([id.0])?;
    let mut insert = transaction
        .prepare_cached("INSERT INTO segments (download_id, start, end) VALUES (?1, ?2, ?3)")?;
    for range in ranges {
        insert.execute(params![id.0, to_sql(range.start), to_sql(range.end)])?;
    }
    Ok(())
}

fn read_segments(connection: &Connection, id: DownloadId) -> rusqlite::Result<Vec<ByteRange>> {
    connection
        .prepare_cached("SELECT start, end FROM segments WHERE download_id = ?1 ORDER BY start")?
        .query_map([id.0], |row| {
            Ok(ByteRange::new(from_sql(row.get(0)?), from_sql(row.get(1)?)))
        })?
        .collect()
}

/// Owned column values; `as_params` lends them as ?1..?18 in `RECORD_COLUMNS` order (no `id`).
struct RecordValues {
    sources: String,
    headers: String,
    directory: String,
    file_name: Option<String>,
    state: &'static str,
    error: Option<String>,
    size: Option<i64>,
    accepts_ranges: bool,
    etag: Option<String>,
    last_modified: Option<String>,
    downloaded: i64,
    connections: Option<String>,
    speed_limit: Option<i64>,
    checksum: Option<String>,
    created_at: i64,
    finished_at: Option<i64>,
    group: Option<String>,
    queue: u32,
}

impl From<&DownloadRecord> for RecordValues {
    fn from(record: &DownloadRecord) -> Self {
        Self {
            sources: json(&record.sources),
            headers: json(&record.headers),
            directory: record.directory.to_string_lossy().into_owned(),
            file_name: record.file_name.clone(),
            state: state_name(record.state),
            error: record.error.as_ref().map(json),
            size: record.size.map(to_sql),
            accepts_ranges: record.accepts_ranges,
            etag: record.validator.etag.clone(),
            last_modified: record.validator.last_modified.clone(),
            downloaded: to_sql(record.downloaded),
            connections: record.connections.as_ref().map(json),
            speed_limit: record.speed_limit.map(to_sql),
            checksum: record.checksum.as_ref().map(json),
            created_at: record.created_at,
            finished_at: record.finished_at,
            group: record.group.as_ref().map(json),
            queue: record.queue,
        }
    }
}

impl RecordValues {
    fn as_params(&self) -> Vec<&dyn rusqlite::ToSql> {
        vec![
            &self.sources,
            &self.headers,
            &self.directory,
            &self.file_name,
            &self.state,
            &self.error,
            &self.size,
            &self.accepts_ranges,
            &self.etag,
            &self.last_modified,
            &self.downloaded,
            &self.connections,
            &self.speed_limit,
            &self.checksum,
            &self.created_at,
            &self.finished_at,
            &self.group,
            &self.queue,
        ]
    }
}

fn read_record(row: &Row<'_>) -> rusqlite::Result<DownloadRecord> {
    Ok(DownloadRecord {
        id: DownloadId(row.get(0)?),
        sources: parse(&row.get::<_, String>(1)?).unwrap_or_default(),
        headers: parse(&row.get::<_, String>(2)?).unwrap_or_default(),
        directory: row.get::<_, String>(3)?.into(),
        file_name: row.get(4)?,
        state: parse_state(&row.get::<_, String>(5)?),
        error: row
            .get::<_, Option<String>>(6)?
            .and_then(|text| parse(&text)),
        size: row.get::<_, Option<i64>>(7)?.map(from_sql),
        accepts_ranges: row.get(8)?,
        validator: Validator {
            etag: row.get(9)?,
            last_modified: row.get(10)?,
        },
        downloaded: from_sql(row.get(11)?),
        remaining: Vec::new(),
        connections: row
            .get::<_, Option<String>>(12)?
            .and_then(|text| parse(&text)),
        speed_limit: row.get::<_, Option<i64>>(13)?.map(from_sql),
        checksum: row
            .get::<_, Option<String>>(14)?
            .and_then(|text| parse(&text)),
        created_at: row.get(15)?,
        finished_at: row.get(16)?,
        group: row
            .get::<_, Option<String>>(17)?
            .and_then(|text| parse(&text)),
        queue: row.get(18)?,
    })
}

const fn state_name(state: DownloadState) -> &'static str {
    match state {
        DownloadState::Queued => "queued",
        DownloadState::Running => "running",
        DownloadState::Paused => "paused",
        DownloadState::Completed => "completed",
        DownloadState::Failed => "failed",
        DownloadState::Cancelled => "cancelled",
    }
}

fn parse_state(text: &str) -> DownloadState {
    match text {
        "running" => DownloadState::Running,
        "paused" => DownloadState::Paused,
        "completed" => DownloadState::Completed,
        "failed" => DownloadState::Failed,
        "cancelled" => DownloadState::Cancelled,
        _ => DownloadState::Queued,
    }
}

fn json<T: Serialize + ?Sized>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn parse<T: DeserializeOwned>(text: &str) -> Option<T> {
    serde_json::from_str(text).ok()
}

/// SQLite integers are signed; `u64` is stored bit for bit (`UNBOUNDED` becomes -1).
#[allow(clippy::cast_possible_wrap)]
const fn to_sql(value: u64) -> i64 {
    value as i64
}

#[allow(clippy::cast_sign_loss)]
const fn from_sql(value: i64) -> u64 {
    value as u64
}

fn backend(error: impl std::fmt::Display) -> StoreError {
    StoreError::Backend(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn media_jobs_round_trip() {
        let store = SqliteStore::in_memory().unwrap();
        let job = MediaJob {
            id: 0,
            parts: vec![DownloadId(3), DownloadId(4)],
            directory: PathBuf::from("/downloads/Video"),
            output_name: "Clip.mp4".into(),
            error: None,
        };
        let id = store.insert_job(&job).await.unwrap();
        let loaded = store.load_jobs().await.unwrap();
        assert_eq!(loaded, [MediaJob { id, ..job.clone() }]);
        store
            .set_job_error(id, Some("ffmpeg missing"))
            .await
            .unwrap();
        assert_eq!(
            store.load_jobs().await.unwrap()[0].error.as_deref(),
            Some("ffmpeg missing")
        );
        store.delete_job(id).await.unwrap();
        assert_eq!(store.load_jobs().await.unwrap(), Vec::<MediaJob>::new());
        store.close().await;
    }

    #[tokio::test]
    async fn corrupt_settings_are_backed_up_instead_of_silently_dropped() {
        let store = SqliteStore::in_memory().unwrap();
        store
            .call(|connection| {
                connection
                    .execute(
                        "INSERT INTO settings (key, value) VALUES ('settings', '{not-json')",
                        [],
                    )
                    .map(drop)
            })
            .await
            .unwrap();
        assert_eq!(store.load_settings().await.unwrap(), None);
        let backup: String = store
            .call(|connection| {
                connection.query_row(
                    "SELECT value FROM settings WHERE key = 'settings_corrupt'",
                    [],
                    |row| row.get(0),
                )
            })
            .await
            .unwrap();
        assert_eq!(backup, "{not-json");
        store.close().await;
    }
}
