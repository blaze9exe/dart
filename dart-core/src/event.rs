//! Event types — the atomic units of a trace

use crate::{Result, DartError};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;
use chrono::{DateTime, Utc};

/// Monotonically increasing event sequence number within a trace
pub type EventSeq = u64;

/// High-level event category
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// Agent loop iteration start
    LoopStart,
    /// Agent loop iteration end
    LoopEnd,
    /// LLM request (with full context for replay)
    ModelRequest,
    /// LLM response (with logprobs for deterministic replay)
    ModelResponse,
    /// Tool/function call
    ToolCall,
    /// Tool/function result
    ToolResult,
    /// Internal agent state change
    StateChange,
    /// Human intervention / input
    HumanInput,
    /// Checkpoint for time-travel
    Checkpoint,
    /// Error / exception
    Error,
    /// Custom user event
    Custom,
}

/// Event payload — one variant per kind
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data")]
pub enum EventPayload {
    LoopStart(LoopStartData),
    LoopEnd(LoopEndData),
    ModelRequest(ModelRequest),
    ModelResponse(ModelResponse),
    ToolCall(ToolCall),
    ToolResult(ToolResult),
    StateChange(StateChange),
    HumanInput(HumanInput),
    Checkpoint(Checkpoint),
    Error(ErrorData),
    Custom(CustomEvent),
}

/// Complete event with metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub seq: EventSeq,
    pub timestamp: DateTime<Utc>,
    pub timestamp_ns: u64, // nanoseconds since epoch for precision
    pub kind: EventKind,
    pub payload: EventPayload,
    pub tags: HashMap<String, String>,
    pub parent_seq: Option<EventSeq>, // for nesting (tool calls within model response)
}

impl Event {
    pub fn new(seq: EventSeq, kind: EventKind, payload: EventPayload) -> Self {
        let now = Utc::now();
        Self {
            seq,
            timestamp: now,
            timestamp_ns: now.timestamp_nanos_opt().unwrap_or(0) as u64,
            kind,
            payload,
            tags: HashMap::new(),
            parent_seq: None,
        }
    }

    pub fn with_parent(mut self, parent_seq: EventSeq) -> Self {
        self.parent_seq = Some(parent_seq);
        self
    }

    pub fn with_tag(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.tags.insert(key.into(), value.into());
        self
    }
}

/// Loop iteration start
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopStartData {
    pub iteration: u64,
    pub agent_state_hash: [u8; 32], // SHA256 of agent state at loop start
}

/// Loop iteration end
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopEndData {
    pub iteration: u64,
    pub next_action: Option<String>, // "model_call", "tool_call", "human_input", "done"
    pub agent_state_hash: [u8; 32],
}

/// LLM request — captures EVERYTHING needed for deterministic replay
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRequest {
    pub request_id: Uuid,
    pub model: String,
    pub provider: String, // "openai", "anthropic", "local", "vllm", etc.
    pub messages: Vec<Message>,
    pub tools: Vec<ToolDefinition>,
    pub tool_choice: ToolChoice,
    pub params: ModelParams,
    /// For deterministic replay: the exact seed used (if provider supports it)
    pub seed: Option<u64>,
    /// For deterministic replay: force temperature=0, top_p=1, top_k=1
    pub deterministic_override: bool,
    /// Raw request bytes for exact reproduction
    pub raw_request: Option<Vec<u8>>,
}

/// LLM response — includes logprobs for replay verification
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelResponse {
    pub request_id: Uuid, // links to ModelRequest
    pub response_id: Uuid,
    pub choices: Vec<Choice>,
    pub usage: Usage,
    /// Log probabilities for each token (critical for replay)
    pub logprobs: Option<LogProbs>,
    /// Raw response bytes
    pub raw_response: Option<Vec<u8>>,
    /// Latency breakdown
    pub latency: LatencyBreakdown,
}

