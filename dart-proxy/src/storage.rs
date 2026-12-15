//! Storage layer - SQLite for metadata, Parquet for events

use dart_core::{
    schema::events_to_batch,
    trace::{AgentInfo, Bookmark, RuntimeInfo},
    DartError, EventKind, Result, SessionId, Trace, TraceHeader, TraceId, TraceMetadata,
};
use parquet::{arrow::ArrowWriter, file::properties::WriterProperties};
use sqlx::{migrate::MigrateDatabase, Row, SqlitePool};
use std::fs::File;
use std::path::PathBuf;
use tokio::fs;
use tracing::{info, instrument};
use uuid::Uuid;

pub struct TraceStorage {
    pool: SqlitePool,
    output_dir: PathBuf,
}

impl TraceStorage {
    pub async fn new(db_path: &str, output_dir: &str) -> Result<Self> {
        if !sqlx::Sqlite::database_exists(db_path).await.unwrap_or(false) {
            info!("Creating database: {}", db_path);
            sqlx::Sqlite::create_database(db_path).await?;
        }

        let pool = SqlitePool::connect(db_path).await?;

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .map_err(|e| DartError::Internal(e.to_string()))?;

        let output_dir = PathBuf::from(output_dir);
        fs::create_dir_all(&output_dir).await?;

        Ok(Self { pool, output_dir })
    }

