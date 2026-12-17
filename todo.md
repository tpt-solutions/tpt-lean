# tpt-lean — Project Todo

Owner: TPT Solutions · License: MIT OR Apache-2.0 · Language: Rust
Core rule: Lean remains the trusted proof checker. tpt-lean accelerates the workflow around Lean.
Second rule: every advanced feature has a simple JSON output mode.

## Decisions (locked)
- [x] Project license: `MIT OR Apache-2.0` (spec said MIT only; changed)
- [x] Copyright holder: TPT Solutions
- [x] Allowed dependency licenses: MIT, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unlicense, CC0-1.0, Unicode-3.0
- [x] Rejected: Apache-2.0-only, GPL, LGPL, AGPL, MPL, proprietary, unknown/custom
- [x] Platforms: Windows, Linux, macOS equally
- [x] MCP hand-written over serde_json (no `rmcp` unless its license is verified)
- [x] CI: GitHub Actions
- [x] Lean test targets: current stable + previous stable (nightly optional)
- [x] Lean sidecar in scope (Phase 2)
- [x] No prebuilt Mathlib indexes shipped; users index locally

---

## Phase 0 — Repository foundation
Crates: `tpt-lean-core`, `tpt-lean-cli`

### Repo and licensing
- [x] Initialize git repo, `.gitignore`, `.gitattributes` (line endings for Windows) (repo existed; .gitattributes added)
- [x] Cargo workspace `Cargo.toml` (shared package metadata, edition, MSRV, `license = "MIT OR Apache-2.0"`, authors/owner TPT Solutions)
- [x] `LICENSE-MIT` (copyright TPT Solutions)
- [x] `LICENSE-APACHE` (Apache-2.0 text, copyright TPT Solutions) (NOTICE file added)
- [x] SPDX header convention (`SPDX-License-Identifier: MIT OR Apache-2.0`) and check (scripts/check-spdx.sh)
- [x] `README.md` (identity, license section, contribution = dual-licensed inbound)
- [x] `CONTRIBUTING.md` (issues-only; `SECURITY.md` removed)
- [x] `rust-toolchain.toml`, `rustfmt.toml`, clippy config

### Dependency policy
- [x] `deny.toml` (allow list above, `confidence-threshold = 0.95`, bans, sources)
- [x] Verify cargo-deny accepts `MIT OR Apache-2.0` crates and rejects an Apache-only test crate
- [x] `cargo deny check licenses` / `bans` / `advisories` locally
- [x] `cargo audit` locally
- [x] Script to generate dependency license report (used per release) (scripts/license-report.sh)
- [x] Document dependency policy (`docs/dependencies.md`)

### CI
- [x] GitHub Actions: build + test on Windows, Linux, macOS (workflow written, not yet run remotely)
- [x] CI: `cargo fmt --check`, `cargo clippy -D warnings`
- [x] CI: cargo-deny (licenses, bans) and cargo-audit
- [x] CI: cache cargo registry/target
- [x] CI: dependency license report artifact

