//! Semantic Replay & Fuzzy Determinism Drift Detection
//! Distinguishes functional regression from harmless stylistic LLM variance.

use serde::{Deserialize, Serialize};

/// Result of semantic determinism comparison between replay runs
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticDriftReport {
    pub baseline_output: String,
    pub replay_output: String,
    pub semantic_similarity: f64,
    pub drift_detected: bool,
    pub classification: DriftClassification,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriftClassification {
    Identical,
    StylisticVariance,
    FunctionalRegression,
}

pub struct SemanticReplayEngine;

impl SemanticReplayEngine {
    /// Compare two LLM outputs semantically to compute similarity and detect functional regression
    pub fn compare(baseline: &str, replay: &str, threshold: f64) -> SemanticDriftReport {
        if baseline == replay {
            return SemanticDriftReport {
                baseline_output: baseline.to_string(),
                replay_output: replay.to_string(),
                semantic_similarity: 1.0,
                drift_detected: false,
                classification: DriftClassification::Identical,
            };
        }

        // Simple Jaccard word-token similarity approximation for demonstration
        let base_words: std::collections::HashSet<&str> = baseline.split_whitespace().collect();
        let replay_words: std::collections::HashSet<&str> = replay.split_whitespace().collect();

        let intersection = base_words.intersection(&replay_words).count() as f64;
        let union = base_words.union(&replay_words).count() as f64;

        let similarity = if union > 0.0 { intersection / union } else { 0.0 };

        let (drift_detected, classification) = if similarity >= threshold {
            (false, DriftClassification::StylisticVariance)
        } else {
            (true, DriftClassification::FunctionalRegression)
        };

        SemanticDriftReport {
            baseline_output: baseline.to_string(),
            replay_output: replay.to_string(),
            semantic_similarity: similarity,
            drift_detected,
            classification,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semantic_comparison() {
        let base = "The account balance is 1500 USD.";
        let replay = "Your account balance currently stands at 1500 USD.";

        let report = SemanticReplayEngine::compare(base, replay, 0.4);
        assert!(!report.drift_detected);
        assert_eq!(report.classification, DriftClassification::StylisticVariance);
    }
}
