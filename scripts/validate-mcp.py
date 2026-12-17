#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Check the MCP stdio server's replies against the official MCP JSON schema.

Starts `tpt-lean mcp stdio --project DIR`, sends initialize, tools/list, two tool calls that need
no Lean (`tpt_lean_format_text`, `tpt_lean_index_status`) and one unknown method, then validates
every reply: the JSON-RPC envelope, and the `result` against the schema type for its request
(`InitializeResult`, `ListToolsResult`, `CallToolResult`). The schema is downloaded on first use
into a cache directory and is not vendored here (its license is changing from MIT to Apache-2.0).
Requires the `jsonschema` package.

usage: validate-mcp.py --exe PATH/TO/tpt-lean --project DIR [--schema PATH_OR_URL]
"""
import argparse
import json
import os
import subprocess
import sys
import urllib.request

SCHEMA_URL = (
    "https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/"
    "schema/2025-06-18/schema.json"
)
PROTOCOL_VERSION = "2025-06-18"


def load_schema(source):
    if source.startswith(("http://", "https://")):
        cache_dir = os.path.join(
            os.environ.get("TMPDIR") or os.environ.get("TEMP") or "/tmp", "tpt-lean-mcp-schema"
        )
        os.makedirs(cache_dir, exist_ok=True)
        cached = os.path.join(cache_dir, "mcp-2025-06-18-schema.json")
        if not os.path.exists(cached):
            with urllib.request.urlopen(source, timeout=60) as response:
                data = response.read()
            with open(cached, "wb") as f:
                f.write(data)
        source = cached
    with open(source, encoding="utf-8") as f:
        return json.load(f)


def requests_to_send():
    return [
        {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {"name": "validate-mcp", "version": "0"},
        }},
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
        {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {
            "name": "tpt_lean_format_text",
            "arguments": {"text": "def x := 1   \n"},
        }},
        {"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {
            "name": "tpt_lean_index_status",
            "arguments": {},
        }},
        {"jsonrpc": "2.0", "id": 5, "method": "no/such/method"},
    ]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", required=True)
    parser.add_argument("--project", required=True)
    parser.add_argument("--schema", default=SCHEMA_URL)
    args = parser.parse_args()

    import jsonschema

    schema = load_schema(args.schema)

    def validator_for(name):
        # A copy of the schema whose root is the named definition, so `$ref`s still resolve.
        root = dict(schema)
        root["$ref"] = f"#/definitions/{name}"
        return jsonschema.Draft7Validator(root)

    payload = "".join(json.dumps(m) + "\n" for m in requests_to_send())
    proc = subprocess.run(
        [args.exe, "mcp", "stdio", "--project", args.project],
        input=payload.encode("utf-8"),
        capture_output=True,
        timeout=120,
    )
    replies = {}
    for line in proc.stdout.decode("utf-8").splitlines():
        if line.strip():
            message = json.loads(line)
            replies[message.get("id")] = message

    expected_result = {1: "InitializeResult", 2: "ListToolsResult", 3: "CallToolResult", 4: "CallToolResult"}
    failures = []
    for request_id in [1, 2, 3, 4, 5]:
        reply = replies.get(request_id)
        if reply is None:
            failures.append(f"id {request_id}: no reply")
            continue
        # The schema's error reply is `JSONRPCError`; a success reply is `JSONRPCResponse`.
        envelope = "JSONRPCError" if "error" in reply else "JSONRPCResponse"
        for error in validator_for(envelope).iter_errors(reply):
            failures.append(f"id {request_id} envelope: {error.message}")
        if request_id in expected_result and "result" in reply:
            for error in validator_for(expected_result[request_id]).iter_errors(reply["result"]):
                location = "/".join(str(p) for p in error.path) or "(root)"
                failures.append(f"id {request_id} {expected_result[request_id]} at {location}: {error.message}")
        if request_id == 5 and "error" not in reply:
            failures.append("id 5: an unknown method must get an error reply")

    if failures:
        for f in failures[:20]:
            print(f, file=sys.stderr)
        print(f"{len(failures)} problem(s)", file=sys.stderr)
        return 1
    print(f"valid MCP {PROTOCOL_VERSION} replies for {len(replies)} request(s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
