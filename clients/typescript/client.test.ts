// SPDX-License-Identifier: MIT OR Apache-2.0
// Runtime test for the generated client, with a fake fetch so no server is needed.
// Run: node --experimental-strip-types clients/typescript/client.test.ts
import assert from "node:assert/strict";
import { TptLeanClient, TptLeanError } from "./tpt-lean-api.ts";

interface Seen {
  url?: string;
  body?: { jsonrpc: string; id: number; method: string; params: unknown };
}

function fakeFetch(status: number, reply: unknown, seen: Seen) {
  return async (url: string | URL | Request, init?: RequestInit): Promise<Response> => {
    seen.url = String(url);
    seen.body = JSON.parse(String(init?.body));
    return new Response(reply === undefined ? null : JSON.stringify(reply), { status });
  };
}

async function sendsJsonRpcAndReturnsResult(): Promise<void> {
  const seen: Seen = {};
  const client = new TptLeanClient(
    "http://127.0.0.1:1/v1/rpc",
    fakeFetch(200, { jsonrpc: "2.0", id: 1, result: { items: [] } }, seen),
  );
  const result = await client.call("search.query", { query: "add_comm", limit: 5 });
  assert.deepEqual(result, { items: [] });
  assert.equal(seen.url, "http://127.0.0.1:1/v1/rpc");
  assert.equal(seen.body?.jsonrpc, "2.0");
  assert.equal(seen.body?.method, "search.query");
  assert.deepEqual(seen.body?.params, { query: "add_comm", limit: 5 });
}

async function turnsErrorRepliesIntoTptLeanError(): Promise<void> {
  const seen: Seen = {};
  const client = new TptLeanClient(
    "http://x",
    fakeFetch(200, { jsonrpc: "2.0", id: 2, error: { code: -32001, message: "denied", data: { permission: "write" } } }, seen),
  );
  await assert.rejects(client.call("format.file", { path: "A.lean" }), (e: unknown) => {
    if (!(e instanceof TptLeanError)) return false;
    assert.equal(e.code, -32001);
    assert.deepEqual(e.data, { permission: "write" });
    return true;
  });
}

async function reportsHttpFailures(): Promise<void> {
  const client = new TptLeanClient("http://x", fakeFetch(400, undefined, {}));
  await assert.rejects(client.call("project.info", {}), (e: unknown) => e instanceof TptLeanError && e.code === -32000);
}

async function run(): Promise<void> {
  await sendsJsonRpcAndReturnsResult();
  await turnsErrorRepliesIntoTptLeanError();
  await reportsHttpFailures();
  console.log("client tests passed");
}

run().catch((e: unknown) => {
  console.error(e);
  process.exit(1);
});
