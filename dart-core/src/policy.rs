//! Policy types â€” for future ANSPR integration
//! Defines the policy language subset used for agent permissions

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use chrono::{DateTime, Utc};

/// Policy document (Cedar-inspired but simpler)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Policy {
    pub version: String,
    pub statements: Vec<Statement>,
}

/// Policy statement
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Statement {
    pub sid: String,                    // Statement ID
    pub effect: Effect,
    pub principal: Principal,           // Who this applies to
    pub action: Action,                 // What action
    pub resource: Resource,             // On what resource
    pub condition: Option<Condition>, #[serde(default)] pub obligations: Vec<Obligation>,   // When (context)
}

/// Allow or deny
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Allow,
    Deny,
}

/// Who the policy applies to
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Principal {
    Agent { id: String, version: Option<String> },
    Role { name: String },
    Any,
}

/// What action is being controlled
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Action {
    ToolCall { name: String },
    ModelCall { provider: String, model: Option<String> },
    SecretAccess { name: String },
    StateRead { path: String },
    StateWrite { path: String },
    NetworkRequest { host: String },
    Custom { name: String },
}

/// Resource being accessed
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Resource {
    Tool { name: String },
    Model { provider: String, model: String },
    Secret { name: String },
    State { path: String },
    Url { pattern: String },
    Any,
}

/// Condition for policy evaluation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Condition {
    /// All must match (AND)
    pub all: Vec<ConditionExpr>,
    /// Any must match (OR)
    pub any: Vec<ConditionExpr>,
}

/// Single condition expression
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum ConditionExpr {
    /// String equality
    Eq { var: String, value: serde_json::Value },
    /// String inequality
    Ne { var: String, value: serde_json::Value },
    /// Numeric comparison
    Lt { var: String, value: f64 },
    Le { var: String, value: f64 },
    Gt { var: String, value: f64 },
    Ge { var: String, value: f64 },
    /// String prefix match
    StartsWith { var: String, prefix: String },
    /// String suffix match
    EndsWith { var: String, suffix: String },
    /// String contains
    Contains { var: String, substr: String },
    /// Regex match
    Matches { var: String, pattern: String },
    /// In list
    In { var: String, values: Vec<serde_json::Value> },
    /// Time range
    TimeBetween { start: DateTime<Utc>, end: DateTime<Utc> },
    /// Custom function
    Custom { func: String, args: HashMap<String, serde_json::Value> },
}

/// Policy evaluation context (provided at runtime)
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PolicyContext {
    pub agent_id: String,
    pub agent_version: Option<String>,
    pub session_id: String,
    pub trace_id: String,
    pub current_iteration: u64,
    pub timestamp: DateTime<Utc>, #[serde(default)] pub roles: Vec<String>,
    pub variables: HashMap<String, serde_json::Value>,
}

/// Evaluation result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyDecision {
    pub allowed: bool,
    pub matched_statements: Vec<String>,
    pub missing_context: Vec<String>,
    pub obligations: Vec<Obligation>,
}

/// Post-decision obligations (e.g., logging, notification)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Obligation {
    pub kind: ObligationKind,
    pub params: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObligationKind {
    Log,
    Notify,
    Audit,
    RateLimit,
    RequireApproval,
}

impl Policy {
    pub fn evaluate(&self, action: &Action, resource: &Resource, context: &PolicyContext) -> PolicyDecision {
        let mut allowed = false; // default deny
        let mut matched_statements = Vec::new();
        let missing_context = Vec::new();
        let mut obligations = Vec::new();

        for stmt in &self.statements {
            // 1. Check principal match
            let principal_match = match &stmt.principal {
                Principal::Any => true,
                Principal::Agent { id, version } => {
                    id == &context.agent_id && (version.is_none() || version == &context.agent_version)
                }
                Principal::Role { name } => context.roles.iter().any(|r| r == name || name == "*"),
            };

            if !principal_match {
                continue;
            }

            // 2. Check action match
            let action_match = match (&stmt.action, action) {
                (Action::ToolCall { name: n1 }, Action::ToolCall { name: n2 }) => n1 == n2 || n1 == "*",
                (Action::ModelCall { provider: p1, model: m1 }, Action::ModelCall { provider: p2, model: m2 }) => {
                    (p1 == p2 || p1 == "*") && (m1.is_none() || m1 == m2 || m1.as_deref() == Some("*"))
                }
                (Action::SecretAccess { name: n1 }, Action::SecretAccess { name: n2 }) | (Action::Custom { name: n1 }, Action::Custom { name: n2 }) => n1 == n2 || n1 == "*", (Action::StateRead { path: p1 }, Action::StateRead { path: p2 }) | (Action::StateWrite { path: p1 }, Action::StateWrite { path: p2 }) => p1 == p2 || p1 == "*" || (p1.ends_with("*") && p2.starts_with(p1.trim_end_matches("*"))), (Action::NetworkRequest { host: h1 }, Action::NetworkRequest { host: h2 }) => h1 == h2 || h1 == "*" || (h1.starts_with("*.") && h2.ends_with(&h1[1..])),
                _ => false,
            };

            if !action_match {
                continue;
            }

            // 3. Check resource match
            let resource_match = match (&stmt.resource, resource) {
                (Resource::Tool { name: n1 }, Resource::Tool { name: n2 }) => n1 == n2 || n1 == "*",
                (Resource::Model { provider: p1, model: m1 }, Resource::Model { provider: p2, model: m2 }) => {
                    (p1 == p2 || p1 == "*") && (m1 == m2 || m1 == "*")
                }
                (Resource::Secret { name: n1 }, Resource::Secret { name: n2 }) => n1 == n2 || n1 == "*", (Resource::State { path: p1 }, Resource::State { path: p2 }) => p1 == p2 || p1 == "*" || (p1.ends_with("*") && p2.starts_with(p1.trim_end_matches("*"))), (Resource::Url { pattern: p1 }, Resource::Url { pattern: p2 }) => p1 == p2 || p1 == "*" || (p1.ends_with("*") && p2.starts_with(p1.trim_end_matches("*"))), (Resource::Any, _) => true,
                _ => false,
            };

            if !resource_match {
                continue;
            }

            // 4. Check conditions if present
            let mut condition_matched = true;
            if let Some(cond) = &stmt.condition {
                for expr in &cond.all {
                    if !Self::eval_expr(expr, context) {
                        condition_matched = false;
                        break;
                    }
                }
                if condition_matched && !cond.any.is_empty() {
                    let any_match = cond.any.iter().any(|expr| Self::eval_expr(expr, context));
                    if !any_match {
                        condition_matched = false;
                    }
                }
            }

            if condition_matched {
                matched_statements.push(stmt.sid.clone());
                match stmt.effect {
                    Effect::Allow => { allowed = true; obligations.extend(stmt.obligations.clone()); }
                    Effect::Deny => {
                        allowed = false; // Deny overrides
                        break;
                    }
                }
            }
        }

        PolicyDecision {
            allowed,
            matched_statements,
            missing_context,
            obligations,
        }
    }