### tpt-lean-core
- [x] Error types and stable error codes
- [x] Config model + loading (`tpt-lean.toml`: project, build, index, server, security)
- [x] Config precedence (defaults, project, `.tpt-lean/config.toml`, env, CLI flags)
- [x] Project discovery (find `lakefile.lean` / `lakefile.toml` / `tpt-lean.toml`)
- [x] Toolchain detection (`lean`, `lake`, `elan`, `lean-toolchain`)
- [x] Path normalization (Windows/Unix, case, UNC, `\\?\`)
- [x] File identity and hashing (pick MIT-compatible hash crate, e.g. blake3 — check license) (SHA-256; BLAKE3 not used)
- [x] Cache key types
- [x] Process execution policy types (timeout, memory limit, cancellation token, output limit, env sanitization)
- [x] Logging/tracing integration
- [x] JSON schema types and schema conventions (versioned, stable field names)
- [x] Data directory layout: `.tpt-lean/` (config, index.sqlite, logs, profiles, runs, tmp)
- [x] Global cache dir per OS (XDG / `~/Library/Caches` / `%LOCALAPPDATA%`)

### tpt-lean-cli
- [x] CLI shell with subcommand skeleton (all commands from spec section 15 stubbed) (unknown commands return not_implemented)
- [x] Global flags: `--json`, `--ndjson`, `--project`, `--verbose`, `--quiet`
- [x] Binary names `tpt-lean` and alias `tlean`
- [x] Exit code conventions
- [x] Human vs JSON output abstraction
- [x] Unit tests for config loading, path normalization, cache keys

---

## Phase 1 — Immediate useful tools
Crates: `tpt-lean-syntax`, `tpt-lean-index`, `tpt-lean-search`, `tpt-lean-fmt`

### tpt-lean-syntax
- [x] Tokenizer (keywords, identifiers with namespaces/guillemets, numbers, strings, unicode ops, comments incl. nested `/- -/` and doc comments)
- [x] Source spans / `TextRange`, line/column mapping (UTF-8 and UTF-16 for LSP)
- [x] Lossless CST (`SyntaxNode`, `SyntaxElement`, `Token`) (shallow: items, not a full grammar)
- [x] Comment and whitespace preservation (round-trip test: parse → print == input)
- [x] Indentation tracking
- [x] Import extraction
- [x] Declaration boundary detection (theorem, def, lemma, instance, structure, inductive, class, abbrev, namespace, section, etc.)
- [x] Tactic block detection (`by`, `·`, `case`/`next`, with nesting depth)
- [x] Lightweight symbol extraction (name, kind, namespace, range, docstring)
- [x] Error recovery and "uncertain" markers (needed by formatter safety)
- [x] Fuzz/property tests (no panics, round-trip) (deterministic pseudo-random round-trip test, not cargo-fuzz)
- [x] Golden tests: `input.lean`, `expected_symbols.json` (txt format, not json)

### tpt-lean-index
- [x] SQLite integration (choose crate, verify license, bundled SQLite)
- [x] Schema + migrations: projects, files, symbols, docstrings, imports, dependencies, diagnostics, build_runs, profile_runs, cache_entries (schema v2: adds module_sources and declarations; docstrings live in symbols and declarations, dependencies are import edges)
- [x] FTS5 setup for name/docstring search
- [x] Fast file scan (respect ignore rules, `.lake` handling) (skips .lake/build/target; honours `.gitignore` files in the root and subdirectories; `tpt-lean-index::ignore`)
- [x] Syntax-level indexing using `tpt-lean-syntax`
- [x] Import graph / dependency edges
- [x] Incremental invalidation by file hash and import graph (sidecar data is dropped when a module's source or import closure changes)
- [x] Mathlib/dependency indexing from local `.lake/packages` (no redistribution)
- [x] Index health check API (used by doctor)
- [x] Schema version + upgrade path (stepwise migrations, each in a transaction; newer databases refused)
- [x] `tpt-lean index scan` / `refresh` / `status`
- [x] Concurrency model (readers while writer refreshes; WAL)
- [x] Hooks for semantic enrichment (filled in Phase 2: `store_declarations` takes sidecar output)

### tpt-lean-search
- [x] Name search (exact, prefix, namespace-aware)
- [x] Docstring search (FTS5)
- [x] `--namespace` filter and `--near` mode
- [x] Ranking factors (exact name, namespace, docstring, kind, package, imported modules first via `search --from`, recency and dependency distance, weights in `[search]`). Done in Phase 10; this line was stale.
- [x] Output: table, JSON, NDJSON
- [x] `tpt-lean search` CLI wiring
- [x] Benchmarks vs targets (warm p50 < 10 ms, p95 < 50 ms) (measured: p50 0.99 ms, p95 4.0 ms over 300 queries on 5,000 symbols, in-memory index, release; `crates/tpt-lean-search/tests/bench.rs`, run with `--ignored`)
- [x] Type-shaped search placeholder (completed in Phase 2) (see `search --type` below)

### tpt-lean-fmt
- [x] Trailing whitespace and final newline normalization
- [x] Indentation normalization (tabs refused; by-block body re-indented)
- [x] Simple tactic block alignment
- [x] Import formatting (sort/dedupe, conservative)
- [x] Spacing around common tokens (limited set of operators)
- [x] Comments preserved exactly
- [x] Refuse to write if syntax tree invalid or uncertain
- [x] Idempotency tests (fmt(fmt(x)) == fmt(x))
- [x] `tpt-lean fmt`, `fmt --check`, `fmt <file>`, `fmt --diff`
- [x] `fmt --verify` (done in Phase 2: formatted text is written only if Lean reports no new errors)
- [x] Golden tests: `input.lean` → `expected_formatted.lean`
- [x] Benchmark: 5,000-line file < 100 ms (measured: 6,255 lines, median 76 ms over 10 release runs; `crates/tpt-lean-fmt/tests/bench.rs`; the margin is small)

### doctor (initial)
- [x] `tpt-lean doctor`: Lean, Lake, toolchain compat, project config, dependency cache, Mathlib availability, write permissions, SQLite index health (partial: toolchain pin shown but no compatibility check; Mathlib presence only)
- [x] Doctor suggestions (e.g. `cache prune`)
- [x] Doctor JSON output
- [x] Server socket health (stub until Phase 3)

---

## Phase 2 — Lean semantic adapter
Crate: `tpt-lean-adapter`

### Level 1 — CLI integration
- [x] `lean --version`, `lake --version`, `lake env printenv`
- [x] Controlled `lake build` (typed options only)
- [x] Controlled `lean` invocation (typed options only)
- [x] Output parsing into structured diagnostics (severity, file, line, col, message)
- [x] Process runner enforcing timeout, memory limit (where supported), cancellation, output size limit, env sanitization (memory limit by sampling watchdog over the process tree; timeout/cancel kill the whole tree)
- [ ] Windows process handling (job objects for kill/limit) and POSIX equivalents. Decided (`docs/decisions.md`): keep the sampling watchdog and the workspace's `unsafe` ban; job objects are not built.
- [x] No arbitrary shell execution anywhere (test for it)

### Level 2 — LSP integration
- [x] JSON-RPC LSP client over stdio to `lake serve` / `lean --server`
- [x] Document sync, diagnostics
- [x] Goals query (`$/lean/plainGoal`, `plainTermGoal`)
- [x] Document / workspace symbols (answered by the LSP proxy: `textDocument/documentSymbol` from syntax, `workspace/symbol` from the index)
- [x] Request cancellation, restarts, crash recovery
- [x] Version compatibility handling across Lean versions. Tested set is 4.35.0 and 4.36.0 (CI `lean-integration`); `doctor` and `explain` warn on any other version, and features are not blocked. Phase 11 added the project-directory probe.

### Level 3 — Lean sidecar
- [x] Small Lean package emitting structured JSON (symbols, types, goals) using Lean APIs (`lean/tpt-lean-sidecar` emits declarations with kind, pretty type and docstring, and goals at a position (`tpt_sidecar goals FILE LINE COL`, schema v1; `goals FILE:LINE:COL --sidecar`); tested against Lean 4.36.0 on expected goal text; not yet compared side by side with the language server's `plainGoal` output)
- [x] Sidecar licensed MIT OR Apache-2.0 like the rest (SPDX headers in each file)
- [x] Sidecar build/versioning against current + previous stable Lean (`lake -R build -K buildDirName=.lake/build-v4.35.0` under `ELAN_TOOLCHAIN=leanprover/lean4:v4.35.0`; tests pick the binary for the active version; docstring whitespace normalised across versions)
- [x] Semantic enrichment into index (declaration types, docstrings; via `tpt-lean index sidecar`)

### Level 4 — Native artifact reader
- [x] Deferred: evaluate `.olean`/`.ilean` stability; decision recorded in `docs/decisions.md`: do not implement now.

### Commands
- [x] `tpt-lean check` (file and project)
- [x] `tpt-lean goals <file>:<line>:<col>`
- [x] `tpt-lean explain <file>:<line>:<col>` and `--last-error` (JSON schema per spec 8.3)
- [x] `tpt-lean context-pack <file>:<line>:<col> [--json] [--max-tokens]`
- [x] Context pack content: snippet, goal, hypotheses, diagnostics, imported symbols, nearby defs, relevant lemmas, recent build errors, project constraints (all in the JSON pack; the human output shows snippet, goal and diagnostics)
- [x] Token budgeting for context pack (`--max-tokens`, with a `truncated` flag)
- [x] Type-shaped search (`--type`): declarations whose sidecar type contains every identifier of the pattern as a whole token; verified end to end with Lean 4.36.0 (goal-based search `--goal-at` is also done)
- [x] `fmt --verify`
- [ ] Cached diagnostics / safe cached goals in index. Decided (`docs/decisions.md`): key on the import closure before wiring into `check`. Not wired, so nothing uses the cache yet.
- [x] Integration tests against current + previous stable Lean (v4.36.0 and v4.35.0: the full suite passes on both locally; CI job `lean-integration` runs both, not verified on GitHub)
- [x] Context pack perf target (p50 < 100 ms, p95 < 500 ms excl. elaboration): through the server's warm session, p50 1 ms for repeated text and p50 231 ms / p95 234 ms after an edit (10 edits). The first call starts Lean and took 4.7-6.0 s; the CLI starts Lean on every call (7-9 s). Measured by `crates/tpt-lean-server/tests/bench.rs`.

---

## Phase 3 — FFI and API foundation
Crates: `tpt-lean-ffi`, `tpt-lean-server`

### tpt-lean-ffi
- [x] Crate setup (`cdylib` + `staticlib`)
- [x] Hand-written C header `tpt_lean.h` as ABI contract
- [x] `tptl_abi_version()` (separate from crate version)
- [x] Context new/free, `tptl_last_error`
- [x] Project discovery
- [x] Index open/free
- [x] Search query + results free + results to JSON
- [x] Syntax parse
- [x] `tptl_format_text` + `tptl_string_free`
- [x] Diagnostic parsing
- [x] Cache query
- [x] Stable error codes (`TptlStatus`)
- [x] No panic unwinding across boundary (`catch_unwind` on every export)
- [x] No Rust types across boundary; explicit lengths; explicit ownership. Audited. Types are C-only (`tpt_lean.h`); ownership is explicit (every returned string is freed with `tptl_string_free`, handles with their `*_free`). The audit found that the NUL-terminated source inputs silently cut the source at an embedded NUL. Fixed by additive `tptl_format_text_n` and `tptl_syntax_parse_n`, which take a length and reject NUL bytes (tests in `tests/abi.rs` and the C harness).
- [x] Document thread safety per handle type
- [x] Tests: C harness, Python ctypes, Go cgo. C harness passes (clang against the MSVC import library); Python ctypes and Go without cgo pass; Go cgo passes with MinGW gcc (`crates/tpt-lean-ffi/tests/go/cgo`, run from the DLL folder; see `docs/ffi.md`).
- [x] FFI tests: memory frees, invalid args, error handling, ABI version, concurrent reads (`tests/abi.rs`, `tests/ffi/test_ffi.py`, `tests/c/harness.c`; C harness not run in this environment, no compiler found)
- [ ] Windows/Linux/macOS build of shared lib. Windows verified locally (`cargo build -p tpt-lean-ffi`). Linux verified in a Docker container (`rust:1-bookworm`): the `.so` builds with the C ABI exported, the FFI crate tests pass, and the C harness passes with gcc. macOS is not verified: the `.dylib` build and the harness have not been run on macOS.
- [ ] Later (tracked, not MVP): build orchestration, profiling, goals, async callbacks, event streams
- [ ] Optional: header generation (not a blocker)

### tpt-lean-server
- [x] JSON-RPC 2.0 core (shared crate/module reused by MCP)
- [x] Transports: Unix domain socket (Linux/macOS, owner-only file), named pipe (Windows, default there; `crates/tpt-lean-pipe`), and localhost TCP (every platform, `--port`)
- [x] Optional localhost HTTP: `POST /v1/rpc` (`server start --http PORT`; loopback Host check; one request per connection)
- [x] Remote access disabled by default
- [x] Methods: `project.info`, `project.doctor`
- [x] Methods: `search.query`, `search.symbol`, `search.goal` (goal search returns index lemma candidates for the goal target; the CLI `--goal-at` flag is not wired)
- [x] Methods: `index.status`, `index.refresh`
- [x] Methods: `format.text`, `format.file`
- [x] Methods: `check.file`, `check.project` (`check.project` returns the CI report; no multi-file check beyond the project build)
- [x] Methods: `goals.at`, `diagnostics.get`, `diagnostics.explain`
- [x] Methods: `imports.suggest`, `imports.unused` (wired in Phase 7)
- [x] Methods: `context.pack`
- [x] Methods: `build.run/cancel/status`, `profile.run/get` (wired in Phases 5–6; all five done; builds run one at a time and are kept in memory per server process)
- [x] Streaming: `GET /v1/events` (SSE) and `build.subscribe` (JSON-RPC notifications) for build events; notifications for other methods are not implemented
- [x] API request/response JSON schemas
- [x] Permission enforcement per request (read/write/build/profile; the network class is not used because tpt-lean makes no network requests of its own; `server/permission.rs`, MCP `permission.rs`)
- [x] Path safety checks on every path param
- [x] `tpt-lean server start|stop|status`
- [x] Persistent daemon behavior (warm index/LSP, idle shutdown): the server keeps one Lean session per project for context.pack and explain, stops it after 10 minutes idle or on shutdown, and reuses it while the text is unchanged. The index is opened per request, which is cheap.
- [x] Schema-based request/response tests, permission tests

---

## Phase 4 — MCP server
Crate: `tpt-lean-mcp` (hand-written over serde_json)

- [x] MCP protocol implementation (initialize, capabilities, tools/list, tools/call, resources, prompts, cancellation, progress; server/discover and the per-request version of the newest revision; tasks, subscriptions, logging, sampling, elicitation and completion are not implemented, see docs/mcp.md)
- [x] Verify target MCP protocol version(s) (checked against the official schemas: 2026-07-28 is the latest and needs no initialize; 2025-11-25 is the default when a client names no version; 2025-06-18, 2025-03-26 and 2024-11-05 are also spoken)
- [x] stdio transport (first)
- [x] `tpt-lean mcp stdio`
- [x] Tool `tpt_lean_search`
- [x] Tool `tpt_lean_context_pack`
- [x] Tool `tpt_lean_goals_at`
- [x] Tool `tpt_lean_check_file`
- [x] Tool `tpt_lean_format_text`
- [x] Tool `tpt_lean_explain_diagnostic`
- [x] Tool `tpt_lean_format_file` (write permission)
- [x] Tool `tpt_lean_build_project` (build permission)
- [x] Tool `tpt_lean_profile_file` (profile permission: needs allow_build and allow_profile)
- [x] Tool `tpt_lean_imports_suggest`
- [x] Tool `tpt_lean_index_status`
- [x] Tool input/output JSON schemas
- [x] Resources: project info, diagnostics, index status, file symbols, file syntax (`ast`), goals at a position, build log, stored profiles
- [x] Optional prompts: explain_lean_error, find_lemma_for_goal, reduce_proof_timeout, suggest_imports, summarize_proof_state
- [x] Local HTTP/SSE transport
- [x] Permission model (default read-only, explicit write/build/profile)
- [x] Tests: schema validation, permission enforcement, streaming cancellation, timeouts. Timeout test added (`check_file_reports_a_timeout_instead_of_a_result`). Schema validation against the official MCP 2025-06-18 schema: `scripts/validate-mcp.py` downloads it on first use (not vendored, so the license question stays open) and checks the stdio replies; not run in CI.
- [x] Client setup docs (Claude Code, Claude Desktop, other MCP clients) (`docs/mcp.md`; Desktop config not yet tested)

---

## Phase 5 — Build/cache acceleration
Crate: `tpt-lean-build`

- [x] Project understanding (module graph from imports)
- [x] Safe Lake invocation via adapter
- [x] Parallel orchestration where possible (Lake's in-process scheduler runs independent modules concurrently; `build --plan` shows the import waves; running waves as separate Lake processes was measured to be slower, so it is not done; see docs/build.md)
- [x] Cache key: lean version, package versions, lakefile hash, lock hash, source hash, import hashes, flags, env vars, target triple
- [x] Cache layers: memory, local disk, optional shared team cache (`TPT_LEAN_SHARED_CACHE`), CI cache (`cache export` / `cache import`); a remote service is not implemented
- [x] Build event stream (`file_started`, `file_finished`, etc.) as structured events
- [x] `tpt-lean build` (human progress)
- [x] `tpt-lean build --json`
- [x] `tpt-lean build --watch` (polling watcher with no file-watcher crate, so no new license to check)
- [x] `tpt-lean build --explain-slow`
- [x] `tpt-lean clean`
- [x] `tpt-lean cache status`
- [x] `tpt-lean cache prune`
- [ ] Cache-hit overhead < 200 ms (tpt-lean's own key work is about 1 ms; Lake itself takes about 1.1 s to do nothing here). Decided (`docs/decisions.md`): Lake still runs on a hit, so this target is not met by design. A separate note: a full build through tpt-lean is about 2.5 times slower than `lake build` from a shell (see CHANGELOG, Known); the mechanism is not yet known.
- [ ] Better logs and diagnostics
- [x] Wire `build.*` into server and MCP (server `build.run`/`build.cancel`/`build.status`; MCP `tpt_lean_build_project`)
- [x] Tests for cache correctness/invalidation
- [ ] Later: deeper build graph support (tracked, not initial)

---

## Phase 6 — Profiling, LSP proxy, docgen
Crates: `tpt-lean-profile`, `tpt-lean-lsp`, `tpt-lean-docgen`

### tpt-lean-profile
- [x] Per-file timing
- [x] Per-declaration timing
- [x] Tactic timing where available
- [x] Memory usage tracking (peak resident size of the Lean process tree, sampled every 100 ms; not per declaration)
- [x] Build-step timing, cache hit/miss reports (`profile --build`, `build --report`; Phase 10).
- [x] Slow import detection (`profile --imports`: one approximate lean run per direct import, minus an empty-file baseline)
- [x] Dependency bottleneck graph (`profile --graph --graph-depth N`: project modules expanded, most expensive import marked; external packages are leaves)
- [x] Flamegraph output (folded stacks; render with flamegraph.pl or inferno)
- [x] JSON reports
- [x] Suggested actions in report
- [x] `tpt-lean profile <file>`, `--flamegraph OUT.folded`, `--slowest N`, `--compare a.json b.json`
- [x] Wire into server/MCP (server `profile.run`/`profile.get`; MCP `tpt_lean_profile_file`)

### tpt-lean-lsp
- [x] Rust LSP proxy to official Lean LSP
- [x] Faster document sync, cached symbols, cached diagnostics (symbols are rebuilt only when the text changes; diagnostics are cached per text; a `didChange` with unchanged text does no work; no timing measured)
- [x] Instant project search: the LSP proxy keeps the index open; benchmark about 4 ms per request in debug (Phase 10).
- [x] Better progress reporting (`$/progress` for Lean's elaboration per open document, from `$/lean/fileProgress`; not tested in an editor)
- [x] Request cancellation
- [x] Lightweight syntax features before elaboration finishes
- [x] Features: go-to-definition, hover, document/workspace symbols, diagnostics, goal display, proof-state panel support (`tpt-lean.proofState` command)
- [x] Code actions: import suggestions, lemma search, formatting, explain-error (import quick fix, lemma search and explain-error as commands, formatting as a document action and `textDocument/formatting`)
- [x] `tpt-lean lsp`
- [x] Editor setup docs (VS Code, Neovim, Emacs, Helix) (`docs/editors.md`; settings not yet tried in each editor)

### tpt-lean-docgen
- [ ] Input from indexed sources, sidecar JSON, LSP symbols. Done: indexed sources (`docgen --from-index`) and sidecar JSON (`--from-sidecar`). LSP symbols: decided not to build (`docs/decisions.md`); the index already holds the same symbols.
- [x] Static HTML output
- [x] Local search index
- [x] Dark mode
- [x] Source links
- [x] Theorem/definition pages
- [x] Namespace tree
- [x] Dependency graph (inline SVG on the Dependencies page; omitted above 200 modules)
- [x] JSON export
- [x] `tpt-lean docgen`, `--open`, `--json`, `--include-deps`

---

## Phase 7 — Remaining CLI utilities (not in spec phase list)
- [x] `tpt-lean init <name>` with generated lakefile.lean, lean-toolchain, Main.lean, tpt-lean.toml, .gitignore, README.md
- [x] `init --mathlib`: pinned to the Mathlib tag v4.36.0 (`MATHLIB_PIN`), with `lean-toolchain` set to v4.36.0 to match. The tag exists; a full Mathlib build (hours, several GB) was not run here, so the generated project is unverified end to end.
- [x] Templates: theorem, mathlib, teaching, library (`mathlib` is an alias for `--mathlib` with the default starter; the pinned Mathlib toolchain is still open below)
- [x] `tpt-lean imports` (list graph)
- [x] `imports --unused`
- [x] `imports --suggest "<query>"`
- [x] `imports --minimize <file>`
- [x] Import dependency cost / compile-time estimate: `imports --cost --timed` (Phase 10). No prediction without running Lean.
- [x] `tpt-lean bisect`: commits, imports, flags and deps axes done. `--axis deps` bisects `lake-manifest.json` and `lean-toolchain` changes with the source held fixed, which covers Mathlib updates. Not run against a real Mathlib build (hours); tested with a stand-in check.
- [x] `tpt-lean ci --json --sarif`
- [x] SARIF output + schema validation (`scripts/validate-sarif.py` checks output against the official OASIS 2.1.0 schema, downloaded on demand; not run in CI)
- [x] Machine-readable failure summaries, cache stats in CI output (cache stats are the build cache's hit/miss and entry count; cache hits never skip the build)
- [x] Doctor extensions (server socket health, LSP health, cache age warnings)
- [x] Security hardening pass (path safety fuzzing, symlink escape, device files, timeouts)

---

## Phase 8 — Optional WASM
Crate: `tpt-lean-wasm`

- [x] Verify dependencies compile to WASM and licenses still pass
- [x] Syntax tokenizer binding
- [x] Formatter binding
- [x] CST viewer
- [x] Search over prebuilt compact index
- [x] Documentation search
- [x] Restricted browser-safe API (no process spawn, no native FS)
- [ ] npm packaging and browser/Node examples. Browser example and Node example done (Phase 10). Open: publishing the package is a maintainer decision (`docs/decisions.md`).
- [x] Tests (wasm-bindgen-test or equivalent)

---

## Phase 9 — Release, packaging, docs
- [ ] Verify performance targets (done: search, fmt, context pack, incremental index (27 ms p50 for one edit in 500 files, after a 372 ms full refresh; `crates/tpt-lean-index/tests/bench.rs`); open: cache-hit build, see the cache-hit item)
- [x] Benchmark suite in CI (`benchmarks` job in `.github/workflows/ci.yml` runs the search, formatter and index benchmarks in release mode, uploads `bench-results.txt`, and is advisory (`continue-on-error`) because shared runners are noisy; the server context-pack benchmark needs Lean and is not in that job; the job has not run on GitHub)
- [ ] Per-release dependency license report. The script runs and `cargo deny check licenses bans sources` passes locally; run it at each release.
- [x] Per-release `cargo deny` / `cargo audit` gate
- [x] Versioning policy (crate semver vs ABI version) (`docs/versioning.md`)
- [x] CHANGELOG
- [x] User docs (install, quickstart, every command, JSON schemas): `docs/install.md`, `docs/quickstart.md` (run on a fresh project), `docs/cli.md` (flags taken from the argument checks), `docs/json-schemas.md` (envelope, error codes, kinds checked against real output); linked from the README
- [x] Security model docs (permission classes, path safety, command safety, resource limits) (`docs/security.md`)
- [x] Integration docs: FFI, JSON-RPC API, MCP
- [ ] Generated client SDKs (decide languages). TypeScript done; deciding on other languages is open (`docs/decisions.md`).
- [ ] Decide: publish crates to crates.io. Maintainer decision; see `docs/decisions.md`.
- [ ] Decide: prebuilt binaries on GitHub Releases. Maintainer decision, after the first tag; see `docs/decisions.md`.
- [ ] Decide: other packaging (winget, Homebrew, cargo install). Manifests exist under `packaging/`; submitting them is a maintainer decision.
- [ ] Deferred: review attribution/NOTICE requirements before ever shipping Mathlib-derived prebuilt indexes. Deferred; see `docs/decisions.md`.
- [ ] Deferred: native `.olean`/`.ilean` reader re-evaluation

---

## Cross-cutting (check off when fully done across all phases)
- [x] Every feature has a JSON output mode
- [x] Every path from API/MCP is checked against workspace roots (no API layer yet; WorkspaceRoot exists)
- [x] No arbitrary shell execution; commands built from typed options only
- [ ] Every Lean process has timeout, memory limit (where supported), cancellation, output limit, sanitized env. Decided (`docs/decisions.md`): the LSP client has no memory cap; the watchdog is the limit.
- [x] Index and cache treated as acceleration only; Lean is the source of truth
- [x] No Apache-only (or other disallowed) dependency in the tree
- [x] Unit, golden, integration, FFI, and MCP/API schema tests in place (spec section 17) (unit and golden present; no Lean integration, FFI or MCP tests)
- [x] Windows, Linux, macOS all green in CI. Verified on GitHub: run 49946054637 (master, `3a39f90`): Build and test on windows-latest, ubuntu-latest and macos-latest all succeeded.

---

## Phase 10 — Review follow-ups and adoption (from project review)

### Docs and stale statements
- [x] README: drop the "planned commands exit with code 10" paragraph and the short command table; list every implemented command and link `docs/cli.md` (done: README lists every implemented command and links docs/cli.md)
- [x] Profile: `NOT_MEASURED` in `crates/tpt-lean-profile/src/run.rs` no longer mentions build-step timing (done with `profile --build`; the note was removed and the crate docs point to the CLI)
- [x] `docs/install.md` and README: one-line install commands, marked "after first release" (done: docs/install.md has them under "after first release"; not run until a tag exists)

### Open items to close
- [x] Build-step timing and cache hit/miss report (`profile --build`, `build --report`), from `tpt-lean-build` events (done: `build --report` and `profile --build` print the same report)
- [x] `imports --cost`: attach compile-time estimate per import (done: `imports --cost --timed FILE` reuses the `profile --imports` timings; the whole-project `--cost` stays structural)
- [x] `bisect --axis commits|imports|flags` (done: `--file` and `--flags` select the other axes; the imports and flags checks rewrite the file temporarily and restore it; no live `lake build` run)
- [x] Search ranking: recency and dependency-distance factors, weights in config (done: `[search]` keys default to 0, so ordering is unchanged until a weight is set; recency uses the index's `indexed_at`)
- [x] LSP: keep the index handle open in the proxy instead of opening per request; add a benchmark for instant project search (done: opened once and reused; the benchmark is an ignored test, about 4 ms per request in debug. Lemma search in tpt-lean-adapter still opens the index per call)
- [x] Index: store last diagnostics per file hash (done: schema v3 `diagnostics_cache` with `store_diagnostics` and `cached_diagnostics`; not wired into `check`, since a file hash does not cover imports)
- [x] docgen: `--from-sidecar` input source (done: `docgen --from-sidecar Module`; the sidecar gives no imports or line numbers, and the live path was not run against a built module)
- [x] MCP: resources for ast, goals and build log; schema validation, permission, cancellation and timeout tests (done: the three resources exist; schema validation uses a hand-written validator since no JSON Schema crate is in the lock file; permission denial is tested per tool class; timeouts return `timed_out`; cancellation is covered by the stdio test, which gets no reply for a cancelled request)
- [x] wasm: browser example in `crates/tpt-lean-wasm/npm/examples/`; `private` stays until a publish decision is made (done: examples/browser with build:web; loaded as an ES module in Node, not opened in a browser)
- [x] Sidecar: goals for theorem statements and `sorry` (done: schema v2 adds `target` (`tactic`, `term`, `statement`, `none`); v1 is still read; `sites` mode answers several positions per elaboration)
- [x] LSP: idle and health timeout; memory cap where supported (done: `lsp.idle_timeout_seconds` and `lsp.health_timeout_seconds`; the memory cap is deferred because job objects need `unsafe`; the live idle and hung-server paths are not covered by tests)

### Release and install
- [x] `.github/workflows/release.yml`: on tag `v*`, build `tpt-lean-cli` for Windows, Linux and macOS (x86_64 and aarch64); archive with `tpt-lean` and `tlean`; publish `SHA256SUMS` to the GitHub Release (written; never run on GitHub, needs a tag)
- [x] `scripts/install.sh` and `scripts/install.ps1`: detect OS and arch, download, verify checksum, install to a user directory, print PATH hint; support `--version` and `--dry-run` (written; dry-run tested on Windows with a stubbed uname; a real download is not tested)
- [x] Package manifests under `packaging/`: winget, Homebrew formula, Scoop manifest, plus `scripts/update-manifests.sh` to fill version, URL and hash from a release (templates written; update-manifests.sh tested on a copy; nothing submitted)
- [x] `[package.metadata.binstall]` in `tpt-lean-cli/Cargo.toml` so `cargo binstall` works against the same assets (written; `cargo binstall` itself not run)
- [x] `tpt-lean completions <bash|zsh|fish|powershell>` (done; generated from one table, tested against the help text)
- [x] `doctor --fix`: apply safe fixes (create config, build sidecar, refresh index) after printing a plan (done: index, default config when none exists, and `lake build` of the sidecar source when present)

### New commands (ease of use)
- [x] `tpt-lean setup [--editor vscode|neovim|helix|emacs] [--mcp claude|cursor] [--dry-run]`: writes editor LSP config and MCP server entries from `docs/editors.md` and `docs/mcp.md`; merges without clobbering and shows a diff first (done; merges, shows a diff, --dry-run exits 1 on pending change)
- [x] `tpt-lean watch`: re-check changed files and print a compact diagnostics and proof-state summary; `--json` streams ndjson (reuse `tpt-lean-build/src/watch.rs`) (done; polls file stamps and runs lean per file. It does not reuse tpt-lean-build/src/watch.rs, which runs Lake)
- [x] `tpt-lean upgrade --to VERSION [--apply]`: Lean toolchain move with build check and rollback (plan-only by default; Mathlib pin and manifest are reported, not edited)
- [x] `tpt-lean fix [file] [--apply]`: apply safe mechanical fixes (missing imports from `imports --suggest`, unused imports from `imports --unused`, formatting) as a reviewable patch; dry-run by default; roll back if Lean reports more errors afterwards (done: the planner is unit-tested; the Lean-backed apply and rollback path is not run live here)
- [x] `tpt-lean sorry-report [--deny-sorry]`: list `sorry` and `admit` per declaration with goals where the sidecar provides them; non-zero exit in CI mode (done: `--sidecar` adds goals, one elaboration per file)

### Proposals only (not built; record decision later)
- [x] VS Code extension wrapper around the LSP proxy (`editors/vscode/`; compiles and render tests pass; not run in a VS Code host; not published)
- [x] GitHub Action for `ci --sarif`, as a composite `action.yml` at the repo root instead of a separate `tpt/tpt-lean-action` repo (written; `docs/github-action.md`; YAML checked and the `ci`/`sorry-report` commands checked locally, not run on GitHub)
- [x] Generated TypeScript client from `crates/tpt-lean-server/schemas`: `scripts/gen-ts-client.py`, output `clients/typescript/tpt-lean-api.ts`, CI job `clients` (Phase 12).

### Explicitly open, not doable in this environment
- [ ] Cache-hit build under 200 ms. Decided (`docs/decisions.md`): Lake still runs on a hit, so this is not met by design.
- [x] Go cgo FFI test. Written and passing with MinGW gcc (`crates/tpt-lean-ffi/tests/go/cgo`). Needed two workarounds for spaces in paths; see `docs/ffi.md`.
- [x] CI green on Windows, Linux and macOS. Verified on GitHub: run 49946054637 (`3a39f90`), all nine jobs succeeded.
- [ ] Windows job objects for process limits (workspace forbids `unsafe`). Decided (`docs/decisions.md`): not built.

---

## Phase 11 — Review pass (stubs, stale docs, verify safety)
- [x] `fmt --verify`: a Lean run that exits non-zero with no parsed error is now an error, not "verified" (`crates/tpt-lean-adapter/src/verify.rs`). Before, a broken Lean install let formatting through unchecked.
- [x] Stale "not implemented" claims corrected to match the code: `tpt-lean-profile` crate docs and README (flamegraph, memory, slow imports, dependency graph are implemented), CLI CHANGELOG (flamegraph, `fmt --verify`), CLI README (exit code 10 is reserved, no command returns it).
- [x] Bisect limitation corrected in `tpt-lean-tools` docs: commits, imports and flags axes exist; dependency and Mathlib axes do not.
- [x] CI cache statistics described accurately as a single pre-build probe, in `tpt-lean-tools` README and CHANGELOG.
- [x] `tpt-lean doctor`: the Lean version is probed from the project directory, so elan applies the project's pin. A mismatch with `lean-toolchain` prints the fix (`elan toolchain install ...`). The compatibility decision is a pure function with unit tests (`crates/tpt-lean-tools/src/project_doctor.rs`).
- [x] `tpt-lean doctor`: the built sidecar's `lean-toolchain` pin is compared with the installed Lean; a mismatch warns with the fix. The binary does not record its Lean version, so only the pins are compared.
- [x] `tpt-lean init <dir> --ci`: writes `.github/workflows/lean.yml`, which calls `tpt-solutions/tpt-lean@v0.1.0` (`CI_ACTION_TAG`). With `--mathlib` it installs elan and runs `lake exe cache get` before the action. Both outputs parse as YAML and are tested. The workflow cannot run until `v0.1.0` is published.
- [x] Review ideas recorded under "Ideas" above.
- [x] Full workspace test run with Lean 4.36.0 passes; `fmt --check` and clippy `-D warnings` pass on the touched crates.
- [x] CI cache stats: real per-file hits. `ci` snapshots the `.olean` files under `.lake` before and after `lake build`; a module whose `.olean` was rewritten is rebuilt, and one whose `.olean` is unchanged is reused. Verified on a demo project (first run 2 rebuilt; second 2 reused; after editing one module, 1 rebuilt and 1 reused).
- [x] `Error::not_implemented` constructor removed (no callers).
- [x] Test setup check: `scripts/dev-check.sh` and `scripts/dev-check.ps1` check cargo, lean and ELAN_HOME before running fmt, clippy and tests (Phase 12).
- [ ] Adoption: publish a first tagged release so the release workflow, install scripts and package manifests are exercised (none has run on GitHub yet).
- [x] Adoption: doctor checks that the `lean` found on PATH matches `lean-toolchain` and the sidecar build, with the fix command printed (done, Phase 11)

### Ideas (proposed, not started)
- [x] Verified repair loop: `tpt-lean repair FILE` tries tactics at each `sorry`/`admit` and keeps those Lean accepts (done, Phase 12). Candidates use the warm session by default; `simp?`/`exact?` are tried too.
- [x] Proof-drift report: `tpt-lean drift --from REV --to REV` lists declarations whose `sorry`/`admit` count changed (done, Phase 12). Goals are not compared.
- [ ] First tagged release (`v0.1.0`): exercises the release workflow, install scripts, and Homebrew/Scoop/winget manifests, none of which has run on GitHub.
- [x] `init --ci`: generate a GitHub Actions workflow for the new project (done, Phase 11)
- [x] Devcontainer / Codespaces config with Lean and tpt-lean preinstalled: `init --devcontainer` (done, Phase 12).
- [x] `tpt-lean demo`: scaffolds a sample project and runs `repair` as a dry run (done, Phase 12). It runs repair, not check, explain and fmt.
- [ ] Publish the VS Code extension (built and render-tested; never run in a VS Code host). Needs a marketplace publisher account; not possible here.

## Phase 12 — Adoption features (drift, repair, demo, devcontainer)
- [x] `drift` (`crates/tpt-lean-tools/src/drift.rs`): compares textual `sorry`/`admit` counts per declaration between two git revisions with `git show`. Tests use a temporary git repository.
- [x] `repair` (`crates/tpt-lean-tools/src/repair.rs`): accepts a candidate only if Lean reports no new errors, no new `sorry` warnings and fewer `sorry`/`admit` tokens. Tested against real Lean 4.36.0 (`closes_a_trivial_hole_and_keeps_the_rest`).
- [x] `demo` and `init --devcontainer` (CLI). Devcontainer JSON is tested for validity.
- [x] `doctor` checks the Lean version from the project directory (Phase 11).
- [x] `repair` is slow: one `lean` run per candidate. Done: candidates use a warm `lake serve` session by default (about 0.2 s per candidate after about 10 s of startup on the demo, against about 2 s per run); `--cold` restores per-run checks. Falls back to per-run checks if the session fails; a test checks that the session stays warm.
- [ ] `repair` goal comparison. Decided (`docs/decisions.md`): not built. A candidate only replaces a `sorry`/`admit` in a proof body, and Lean accepts it only when it reports no new errors and the file has fewer holes, so a separate goal comparison would add nothing.
- [x] `drift` flags weakened statements. `drift --statements` compares Lean's elaborated statements per declaration: a gained hypothesis is weakened; a changed conclusion or hypotheses are listed for review. This is a syntactic check, not a proof that the new statement is weaker, and it elaborates each changed file twice.
- [ ] The devcontainer and CI workflow reference `v0.1.0`, which is not tagged yet (tagging deferred by the maintainer).

## Phase 13 — Remaining items pass
- [x] TypeScript client generated from the server schemas (`scripts/gen-ts-client.py`), type-checked with `tsc --strict` and runtime-tested under Node 22; CI job `clients` runs both.
- [x] `repair` tries `simp?` and `exact?`, and writes the verified suggestion. Tested on real Lean: `theorem swap ... := by exact Nat.add_comm a b` compiles.
- [x] `scripts/dev-check.sh` and `scripts/dev-check.ps1`: environment check, then fmt, clippy and tests.
- [x] `Error::not_implemented` removed.
- [x] CI cache stats report `modules_rebuilt`.
- [x] MCP timeout test against real Lean.
- [x] C harness built with clang and run (passes). Go no-cgo tests run for real (six pass).
- [x] `cargo deny check licenses bans sources` passes; license report script runs.
- [x] `docs/decisions.md` records the open maintainer decisions and the reasons for each deferral.
- [ ] Everything still open is listed in `docs/decisions.md` or above with its reason: CI runs on GitHub, the first tag, publishing, the job-object and `unsafe` policy, the cache-hit design, and the VS Code marketplace.

