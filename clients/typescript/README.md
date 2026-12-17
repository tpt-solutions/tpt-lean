# TypeScript client

`tpt-lean-api.ts` is generated from the server's JSON schemas (`crates/tpt-lean-server/schemas`)
by `scripts/gen-ts-client.py`. It holds one parameter type and one result type per method, a
`Methods` map from method name to those types, and `TptLeanClient`, which posts JSON-RPC to
`/v1/rpc` (see [docs/server-api.md](../../docs/server-api.md)).

```ts
import { TptLeanClient } from "./tpt-lean-api.ts";

const client = new TptLeanClient("http://127.0.0.1:7373/v1/rpc");
const { items } = await client.call("search.query", { query: "add_comm", limit: 5 });
```

Regenerate after changing a schema: `python scripts/gen-ts-client.py`. CI runs `--check`.

The runtime test runs under Node 22 without a compiler:
`node --experimental-strip-types clients/typescript/client.test.ts`. The types were also checked
with `tsc --strict` (TypeScript 5), but no `tsconfig` or npm package is provided; publishing the
client is a separate decision.
