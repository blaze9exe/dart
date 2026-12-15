//! DART Capture Proxy
//!
//! OpenAI-compatible proxy that intercepts all LLM traffic,
//! records full request/response with logprobs, and stores to SQLite + Parquet.

use dart_core::{Result, DartError, SessionId, TraceHeader, Trace, Event, EventKind, EventPayload, ModelRequest, ModelResponse, ToolCall, ToolResult, AgentInfo, RuntimeInfo};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;
use tracing::{info, warn, error, debug, instrument};
use clap::Parser;

mod capture;
mod storage;
mod proxy;
mod config;
mod ui;

use capture::CaptureEngine;
use config::ProxyConfig;

#[derive(Parser, Debug)]
#[command(name = "dart-proxy", version, about = "DART Capture Proxy")]
struct Args {
    /// Port to listen on
    #[arg(short, long, default_value = "8080")]
    port: u16,

    /// Target API base URL (e.g., https://api.openai.com/v1)
    #[arg(long, default_value = "https://api.openai.com/v1")]
    target: String,

    /// SQLite database path
    #[arg(long, default_value = "dart_traces.db")]
    db: String,

    /// Parquet output directory
    #[arg(long, default_value = "./traces")]
    output_dir: String,

    /// Session ID (auto-generated if not provided)
    #[arg(long)]
    session_id: Option<String>,

    /// Agent name
    #[arg(long, default_value = "unknown-agent")]
    agent_name: String,

    /// Agent version
    #[arg(long, default_value = "0.0.0")]
    agent_version: String,

    /// Framework (langgraph, autogen, crewai, custom)
    #[arg(long)]
    framework: Option<String>,

    /// Enable deterministic mode (force seed, temp=0)
    #[arg(long)]
    deterministic: bool,

    /// Log level
    #[arg(long, default_value = "info")]
    log_level: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    // Initialize tracing
    tracing_subscriber::fmt()
        .with_env_filter(format!("dart_proxy={},{}", args.log_level, args.log_level))
        .init();

    info!("Starting DART Capture Proxy v{}", env!("CARGO_PKG_VERSION"));
    info!("Target: {}", args.target);
    info!("Database: {}", args.db);
    info!("Output dir: {}", args.output_dir);

    // Parse session ID
    let session_id = if let Some(s) = args.session_id {
        SessionId(uuid::Uuid::parse_str(&s).map_err(|e| DartError::Config(format!("Invalid session ID: {}", e)))?)
    } else {
        SessionId::new()
    };
    info!("Session ID: {}", session_id);

    // Create config
    let config = ProxyConfig {
        port: args.port,
        target_base: args.target,
        db_path: args.db,
        output_dir: args.output_dir,
        session_id,
        agent_name: args.agent_name,
        agent_version: args.agent_version,
        framework: args.framework,
        deterministic: args.deterministic,
    };

    // Initialize capture engine
    let engine = CaptureEngine::new(config).await?;
    info!("Capture engine initialized");

    // Start proxy server
    proxy::run_server(engine).await?;

    Ok(())
}