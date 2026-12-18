//! DART CLI — Command-line interface for Deterministic Agent Replay & Time-Travel

use clap::{Parser, Subcommand};
use tracing::{info, debug};
use dart_core::{Result, DartError, TraceId};
use dart_replay::{ReplayEngine, ReplayMode};

#[derive(Parser, Debug)]
#[command(name = "dafrap", version, about = "DAFRAP: Deterministic Agent Flight Recorder & Policy Engine")]
struct Cli {
    #[arg(short, long, default_value = "info")]
    log_level: String,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Start the DART capture proxy server
    Proxy {
        #[arg(short, long, default_value = "8080")]
        port: u16,
        #[arg(long, default_value = "https://api.openai.com/v1")]
        target: String,
        #[arg(long, default_value = "dart_traces.db")]
        db: String,
        #[arg(long, default_value = "./traces")]
        output_dir: String,
        #[arg(long)]
        session_id: Option<String>,
        #[arg(long, default_value = "unknown-agent")]
        agent_name: String,
        #[arg(long, default_value = "0.0.0")]
        agent_version: String,
        #[arg(long)]
        framework: Option<String>,
        #[arg(long)]
        deterministic: bool,
    },
    /// Replay a trace
    Replay {
        #[arg(long)]
        trace_id: String,
        #[arg(long, default_value = "dart_traces.db")]
        db: String,
        #[arg(long, default_value = "./traces")]
        output_dir: String,
        #[arg(long, default_value = "strict")]
        mode: String,
    },
    /// Inspect trace sessions and events
    Inspect {
        #[arg(long, default_value = "dart_traces.db")]
        db: String,
        #[arg(long)]
        session_id: Option<String>,
    },
    /// Run determinism audit on a trace
    Audit {
        #[arg(long)]
        trace_id: String,
        #[arg(long, default_value = "dart_traces.db")]
        db: String,
        #[arg(long, default_value = "./traces")]
        output_dir: String,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    tracing_subscriber::fmt()
        .with_env_filter(format!("dart_cli={},dart_proxy={},dart_core={}", cli.log_level, cli.log_level, cli.log_level))
        .init();

    match cli.command {
        Commands::Proxy { port, target, db, output_dir, session_id, agent_name, agent_version, framework, deterministic } => {
            info!("Starting DART Proxy via CLI...");
            let sid = if let Some(s) = session_id {
                dart_core::SessionId(uuid::Uuid::parse_str(&s).map_err(|e| DartError::Config(format!("Invalid session ID: {}", e)))?)
            } else {
                dart_core::SessionId::new()
            };

            let config = dart_proxy::config::ProxyConfig {
                port,
                target_base: target,
                db_path: db,
                output_dir,
                session_id: sid,
                agent_name,
                agent_version,
                framework,
                deterministic,
            };

            let engine = dart_proxy::capture::CaptureEngine::new(config).await?;
            dart_proxy::run_server(engine).await?;
        }
        Commands::Replay { trace_id, db, output_dir, mode } => {
            info!("Replaying trace {}...", trace_id);
            let storage = dart_proxy::storage::TraceStorage::new(&db, &output_dir).await?;
            let tid = TraceId(uuid::Uuid::parse_str(&trace_id).map_err(|e| DartError::Config(format!("Invalid trace ID: {}", e)))?);

            let trace = storage.load_trace(&tid).await?.ok_or_else(|| DartError::NotFound(format!("Trace {} not found", trace_id)))?;

            let r_mode = match mode.as_str() {
                "simulation" => ReplayMode::Simulation,
                "verify" => ReplayMode::Verify,
                _ => ReplayMode::Strict,
            };

            let mut engine = ReplayEngine::new(trace, r_mode);
            info!("Loaded trace with {} events. Running replay...", engine.trace().events.len());
            while let Some(event) = engine.next_event() {
                debug!("Replaying event seq={}, kind={:?}", event.seq, event.kind);
            }
            info!("Replay completed successfully.");
        }
        Commands::Inspect { db, session_id } => {
            info!("Inspecting DART database: {}", db);
            let pool = sqlx::SqlitePool::connect(&db).await.map_err(|e| DartError::Sql(e))?;
            let query = if let Some(sid) = session_id {
                let bytes = uuid::Uuid::parse_str(&sid).map_err(|e| DartError::Config(format!("Invalid session ID: {}", e)))?.as_bytes().to_vec();
                sqlx::query("SELECT * FROM sessions WHERE session_id = ?").bind(bytes)
            } else {
                sqlx::query("SELECT * FROM sessions")
            };

            let rows = query.fetch_all(&pool).await.map_err(|e| DartError::Sql(e))?;
            info!("Found {} sessions:", rows.len());
            for row in rows {
                let trace_id_bytes: Vec<u8> = sqlx::Row::get(&row, "trace_id");
                let agent_name: String = sqlx::Row::get(&row, "agent_name");
                let event_count: i64 = sqlx::Row::get(&row, "event_count");
                let duration_ms: i64 = sqlx::Row::get(&row, "duration_ms");
                info!("  Trace ID: {}, Agent: {}, Events: {}, Duration: {}ms", hex::encode(&trace_id_bytes), agent_name, event_count, duration_ms);
            }
        }
        Commands::Audit { trace_id, db, output_dir } => {
            info!("Auditing determinism for trace {}...", trace_id);
            let storage = dart_proxy::storage::TraceStorage::new(&db, &output_dir).await?;
            let tid = TraceId(uuid::Uuid::parse_str(&trace_id).map_err(|e| DartError::Config(format!("Invalid trace ID: {}", e)))?);

            let trace = storage.load_trace(&tid).await?.ok_or_else(|| DartError::NotFound(format!("Trace {} not found", trace_id)))?;
            let engine = ReplayEngine::new(trace, ReplayMode::Verify);
            let report = engine.audit_determinism();

            info!("Determinism Audit Report:");
            info!("  Session ID: {}", report.session_id);
            info!("  Trace ID: {}", report.trace_id);
            info!("  Total Events: {}", report.total_events);
            info!("  Model Calls: {}", report.model_calls);
            info!("  Tool Calls: {}", report.tool_calls);
            info!("  Errors: {}", report.errors);
            info!("  Is Deterministic: {}", report.is_deterministic);
        }
    }

    Ok(())
}
