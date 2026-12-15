//! Capture Engine - Core recording logic

use dart_core::{
    Result, DartError, SessionId, TraceHeader, Trace, TraceMetadata, Event, EventKind, EventPayload,
    ModelRequest, ModelResponse, ToolCall, ToolResult, Message, ToolDefinition, ToolChoice,
    ModelParams, Usage, LatencyBreakdown, LogProbs, TokenLogProb, TopLogProb, Choice, FinishReason,
    AgentInfo,
};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tracing::{info, warn, debug, instrument};
use uuid::Uuid;
use chrono::Utc;
use reqwest::Client;
use serde_json::Value;

use crate::config::ProxyConfig;
use crate::storage::TraceStorage;

/// Configuration for deterministic replay
#[derive(Debug, Clone)]
pub struct DeterministicConfig {
    pub force_seed: Option<u64>,
    pub force_temperature: Option<f32>,
    pub force_top_p: Option<f32>,
    pub force_top_k: Option<u32>,
    pub require_logprobs: bool,
}

impl Default for DeterministicConfig {
    fn default() -> Self {
        Self {
            force_seed: Some(42),
            force_temperature: Some(0.0),
            force_top_p: Some(1.0),
            force_top_k: Some(1),
            require_logprobs: true,
        }
    }
}

/// Main capture engine
pub struct CaptureEngine {
    config: ProxyConfig,
    deterministic: DeterministicConfig,
    storage: Arc<TraceStorage>,
    http_client: Client,
    current_trace: Arc<RwLock<Trace>>,
    event_seq: Arc<RwLock<u64>>,
    start_time: Instant, policy: Arc<RwLock<Option<dart_core::Policy>>>,
}

impl CaptureEngine {
    pub async fn set_policy(&self, policy: dart_core::Policy) { *self.policy.write().await = Some(policy); } async fn enforce_policy(&self, action: &dart_core::Action, resource: &dart_core::Resource) -> Result<()> { if let Some(pol) = self.policy.read().await.as_ref() { let tid = self.current_trace.read().await.header.trace_id.to_string(); let ctx = dart_core::PolicyContext { agent_id: self.config.agent_name.clone(), agent_version: Some(self.config.agent_version.clone()), session_id: self.config.session_id.to_string(), trace_id: tid, current_iteration: 0, timestamp: chrono::Utc::now(), roles: vec![], variables: Default::default() }; if !pol.evaluate(action, resource, &ctx).allowed { self.record_event(EventKind::Error, EventPayload::Error(dart_core::ErrorData { error_id: Uuid::now_v7(), kind: dart_core::ErrorKind::PolicyViolation, message: format!("Denied {:?}", action), stack_trace: None, recoverable: false, context: Default::default() })).await?; return Err(DartError::Policy(format!("Denied {:?}", action))); } } Ok(()) }

    pub fn config(&self) -> &ProxyConfig {
        &self.config
    }

    pub fn storage(&self) -> Arc<TraceStorage> {
        self.storage.clone()
    }

    pub async fn load_trace_by_id(&self, trace_id_str: &str) -> Result<Option<Trace>> {
        let uuid = Uuid::parse_str(trace_id_str).map_err(|e| DartError::InvalidTraceFormat(e.to_string()))?;
        let trace_id = dart_core::TraceId(uuid);
        self.storage.load_trace(&trace_id).await
    }

    pub async fn new(config: ProxyConfig) -> Result<Self> {
        let storage = Arc::new(TraceStorage::new(&config.db_path, &config.output_dir).await?);
        let http_client = Client::builder()
            .timeout(Duration::from_secs(300))
            .build()?;

        // Create initial trace
        let config_hash = Self::compute_config_hash(&config);
        let header = TraceHeader::new(config.session_id, config.agent_info(), config_hash);
        let trace = Trace::new(header);

        Ok(Self {
            config,
            deterministic: DeterministicConfig::default(),
            storage,
            http_client,
            current_trace: Arc::new(RwLock::new(trace)),
            event_seq: Arc::new(RwLock::new(0)),
            start_time: Instant::now(), policy: Arc::new(RwLock::new(None)),
        })
    }

    fn compute_config_hash(config: &ProxyConfig) -> [u8; 32] {
        use ring::digest::{digest, SHA256};
        let data = serde_json::to_vec(&(
            &config.target_base,
            config.deterministic,
            &config.agent_name,
            &config.agent_version,
        )).unwrap();
        let hash = digest(&SHA256, &data);
        let mut result = [0u8; 32];
        result.copy_from_slice(hash.as_ref());
        result
    }

    /// Get next event sequence number
    async fn next_seq(&self) -> u64 {
        let mut seq = self.event_seq.write().await;
        *seq += 1;
        *seq
    }

