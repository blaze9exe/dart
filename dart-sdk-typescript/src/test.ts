import { DartClient } from "./index.js";
import assert from "node:assert";
import test from "node:test";

test("DartClient initialization", () => {
  const client = new DartClient({ proxyUrl: "http://localhost:8080", sessionId: "ts-test-session" });
  assert.strictEqual(client.sessionId, "ts-test-session");
});
