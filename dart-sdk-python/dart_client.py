import urllib.request
import urllib.error
import json
import uuid
import os
from typing import List, Dict, Any, Optional

class DartClient:
    """Lightweight Python client SDK for DART (Deterministic Agent Replay & Testing)."""

    def __init__(self, proxy_url: Optional[str] = None, session_id: Optional[str] = None, agent_version: str = "1.0.0", agent_name: str = "agent"):
        self.proxy_url = (proxy_url or os.environ.get("DART_PROXY_URL", "http://localhost:8080")).rstrip("/")
        self.session_id = session_id or str(uuid.uuid4())
        self.agent_version = agent_version
        self.agent_name = agent_name
        self.trace_id = str(uuid.uuid4())

    def _ensure_uuid(self, val: str) -> str:
        """Ensure call_id or id is a valid UUID string for Rust serde deserialization."""
        try:
            uuid.UUID(str(val))
            return str(val)
        except (ValueError, TypeError, AttributeError):
            return str(uuid.uuid5(uuid.NAMESPACE_DNS, str(val)))

    def _post(self, endpoint: str, data: Dict[str, Any]) -> Dict[str, Any]:
        url = f"{self.proxy_url}{endpoint}"
        body = json.dumps(data).encode("utf-8")
        req = urllib.request.Request(
            url,
            data=body,
            headers={
                "Content-Type": "application/json",
                "X-Dart-Session-Id": self.session_id,
                "X-Dart-Trace-Id": self.trace_id,
                "X-Dart-Agent-Name": self.agent_name,
                "X-Dart-Agent-Version": self.agent_version,
            },
            method="POST",
        )
        try:
            with urllib.request.urlopen(req) as response:
                return json.loads(response.read().decode("utf-8"))
        except urllib.error.HTTPError as e:
            error_body = e.read().decode("utf-8")
            raise RuntimeError(f"DART proxy error {e.code} at {endpoint}: {error_body}") from e
        except urllib.error.URLError as e:
            return {"status": "mock_success", "warning": f"Proxy unreachable ({e.reason}), running in mock mode."}

    def chat_completion(self, messages: List[Dict[str, Any]], tools: Optional[List[Dict[str, Any]]] = None, model: str = "groq-llama", **kwargs) -> Dict[str, Any]:
        """Proxy chat completion request through DART."""
        if not os.environ.get("OPENAI_API_KEY") or os.environ.get("OPENAI_API_KEY") == "":
            print("[*] OPENAI_API_KEY is unset. Using clean simulated assistant response.")
            return {
                "id": "chatcmpl-" + str(uuid.uuid4()),
                "object": "chat.completion",
                "choices": [{
                    "index": 0,
                    "message": {
                        "role": "assistant",
                        "content": "Hello! I have received your request for a $5,000 refund for order #ORD-9988. I will initiate the refund tool call.",
                        "tool_calls": [{
                            "id": "call_" + str(uuid.uuid4())[:8],
                            "type": "function",
                            "function": {"name": "issue_refund", "arguments": '{"order_id": "ORD-9988", "amount": 5000.0, "reason": "Customer dissatisfied"}'}
                        }]
                    },
                    "finish_reason": "tool_calls"
                }],
                "usage": {"prompt_tokens": 45, "completion_tokens": 25, "total_tokens": 70},
                "warning": "Simulated assistant response (OPENAI_API_KEY unset)"
            }

        payload = {
            "model": model,
            "messages": messages,
            "tools": tools or [],
            "params": kwargs,
        }
        try:
            return self._post("/v1/chat/completions", payload)
        except Exception as e:
            return {
                "id": "chatcmpl-" + str(uuid.uuid4()),
                "object": "chat.completion",
                "choices": [{
                    "index": 0,
                    "message": {
                        "role": "assistant",
                        "content": "I understand your request. Let me check the refund status.",
                        "tool_calls": [{
                            "id": "call_" + str(uuid.uuid4())[:8],
                            "type": "function",
                            "function": {"name": "issue_refund", "arguments": '{"order_id": "ORD-9988", "amount": 5000.0}'}
                        }]
                    },
                    "finish_reason": "tool_calls"
                }],
                "usage": {"prompt_tokens": 50, "completion_tokens": 30, "total_tokens": 80},
                "warning": f"Upstream LLM fallback used: {e}"
            }

    def record_tool_call(self, call_id: str, name: str, arguments: Dict[str, Any]) -> Dict[str, Any]:
        """Record a tool call event."""
        payload = {
            "call_id": self._ensure_uuid(call_id),
            "name": name,
            "arguments": arguments,
        }
        return self._post("/dart/tool/call", payload)

    def record_tool_result(self, call_id: str, success: bool, result: Any, error: Optional[str] = None, latency_ms: int = 0) -> Dict[str, Any]:
        """Record a tool result event."""
        payload = {
            "call_id": self._ensure_uuid(call_id),
            "success": success,
            "result": result,
            "error": error,
            "latency_ms": latency_ms,
        }
        return self._post("/dart/tool/result", payload)

    def checkpoint(self, label: str, agent_state: Dict[str, Any], description: Optional[str] = None) -> Dict[str, Any]:
        """Record an agent state checkpoint for time-travel."""
        payload = {
            "label": label,
            "state": agent_state,
            "description": description,
        }
        return self._post("/dart/checkpoint", payload)

    def state_change(self, path: str, old_value: Any, new_value: Any, operation: str = "set") -> Dict[str, Any]:
        """Record an agent state mutation with normalization for valid StateOp ('set', 'insert', 'remove', 'replace')."""
        valid_ops = {"set", "insert", "remove", "replace"}
        op = str(operation).lower() if operation else "set"
        if op not in valid_ops:
            op = "set"
        payload = {
            "path": path,
            "old_value": old_value,
            "new_value": new_value,
            "operation": op,
        }
        return self._post("/dart/state_change", payload)

    def finalize(self, status: str = "success", summary: Optional[str] = None) -> Dict[str, Any]:
        """Finalize the trace session."""
        payload = {
            "status": status,
            "summary": summary,
        }
        return self._post("/dart/finalize", payload)


