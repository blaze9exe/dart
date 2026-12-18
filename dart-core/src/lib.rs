//! DART Core â€” Deterministic Agent Replay & Time-Travel
//!
//! This crate defines the canonical trace format, event types, and schemas
//! used across capture, replay, and analysis.

pub mod trace;
pub mod event;
pub mod schema;
pub mod policy;
pub use policy::*;
pub mod zk_proof;
pub mod anomaly;
pub mod error;

pub use trace::{Trace, TraceHeader, TraceMetadata, SessionId, TraceId, AgentInfo, RuntimeInfo};
pub use event::*;
pub use schema::{TraceSchema, ArrowSchemaExt};
pub use error::{DartError, Result};

/// Current trace format version
pub const TRACE_VERSION: u32 = 1;

/// Magic bytes for DART trace files: "DART" + version (u32 LE)
pub const TRACE_MAGIC: [u8; 8] = *b"DART\x01\x00\x00\x00";



