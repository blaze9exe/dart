//! DART Replay Engine — Deterministic replay, time-travel, and state branching

pub mod semantic;

use dart_core::{Result, DartError, Trace, Event, EventSeq, EventKind, EventPayload, ModelRequest, ModelResponse, ToolCall, ToolResult, Checkpoint, StateChange};
use std::sync::Arc;
use std::collections::{HashMap, BTreeMap};
use tracing::{info, warn, error, debug};
use uuid::Uuid;

/// Unique identifier for a trace branch
pub type BranchId = Uuid;

/// Replay mode
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayMode {
    /// Strict replay: enforce exact matching of model responses and tool outputs
    Strict,
    /// Simulation replay: use mock responses from trace but allow execution flow
    Simulation,
    /// Verification mode: verify determinism and check for drift
    Verify,
}

/// A branch in the trace execution tree, enabling alternative paths and time-travel
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TraceBranch {
    pub branch_id: BranchId,
    pub parent_branch_id: Option<BranchId>,
    pub branch_point_seq: EventSeq,
    pub name: String,
    pub events: Vec<Event>,
    pub overrides: HashMap<EventSeq, EventPayload>,
}

impl TraceBranch {
    pub fn new(name: impl Into<String>, parent_branch_id: Option<BranchId>, branch_point_seq: EventSeq) -> Self {
        Self {
            branch_id: Uuid::new_v4(),
            parent_branch_id,
            branch_point_seq,
            name: name.into(),
            events: Vec::new(),
            overrides: HashMap::new(),
        }
    }
}

/// Manager for multi-branch time-travel and exploration
#[derive(Debug, Clone)]
pub struct BranchManager {
    root_trace: Trace,
    branches: HashMap<BranchId, TraceBranch>,
    active_branch_id: BranchId,
}

impl BranchManager {
    pub fn new(root_trace: Trace) -> Self {
        let root_branch_id = Uuid::new_v4();
        let events = root_trace.events.clone();
        let root_branch = TraceBranch {
            branch_id: root_branch_id,
            parent_branch_id: None,
            branch_point_seq: 0,
            name: "main".into(),
            events,
            overrides: HashMap::new(),
        };

        let mut branches = HashMap::new();
        branches.insert(root_branch_id, root_branch);

        Self {
            root_trace,
            branches,
            active_branch_id: root_branch_id,
        }
    }

    pub fn active_branch(&self) -> &TraceBranch {
        self.branches.get(&self.active_branch_id).expect("Active branch must exist")
    }

    pub fn active_branch_mut(&mut self) -> &mut TraceBranch {
        self.branches.get_mut(&self.active_branch_id).expect("Active branch must exist")
    }

    /// Create a new branch starting from a specific event sequence number on the active branch
    pub fn fork(&mut self, name: impl Into<String>, at_seq: EventSeq) -> Result<BranchId> {
        let current = self.active_branch();
        let parent_events: Vec<Event> = current.events.iter()
            .filter(|e| e.seq <= at_seq)
            .cloned()
            .collect();

        let new_branch_id = Uuid::new_v4();
        let new_branch = TraceBranch {
            branch_id: new_branch_id,
            parent_branch_id: Some(self.active_branch_id),
            branch_point_seq: at_seq,
            name: name.into(),
            events: parent_events,
            overrides: HashMap::new(),
        };

        self.branches.insert(new_branch_id, new_branch);
        Ok(new_branch_id)
    }

    pub fn switch_branch(&mut self, branch_id: BranchId) -> Result<()> {
        if !self.branches.contains_key(&branch_id) {
            return Err(DartError::NotFound(format!("Branch {} not found", branch_id)));
        }
        self.active_branch_id = branch_id;
        Ok(())
    }

    pub fn list_branches(&self) -> Vec<(BranchId, String, usize, Option<EventSeq>)> {
        self.branches.iter()
            .map(|(id, b)| (*id, b.name.clone(), b.events.len(), b.parent_branch_id.map(|_| b.branch_point_seq)))
            .collect()
    }

    pub fn get_branch(&self, branch_id: BranchId) -> Option<&TraceBranch> {
        self.branches.get(&branch_id)
    }
}

/// Time-travel replay engine with cursor, stepping, seeking, and state reconstruction
pub struct TimeTravelEngine {
    branch_manager: BranchManager,
    cursor_idx: usize,
    mode: ReplayMode,
}

impl TimeTravelEngine {
    pub fn new(trace: Trace, mode: ReplayMode) -> Self {
        let branch_manager = BranchManager::new(trace);
        Self {
            branch_manager,
            cursor_idx: 0,
            mode,
        }
    }

    pub fn cursor_seq(&self) -> Option<EventSeq> {
        let events = &self.branch_manager.active_branch().events;
        events.get(self.cursor_idx).map(|e| e.seq)
    }

    pub fn cursor_idx(&self) -> usize {
        self.cursor_idx
    }

    pub fn seek(&mut self, seq: EventSeq) -> Result<()> {
        let events = &self.branch_manager.active_branch().events;
        let pos = events.iter().position(|e| e.seq == seq)
            .ok_or_else(|| DartError::NotFound(format!("Event seq {} not found on active branch", seq)))?;
        self.cursor_idx = pos;
        Ok(())
    }

