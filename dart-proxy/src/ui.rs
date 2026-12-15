//! Embedded Dark-Mode Single-Page Web UI for DART

pub const UI_HTML: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <title>DART — Deterministic Agent Replay & Testing Dashboard</title>
    <style>
        :root {
            --bg-base: #0f172a;
            --bg-surface: #1e293b;
            --bg-card: #334155;
            --text-main: #f8fafc;
            --text-muted: #94a3b8;
            --accent: #3b82f6;
            --accent-hover: #2563eb;
            --success: #22c55e;
            --danger: #ef4444;
            --border: #475569;
        }
        * { box-sizing: border-box; margin: 0; padding: 0; font-family: system-ui, -apple-system, sans-serif; }
        body { background-color: var(--bg-base); color: var(--text-main); display: flex; height: 100vh; overflow: hidden; }
        aside { width: 320px; background-color: var(--bg-surface); border-right: 1px solid var(--border); display: flex; flex-direction: column; padding: 16px; overflow-y: auto; }
        main { flex: 1; display: flex; flex-direction: column; overflow: hidden; }
        header { padding: 16px 24px; background-color: var(--bg-surface); border-bottom: 1px solid var(--border); display: flex; justify-content: space-between; align-items: center; }
        h1 { font-size: 1.25rem; font-weight: 600; color: var(--text-main); display: flex; align-items: center; gap: 8px; }
        h1 span { background: var(--accent); color: white; padding: 2px 8px; border-radius: 4px; font-size: 0.75rem; }
        .trace-item { background: var(--bg-card); padding: 12px; border-radius: 6px; margin-bottom: 8px; cursor: pointer; border: 1px solid transparent; transition: all 0.2s; }
        .trace-item:hover { border-color: var(--accent); }
        .trace-item.active { border-color: var(--accent); background: #1e3a8a44; }
        .trace-id { font-size: 0.85rem; font-weight: 600; color: var(--accent); word-break: break-all; }
        .trace-meta { font-size: 0.75rem; color: var(--text-muted); margin-top: 4px; display: flex; justify-content: space-between; }
        .content-area { flex: 1; padding: 24px; overflow-y: auto; display: flex; flex-direction: column; gap: 20px; }
        .tabs { display: flex; gap: 8px; border-bottom: 1px solid var(--border); padding-bottom: 8px; }
        .tab { background: none; border: none; color: var(--text-muted); padding: 8px 16px; cursor: pointer; font-weight: 500; border-radius: 4px; }
        .tab.active { background: var(--accent); color: white; }
        .card { background: var(--bg-surface); border: 1px solid var(--border); border-radius: 8px; padding: 16px; }
        .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 16px; }
        .stat-card { background: var(--bg-card); padding: 16px; border-radius: 6px; }
        .stat-value { font-size: 1.5rem; font-weight: 700; margin-top: 4px; color: var(--text-main); }
        table { width: 100%; border-collapse: collapse; margin-top: 8px; }
        th, td { text-align: left; padding: 10px; border-bottom: 1px solid var(--border); font-size: 0.9rem; }
        th { color: var(--text-muted); font-weight: 600; }
        pre { background: var(--bg-base); padding: 12px; border-radius: 6px; overflow-x: auto; font-size: 0.85rem; color: #38bdf8; max-height: 300px; }
        button.btn { background: var(--accent); color: white; border: none; padding: 8px 16px; border-radius: 4px; cursor: pointer; font-weight: 500; }
        button.btn:hover { background: var(--accent-hover); }
        input, select { background: var(--bg-base); border: 1px solid var(--border); color: var(--text-main); padding: 8px; border-radius: 4px; width: 100%; margin-top: 4px; }
    </style>
</head>
<body>
    <aside>
        <h2>Traces</h2>
        <div id="trace-list" style="margin-top: 12px;">
            <p style="color: var(--text-muted); font-size: 0.9rem;">Loading traces...</p>
        </div>
    </aside>
    <main>
        <header>
            <h1>DART Dashboard <span>v0.1.0</span></h1>
            <button class="btn" onclick="loadTraces()">Refresh</button>
        </header>
        <div class="content-area" id="main-content">
            <div class="card">
                <h2>Welcome to DART</h2>
                <p style="color: var(--text-muted); margin-top: 8px;">Select a trace from the sidebar to inspect its timeline, audit determinism, reconstruct state, or fork branches.</p>
            </div>
        </div>
    </main>
    <script>
        let currentTraceId = null;

        async function loadTraces() {
            try {
                const res = await fetch('/dart/traces');
                const traces = await res.json();
                const listEl = document.getElementById('trace-list');
                if (traces.length === 0) {
                    listEl.innerHTML = '<p style="color: var(--text-muted); font-size: 0.9rem;">No traces recorded yet.</p>';
                    return;
                }
                listEl.innerHTML = traces.map(t => `
                    <div class="trace-item ${currentTraceId === t.trace_id ? 'active' : ''}" onclick="selectTrace('${t.trace_id}')">
                        <div class="trace-id">${t.agent_name} (${t.trace_id.substring(0, 8)}...)</div>
                        <div class="trace-meta">
                            <span>Events: ${t.event_count}</span>
                            <span>${new Date(t.created_at).toLocaleTimeString()}</span>
                        </div>
                    </div>
                `).join('');
            } catch (e) {
                console.error(e);
            }
        }

        async function selectTrace(traceId) {
            currentTraceId = traceId;
            loadTraces();
            try {
                const res = await fetch(`/dart/traces/${traceId}/events`);
                const traceData = await res.json();
                renderTraceView(traceData);
            } catch (e) {
                console.error(e);
            }
        }

        function renderTraceView(trace) {
            const content = document.getElementById('main-content');
            content.innerHTML = `
                <div class="grid">
                    <div class="stat-card">
                        <div style="color: var(--text-muted); font-size: 0.85rem;">Agent</div>
                        <div class="stat-value">${trace.header.agent_info.name}</div>
                    </div>
                    <div class="stat-card">
                        <div style="color: var(--text-muted); font-size: 0.85rem;">Total Events</div>
                        <div class="stat-value">${trace.events.length}</div>
                    </div>
                    <div class="stat-card">
                        <div style="color: var(--text-muted); font-size: 0.85rem;">Model Calls</div>
                        <div class="stat-value">${trace.metadata.model_calls}</div>
                    </div>
                    <div class="stat-card">
                        <div style="color: var(--text-muted); font-size: 0.85rem;">Errors</div>
                        <div class="stat-value" style="color: ${trace.metadata.errors > 0 ? 'var(--danger)' : 'var(--success)'}">${trace.metadata.errors}</div>
                    </div>
                </div>

                <div class="tabs">
                    <button class="tab active" onclick="switchTab('timeline', this)">Timeline</button>
                    <button class="tab" onclick="switchTab('state', this)">Time-Travel State</button>
                    <button class="tab" onclick="switchTab('audit', this)">Determinism Audit</button>
                    <button class="tab" onclick="switchTab('fork', this)">Branch Forker</button>
                </div>

                <div id="tab-content" class="card">
                    ${renderTimelineTable(trace.events)}
                </div>
            `;
        }

        function renderTimelineTable(events) {
            if (!events || events.length === 0) return '<p style="color: var(--text-muted);">No events in trace.</p>';
            return `
                <h3>Event Timeline</h3>
                <table>
                    <thead>
                        <tr>
                            <th>Seq</th>
                            <th>Kind</th>
                            <th>Timestamp</th>
                            <th>Details</th>
                        </tr>
                    </thead>
                    <tbody>
                        ${events.map(e => `
                            <tr>
                                <td>#${e.seq}</td>
                                <td><span style="background: var(--bg-card); padding: 2px 6px; border-radius: 4px; font-size: 0.8rem; color: var(--accent);">${e.kind}</span></td>
                                <td>${new Date(e.timestamp).toLocaleTimeString()}</td>
                                <td><pre>${escapeHtml(JSON.stringify(cleanPayload(e.payload), null, 2))}</pre></td>
                            </tr>
                        `).join('')}
                    </tbody>
                </table>
            `;
        }

        function recursiveClean(obj) {
            if (!obj || typeof obj !== 'object') return obj;
            if (Array.isArray(obj)) {
                if (obj.length > 0 && obj.every(x => typeof x === 'number' && x >= 0 && x <= 255)) {
                    return bytesToString(obj);
                }
                return obj.map(recursiveClean);
            }
            const cleaned = {};
            for (const key of Object.keys(obj)) {
                if ((key === 'raw_request' || key === 'raw_response') && Array.isArray(obj[key])) {
                    cleaned[key] = bytesToString(obj[key]);
                } else {
                    cleaned[key] = recursiveClean(obj[key]);
                }
            }
            return cleaned;
        }

        function cleanPayload(payload) {
            if (!payload) return payload;
            const clone = JSON.parse(JSON.stringify(payload));
            return recursiveClean(clone);
        }

        function bytesToString(arr) {
            try {
                const uint8 = new Uint8Array(arr);
                const decoder = new TextDecoder('utf-8', { fatal: false });
                const str = decoder.decode(uint8);
                try {
                    return JSON.parse(str);
                } catch {
                    return str;
                }
            } catch {
                return `[Byte array length ${arr.length}]`;
            }
        }

        async function switchTab(tabName, btn) {
            document.querySelectorAll('.tab').forEach(t => t.classList.remove('active'));
            btn.classList.add('active');
            const container = document.getElementById('tab-content');

            if (tabName === 'timeline') {
                const res = await fetch(`/dart/traces/${currentTraceId}/events`);
                const trace = await res.json();
                container.innerHTML = renderTimelineTable(trace.events);
            } else if (tabName === 'state') {
                container.innerHTML = `
                    <h3>Reconstruct Agent State</h3>
                    <p style="color: var(--text-muted); margin-bottom: 12px;">Enter an event sequence number to view the reconstructed state at that point.</p>
                    <div style="display: flex; gap: 12px; margin-bottom: 12px;">
                        <input type="number" id="seq-input" value="1" min="1" style="max-width: 200px;">
                        <button class="btn" onclick="fetchState()">Reconstruct State</button>
                    </div>
                    <pre id="state-output">Click reconstruct to load state...</pre>
                `;
            } else if (tabName === 'audit') {
                const res = await fetch(`/dart/traces/${currentTraceId}/audit`);
                const audit = await res.json();
                container.innerHTML = `
                    <h3>Cryptographic Determinism Audit</h3>
                    <div style="margin-top: 12px;">
                        <p><strong>Is Deterministic:</strong> <span style="color: ${audit.is_deterministic ? 'var(--success)' : 'var(--danger)'}">${audit.is_deterministic}</span></p>
                        <p><strong>Total Events:</strong> ${audit.total_events}</p>
                        <p><strong>Model Calls:</strong> ${audit.model_calls}</p>
                        <p><strong>Tool Calls:</strong> ${audit.tool_calls}</p>
                        <p><strong>Errors:</strong> ${audit.errors}</p>
                    </div>
                `;
            } else if (tabName === 'fork') {
                container.innerHTML = `
                    <h3>Fork Trace Branch</h3>
                    <p style="color: var(--text-muted); margin-bottom: 12px;">Create an alternative execution branch from a specific sequence number.</p>
                    <div style="display: flex; flex-direction: column; gap: 12px; max-width: 400px;">
                        <div>
                            <label style="font-size: 0.85rem; color: var(--text-muted);">Branch Name</label>
                            <input type="text" id="branch-name" value="alternative-path">
                        </div>
                        <div>
                            <label style="font-size: 0.85rem; color: var(--text-muted);">At Sequence</label>
                            <input type="number" id="branch-seq" value="1" min="1">
                        </div>
                        <button class="btn" onclick="forkBranch()">Fork Branch</button>
                    </div>
                    <pre id="fork-output" style="margin-top: 12px; display: none;"></pre>
                `;
            }
        }

        async function fetchState() {
            const seq = document.getElementById('seq-input').value;
            const out = document.getElementById('state-output');
            out.textContent = 'Loading state...';
            try {
                const res = await fetch(`/dart/traces/${currentTraceId}/state?seq=${seq}`);
                const data = await res.json();
                out.textContent = JSON.stringify(data, null, 2);
            } catch (e) {
                out.textContent = 'Error: ' + e.message;
            }
        }

        async function forkBranch() {
            const name = document.getElementById('branch-name').value;
            const seq = parseInt(document.getElementById('branch-seq').value);
            const out = document.getElementById('fork-output');
            out.style.display = 'block';
            out.textContent = 'Forking branch...';
            try {
                const res = await fetch(`/dart/traces/${currentTraceId}/fork`, {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ name, at_seq: seq })
                });
                const data = await res.json();
                out.textContent = JSON.stringify(data, null, 2);
            } catch (e) {
                out.textContent = 'Error: ' + e.message;
            }
        }

        function escapeHtml(str) {
            return str.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
        }

        window.onload = loadTraces;
    </script>
</body>
</html>
"#;
