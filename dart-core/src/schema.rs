//! Arrow/Parquet schema definitions for trace storage

use crate::{Result, DartError, TRACE_VERSION};
use arrow::{
    array::{
        Array, ArrayRef, BooleanArray, Float64Array, Int64Array, LargeStringArray,
        ListArray, RecordBatch, StringArray, StructArray, TimestampNanosecondArray,
        UInt64Array, FixedSizeBinaryArray,
    },
    datatypes::{DataType, Field, Fields, Schema, SchemaRef, TimeUnit},
    record_batch,
};
use parquet::{
    arrow::ArrowWriter,
    file::properties::WriterProperties,
};
use std::sync::Arc;
use std::fs::File;
use chrono::{DateTime, Utc};
use uuid::Uuid;

/// Trait for converting to Arrow schema
pub trait ArrowSchemaExt {
    fn arrow_schema() -> SchemaRef;
    fn to_record_batch(events: &[crate::Event]) -> Result<RecordBatch>;
}

/// Main trace schema for Parquet storage
pub struct TraceSchema;

impl TraceSchema {
    /// Schema for the events table
    pub fn events_schema() -> SchemaRef {
        Arc::new(Schema::new(vec![
            Field::new("seq", DataType::UInt64, false),
            Field::new("timestamp", DataType::Timestamp(TimeUnit::Nanosecond, None), false),
            Field::new("kind", DataType::Utf8, false),
            // Payload as JSON string for flexibility
            Field::new("payload_json", DataType::Utf8, false),
            // Common indexed fields for fast queries
            Field::new("model", DataType::Utf8, true),
            Field::new("provider", DataType::Utf8, true),
            Field::new("tool_name", DataType::Utf8, true),
            Field::new("success", DataType::Boolean, true),
            Field::new("latency_ms", DataType::UInt64, true),
            Field::new("tokens_total", DataType::UInt64, true),
            Field::new("cost_usd", DataType::Float64, true),
            Field::new("error_kind", DataType::Utf8, true),
            Field::new("parent_seq", DataType::UInt64, true),
            Field::new("tags_json", DataType::Utf8, true),
        ]))
    }

    /// Schema for session metadata table
    pub fn sessions_schema() -> SchemaRef {
        Arc::new(Schema::new(vec![
            Field::new("session_id", DataType::FixedSizeBinary(16), false),
            Field::new("trace_id", DataType::FixedSizeBinary(16), false),
            Field::new("created_at", DataType::Timestamp(TimeUnit::Nanosecond, None), false),
            Field::new("agent_name", DataType::Utf8, false),
            Field::new("agent_version", DataType::Utf8, false),
            Field::new("framework", DataType::Utf8, true),
            Field::new("duration_ms", DataType::UInt64, false),
            Field::new("event_count", DataType::UInt64, false),
            Field::new("model_calls", DataType::UInt64, false),
            Field::new("tool_calls", DataType::UInt64, false),
            Field::new("total_tokens", DataType::UInt64, false),
            Field::new("total_cost_usd", DataType::Float64, false),
            Field::new("errors", DataType::UInt64, false),
            Field::new("config_hash", DataType::FixedSizeBinary(32), false),
            Field::new("tags_json", DataType::Utf8, true),
        ]))
    }

    /// Schema for bookmarks table
    pub fn bookmarks_schema() -> SchemaRef {
        Arc::new(Schema::new(vec![
            Field::new("trace_id", DataType::FixedSizeBinary(16), false),
            Field::new("event_index", DataType::UInt64, false),
            Field::new("label", DataType::Utf8, false),
            Field::new("note", DataType::Utf8, true),
            Field::new("created_at", DataType::Timestamp(TimeUnit::Nanosecond, None), false),
        ]))
    }
}

