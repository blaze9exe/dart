//! DART End-to-End Integration Tests

use axum::{routing::post, Json, Router};
use dart_core::{
    SessionId, ToolCall, ToolResult,
};
use dart_proxy::{
    capture::CaptureEngine,
    config::ProxyConfig,
    storage::TraceStorage,
};
use dart_replay::{ReplayEngine, ReplayMode};
use serde_json::{json, Value};
use std::net::SocketAddr;
use tempfile::TempDir;
use uuid::Uuid;

/// Start a mock OpenAI upstream server
async fn start_mock_upstream() -> SocketAddr {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(|Json(body): Json<Value>| async move {
            // Return a valid OpenAI-compatible chat completion response with logprobs
            Json(json!({
                "id": "chatcmpl-123",
                "object": "chat.completion",
                "created": 1677652288,
                "model": body.get("model").and_then(|v| v.as_str()).unwrap_or("gpt-4o"),
                "choices": [{
                    "index": 0,
                    "message": {
                        "role": "assistant",
                        "content": "Hello! How can I help you today?"
                    },
                    "finish_reason": "stop"
                }],
                "usage": {
                    "prompt_tokens": 10,
                    "completion_tokens": 9,
                    "total_tokens": 19
                }
            }))
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    addr
}

#[tokio::test]
async fn test_end_to_end_capture_and_replay() {
    // 1. Start mock upstream server
    let upstream_addr = start_mock_upstream().await;
    let target_base = format!("http://{}/v1", upstream_addr);

    // 2. Set up temporary storage and directories
    let temp_dir = TempDir::new().unwrap();
    let db_path = temp_dir.path().join("test_dart.db").to_str().unwrap().to_string();
    let output_dir = temp_dir.path().join("traces").to_str().unwrap().to_string();

    let session_id = SessionId::new();
    let config = ProxyConfig {
        port: 0,
        target_base,
        db_path: db_path.clone(),
        output_dir: output_dir.clone(),
        session_id,
        agent_name: "test-agent".to_string(),
        agent_version: "1.0.0".to_string(),
        framework: Some("custom".to_string()),
        deterministic: true,
    };

    // 3. Initialize CaptureEngine
    let engine = CaptureEngine::new(config).await.unwrap();

    // 4. Test chat completion request handling
    let req_body = json!({
        "model": "gpt-4o",
        "messages": [
            {"role": "user", "content": "Hello"}
        ]
    });
    let response = engine.handle_chat_completion(req_body).await.unwrap();
    assert_eq!(response["id"], "chatcmpl-123");

    // 5. Test recording tool call and result
    let call_id = Uuid::now_v7();
    let tool_call = ToolCall {
        call_id,
        name: "calculator".to_string(),
        arguments: json!({"expression": "2 + 2"}),
        idempotency_key: None,
        timeout_ms: Some(1000),
    };
    engine.record_tool_call(tool_call).await.unwrap();

    let tool_result = ToolResult {
        call_id,
        success: true,
        result: json!({"result": 4}),
        error: None,
        latency_ms: 15,
        external_state_hash: None,
    };
    engine.record_tool_result(tool_result).await.unwrap();

    // 6. Test recording a checkpoint
    engine.record_checkpoint(
        "step-1".to_string(),
        json!({"state_var": "value"}),
        Some("Checkpoint after calc".to_string()),
    ).await.unwrap();

    // 7. Finalize trace
    engine.finalize().await.unwrap();

    // 8. Verify SQLite metadata & Parquet loading via TraceStorage
    let storage = TraceStorage::new(&db_path, &output_dir).await.unwrap();
    let trace_header = storage.list_traces(&session_id).await.unwrap();
    assert_eq!(trace_header.len(), 1);
    let trace_id = trace_header[0].trace_id;

    let loaded_trace = storage.load_trace(&trace_id).await.unwrap().expect("Trace should exist");
    assert_eq!(loaded_trace.header.session_id, session_id);
    assert_eq!(loaded_trace.metadata.model_calls, 1);
    assert_eq!(loaded_trace.metadata.tool_calls, 1);
    assert!(loaded_trace.metadata.event_count >= 4);

    // 9. Test ReplayEngine and determinism audit
    let replay_engine = ReplayEngine::new(loaded_trace, ReplayMode::Verify);
    let audit_report = replay_engine.audit_determinism();
    assert!(audit_report.is_deterministic);
    assert_eq!(audit_report.model_calls, 1);
    assert_eq!(audit_report.tool_calls, 1);

    println!("End-to-end integration test passed successfully!");
}


#[tokio::test] async fn test_policy_enforcement() { let td = TempDir::new().unwrap(); let cfg = ProxyConfig { port: 0, target_base: "http://127.0.0.1:0".into(), db_path: td.path().join("p.db").to_str().unwrap().into(), output_dir: td.path().join("t").to_str().unwrap().into(), session_id: SessionId::new(), agent_name: "a".into(), agent_version: "1".into(), framework: None, deterministic: false }; let eng = CaptureEngine::new(cfg).await.unwrap(); let pol: dart_core::Policy = serde_json::from_value(json!({"version":"1.0","statements":[{"sid":"allow-calc","effect":"allow","principal":{"type":"Any"},"action":{"type":"ToolCall","name":"calculator"},"resource":{"type":"Any"},"condition":null},{"sid":"deny-shell","effect":"deny","principal":{"type":"Any"},"action":{"type":"ToolCall","name":"shell"},"resource":{"type":"Any"},"condition":null}]})).unwrap(); eng.set_policy(pol).await; assert!(eng.record_tool_call(ToolCall { call_id: Uuid::now_v7(), name: "calculator".into(), arguments: json!({}), idempotency_key: None, timeout_ms: None }).await.is_ok()); assert!(eng.record_tool_call(ToolCall { call_id: Uuid::now_v7(), name: "shell".into(), arguments: json!({}), idempotency_key: None, timeout_ms: None }).await.is_err()); }