    #[instrument(skip(self, trace))]
    pub async fn persist_trace(&self, trace: &Trace) -> Result<()> {
        let session_id = trace.header.session_id.0.as_bytes().to_vec();
        let trace_id = trace.header.trace_id.0.as_bytes().to_vec();
        let config_hash = trace.header.config_hash.to_vec();

        sqlx::query(
            r#"
            INSERT OR IGNORE INTO sessions
            (session_id, trace_id, created_at, agent_name, agent_version, framework, config_hash)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(&session_id)
        .bind(&trace_id)
        .bind(trace.header.created_at)
        .bind(&trace.header.agent_info.name)
        .bind(&trace.header.agent_info.version)
        .bind(&trace.header.agent_info.framework)
        .bind(&config_hash)
        .execute(&self.pool)
        .await?;

        sqlx::query(
            r#"
            UPDATE sessions SET
                duration_ms = ?,
                event_count = ?,
                model_calls = ?,
                tool_calls = ?,
                total_tokens = ?,
                total_cost_usd = ?,
                errors = ?,
                tags_json = ?
            WHERE trace_id = ?
            "#,
        )
        .bind(trace.metadata.duration_ms as i64)
        .bind(trace.metadata.event_count as i64)
        .bind(trace.metadata.model_calls as i64)
        .bind(trace.metadata.tool_calls as i64)
        .bind(trace.metadata.total_tokens as i64)
        .bind(trace.metadata.total_cost_usd)
        .bind(trace.metadata.errors as i64)
        .bind(serde_json::to_string(&trace.metadata.tags)?)
        .bind(&trace_id)
        .execute(&self.pool)
        .await?;

        for bookmark in &trace.metadata.bookmarks {
            sqlx::query(
                r#"
                INSERT OR REPLACE INTO bookmarks
                (trace_id, event_index, label, note, created_at)
                VALUES (?, ?, ?, ?, ?)
                "#,
            )
            .bind(&trace_id)
            .bind(bookmark.event_index as i64)
            .bind(&bookmark.label)
            .bind(&bookmark.note)
            .bind(bookmark.created_at)
            .execute(&self.pool)
            .await?;
        }

        let parquet_path = self
            .output_dir
            .join(format!("{}.parquet", hex::encode(&trace_id)));
        let batch = events_to_batch(&trace.events)?;
        let file = File::create(&parquet_path)?;
        let props = WriterProperties::builder().build();
        let mut writer = ArrowWriter::try_new(file, batch.schema(), Some(props))?;
        writer.write(&batch)?;
        writer.close()?;

        Ok(())
    }

    pub async fn load_trace(&self, trace_id: &TraceId) -> Result<Option<Trace>> {
        let trace_id_bytes = trace_id.0.as_bytes().to_vec();
        let row = sqlx::query("SELECT * FROM sessions WHERE trace_id = ?")
            .bind(&trace_id_bytes)
            .fetch_optional(&self.pool)
            .await?;

        let Some(row) = row else {
            return Ok(None);
        };

        let session_id = SessionId(
            Uuid::from_slice(&row.get::<Vec<u8>, _>("session_id"))
                .map_err(|e| DartError::InvalidTraceFormat(e.to_string()))?,
        );

        let mut config_hash = [0u8; 32];
        let hash_bytes: Vec<u8> = row.get("config_hash");
        if hash_bytes.len() == 32 {
            config_hash.copy_from_slice(&hash_bytes);
        }

        let header = TraceHeader {
            magic: dart_core::TRACE_MAGIC,
            version: dart_core::TRACE_VERSION,
            session_id,
            trace_id: *trace_id,
            created_at: row.get("created_at"),
            agent_info: AgentInfo {
                name: row.get("agent_name"),
                version: row.get("agent_version"),
                framework: row.get("framework"),
                runtime: RuntimeInfo {
                    os: "unknown".to_string(),
                    arch: "unknown".to_string(),
                    rust_version: None,
                    capture_version: "0.1.0".to_string(),
                },
                identity: None,
            },
            config_hash,
        };

        let bookmark_rows = sqlx::query(
            "SELECT * FROM bookmarks WHERE trace_id = ? ORDER BY event_index",
        )
        .bind(&trace_id_bytes)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();

        let bookmarks = bookmark_rows
            .into_iter()
            .map(|b| Bookmark {
                event_index: b.get::<i64, _>("event_index") as u64,
                label: b.get("label"),
                note: b.get("note"),
                created_at: b.get("created_at"),
            })
            .collect();

        let parquet_path = self
            .output_dir
            .join(format!("{}.parquet", hex::encode(&trace_id_bytes)));
        let events = if parquet_path.exists() {
            self.read_events_parquet(&parquet_path).await?
        } else {
            Vec::new()
        };

        let metadata = TraceMetadata {
            event_count: row.get::<i64, _>("event_count") as u64,
            duration_ms: row.get::<i64, _>("duration_ms") as u64,
            model_calls: row.get::<i64, _>("model_calls") as u64,
            tool_calls: row.get::<i64, _>("tool_calls") as u64,
            total_tokens: row.get::<i64, _>("total_tokens") as u64,
            total_cost_usd: row.get("total_cost_usd"),
            errors: row.get::<i64, _>("errors") as u64,
            tags: serde_json::from_str(&row.get::<String, _>("tags_json")).unwrap_or_default(),
            bookmarks,
        };

        Ok(Some(Trace {
            header,
            metadata,
            events,
        }))
    }

    async fn read_events_parquet(&self, path: &PathBuf) -> Result<Vec<dart_core::Event>> {
        use arrow::record_batch::RecordBatch;
        use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;

        let file = File::open(path)?;
        let builder = ParquetRecordBatchReaderBuilder::try_new(file)?;
        let reader = builder.build()?;
        let mut events = Vec::new();

        for batch in reader {
            let batch: RecordBatch = batch?;
            events.extend(self.batch_to_events(&batch)?);
        }

        Ok(events)
    }

    fn batch_to_events(
        &self,
        batch: &arrow::record_batch::RecordBatch,
    ) -> Result<Vec<dart_core::Event>> {
        use arrow::array::*;
        let n = batch.num_rows();
        let mut events = Vec::with_capacity(n);

        let seqs = batch.column_by_name("seq").unwrap().as_any().downcast_ref::<UInt64Array>().unwrap();
        let timestamps = batch.column_by_name("timestamp").unwrap().as_any().downcast_ref::<TimestampNanosecondArray>().unwrap();
        let kinds = batch.column_by_name("kind").unwrap().as_any().downcast_ref::<StringArray>().unwrap();
        let payloads = batch.column_by_name("payload_json").unwrap().as_any().downcast_ref::<StringArray>().unwrap();
        let parent_seqs = batch.column_by_name("parent_seq").unwrap().as_any().downcast_ref::<UInt64Array>().unwrap();
        let tags = batch.column_by_name("tags_json").unwrap().as_any().downcast_ref::<StringArray>().unwrap();

        for i in 0..n {
            let kind = match kinds.value(i) {
                "loopstart" => EventKind::LoopStart,
                "loopend" => EventKind::LoopEnd,
                "modelrequest" => EventKind::ModelRequest,
                "modelresponse" => EventKind::ModelResponse,
                "toolcall" => EventKind::ToolCall,
                "toolresult" => EventKind::ToolResult,
                "statechange" => EventKind::StateChange,
                "humaninput" => EventKind::HumanInput,
                "checkpoint" => EventKind::Checkpoint,
                "error" => EventKind::Error,
                _ => EventKind::Custom,
            };

            let payload: dart_core::EventPayload = serde_json::from_str(payloads.value(i))?;
            let tags_map: std::collections::HashMap<String, String> =
serde_json::from_str(tags.value(i)).unwrap_or_default();
events.push(dart_core::Event {
seq: seqs.value(i),
timestamp: chrono::DateTime::from_timestamp_nanos(timestamps.value(i)),
timestamp_ns: timestamps.value(i) as u64,
kind,
payload,
tags: tags_map,
parent_seq: if parent_seqs.is_null(i) {
None
} else {
Some(parent_seqs.value(i))
},
});
}
Ok(events)
}
pub async fn list_traces(&self, session_id: &SessionId) -> Result<Vec<TraceHeader>> {
let session_id_bytes = session_id.0.as_bytes().to_vec();
let rows = sqlx::query("SELECT * FROM sessions WHERE session_id = ? ORDER BY created_at")
.bind(&session_id_bytes)
.fetch_all(&self.pool)
.await?;
Ok(rows
.into_iter()
.map(|row| TraceHeader {
magic: dart_core::TRACE_MAGIC,
version: dart_core::TRACE_VERSION,
session_id: *session_id,
trace_id: TraceId(Uuid::from_slice(&row.get::<Vec<u8>, _>("trace_id")).unwrap()),
created_at: row.get("created_at"),
agent_info: AgentInfo {
name: row.get("agent_name"),
version: row.get("agent_version"),
framework: row.get("framework"),
runtime: RuntimeInfo {
os: "unknown".to_string(),
arch: "unknown".to_string(),
rust_version: None,
capture_version: "0.1.0".to_string(),
},
identity: None,
},
config_hash: {
let mut hash = [0u8; 32];
let bytes: Vec<u8> = row.get("config_hash");
if bytes.len() == 32 {
hash.copy_from_slice(&bytes);
}
hash
},
})
.collect())
}

pub async fn list_all_traces(&self) -> Result<Vec<serde_json::Value>> {
let rows = sqlx::query("SELECT * FROM sessions ORDER BY created_at DESC")
.fetch_all(&self.pool)
.await?;
let mut result = Vec::new();
for row in rows {
let trace_id_bytes: Vec<u8> = row.get("trace_id");
let trace_id = Uuid::from_slice(&trace_id_bytes).map(|u| u.to_string()).unwrap_or_default();
let agent_name: String = row.get("agent_name");
let event_count: i64 = row.get("event_count");
let created_at: chrono::DateTime<chrono::Utc> = row.get("created_at");
result.push(serde_json::json!({
"trace_id": trace_id,
"agent_name": agent_name,
"event_count": event_count,
"created_at": created_at,
}));
}
Ok(result)
}
}