/// Chat message
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: MessageRole,
    pub content: MessageContent,
    pub name: Option<String>,
    pub tool_calls: Option<Vec<ToolCall>>,
    pub tool_call_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageRole {
    System,
    User,
    Assistant,
    Tool,
    Function, // legacy
}

/// Message content — supports multimodal
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MessageContent {
    Text(String),
    Parts(Vec<ContentPart>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ContentPart {
    Text { text: String },
    ImageUrl { image_url: ImageUrl },
    ImageBase64 { data: String, media_type: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageUrl {
    pub url: String,
    pub detail: Option<String>, // "low", "high", "auto"
}

/// Tool definition (OpenAI-compatible)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub r#type: ToolType,
    pub function: FunctionDef,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolType {
    Function,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionDef {
    pub name: String,
    pub description: Option<String>,
    pub parameters: serde_json::Value, // JSON Schema
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolChoice {
    None,
    Auto,
    Required,
    Function { name: String },
}

/// Model sampling parameters
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelParams {
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub top_k: Option<u32>,
    pub max_tokens: Option<u32>,
    pub presence_penalty: Option<f32>,
    pub frequency_penalty: Option<f32>,
    pub stop: Option<Vec<String>>,
    pub logprobs: Option<bool>,
    pub top_logprobs: Option<u32>,
}

/// Model response choice
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Choice {
    pub index: u32,
    pub message: Message,
    pub finish_reason: FinishReason,
    pub logprobs: Option<ChoiceLogProbs>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishReason {
    Stop,
    Length,
    ToolCalls,
    ContentFilter,
    #[serde(other)]
    Other,
}

/// Token usage
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Usage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
    pub cached_tokens: Option<u32>,
}

/// Log probabilities for replay verification
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogProbs {
    pub content: Vec<TokenLogProb>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenLogProb {
    pub token: String,
    pub bytes: Option<Vec<u8>>,
    pub logprob: f64,
    pub top_logprobs: Vec<TopLogProb>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopLogProb {
    pub token: String,
    pub bytes: Option<Vec<u8>>,
    pub logprob: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChoiceLogProbs {
    pub content: Vec<TokenLogProb>,
}

/// Latency breakdown for performance analysis
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LatencyBreakdown {
    pub queue_ms: u64,
    pub prefill_ms: u64,
    pub decode_ms: u64,
    pub total_ms: u64,
}

/// Tool/function call
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub call_id: Uuid,
    pub name: String,
    pub arguments: serde_json::Value, // JSON arguments
    pub idempotency_key: Option<String>,
    pub timeout_ms: Option<u64>,
}

/// Tool/function result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolResult {
    pub call_id: Uuid, // links to ToolCall
    pub success: bool,
    pub result: serde_json::Value,
    pub error: Option<String>,
    pub latency_ms: u64,
    /// For deterministic replay: hash of external state (e.g., DB snapshot ID)
    pub external_state_hash: Option<[u8; 32]>,
}

/// Internal agent state change
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateChange {
    pub path: String, // JSON path within agent state
    pub old_value: Option<serde_json::Value>,
    pub new_value: serde_json::Value,
    pub operation: StateOp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateOp {
    Set,
    Insert,
    Remove,
    Replace,
}

/// Human input / intervention
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HumanInput {
    pub input_id: Uuid,
    pub prompt: String,
    pub response: String,
    pub response_time_ms: u64,
}

/// Checkpoint for time-travel
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Checkpoint {
    pub checkpoint_id: Uuid,
    pub label: String,
    pub agent_state: serde_json::Value, // full state snapshot
    pub description: Option<String>,
}

/// Error event
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorData {
    pub error_id: Uuid,
    pub kind: ErrorKind,
    pub message: String,
    pub stack_trace: Option<String>,
    pub recoverable: bool,
    pub context: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    ModelError,
    ToolError,
    NetworkError,
    Timeout,
    ValidationError,
    PolicyViolation,
    #[serde(other)]
    Other,
}

/// Custom user event
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomEvent {
    pub event_type: String,
    pub data: serde_json::Value,
}