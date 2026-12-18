[![GitHub release](https://img.shields.io/github/v/release/blaze9exe/dafrp?include_prereleases&style=flat-square)](https://github.com/blaze9exe/dafrp/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg?style=flat-square)](LICENSE)
[![Live Demo & Landing Page](https://img.shields.io/badge/demo-live-success?style=flat-square)](https://blaze9exe.github.io/dafrp/)
[![Rust](https://img.shields.io/badge/rust-stable-orange?style=flat-square)](https://www.rust-lang.org/)

🌐 **Live Website & Pilot Signup:** [https://blaze9exe.github.io/dafrp/](https://blaze9exe.github.io/dafrp/)

# DAFRAP: Deterministic Agent Flight Recorder & Policy Engine

**DAFRAP** is an enterprise-grade agent observability, deterministic replay, and policy governance framework designed for regulated industries (fintech, healthcare, legal, and insurance). 

When autonomous AI agents make financial transactions, access customer records, or execute complex multi-step tool calls, traditional logging falls short. DAFRAP acts as an immutable **Flight Recorder & Policy Governor** for AI agents, guaranteeing complete auditability, bit-for-bit deterministic replay, and real-time security enforcement.

---

## 🚀 Key Capabilities

1. **Enterprise Flight Recorder (`dart-proxy`)**:
   - Zero-friction interception proxy supporting OpenAI and Anthropic SDKs (`patch_openai()`, `patch_anthropic()`, `DART_PROXY_URL`).
   - Captures model requests, responses, latencies, tool calls, tool results, state checkpoints, and custom state mutations.
   - Dual storage engine: SQLite for fast session metadata & relational querying + Apache Parquet for high-performance event persistence.

2. **Deterministic Replay & Verification (`dart-replay`)**:
   - Replay agent execution sessions offline in strict, simulation, or verification modes.
   - Cryptographic determinism auditing to detect non-deterministic model behavior or environment drift.

3. **Real-Time Policy Governance (`dart-core`)**:
   - Declarative policy rules enforced at runtime. Intercepts and blocks unauthorized actions (e.g., stopping an unauthorized $5,000 refund before execution) and records policy denial audit events.

4. **Advanced Time-Travel & Branch Forking (`dart-replay`)**:
   - Reconstruct agent state at any event sequence number.
   - Fork alternative execution branches (`TraceBranch`, `BranchManager`) to test counterfactual scenarios without altering production state.

5. **Embedded Single-Page Web UI (`/ui`)**:
   - Zero-dependency, responsive dark-mode dashboard embedded directly into the Rust binary (`include_str!`).
   - Inspect trace timelines, view decoded payloads, run time-travel state reconstruction, examine determinism audit status, and fork branches.

---

## 📦 Workspace Architecture

- **`dart-core`**: Core domain types, event schemas (Arrow/Parquet), policy evaluator, and cryptographic auditing.
- **`dart-proxy`**: Axum capture proxy, SQLite/Parquet storage engines, and embedded Web UI (`/ui`).
- **`dart-replay`**: Time-travel engine, cursor navigation, state reconstruction, and branch forking.
- **`dart-cli`**: Command-line interface for starting the proxy, running replays, inspecting databases, and auditing traces.
- **`dart-sdk-python`**: Lightweight Python client SDK with OpenAI/Anthropic auto-instrumentation and `StateOp` validation.
- **`dart-sdk-typescript`**: Lightweight TypeScript client SDK for Node.js / browser agents.

---

## ⚡ 30-Second Quickstart

### 1. Start the DAFRAP Proxy & Embedded UI
```bash
cargo run --bin dart-proxy
```
*The capture proxy and interactive dashboard are now running at `http://localhost:8080`.*

### 2. Run the Self-Contained Demo Agent
Simulate a customer support & finance agent attempting an unauthorized $5,000 refund, which is intercepted and denied by the DAFRAP policy engine:
```bash
python examples/demo_agent.py
```
*(If `OPENAI_API_KEY` is unset, the demo automatically uses a clean simulated assistant response).*

### 3. Open the Interactive Dashboard
Navigate to **[http://localhost:8080/ui](http://localhost:8080/ui)** in your browser to:
- Select recorded traces from the SQLite store.
- Inspect decoded event timelines (model requests, tool calls, checkpoints, state changes, policy denials).
- Reconstruct agent state at any sequence number using **Time-Travel**.
- View **Cryptographic Determinism Audit** status.
- **Fork** alternative trace branches.

---

## 🛠️ Python SDK & Auto-Instrumentation

```python
import os
from dart_client import DartClient, patch_openai

# Zero-friction auto-instrumentation
patch_openai("http://localhost:8080")

client = DartClient(proxy_url="http://localhost:8080", agent_version="2.1.0")

# Record checkpoints and state changes
client.checkpoint("start", {"tier": "standard", "balance": 1500.0})
client.state_change("account.status", "pending", "active", operation="set")

# Finalize trace session
client.finalize(status="success", summary="Task completed successfully.")
```

---

## 🧪 Testing

Run the full Rust test suite across the workspace:
```bash
cargo test --workspace
```