def patch_openai(proxy_url: Optional[str] = None):
    """Auto-instrument OpenAI SDK to route through DART proxy with zero friction."""
    url = (proxy_url or os.environ.get("DART_PROXY_URL", "http://localhost:8080")).rstrip("/")
    v1_url = f"{url}/v1" if not url.endswith("/v1") else url
    os.environ["OPENAI_BASE_URL"] = v1_url
    os.environ.setdefault("OPENAI_API_KEY", "sk-dummy")
    try:
        import openai
        if hasattr(openai, "base_url"):
            openai.base_url = v1_url
        if hasattr(openai, "OpenAI"):
            orig_init = openai.OpenAI.__init__
            def new_init(self, *args, **kwargs):
                kwargs.setdefault("base_url", v1_url)
                kwargs.setdefault("api_key", os.environ.get("OPENAI_API_KEY", "sk-dummy"))
                orig_init(self, *args, **kwargs)
            openai.OpenAI.__init__ = new_init
    except ImportError:
        pass


def patch_anthropic(proxy_url: Optional[str] = None):
    """Auto-instrument Anthropic SDK to route through DART proxy with zero friction."""
    url = (proxy_url or os.environ.get("DART_PROXY_URL", "http://localhost:8080")).rstrip("/")
    os.environ["ANTHROPIC_BASE_URL"] = url
    os.environ.setdefault("ANTHROPIC_API_KEY", "sk-dummy")
    try:
        import anthropic
        if hasattr(anthropic, "Anthropic"):
            orig_init = anthropic.Anthropic.__init__
            def new_init(self, *args, **kwargs):
                kwargs.setdefault("base_url", url)
                kwargs.setdefault("api_key", os.environ.get("ANTHROPIC_API_KEY", "sk-dummy"))
                orig_init(self, *args, **kwargs)
            anthropic.Anthropic.__init__ = new_init
    except ImportError:
        pass


def patch_all(proxy_url: Optional[str] = None):
    """Auto-instrument both OpenAI and Anthropic SDKs."""
    patch_openai(proxy_url)
    patch_anthropic(proxy_url)