    /// Record an event
    async fn record_event(&self, kind: EventKind, payload: EventPayload) -> Result<Event> {
        let seq = self.next_seq().await;
        let mut event = Event::new(seq, kind, payload);
        event.timestamp_ns = self.start_time.elapsed().as_nanos() as u64;

        let mut trace = self.current_trace.write().await;
        trace.push_event(event.clone());
        Ok(event)
    }

    /// Intercept and record a chat completion request
    #[instrument(skip(self, body))]
    pub async fn handle_chat_completion(&self, mut body: Value) -> Result<Value> {
        let request_start = Instant::now();

        // Parse request
        let m = body["model"].as_str().unwrap_or("unknown").to_string(); self.enforce_policy(&dart_core::Action::ModelCall { provider: "openai".into(), model: Some(m.clone()) }, &dart_core::Resource::Model { provider: "openai".into(), model: m }).await?; let req_id = Uuid::now_v7(); if self.config.deterministic { if let Some(o)=body.as_object_mut() { o.entry("seed").or_insert_with(|| serde_json::json!(42)); o.insert("temperature".into(), serde_json::json!(0.0)); o.insert("top_p".into(), serde_json::json!(1.0)); o.insert("logprobs".into(), serde_json::json!(true)); o.insert("top_logprobs".into(), serde_json::json!(5)); } } let request = ModelRequest { request_id: req_id, model: body["model"].as_str().unwrap_or("unknown").into(), provider: "openai".into(), messages: serde_json::from_value(body["messages"].clone()).unwrap_or_default(), tools: serde_json::from_value(body["tools"].clone()).unwrap_or_default(), tool_choice: ToolChoice::Auto, params: ModelParams { temperature: body["temperature"].as_f64().map(|v|v as f32), top_p: body["top_p"].as_f64().map(|v|v as f32), top_k: None, max_tokens: None, presence_penalty: None, frequency_penalty: None, stop: None, logprobs: body["logprobs"].as_bool(), top_logprobs: body["top_logprobs"].as_u64().map(|v|v as u32) }, seed: body["seed"].as_u64(), deterministic_override: self.config.deterministic, raw_request: serde_json::to_vec(&body).ok() };

        // Apply deterministic overrides if enabled
        let mut modified_request = request.clone();
        if self.config.deterministic {
            self.apply_deterministic_overrides(&mut modified_request);
        }
        // Record request event
        let request_event = self.record_event(
            EventKind::ModelRequest,
            EventPayload::ModelRequest(modified_request.clone()),
        ).await?;

        // Forward to target or mock if API key unset/dummy and targeting OpenAI
        let api_key = std::env::var("OPENAI_API_KEY").unwrap_or_default();
        let is_openai_target = self.config.target_base.contains("openai.com");
        let use_mock = is_openai_target && (api_key.is_empty() || api_key == "sk-dummy");

        let (status, response_bytes, response_json) = if use_mock {
            let mock_json = serde_json::json!({
                "id": format!("chatcmpl-{}", Uuid::now_v7()),
                "object": "chat.completion",
                "choices": [{
                    "index": 0,
                    "message": {
                        "role": "assistant",
                        "content": "Hello! I have received your request for a $5,000 refund for order #ORD-9988. I will initiate the refund tool call.",
                        "tool_calls": [{
                            "id": format!("call_{}", &Uuid::now_v7().to_string()[..8]),
                            "type": "function",
                            "function": {
                                "name": "issue_refund",
                                "arguments": "{\"order_id\": \"ORD-9988\", \"amount\": 5000.0, \"reason\": \"Customer dissatisfied\"}"
                            }
                        }]
                    },
                    "finish_reason": "tool_calls"
                }],
                "usage": {"prompt_tokens": 45, "completion_tokens": 25, "total_tokens": 70}
            });
            let bytes = serde_json::to_vec(&mock_json).unwrap();
            (reqwest::StatusCode::OK, bytes, mock_json)
        } else {
            let url = format!("{}/chat/completions", self.config.target_base.trim_end_matches('/'));
            let response = self.http_client
                .post(&url)
                .json(&body)
                .send()
                .await?;
            let s = response.status();
            let bytes = response.bytes().await.unwrap_or_default();
            let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::json!({}));
            (s, bytes.to_vec(), json)
        };

        let latency = request_start.elapsed();

        // Parse response
        let model_response = ModelResponse { request_id: req_id, response_id: Uuid::now_v7(), choices: Vec::new(), usage: serde_json::from_value(response_json["usage"].clone()).unwrap_or_default(), logprobs: None, raw_response: Some(response_bytes.to_vec()), latency: LatencyBreakdown { total_ms: latency.as_millis() as u64, ..Default::default() } };

        // Record response event
        self.record_event(
            EventKind::ModelResponse,
            EventPayload::ModelResponse(model_response),
        ).await?;

