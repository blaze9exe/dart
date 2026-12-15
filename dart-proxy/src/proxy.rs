//! Proxy server module — Axum server handling OpenAI-compatible requests and DART control endpoints

use axum::{
    routing::{get, post},
    extract::{State, Path, Query},
    Json, Router,
};
use serde_json::Value;
use std::sync::Arc;
use tracing::{info, error};

use crate::capture::CaptureEngine;
use dart_core::{Result, DartError, ToolCall, ToolResult, Trace};
use dart_replay::{TimeTravelEngine, ReplayEngine, ReplayMode};

pub async fn run_server(engine: CaptureEngine) -> Result<()> {
    let port = engine.config().port;
    let engine = Arc::new(engine);

    let app = Router::new()
        .route("/health", get(health_check))
        .route("/", get(health_check))
        .route("/ui", get(serve_ui))
        .route("/v1/chat/completions", post(chat_completions))
        .route("/chat/completions", post(chat_completions))
        .route("/dart/tool/call", post(record_tool_call))
        .route("/dart/tool/result", post(record_tool_result))
        .route("/dart/checkpoint", post(record_checkpoint))
        .route("/dart/finalize", post(finalize_trace))
        .route("/dart/policy", post(set_policy))
        .route("/dart/state_change", post(record_state_change))
        .route("/dart/traces", get(list_traces))
        .route("/dart/traces/:id/events", get(get_trace_events))
        .route("/dart/traces/:id/state", get(get_trace_state))
        .route("/dart/traces/:id/fork", post(fork_trace_branch))
        .route("/dart/traces/:id/audit", get(audit_trace))
        .with_state(engine);

    let addr = format!("0.0.0.0:{}", port);
    info!("DART proxy listening on http://{}", addr);

    let listener = tokio::net::TcpListener::bind(&addr).await
        .map_err(|e| DartError::Proxy(format!("Failed to bind to {}: {}", addr, e)))?;

    axum::serve(listener, app).await
        .map_err(|e| DartError::Proxy(format!("Server error: {}", e)))?;

    Ok(())
}

async fn health_check() -> &'static str {
    "DART Capture Proxy is running"
}

async fn serve_ui() -> axum::response::Html<&'static str> {
    axum::response::Html(crate::ui::UI_HTML)
}

