//! Trace container and metadata

use crate::event::Event;
use crate::{TRACE_VERSION, TRACE_MAGIC, Result, DartError};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;
use chrono::{DateTime, Utc};

/// Unique identifier for a capture session (one agent run)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(pub Uuid);

impl SessionId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
}

impl Default for SessionId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Unique identifier for a single trace file (can have multiple per session)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TraceId(pub Uuid);

impl TraceId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
}

impl std::fmt::Display for TraceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Trace file header — written at start, immutable
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceHeader {
    pub magic: [u8; 8],
    pub version: u32,
    pub session_id: SessionId,
    pub trace_id: TraceId,
    pub created_at: DateTime<Utc>,
    pub agent_info: AgentInfo,
    pub config_hash: [u8; 32], // SHA256 of capture config
}

impl TraceHeader {
    pub fn new(session_id: SessionId, agent_info: AgentInfo, config_hash: [u8; 32]) -> Self {
        Self {
            magic: TRACE_MAGIC,
            version: TRACE_VERSION,
            session_id,
            trace_id: TraceId::new(),
            created_at: Utc::now(),
            agent_info,
            config_hash,
        }
    }

    pub fn validate_magic(&self) -> Result<()> {
        if self.magic != TRACE_MAGIC {
            return Err(DartError::InvalidTraceFormat(
                "Invalid magic bytes".into()
            ));
        }
        if self.version != TRACE_VERSION {
            return Err(DartError::InvalidTraceFormat(
                format!("Unsupported version: {}", self.version)
            ));
        }
        Ok(())
    }
}

/// Mutable metadata updated during/after capture
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TraceMetadata {
    pub event_count: u64,
    pub duration_ms: u64,
    pub model_calls: u64,
    pub tool_calls: u64,
    pub total_tokens: u64,
    pub total_cost_usd: f64,
    pub errors: u64,
    pub tags: HashMap<String, String>,
    pub bookmarks: Vec<Bookmark>,
}

/// User-defined bookmark in the trace
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub event_index: u64,
    pub label: String,
    pub note: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// Agent identification
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentInfo {
    pub name: String,
    pub version: String,
    pub framework: Option<String>, // e.g., "langgraph", "autogen", "custom"
    pub runtime: RuntimeInfo,
    pub identity: Option<AgentIdentity>,
}

/// Runtime environment
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeInfo {
    pub os: String,
    pub arch: String,
    pub rust_version: Option<String>,
    pub capture_version: String, // DART capture version
}

/// Cryptographic agent identity (for AIDP integration)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentIdentity {
    pub did: String,           // did:key:... or did:web:...
    pub public_key: Vec<u8>,   // Ed25519 public key
    pub delegation_chain: Vec<DelegationCert>,
}

/// Delegation certificate (simplified for now)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelegationCert {
    pub issuer_did: String,
    pub subject_did: String,
    pub policy_hash: [u8; 32],
    pub expires_at: DateTime<Utc>,
    pub signature: Vec<u8>,
}

/// Complete trace container
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Trace {
    pub header: TraceHeader,
    pub metadata: TraceMetadata,
    pub events: Vec<Event>,
}

impl Trace {
    pub fn new(header: TraceHeader) -> Self {
        Self {
            header,
            metadata: TraceMetadata::default(),
            events: Vec::new(),
        }
    }

    pub fn push_event(&mut self, event: Event) {
        self.metadata.event_count += 1;
        match &event.kind {
            crate::event::EventKind::ModelRequest => self.metadata.model_calls += 1,
            crate::event::EventKind::ToolCall => self.metadata.tool_calls += 1,
            crate::event::EventKind::Error => self.metadata.errors += 1,
            _ => {}
        }
        self.events.push(event);
    }

    pub fn finalize(&mut self, duration_ms: u64) {
        self.metadata.duration_ms = duration_ms;
    }
}