/// Convert events to RecordBatch for Parquet writing
pub fn events_to_batch(events: &[crate::Event]) -> Result<RecordBatch> {
    let schema = TraceSchema::events_schema();
    let n = events.len();

    let mut seqs = Vec::with_capacity(n);
    let mut timestamps = Vec::with_capacity(n);
    let mut kinds = Vec::with_capacity(n);
    let mut payloads = Vec::with_capacity(n);
    let mut models = Vec::with_capacity(n);
    let mut providers = Vec::with_capacity(n);
    let mut tool_names = Vec::with_capacity(n);
    let mut successes = Vec::with_capacity(n);
    let mut latencies = Vec::with_capacity(n);
    let mut tokens = Vec::with_capacity(n);
    let mut costs = Vec::with_capacity(n);
    let mut error_kinds = Vec::with_capacity(n);
    let mut parent_seqs = Vec::with_capacity(n);
    let mut tags = Vec::with_capacity(n);

    for e in events {
        seqs.push(e.seq);
        timestamps.push(e.timestamp_ns as i64);
        kinds.push(format!("{:?}", e.kind).to_lowercase());
        payloads.push(serde_json::to_string(&e.payload)?);

        // Extract common fields based on event kind
        let (model, provider, tool_name, success, latency, total_tokens, cost, error_kind) = match &e.payload {
            crate::EventPayload::ModelRequest(req) => {
                (Some(req.model.clone()), Some(req.provider.clone()), None, None, None, None, None, None)
            }
            crate::EventPayload::ModelResponse(resp) => {
                let total_tok = resp.usage.total_tokens as u64;
                let cost = estimate_cost(resp.model(), total_tok);
                (None, None, None, None, None, Some(total_tok), Some(cost), None)
            }
            crate::EventPayload::ToolCall(call) => {
                (None, None, Some(call.name.clone()), None, None, None, None, None)
            }
            crate::EventPayload::ToolResult(res) => {
                (None, None, None, Some(res.success), Some(res.latency_ms as u64), None, None, None)
            }
            crate::EventPayload::Error(err) => {
                (None, None, None, Some(false), None, None, None, Some(format!("{:?}", err.kind).to_lowercase()))
            }
            _ => (None, None, None, None, None, None, None, None),
        };

        models.push(model);
        providers.push(provider);
        tool_names.push(tool_name);
        successes.push(success);
        latencies.push(latency);
        tokens.push(total_tokens);
        costs.push(cost);
        error_kinds.push(error_kind);
        parent_seqs.push(e.parent_seq);
        tags.push(serde_json::to_string(&e.tags)?);
    }

    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            std::sync::Arc::new(UInt64Array::from(seqs)),
            std::sync::Arc::new(TimestampNanosecondArray::from(timestamps)),
            std::sync::Arc::new(StringArray::from(kinds)),
            std::sync::Arc::new(StringArray::from(payloads)),
            std::sync::Arc::new(StringArray::from(models)),
            std::sync::Arc::new(StringArray::from(providers)),
            std::sync::Arc::new(StringArray::from(tool_names)),
            std::sync::Arc::new(BooleanArray::from(successes)),
            std::sync::Arc::new(UInt64Array::from(latencies)),
            std::sync::Arc::new(UInt64Array::from(tokens)),
            std::sync::Arc::new(Float64Array::from(costs)),
            std::sync::Arc::new(StringArray::from(error_kinds)),
            std::sync::Arc::new(UInt64Array::from(parent_seqs)),
            std::sync::Arc::new(StringArray::from(tags)),
        ],
    )?;

    Ok(batch)
}

/// Write events to Parquet file
pub fn write_events_parquet(path: &str, events: &[crate::Event]) -> Result<()> {
    let batch = events_to_batch(events)?;
    let schema = batch.schema();
    let file = File::create(path)?;
    let props = WriterProperties::builder()
        .set_compression(parquet::basic::Compression::SNAPPY)
        .set_max_row_group_size(100_000)
        .build();
    let mut writer = ArrowWriter::try_new(file, schema, Some(props))?;
    writer.write(&batch)?;
    writer.close()?;
    Ok(())
}

/// Estimate cost in USD (rough, for display only)
fn estimate_cost(model: &str, tokens: u64) -> f64 {
    // Very rough estimates per 1M tokens
    let (input_per_m, output_per_m) = if model.contains("gpt-4o") {
        (2.50, 10.00)
    } else if model.contains("gpt-4") {
        (30.00, 60.00)
    } else if model.contains("claude-3-5-sonnet") {
        (3.00, 15.00)
    } else if model.contains("claude-3-opus") {
        (15.00, 75.00)
    } else {
        (0.50, 1.50) // default cheap model
    };
    // Assume 50/50 input/output split for rough estimate
    (tokens as f64 / 1_000_000.0) * (input_per_m + output_per_m) / 2.0
}

/// Helper to get model name from response (stored in request)
trait ModelName {
    fn model(&self) -> &str;
}

impl ModelName for crate::ModelResponse {
    fn model(&self) -> &str {
        // Would need to link to request; placeholder
        "unknown"
    }
}