    pub fn step_forward(&mut self) -> Option<&Event> {
        let events = &self.branch_manager.active_branch().events;
        if self.cursor_idx < events.len() {
            let event = &events[self.cursor_idx];
            self.cursor_idx += 1;
            Some(event)
        } else {
            None
        }
    }

    pub fn step_backward(&mut self) -> Option<&Event> {
        if self.cursor_idx > 0 {
            self.cursor_idx -= 1;
            let events = &self.branch_manager.active_branch().events;
            Some(&events[self.cursor_idx])
        } else {
            None
        }
    }

    pub fn current_event(&self) -> Option<&Event> {
        let events = &self.branch_manager.active_branch().events;
        events.get(self.cursor_idx)
    }

    /// Reconstruct agent state at the current cursor or event sequence by replaying state changes and checkpoints
    pub fn reconstruct_state(&self, up_to_seq: EventSeq) -> Result<serde_json::Value> {
        let events = &self.branch_manager.active_branch().events;
        let mut state = serde_json::Value::Object(serde_json::Map::new());

        let mut last_checkpoint_idx = None;
        for (idx, event) in events.iter().enumerate() {
            if event.seq > up_to_seq {
                break;
            }
            if let EventPayload::Checkpoint(cp) = &event.payload {
                state = cp.agent_state.clone();
                last_checkpoint_idx = Some(idx);
            }
        }

        let start_idx = last_checkpoint_idx.map(|i| i + 1).unwrap_or(0);
        for event in events.iter().skip(start_idx) {
            if event.seq > up_to_seq {
                break;
            }
            if let EventPayload::StateChange(sc) = &event.payload {
                apply_state_change(&mut state, sc)?;
            }
        }

        Ok(state)
    }

    pub fn branch_manager(&self) -> &BranchManager {
        &self.branch_manager
    }

    pub fn branch_manager_mut(&mut self) -> &mut BranchManager {
        &mut self.branch_manager
    }
}

fn apply_state_change(state: &mut serde_json::Value, sc: &StateChange) -> Result<()> {
    let parts: Vec<&str> = sc.path.split('.').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return Ok(());
    }

    let mut curr = state;
    for (i, part) in parts.iter().enumerate() {
        if i == parts.len() - 1 {
            if let Some(obj) = curr.as_object_mut() {
                match sc.operation {
                    dart_core::StateOp::Set | dart_core::StateOp::Replace => {
                        obj.insert(part.to_string(), sc.new_value.clone());
                    }
                    dart_core::StateOp::Remove => {
                        obj.remove(*part);
                    }
                    dart_core::StateOp::Insert => {
                        obj.insert(part.to_string(), sc.new_value.clone());
                    }
                }
            }
        } else {
            if let Some(obj) = curr.as_object_mut() {
                curr = obj.entry(part.to_string()).or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
            } else {
                break;
            }
        }
    }
    Ok(())
}

/// Replay session runner (Backward compatible with Step 1/2)
pub struct ReplayEngine {
    trace: Trace,
    mode: ReplayMode,
    current_event_idx: usize,
}

impl ReplayEngine {
    pub fn new(trace: Trace, mode: ReplayMode) -> Self {
        Self {
            trace,
            mode,
            current_event_idx: 0,
        }
    }

    pub fn trace(&self) -> &Trace {
        &self.trace
    }

    pub fn mode(&self) -> ReplayMode {
        self.mode
    }

    pub fn reset(&mut self) {
        self.current_event_idx = 0;
    }

    pub fn next_event(&mut self) -> Option<&Event> {
        if self.current_event_idx < self.trace.events.len() {
            let event = &self.trace.events[self.current_event_idx];
            self.current_event_idx += 1;
            Some(event)
        } else {
            None
        }
    }

    pub fn verify_model_request(&self, request: &ModelRequest) -> Result<bool> {
        let recorded = self.trace.events.iter().find(|e| {
            if let EventPayload::ModelRequest(req) = &e.payload {
                req.request_id == request.request_id || req.model == request.model
            } else {
                false
            }
        });

        match recorded {
            Some(e) => {
                if let EventPayload::ModelRequest(rec_req) = &e.payload {
                    let matches = rec_req.model == request.model;
                    if !matches && self.mode == ReplayMode::Strict {
                        return Err(DartError::DeterminismViolation(
                            format!("Model request mismatch: expected {}, got {}", rec_req.model, request.model)
                        ));
                    }
                    Ok(matches)
                } else {
                    Ok(false)
                }
            }
            None => {
                if self.mode == ReplayMode::Strict {
                    return Err(DartError::Replay("Unrecorded model request during strict replay".into()));
                }
                Ok(false)
            }
        }
    }