        // If error, record error event
        if !status.is_success() {
            self.record_event(
                EventKind::Error,
                EventPayload::Error(dart_core::ErrorData {
                    error_id: Uuid::now_v7(),
                    kind: dart_core::ErrorKind::ModelError,
                    message: format!("HTTP {}", status),
                    stack_trace: None,
                    recoverable: status.is_server_error(),
                    context: [("status".to_string(), serde_json::to_value(status.as_u16()).unwrap())]
                        .into_iter().collect(),
                }),
            ).await?;
        }

        Ok(response_json)
    }

    /// Apply deterministic overrides to request
    fn apply_deterministic_overrides(&self, request: &mut ModelRequest) {
        request.seed = self.deterministic.force_seed.or(request.seed);
        request.deterministic_override = true;

        if let Some(temp) = self.deterministic.force_temperature {
            request.params.temperature = Some(temp);
        }
        if let Some(top_p) = self.deterministic.force_top_p {
            request.params.top_p = Some(top_p);
        }
        if let Some(top_k) = self.deterministic.force_top_k {
            request.params.top_k = Some(top_k);
        }
        if self.deterministic.require_logprobs {
            request.params.logprobs = Some(true);
            request.params.top_logprobs = Some(5);
        }
    }

    /// Record a tool call
    #[instrument(skip(self))]
    pub async fn record_tool_call(&self, call: ToolCall) -> Result<()> { self.enforce_policy(&dart_core::Action::ToolCall { name: call.name.clone() }, &dart_core::Resource::Tool { name: call.name.clone() }).await?;
        if let Some(policy) = &*self.policy.read().await {
            let context = dart_core::policy::PolicyContext {
                agent_id: self.config.agent_name.clone(),
                agent_version: Some(self.config.agent_version.clone()),
                session_id: self.config.session_id.to_string(),
                trace_id: self.current_trace.read().await.header.trace_id.to_string(),
                current_iteration: 0,
                timestamp: Utc::now(),
                roles: vec![], variables: std::collections::HashMap::new(),
            };
            let action = dart_core::policy::Action::ToolCall {
                name: call.name.clone(),
            };
            let resource = dart_core::policy::Resource::Tool {
                name: call.name.clone(),
            };
            let decision = policy.evaluate(&action, &resource, &context);
            if !decision.allowed {
                return Err(DartError::Policy(format!(
                    "Policy denied tool call for tool {}: matched statements {:?}",
                    call.name, decision.matched_statements
                )));
            }
        }
        self.record_event(EventKind::ToolCall, EventPayload::ToolCall(call)).await?;
        Ok(())
    }

    /// Record a tool result
    #[instrument(skip(self))]
    pub async fn record_tool_result(&self, result: ToolResult) -> Result<()> {
        self.record_event(EventKind::ToolResult, EventPayload::ToolResult(result)).await?;
        Ok(())
    }

    /// Record a loop iteration start
    #[instrument(skip(self))]
    pub async fn record_loop_start(&self, iteration: u64, state_hash: [u8; 32]) -> Result<()> {
        self.record_event(
            EventKind::LoopStart,
            EventPayload::LoopStart(dart_core::LoopStartData { iteration, agent_state_hash: state_hash }),
        ).await?;
        Ok(())
    }

    /// Record a loop iteration end
    #[instrument(skip(self))]
    pub async fn record_loop_end(&self, iteration: u64, next_action: Option<String>, state_hash: [u8; 32]) -> Result<()> {
        self.record_event(
            EventKind::LoopEnd,
            EventPayload::LoopEnd(dart_core::LoopEndData { iteration, next_action, agent_state_hash: state_hash }),
        ).await?;
        Ok(())
    }

    /// Record a state change
    #[instrument(skip(self, change))]
    pub async fn record_state_change(&self, change: dart_core::StateChange) -> Result<()> {
        self.record_event(EventKind::StateChange, EventPayload::StateChange(change)).await?;
        Ok(())
    }
    #[instrument(skip(self, state))]
    pub async fn record_checkpoint(&self, label: String, state: Value, description: Option<String>) -> Result<()> {
        self.record_event(
            EventKind::Checkpoint,
            EventPayload::Checkpoint(dart_core::Checkpoint {
                checkpoint_id: Uuid::now_v7(),
                label,
                agent_state: state,
                description,
            }),
        ).await?;
        Ok(())
    }

    /// Finalize and persist trace
    pub async fn finalize(&self) -> Result<()> {
        let duration = self.start_time.elapsed().as_millis() as u64;
        let mut trace = self.current_trace.write().await;
        trace.finalize(duration);

        // Persist to storage
        self.storage.persist_trace(&trace).await?;

        info!("Trace finalized: {} events, {}ms", trace.metadata.event_count, duration);
        Ok(())
    }

    /// Get current trace for inspection
    pub async fn get_trace(&self) -> Trace {
        self.current_trace.read().await.clone()
    }
}




