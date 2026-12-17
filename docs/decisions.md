# Decisions

Open questions from `todo.md` that need a maintainer decision, or that were decided not to be
built yet. Each entry says what was found, what is recommended, and what would change the answer.
A recommendation is not a decision: nothing here is implemented unless it says so.

## Decided: do not implement now

### Native `.olean` / `.ilean` reader
- **Status:** deferred. No reader is built.
- **Why:** the `.olean` format is internal to each Lean release and is not documented for
  external readers. The Lean sidecar (`lean/tpt-lean-sidecar`) gives declarations, types, goals
  and docstrings through Lean's own API, which is stable across the two tested releases.
- **Revisit when:** Lean publishes a stable reader, or the sidecar cannot give a needed fact.

### Compile-time estimate for imports
- **Status:** done in a narrower form. `imports --cost --timed` measures each direct import
  with one `lean` run. There is no model that predicts compile time without running Lean.

## Needs a maintainer decision

### Windows job objects and LSP memory cap (todo: process limits)
- **Decision:** option (a), the recommendation. The sampling watchdog stays; no job objects and no `unsafe`.
- **Found:** Windows process limits need job objects, which need `unsafe` FFI. The workspace sets
  `unsafe_code = "forbid"`.
- **Options:** (a) keep the policy and keep the sampling watchdog (current behaviour); (b) allow
  `unsafe` in one small module with `#[allow(unsafe_code)]` and a review, for hard memory caps.
- **Recommendation:** (a) until a user reports a runaway Lean process. The watchdog already kills
  the process tree on timeout and memory overrun, just later.

### Cache-hit build under 200 ms
- **Decision:** option (a), the recommendation. Lake still runs on a hit, so the 200 ms target is not met by design.
- **Found:** a cache hit still runs Lake (about 1.1 s here). Skipping Lake on a hit would mean
  trusting the cache key over Lake's own dependency tracking.
- **Options:** (a) keep Lake as the authority and accept the time; (b) skip Lake when the key
  matches and Lake's build directory is unchanged.
- **Recommendation:** (a). The project's rule is that Lean stays the source of truth.

### Cached diagnostics and goals in the index
- **Decision:** key the cache on the import closure, the recommendation, when it is wired into `check`. It is not wired, so the cache is not used yet.
- **Found:** the index stores diagnostics per file hash, but a file's hash does not cover its
  imports, so a cached diagnostic can be stale after an imported file changes.
- **Options:** key the cache on the import closure (as the build cache does), or leave it unused.
- **Recommendation:** key on the import closure before wiring it into `check`.

### Publishing and packaging
- **Items:** publish crates to crates.io; prebuilt binaries on GitHub Releases; winget, Homebrew
  and Scoop submission; publish the npm WASM package; publish the VS Code extension.
- **Needs:** account owners and a release date. The first tag (`v0.1.0`) is the precondition for
  all of them and is deferred by the maintainer.
- **Blocked in this environment:** marketplace, crates.io and npm accounts.

### Repair goal comparison
- **Decision:** not built. A candidate replaces a `sorry`/`admit` inside a proof body. Lean accepts
  it only when it reports no new errors and the file has fewer holes, which already says the goal
  was closed. Comparing goals would add a sidecar run per candidate and no new verdict.

### Docgen input from LSP symbols
- **Decision:** not built. The index holds the same symbols (`docgen --from-index`). An LSP source
  would need a live server per file for no new facts.

### Validating MCP messages against the official schema
- **Status:** the check runs without vendoring: `scripts/validate-mcp.py` downloads the official schema on first use, the same way `validate-sarif.py` does for SARIF, and validates the stdio replies (passes on this machine). Vendoring it into the tests would still need the maintainer to choose a license (MIT or Apache-2.0); the recommendation was to vendor under whichever the maintainer picks, and that is not done.
- **Found:** the official MCP schema (`schema/2025-06-18/schema.json` in modelcontextprotocol/modelcontextprotocol) is reachable. Its LICENSE says the project is moving from MIT to Apache-2.0, and new contributions are Apache-2.0. Other MCP-related files may still be MIT.
- **Options:** (a) vendor the schema under `crates/tpt-lean-mcp/tests/` with its LICENSE and a NOTICE line, then validate in tests with a validator crate (`jsonschema` is MIT, so it passes `deny.toml`); (b) validate against a schema file fetched only in a manual check, not in the test suite.
- **Recommendation:** (a), vendoring the 2025-06-18 version under whichever of MIT or Apache-2.0 the maintainer picks. The schema is data, not code, but the choice of license is yours to make.

### Which client languages to generate
- **Done:** TypeScript (`clients/typescript`, generated from the schemas, type-checked with
  `tsc --strict`, runtime-tested with Node 22).
- **Decide:** whether to generate Python or Go clients. Each needs a generator and a test.

### Mathlib-derived prebuilt indexes and attribution
- **Status:** deferred. Shipping any index built from Mathlib needs a review of Mathlib's
  attribution requirements. No such index is shipped.

## Verified environment limits

- **CI on GitHub:** run 49946054637 on master (`3a39f90`) passed all nine jobs, including Windows,
  Linux and macOS builds and tests, both Lean integration jobs, and the cargo-deny gate.
- **Go with cgo:** passes with MinGW gcc from msys64 (see `docs/ffi.md` for the path workarounds). The
  Go tests without cgo pass; the C harness builds with clang and passes.
- **Linux and macOS shared library:** Windows and Linux are verified (Linux in a Docker container with
  gcc). macOS is not verified here.