    pub fn get_mock_response(&self, request_id: Uuid) -> Result<ModelResponse> {
        let resp_event = self.trace.events.iter().find(|e| {
            if let EventPayload::ModelResponse(resp) = &e.payload {
                resp.request_id == request_id
            } else {
                false
            }
        });

        match resp_event {
            Some(e) => {
                if let EventPayload::ModelResponse(resp) = &e.payload {
                    Ok(resp.clone())
                } else {
                    Err(DartError::Replay("Event payload is not a ModelResponse".into()))
                }
            }
            None => Err(DartError::NotFound(format!("Mock response for request {} not found in trace", request_id))),
        }
    }

    pub fn audit_determinism(&self) -> DeterminismReport {
        let mut model_calls = 0;
        let mut tool_calls = 0;
        let mut errors = 0;

        for event in &self.trace.events {
            match event.kind {
                EventKind::ModelRequest => model_calls += 1,
                EventKind::ToolCall => tool_calls += 1,
                EventKind::Error => errors += 1,
                _ => {}
            }
        }

        DeterminismReport {
            session_id: self.trace.header.session_id,
            trace_id: self.trace.header.trace_id,
            total_events: self.trace.events.len() as u64,
            model_calls,
            tool_calls,
            errors,
            is_deterministic: errors == 0,
        }
    }
}

/// Report from determinism audit
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DeterminismReport {
    pub session_id: dart_core::SessionId,
    pub trace_id: dart_core::TraceId,
    pub total_events: u64,
    pub model_calls: u64,
    pub tool_calls: u64,
    pub errors: u64,
    pub is_deterministic: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use dart_core::{TraceHeader, SessionId, TraceId, StateOp, AgentInfo, RuntimeInfo};

    fn sample_trace() -> Trace {
        let session_id = SessionId::new();
        let agent_info = AgentInfo {
            name: "test-agent".into(),
            version: "1.0.0".into(),
            framework: None,
            runtime: RuntimeInfo {
                os: "test".into(),
                arch: "test".into(),
                rust_version: None,
                capture_version: "1.0.0".into(),
            },
            identity: None,
        };
        let header = TraceHeader::new(session_id, agent_info, [0u8; 32]);
        let mut trace = Trace::new(header);

        // Event 1: Checkpoint
        let cp_payload = EventPayload::Checkpoint(Checkpoint {
            checkpoint_id: Uuid::new_v4(),
            label: "start".into(),
            agent_state: serde_json::json!({ "counter": 0, "status": "idle" }),
            description: Some("Initial state".into()),
        });
        trace.push_event(Event::new(1, EventKind::Checkpoint, cp_payload));

        // Event 2: State change
        let sc_payload = EventPayload::StateChange(StateChange {
            path: "counter".into(),
            old_value: Some(serde_json::json!(0)),
            new_value: serde_json::json!(1),
            operation: StateOp::Set,
        });
        trace.push_event(Event::new(2, EventKind::StateChange, sc_payload));

        // Event 3: State change status
        let sc2_payload = EventPayload::StateChange(StateChange {
            path: "status".into(),
            old_value: Some(serde_json::json!("idle")),
            new_value: serde_json::json!("running"),
            operation: StateOp::Set,
        });
        trace.push_event(Event::new(3, EventKind::StateChange, sc2_payload));

        trace
    }

    #[test]
    fn test_time_travel_stepping_and_seeking() {
        let trace = sample_trace();
        let mut engine = TimeTravelEngine::new(trace, ReplayMode::Simulation);

        assert_eq!(engine.cursor_seq(), Some(1));

        let ev1 = engine.step_forward().unwrap();
        assert_eq!(ev1.seq, 1);
        assert_eq!(engine.cursor_seq(), Some(2));

        let ev2 = engine.step_forward().unwrap();
        assert_eq!(ev2.seq, 2);

        let prev = engine.step_backward().unwrap();
        assert_eq!(prev.seq, 2);
        assert_eq!(engine.cursor_seq(), Some(2));

        engine.seek(3).unwrap();
        assert_eq!(engine.cursor_seq(), Some(3));
    }

    #[test]
    fn test_state_reconstruction() {
        let trace = sample_trace();
        let engine = TimeTravelEngine::new(trace, ReplayMode::Simulation);

        let state_at_1 = engine.reconstruct_state(1).unwrap();
        assert_eq!(state_at_1["counter"], 0);
        assert_eq!(state_at_1["status"], "idle");

        let state_at_2 = engine.reconstruct_state(2).unwrap();
        assert_eq!(state_at_2["counter"], 1);
        assert_eq!(state_at_2["status"], "idle");

        let state_at_3 = engine.reconstruct_state(3).unwrap();
        assert_eq!(state_at_3["counter"], 1);
        assert_eq!(state_at_3["status"], "running");
    }

    #[test]
    fn test_branching_and_forking() {
        let trace = sample_trace();
        let mut engine = TimeTravelEngine::new(trace, ReplayMode::Simulation);

        // Fork at seq 2
        let branch_id = engine.branch_manager_mut().fork("alternative-path", 2).unwrap();

        let branches = engine.branch_manager().list_branches();
        assert_eq!(branches.len(), 2);

        engine.branch_manager_mut().switch_branch(branch_id).unwrap();
        assert_eq!(engine.branch_manager().active_branch().name, "alternative-path");
        assert_eq!(engine.branch_manager().active_branch().events.len(), 2);
    }
}