    fn eval_expr(expr: &ConditionExpr, context: &PolicyContext) -> bool {
        match expr {
            ConditionExpr::Eq { var, value } => {
                if let Some(val) = context.variables.get(var) {
                    val == value
                } else {
                    false
                }
            }
            ConditionExpr::Ne { var, value } => {
                if let Some(val) = context.variables.get(var) {
                    val != value
                } else {
                    true
                }
            }
            ConditionExpr::Lt { var, value } => {
                if let Some(val) = context.variables.get(var).and_then(|v| v.as_f64()) {
                    val < *value
                } else {
                    false
                }
            }
            ConditionExpr::Le { var, value } => {
                if let Some(val) = context.variables.get(var).and_then(|v| v.as_f64()) {
                    val <= *value
                } else {
                    false
                }
            }
            ConditionExpr::Gt { var, value } => {
                if let Some(val) = context.variables.get(var).and_then(|v| v.as_f64()) {
                    val > *value
                } else {
                    false
                }
            }
            ConditionExpr::Ge { var, value } => {
                if let Some(val) = context.variables.get(var).and_then(|v| v.as_f64()) {
                    val >= *value
                } else {
                    false
                }
            }
            ConditionExpr::StartsWith { var, prefix } => {
                if let Some(val) = context.variables.get(var).and_then(|v| v.as_str()) {
                    val.starts_with(prefix)
                } else {
                    false
                }
            }
            ConditionExpr::EndsWith { var, suffix } => {
                if let Some(val) = context.variables.get(var).and_then(|v| v.as_str()) {
                    val.ends_with(suffix)
                } else {
                    false
                }
            }
            ConditionExpr::Contains { var, substr } => {
                if let Some(val) = context.variables.get(var).and_then(|v| v.as_str()) {
                    val.contains(substr)
                } else {
                    false
                }
            }
            ConditionExpr::In { var, values } => {
                if let Some(val) = context.variables.get(var) {
                    values.contains(val)
                } else {
                    false
                }
            }
            ConditionExpr::TimeBetween { start, end } => {
                context.timestamp >= *start && context.timestamp <= *end
            }
            ConditionExpr::Matches { var, pattern } => {
                if let Some(val) = context.variables.get(var).and_then(|v| v.as_str()) {
                    if let Ok(re) = regex::Regex::new(pattern) {
                        re.is_match(val)
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_policy_regex_and_numeric_conditions() {
        let policy = Policy {
            version: "1.0".to_string(),
            statements: vec![Statement {
                sid: "stmt-1".to_string(),
                effect: Effect::Allow,
                principal: Principal::Any,
                action: Action::ToolCall { name: "transfer".to_string() },
                resource: Resource::Any,
                condition: Some(Condition {
                    all: vec![
                        ConditionExpr::Matches { var: "account".to_string(), pattern: "^ACC-[0-9]{4}$".to_string() },
                        ConditionExpr::Lt { var: "amount".to_string(), value: 5000.0 },
                    ],
                    any: vec![],
                }),
                obligations: vec![],
            }],
        };

        let mut ctx = PolicyContext {
            agent_id: "agent-1".to_string(),
            session_id: "sess-1".to_string(),
            trace_id: "trace-1".to_string(),
            ..Default::default()
        };
        ctx.variables.insert("account".to_string(), serde_json::json!("ACC-1234"));
        ctx.variables.insert("amount".to_string(), serde_json::json!(2500.0));

        let decision = policy.evaluate(
            &Action::ToolCall { name: "transfer".to_string() },
            &Resource::Any,
            &ctx
        );

        assert!(decision.allowed);
        assert_eq!(decision.matched_statements, vec!["stmt-1".to_string()]);
    }
}


