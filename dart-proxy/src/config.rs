//! Proxy configuration

use dart_core::{SessionId, AgentInfo, RuntimeInfo};
use std::path::PathBuf;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyConfig {
    pub port: u16,
    pub target_base: String,
    pub db_path: String,
    pub output_dir: String,
    pub session_id: SessionId,
    pub agent_name: String,
    pub agent_version: String,
    pub framework: Option<String>,
    pub deterministic: bool,
}

impl ProxyConfig {
    pub fn agent_info(&self) -> AgentInfo {
        AgentInfo {
            name: self.agent_name.clone(),
            version: self.agent_version.clone(),
            framework: self.framework.clone(),
            runtime: RuntimeInfo {
                os: std::env::consts::OS.to_string(),
                arch: std::env::consts::ARCH.to_string(),
                rust_version: Some(env!("CARGO_PKG_RUST_VERSION").to_string()),
                capture_version: env!("CARGO_PKG_VERSION").to_string(),
            },
            identity: None,
        }
    }

    pub fn output_dir_path(&self) -> PathBuf {
        PathBuf::from(&self.output_dir)
    }
}