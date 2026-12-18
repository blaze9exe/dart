//! Autonomous Policy Self-Healing & Anomaly Detection
//! Analyzes agent execution traces to detect novel tool usage clusters
//! and recommend adaptive safety boundaries.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Anomaly alert generated from unusual agent behavior
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnomalyAlert {
    pub agent_id: String,
    pub session_id: String,
    pub anomaly_type: String,
    pub severity: AnomalySeverity,
    pub description: String,
    pub recommended_rule: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnomalySeverity {
    Low,
    Medium,
    High,
    Critical,
}

/// Anomaly detector for autonomous agent execution
pub struct AnomalyDetector {
    known_tool_frequencies: HashMap<String, u64>,
}

impl AnomalyDetector {
    pub fn new() -> Self {
        Self {
            known_tool_frequencies: HashMap::new(),
        }
    }

    /// Observe a tool call frequency and detect anomalous spikes or unknown parameters
    pub fn inspect_tool_call(&mut self, agent_id: &str, session_id: &str, tool_name: &str, args_size: usize) -> Option<AnomalyAlert> {
        let count = self.known_tool_frequencies.entry(tool_name.to_string()).or_insert(0);
        *count += 1;

        // Detect excessive argument payload size or rare unexpected tools
        if args_size > 10_000 {
            Some(AnomalyAlert {
                agent_id: agent_id.to_string(),
                session_id: session_id.to_string(),
                anomaly_type: "excessive_payload".to_string(),
                severity: AnomalySeverity::High,
                description: format!("Tool '{}' invoked with unusually large payload size: {} bytes", tool_name, args_size),
                recommended_rule: format!("Deny ToolCall {{ name: \"{}\" }} when args_size > 10000", tool_name),
            })
        } else if *count == 1 && tool_name.contains("admin") {
            Some(AnomalyAlert {
                agent_id: agent_id.to_string(),
                session_id: session_id.to_string(),
                anomaly_type: "unseen_privileged_tool".to_string(),
                severity: AnomalySeverity::Critical,
                description: format!("First-time invocation of privileged administrative tool: '{}'", tool_name),
                recommended_rule: format!("RequireApproval for ToolCall {{ name: \"{}\" }}", tool_name),
            })
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_anomaly_detection() {
        let mut detector = AnomalyDetector::new();
        let alert = detector.inspect_tool_call("agent_v1", "sess_1", "admin_reset_db", 500);
        assert!(alert.is_some());
        let a = alert.unwrap();
        assert_eq!(a.severity, AnomalySeverity::Critical);
    }
}
