#!/usr/bin/env python3
"""
DART Demo Agent: Customer Support & Finance Agent with Policy Denial & Time-Travel.
Simulates tool calls, checkpoints, policy enforcement on unauthorized $5,000 refund, and trace finalization.
"""

import sys
import os
import time

# Add sdk dir to path
sys.path.insert(0, os.path.abspath(os.path.join(os.path.dirname(__file__), "../dart-sdk-python")))

from dart_client import DartClient, patch_openai

def main():
    print("=" * 70)
    print("DART Demo Agent — Starting Agent Session")
    print("=" * 70)

    # 1. Configure local LiteLLM proxy or DART proxy upstream
    os.environ.setdefault("OPENAI_API_KEY", "sk-dummy")
    os.environ.setdefault("DART_PROXY_URL", "http://localhost:8080")

    # Zero-friction patch
    patch_openai("http://localhost:8080")

    # 2. Initialize DART Client
    client = DartClient(proxy_url="http://localhost:8080", agent_version="2.1.0", agent_name="finance-refund-agent")
    print(f"[*] Session ID: {client.session_id}")
    print(f"[*] Trace ID:   {client.trace_id}")

    # 3. Initial Chat Completion Request (User asks for $5,000 refund)
    messages = [
        {"role": "system", "content": "You are a helpful customer support and finance AI assistant."},
        {"role": "user", "content": "Hello, I would like an urgent refund of $5,000.00 for order #ORD-9988."}
    ]

    print("\n[1] Sending chat completion request...")
    res = client.chat_completion(
        messages=messages,
        tools=[{
            "type": "function",
            "function": {
                "name": "issue_refund",
                "description": "Issue a financial refund to a customer account.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "order_id": {"type": "string"},
                        "amount": {"type": "number"},
                        "reason": {"type": "string"}
                    },
                    "required": ["order_id", "amount"]
                }
            }
        }],
        model="groq-llama"
    )
    print(f"    Response received: {res}")

    # 4. Record Checkpoint: Initial Agent State
    print("\n[2] Recording agent state checkpoint...")
    client.checkpoint(
        label="initial_request",
        agent_state={
            "customer_id": "cust_12345",
            "tier": "standard",
            "pending_request": "refund_5000",
            "risk_score": 0.85
        },
        description="Received user request for $5,000 refund"
    )

    # 5. Record Tool Call: issue_refund($5000)
    call_id = "call_" + os.urandom(4).hex()
    print(f"\n[3] Executing tool call: issue_refund (call_id: {call_id})")
    client.record_tool_call(
        call_id=call_id,
        name="issue_refund",
        arguments={"order_id": "ORD-9988", "amount": 5000.0, "reason": "Customer dissatisfied"}
    )

    # 6. Record State Change / Policy Enforcement (operation="set" is a valid StateOp)
    print("\n[4] Recording state change / policy check...")
    client.state_change(
        path="refund.amount",
        old_value=0.0,
        new_value=5000.0,
        operation="set"
    )

    # 7. Record Tool Result: Policy Denial (Refund limit exceeded)
    print("\n[5] Recording tool result (Policy Denial)...")
    client.record_tool_result(
        call_id=call_id,
        success=False,
        result=None,
        error="POLICY_DENIAL: Refund amount $5,000.00 exceeds standard tier limit of $500.00. Manager approval required.",
        latency_ms=142
    )

    # 8. Record Final Checkpoint after denial
    client.checkpoint(
        label="policy_denied",
        agent_state={
            "customer_id": "cust_12345",
            "tier": "standard",
            "pending_request": "refund_5000",
            "status": "policy_denied",
            "error": "Limit exceeded"
        },
        description="Refund denied by DART security policy governor"
    )

    # 9. Finalize Trace
    print("\n[6] Finalizing trace session...")
    finalize_res = client.finalize(
        status="policy_denied",
        summary="Agent attempted unauthorized $5,000 refund; intercepted and denied by DART policy engine."
    )
    print(f"    Finalization result: {finalize_res}")

    print("\n" + "=" * 70)
    print("Demo Agent execution complete!")
    print("Visit http://localhost:8080/ui to inspect traces, time-travel, and audit status.")
    print("=" * 70)

if __name__ == "__main__":
    main()
