/**
 * DART TypeScript Client SDK & Middleware
 */

export interface DartClientOptions {
  proxyUrl?: string;
  sessionId?: string;
  agentVersion?: string;
}

export class DartClient {
  private proxyUrl: string;
  public sessionId: string;
  public traceId: string;
  private agentVersion: string;

  constructor(options: DartClientOptions = {}) {
    this.proxyUrl = (options.proxyUrl || "http://localhost:8080").replace(/\/$/, "");
    this.sessionId = options.sessionId || crypto.randomUUID();
    this.traceId = crypto.randomUUID();
    this.agentVersion = options.agentVersion || "1.0.0";
  }

  private ensureUuid(val: string): string {
    const uuidRegex = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
    if (uuidRegex.test(val)) {
      return val;
    }
    return crypto.randomUUID();
  }

  private async post(endpoint: string, data: any): Promise<any> {
    const url = `${this.proxyUrl}${endpoint}`;
    const response = await fetch(url, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "X-Dart-Session-Id": this.sessionId,
        "X-Dart-Trace-Id": this.traceId,
      },
      body: JSON.stringify(data),
    });

    if (!response.ok) {
      const errorText = await response.text();
      throw new Error(`DART proxy error ${response.status} at ${endpoint}: ${errorText}`);
    }

    return response.json();
  }

  public async chatCompletion(messages: any[], tools: any[] = [], model: string = "groq-llama", params: any = {}): Promise<any> {
    return this.post("/v1/chat/completions", {
      model,
      messages,
      tools,
      params,
    });
  }

  public async recordToolCall(callId: string, name: string, argumentsObj: any): Promise<any> {
    return this.post("/dart/tool/call", {
      call_id: this.ensureUuid(callId),
      name,
      arguments: argumentsObj,
    });
  }

  public async recordToolResult(callId: string, success: boolean, result: any, error?: string, latencyMs: number = 0): Promise<any> {
    return this.post("/dart/tool/result", {
      call_id: this.ensureUuid(callId),
      success,
      result,
      error: error || null,
      latency_ms: latencyMs,
    });
  }

  public async checkpoint(label: string, agentState: any, description?: string): Promise<any> {
    return this.post("/dart/checkpoint", {
      label,
      state: agentState,
      description: description || null,
    });
  }

  public async stateChange(path: string, oldValue: any, newValue: any, operation: string = "set"): Promise<any> {
    const validOps = new Set(["set", "insert", "remove", "replace"]);
    let op = (operation || "set").toLowerCase();
    if (!validOps.has(op)) {
      op = "set";
    }
    return this.post("/dart/state_change", {
      path,
      old_value: oldValue !== undefined ? oldValue : null,
      new_value: newValue,
      operation: op,
    });
  }

  public async finalize(status: string = "success", summary?: string): Promise<any> {
    return this.post("/dart/finalize", {
      status,
      summary: summary || null,
    });
  }
}