async fn chat_completions(
    State(engine): State<Arc<CaptureEngine>>,
    Json(body): Json<Value>,
) -> std::result::Result<Json<Value>, axum::http::StatusCode> {
    match engine.handle_chat_completion(body).await {
        Ok(res) => Ok(Json(res)),
        Err(e) => {
            error!("Error handling chat completion: {}", e);
            Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn record_tool_call(
    State(engine): State<Arc<CaptureEngine>>,
    Json(call): Json<ToolCall>,
) -> std::result::Result<Json<Value>, axum::http::StatusCode> {
    match engine.record_tool_call(call).await {
        Ok(_) => Ok(Json(serde_json::json!({"status": "recorded"}))),
        Err(e) => {
            error!("Error recording tool call: {}", e);
            Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn record_tool_result(
    State(engine): State<Arc<CaptureEngine>>,
    Json(result): Json<ToolResult>,
) -> std::result::Result<Json<Value>, axum::http::StatusCode> {
    match engine.record_tool_result(result).await {
        Ok(_) => Ok(Json(serde_json::json!({"status": "recorded"}))),
        Err(e) => {
            error!("Error recording tool result: {}", e);
            Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

#[derive(serde::Deserialize)]
struct CheckpointRequest {
    label: String,
    state: Value,
    description: Option<String>,
}

async fn record_checkpoint(
    State(engine): State<Arc<CaptureEngine>>,
    Json(req): Json<CheckpointRequest>,
) -> std::result::Result<Json<Value>, axum::http::StatusCode> {
    match engine.record_checkpoint(req.label, req.state, req.description).await {
        Ok(_) => Ok(Json(serde_json::json!({"status": "checkpoint_recorded"}))),
        Err(e) => {
            error!("Error recording checkpoint: {}", e);
            Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn finalize_trace(
    State(engine): State<Arc<CaptureEngine>>,
) -> std::result::Result<Json<Value>, axum::http::StatusCode> {
    match engine.finalize().await {
        Ok(_) => Ok(Json(serde_json::json!({"status": "finalized"}))),
        Err(e) => {
            error!("Error finalizing trace: {}", e);
            Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn set_policy(
    State(engine): State<Arc<CaptureEngine>>,
    Json(policy): Json<dart_core::Policy>,
) -> Json<Value> {
    engine.set_policy(policy).await;
    Json(serde_json::json!({"status": "policy_updated"}))
}

async fn record_state_change(
    State(engine): State<Arc<CaptureEngine>>,
    Json(change): Json<dart_core::StateChange>,
) -> std::result::Result<Json<Value>, axum::http::StatusCode> {
    match engine.record_state_change(change).await {
        Ok(_) => Ok(Json(serde_json::json!({"status": "state_change_recorded"}))),
        Err(e) => {
            error!("Error recording state change: {}", e);
            Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn list_traces(
    State(engine): State<Arc<CaptureEngine>>,
) -> std::result::Result<Json<Value>, axum::http::StatusCode> {
    match engine.storage().list_all_traces().await {
        Ok(traces) => Ok(Json(serde_json::json!(traces))),
        Err(e) => {
            error!("Error listing traces: {}", e);
            Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn get_trace_events(
    State(engine): State<Arc<CaptureEngine>>,
    Path(id): Path<String>,
) -> std::result::Result<Json<Value>, axum::http::StatusCode> {
    match engine.load_trace_by_id(&id).await {
        Ok(Some(trace)) => Ok(Json(serde_json::to_value(trace).unwrap_or_default())),
        Ok(None) => Err(axum::http::StatusCode::NOT_FOUND),
        Err(e) => {
            error!("Error loading trace {}: {}", id, e);
            Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

#[derive(serde::Deserialize)]
struct StateQuery {
    seq: u64,
}

async fn get_trace_state(
    State(engine): State<Arc<CaptureEngine>>,
    Path(id): Path<String>,
    Query(query): Query<StateQuery>,
) -> std::result::Result<Json<Value>, axum::http::StatusCode> {
    match engine.load_trace_by_id(&id).await {
        Ok(Some(trace)) => {
            let tt = TimeTravelEngine::new(trace, ReplayMode::Simulation);
            match tt.reconstruct_state(query.seq) {
                Ok(state) => Ok(Json(serde_json::json!({ "seq": query.seq, "state": state }))),
                Err(_) => Err(axum::http::StatusCode::BAD_REQUEST),
            }
        }
        Ok(None) => Err(axum::http::StatusCode::NOT_FOUND),
        Err(_) => Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR),
    }
}

#[derive(serde::Deserialize)]
struct ForkRequest {
    name: String,
    at_seq: u64,
}

async fn fork_trace_branch(
    State(engine): State<Arc<CaptureEngine>>,
    Path(id): Path<String>,
    Json(req): Json<ForkRequest>,
) -> std::result::Result<Json<Value>, axum::http::StatusCode> {
    match engine.load_trace_by_id(&id).await {
        Ok(Some(trace)) => {
            let mut tt = TimeTravelEngine::new(trace, ReplayMode::Simulation);
            match tt.branch_manager_mut().fork(req.name, req.at_seq) {
                Ok(branch_id) => Ok(Json(serde_json::json!({ "branch_id": branch_id, "status": "forked" }))),
                Err(_) => Err(axum::http::StatusCode::BAD_REQUEST),
            }
        }
        Ok(None) => Err(axum::http::StatusCode::NOT_FOUND),
        Err(_) => Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR),
    }
}

async fn audit_trace(
    State(engine): State<Arc<CaptureEngine>>,
    Path(id): Path<String>,
) -> std::result::Result<Json<Value>, axum::http::StatusCode> {
    match engine.load_trace_by_id(&id).await {
        Ok(Some(trace)) => {
            let replay = ReplayEngine::new(trace, ReplayMode::Verify);
            let report = replay.audit_determinism();
            Ok(Json(serde_json::to_value(report).unwrap_or_default()))
        }
        Ok(None) => Err(axum::http::StatusCode::NOT_FOUND),
        Err(_) => Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR),
    }
}
